// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Minimal readers for what the campaign setup needs from job prefabs, start
//! item sets, the human names file and the human head presets, plus the
//! starting crew composition.
//! Rules: `docs/specs/campaign-setup.md` §2.2.2, §6.1 and §6.4; `<Override>`
//! handling: `docs/specs/content-packages.md` §5.2.
//!
//! Each reader takes the already parsed root element of one content file and
//! returns its entries in file order. Merging several files (collection
//! order, overrides between packages) is the prefab collection's job.

use abyssal_xml::{Element, values};

/// Default `campaignsetupuiorder` of a job.
pub const DEFAULT_UI_ORDER: i32 = 10;

/// How many jobs the fallback crew takes when no job has an initial count.
const FALLBACK_CREW: usize = 3;

/// What the campaign setup needs from a job prefab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobInfo {
    /// `identifier`, lower-cased.
    pub identifier: String,
    /// `initialcount`: crew members of this job in a new campaign (default 0;
    /// negative values count as 0).
    pub initial_count: u32,
    /// `campaignsetupuiorder`: column order in the crew page (default 10).
    pub ui_order: i32,
    /// `uicolor`, unparsed.
    pub ui_color: Option<String>,
    /// Number of `ItemSet` children (outfit variants).
    pub variants: usize,
    /// `hiddenjob`.
    pub hidden: bool,
    /// True if the element was inside `<Override>`.
    pub is_override: bool,
}

/// A start item set prefab (`StartItems` content type).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartItemSet {
    /// `identifier`, lower-cased.
    pub identifier: String,
    /// `order` in the settings window (default 0).
    pub order: i32,
    /// True if the element was inside `<Override>`.
    pub is_override: bool,
    /// The items, in file order (`initial-supplies.md` §5.1).
    pub entries: Vec<StartItem>,
}

/// One entry of a start item set (`initial-supplies.md` §5.1). Element
/// names are not checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartItem {
    /// `identifier`: the item prefab, as written (trimmed).
    pub identifier: String,
    /// `amount` (default 1).
    pub amount: i32,
    /// `multiplayeronly` (default false): skipped in single-player modes.
    pub multiplayer_only: bool,
}

/// The set to use (§5.2 step 1 of `initial-supplies.md`): among the sets
/// with `identifier` (letter case ignored), an override wins over the
/// base definition; otherwise the first one.
pub fn find_start_item_set<'a>(
    sets: &'a [StartItemSet],
    identifier: &str,
) -> Option<&'a StartItemSet> {
    let mut matching = sets
        .iter()
        .filter(|s| s.identifier.eq_ignore_ascii_case(identifier.trim()));
    let first = matching.next()?;
    Some(
        std::iter::once(first)
            .chain(matching)
            .find(|s| s.is_override)
            .unwrap_or(first),
    )
}

/// Collects prefab elements named `prefab` under `e`, descending into the
/// root, plural containers named `container` and `<Override>` elements (which
/// mark everything below them as overrides). Anything else is skipped.
fn collect_prefabs<'a>(
    e: &'a Element,
    prefab: &str,
    container: &str,
    in_override: bool,
    is_root: bool,
    out: &mut Vec<(&'a Element, bool)>,
) {
    if e.is(prefab) {
        out.push((e, in_override));
    } else if e.is("override") {
        for child in &e.children {
            collect_prefabs(child, prefab, container, true, false, out);
        }
    } else if is_root || e.is(container) {
        for child in &e.children {
            collect_prefabs(child, prefab, container, in_override, false, out);
        }
    }
}

/// The lower-cased, non-empty `identifier` of a prefab element.
fn identifier(e: &Element) -> Option<String> {
    let id = e.attr("identifier").unwrap_or("").trim();
    if id.is_empty() {
        tracing::error!(
            "{} element on line {} has no identifier; skipped",
            e.name,
            e.line
        );
        None
    } else {
        Some(id.to_lowercase())
    }
}

/// An integer attribute read with the helper rules; invalid → error, default.
fn int_attr(e: &Element, name: &str, default: i32) -> i32 {
    match e.attr(name) {
        None => default,
        Some(v) => values::parse_i32(v).unwrap_or_else(|err| {
            tracing::error!("{} line {}: {name}: {err}", e.name, e.line);
            default
        }),
    }
}

/// A boolean attribute read with the helper rules; invalid → error, false.
fn bool_attr(e: &Element, name: &str) -> bool {
    match e.attr(name) {
        None => false,
        Some(v) => values::parse_bool(v).unwrap_or_else(|err| {
            tracing::error!("{} line {}: {name}: {err}", e.name, e.line);
            false
        }),
    }
}

/// Reads the jobs of a `Jobs` content file (root `Jobs`, a single `Job` or
/// `Override`). Other elements (e.g. `ItemRepairPriorities`) are ignored.
pub fn parse_jobs(root: &Element) -> Vec<JobInfo> {
    let mut elements = Vec::new();
    collect_prefabs(root, "job", "jobs", false, true, &mut elements);
    elements
        .into_iter()
        .filter_map(|(e, is_override)| {
            Some(JobInfo {
                identifier: identifier(e)?,
                initial_count: u32::try_from(int_attr(e, "initialcount", 0)).unwrap_or(0),
                ui_order: int_attr(e, "campaignsetupuiorder", DEFAULT_UI_ORDER),
                ui_color: e.attr("uicolor").map(str::to_owned),
                variants: e.children_named("itemset").count(),
                hidden: bool_attr(e, "hiddenjob"),
                is_override,
            })
        })
        .collect()
}

/// A `StartItems` content file read like a generic prefab file
/// (`initial-supplies.md` §5.1, `content-packages.md` §5.2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartItemFile {
    /// The item sets in file order.
    pub sets: Vec<StartItemSet>,
    /// The file has a `<Clear>` element: it is an override file for start
    /// item sets.
    pub clears: bool,
    /// Content errors (invalid element names, sets without an identifier).
    /// Each one fails the package in the original (`content-packages.md`
    /// §6.3).
    pub errors: Vec<String>,
}

/// Reads a `StartItems` content file (§5.1): from the root, `StartItems`
/// recurses into its children (nested plural elements too), `ItemSet` is
/// one set (the root may itself be one), `Override` handles its children
/// as overrides, `Clear` marks the file as an override file, and any other
/// element name is a content error.
pub fn read_start_item_file(root: &Element) -> StartItemFile {
    let mut out = StartItemFile::default();
    walk_start_items(root, false, &mut out);
    out
}

fn walk_start_items(e: &Element, in_override: bool, out: &mut StartItemFile) {
    if e.is("startitems") {
        for child in &e.children {
            walk_start_items(child, in_override, out);
        }
    } else if e.is("override") {
        for child in &e.children {
            walk_start_items(child, true, out);
        }
    } else if e.is("clear") {
        out.clears = true;
    } else if e.is("itemset") {
        let id = e.attr("identifier").unwrap_or("").trim();
        if id.is_empty() {
            out.errors.push(format!(
                "start item set on line {} has no identifier",
                e.line
            ));
            return;
        }
        out.sets.push(StartItemSet {
            identifier: id.to_lowercase(),
            order: int_attr(e, "order", 0),
            is_override: in_override,
            entries: e
                .children
                .iter()
                .map(|item| StartItem {
                    identifier: item.attr("identifier").unwrap_or("").trim().to_owned(),
                    amount: int_attr(item, "amount", 1),
                    multiplayer_only: bool_attr(item, "multiplayeronly"),
                })
                .collect(),
        });
    } else {
        out.errors.push(format!(
            "invalid element <{}> on line {} in a start item file",
            e.name, e.line
        ));
    }
}

/// Reads the item sets of a `StartItems` content file (§5.1); content
/// errors are logged. See [`read_start_item_file`].
pub fn parse_start_item_sets(root: &Element) -> Vec<StartItemSet> {
    let file = read_start_item_file(root);
    for e in &file.errors {
        tracing::error!("{e}");
    }
    file.sets
}

/// The start item sets of every loaded `StartItems` file, given as
/// (package load priority, file) in load order (`content-packages.md`
/// §5.2): when some file has `<Clear>`, sets from packages with a lower
/// priority index than the highest-index clearing package are hidden.
pub fn merge_start_item_files(files: &[(usize, StartItemFile)]) -> Vec<StartItemSet> {
    let floor = files
        .iter()
        .filter(|(_, f)| f.clears)
        .map(|(p, _)| *p)
        .max();
    files
        .iter()
        .filter(|(p, _)| floor.is_none_or(|floor| *p >= floor))
        .flat_map(|(_, f)| f.sets.iter().cloned())
        .collect()
}

/// The starting crew (§6.1) with a fresh random generator: see
/// [`crew_composition_with`].
pub fn crew_composition(jobs: &[JobInfo]) -> Vec<(usize, usize)> {
    crew_composition_with(jobs, &mut fastrand::Rng::new())
}

/// The starting crew (§6.1) as `(job index, variant)` pairs: `initial_count`
/// members per job in collection order, each with a uniformly random
/// variant; if that gives nobody, one member of each of the first three
/// jobs (hidden ones included). Sorted by `ui_order`; the sort is stable
/// (the original's is not, so equal orders may come out differently there).
pub fn crew_composition_with(jobs: &[JobInfo], rng: &mut fastrand::Rng) -> Vec<(usize, usize)> {
    let mut variant = |job: &JobInfo| match job.variants {
        0 => 0,
        n => rng.usize(..n),
    };
    let mut crew: Vec<(usize, usize)> = jobs
        .iter()
        .enumerate()
        .flat_map(|(i, job)| (0..job.initial_count).map(move |_| (i, job)))
        .map(|(i, job)| (i, variant(job)))
        .collect();
    if crew.is_empty() {
        tracing::error!(
            "no starting crew: no job prefab has an initial count; set `initialcount` on the jobs that should start in the crew"
        );
        tracing::warn!(
            "using the first {FALLBACK_CREW} jobs as the starting crew, hidden ones included"
        );
        crew = jobs
            .iter()
            .enumerate()
            .take(FALLBACK_CREW)
            .map(|(i, job)| (i, variant(job)))
            .collect();
    }
    crew.sort_by_key(|(i, _)| jobs[*i].ui_order);
    crew
}

/// One name entry of the names file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NameEntry {
    /// Element name, lower-cased (the placeholder it fills).
    element: String,
    value: String,
    /// Required head tags, lower-cased.
    tags: Vec<String>,
}

/// A character names file (§6.4): a `format` with `[element]` placeholders
/// and entries `<element value="…" tags="…"/>`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NamesFile {
    /// `format` of the root, e.g. `[firstname] [lastname]`; empty if missing.
    pub format: String,
    entries: Vec<NameEntry>,
}

impl NamesFile {
    /// Reads the names file's root element. Children without a `value`
    /// attribute are skipped.
    pub fn parse(root: &Element) -> Self {
        let entries = root
            .children
            .iter()
            .filter_map(|e| {
                Some(NameEntry {
                    element: e.name.to_lowercase(),
                    value: e.attr("value")?.to_owned(),
                    tags: values::identifier_list(e.attr("tags").unwrap_or(""))
                        .map(str::to_lowercase)
                        .collect(),
                })
            })
            .collect();
        Self {
            format: root.attr("format").unwrap_or("").to_owned(),
            entries,
        }
    }

    /// A random name with a fresh random generator: see
    /// [`NamesFile::random_name_with`].
    pub fn random_name(&self, head_tags: &[String]) -> String {
        self.random_name_with(head_tags, &mut fastrand::Rng::new())
    }

    /// The format with each `[element]` replaced by a random value among
    /// that element's entries whose tags are all among `head_tags`
    /// (case-insensitive; entries without tags always qualify). A placeholder
    /// without any qualifying entry becomes empty (with a warning).
    pub fn random_name_with(&self, head_tags: &[String], rng: &mut fastrand::Rng) -> String {
        let mut out = String::with_capacity(self.format.len());
        let mut rest = self.format.as_str();
        while let Some(open) = rest.find('[') {
            let Some(close) = rest[open..].find(']').map(|c| open + c) else {
                break;
            };
            out.push_str(&rest[..open]);
            let element = &rest[open + 1..close];
            let candidates: Vec<&NameEntry> = self
                .entries
                .iter()
                .filter(|n| n.element.eq_ignore_ascii_case(element))
                .filter(|n| {
                    n.tags
                        .iter()
                        .all(|t| head_tags.iter().any(|h| h.eq_ignore_ascii_case(t)))
                })
                .collect();
            if candidates.is_empty() {
                tracing::warn!("names file: no {element:?} entry matches tags {head_tags:?}");
            } else {
                out.push_str(&candidates[rng.usize(..candidates.len())].value);
            }
            rest = &rest[close + 1..];
        }
        out.push_str(rest);
        out
    }
}

/// The `Character` element of a character file (the root, or the first one
/// inside a root `<Override>`).
fn character_element(root: &Element) -> Option<&Element> {
    if root.is("override") {
        root.child("character")
    } else {
        Some(root)
    }
}

/// The `tags` of each head preset (`Heads/Head`) of a character file, in file
/// order, lower-cased.
pub fn parse_head_tags(character_root: &Element) -> Vec<Vec<String>> {
    let Some(character) = character_element(character_root) else {
        return Vec::new();
    };
    character
        .children_named("heads")
        .flat_map(|heads| heads.children_named("head"))
        .map(|head| {
            values::identifier_list(head.attr("tags").unwrap_or(""))
                .map(str::to_lowercase)
                .collect()
        })
        .collect()
}

/// The raw `path` of the character file's `names` element, if present and
/// not empty.
pub fn names_path(character_root: &Element) -> Option<String> {
    character_element(character_root)?
        .child("names")?
        .attr("path")
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn element(xml: &str) -> Element {
        Document::parse(xml).unwrap().root
    }

    const JOBS: &str = r#"<Jobs>
        <Job identifier="Pilot" initialcount="1" CampaignSetupUIOrder="5" uicolor="0.5,0.5,1">
          <ItemSet/><itemset/><Skills/>
        </Job>
        <Job identifier="cook" initialcount="2" campaignsetupuiorder="1"><ItemSet/></Job>
        <Job identifier="ghost" hiddenjob="true" initialcount="-1"/>
        <Job initialcount="1"/>
        <ItemRepairPriorities><Job identifier="nested"/></ItemRepairPriorities>
        <Override>
          <Job identifier="cook" initialcount="0" hiddenjob="maybe"/>
        </Override>
      </Jobs>"#;

    #[test]
    fn reads_jobs_and_overrides() {
        let jobs = parse_jobs(&element(JOBS));
        let ids: Vec<_> = jobs.iter().map(|j| j.identifier.as_str()).collect();
        assert_eq!(ids, ["pilot", "cook", "ghost", "cook"]);
        let pilot = &jobs[0];
        assert_eq!(
            (pilot.initial_count, pilot.ui_order, pilot.variants),
            (1, 5, 2)
        );
        assert_eq!(pilot.ui_color.as_deref(), Some("0.5,0.5,1"));
        assert!(!pilot.hidden && !pilot.is_override);
        let ghost = &jobs[2];
        assert_eq!((ghost.initial_count, ghost.ui_order), (0, DEFAULT_UI_ORDER));
        assert!(ghost.hidden && ghost.ui_color.is_none());
        assert!(jobs[3].is_override && !jobs[3].hidden, "bad bool → false");

        let single = parse_jobs(&element(r#"<override><Job identifier="a"/></override>"#));
        assert_eq!(single.len(), 1);
        assert!(single[0].is_override);
        assert_eq!(parse_jobs(&element(r#"<job identifier="b"/>"#)).len(), 1);
    }

    #[test]
    fn crew_from_initial_counts_sorted_by_order() {
        let jobs = parse_jobs(&element(JOBS));
        let mut rng = fastrand::Rng::with_seed(7);
        let crew = crew_composition_with(&jobs[..3], &mut rng);
        let indices: Vec<_> = crew.iter().map(|(i, _)| *i).collect();
        assert_eq!(indices, [1, 1, 0], "cook (order 1) twice, then pilot (5)");
        assert!(crew[2].1 < 2);
        assert_eq!(crew[0].1, 0, "one variant → variant 0");
    }

    #[test]
    fn variants_are_random_and_in_range() {
        let job = |v| JobInfo {
            identifier: "x".into(),
            initial_count: 50,
            ui_order: 0,
            ui_color: None,
            variants: v,
            hidden: false,
            is_override: false,
        };
        let crew = crew_composition(&[job(3), job(0)]);
        assert_eq!(crew.len(), 100);
        assert!(
            crew.iter()
                .all(|&(i, v)| if i == 0 { v < 3 } else { v == 0 })
        );
        let distinct: std::collections::BTreeSet<_> = crew[..50].iter().map(|c| c.1).collect();
        assert!(distinct.len() > 1);
    }

    #[test]
    fn fallback_takes_first_three_jobs_including_hidden() {
        let jobs = parse_jobs(&element(
            r#"<Jobs>
                <Job identifier="a" campaignsetupuiorder="3"/>
                <Job identifier="b" hiddenjob="true"/>
                <Job identifier="c" campaignsetupuiorder="1"/>
                <Job identifier="d" campaignsetupuiorder="0"/>
              </Jobs>"#,
        ));
        let crew = crew_composition(&jobs);
        let indices: Vec<_> = crew.iter().map(|(i, _)| *i).collect();
        assert_eq!(indices, [2, 0, 1]);
        assert!(crew_composition(&[]).is_empty());
    }

    #[test]
    fn start_item_entries_and_set_choice() {
        let sets = parse_start_item_sets(&element(
            r#"<StartItems>
                <ItemSet identifier="normal"><Item identifier=" a " amount="3"/><Thing identifier="b" MultiPlayerOnly="true"/></ItemSet>
                <Override><ItemSet identifier="Normal"><Item identifier="c"/></ItemSet></Override>
              </StartItems>"#,
        ));
        assert_eq!(
            sets[0].entries,
            [
                StartItem {
                    identifier: "a".into(),
                    amount: 3,
                    multiplayer_only: false
                },
                StartItem {
                    identifier: "b".into(),
                    amount: 1,
                    multiplayer_only: true
                }
            ]
        );
        let chosen = find_start_item_set(&sets, "NORMAL").unwrap();
        assert!(chosen.is_override);
        assert!(find_start_item_set(&sets, "hard").is_none());
    }

    #[test]
    fn reads_start_item_sets() {
        let sets = parse_start_item_sets(&element(
            r#"<StartItems>
                <ItemSet identifier="Easy" order="2"><Item identifier="x"/></ItemSet>
                <ItemSet identifier="plain"/>
                <Override><ItemSet identifier="hard" order="bad"/></Override>
              </StartItems>"#,
        ));
        assert_eq!(
            sets,
            [
                StartItemSet {
                    identifier: "easy".into(),
                    order: 2,
                    is_override: false,
                    entries: vec![StartItem {
                        identifier: "x".into(),
                        amount: 1,
                        multiplayer_only: false
                    }],
                },
                StartItemSet {
                    identifier: "plain".into(),
                    order: 0,
                    is_override: false,
                    entries: Vec::new(),
                },
                StartItemSet {
                    identifier: "hard".into(),
                    order: 0,
                    is_override: true,
                    entries: Vec::new(),
                },
            ]
        );
    }

    #[test]
    fn start_item_files_are_read_like_generic_prefab_files() {
        // Nested plural elements recurse; an override inside a plural
        // element and a plural element inside an override.
        let file = read_start_item_file(&element(
            r#"<StartItems>
                <startitems><ItemSet identifier="a"/></startitems>
                <Override><StartItems><ItemSet identifier="b"/></StartItems></Override>
                <Clear/>
              </StartItems>"#,
        ));
        let ids: Vec<_> = file
            .sets
            .iter()
            .map(|s| (s.identifier.as_str(), s.is_override))
            .collect();
        assert_eq!(ids, [("a", false), ("b", true)]);
        assert!(file.clears);
        assert!(file.errors.is_empty());
        // The root may itself be one set, or an override.
        let single = read_start_item_file(&element(r#"<itemset identifier="solo"/>"#));
        assert_eq!(single.sets[0].identifier, "solo");
        let over = read_start_item_file(&element(
            r#"<Override><ItemSet identifier="x"/></Override>"#,
        ));
        assert!(over.sets[0].is_override);
        // Any other element name is a content error; the rest still loads.
        let bad = read_start_item_file(&element(
            r#"<StartItems><Item identifier="loose"/><ItemSet identifier="ok"/><ItemSet/></StartItems>"#,
        ));
        assert_eq!(bad.sets.len(), 1);
        assert_eq!(bad.errors.len(), 2, "{:?}", bad.errors);
        assert!(bad.errors[0].contains("<Item>"));
        let bad_root = read_start_item_file(&element(r#"<Items/>"#));
        assert!(bad_root.sets.is_empty());
        assert_eq!(bad_root.errors.len(), 1);
    }

    #[test]
    fn clear_hides_start_item_sets_of_lower_priority_indices() {
        let file = |id: &str, clears: bool| StartItemFile {
            sets: vec![StartItemSet {
                identifier: id.into(),
                order: 0,
                is_override: false,
                entries: Vec::new(),
            }],
            clears,
            errors: Vec::new(),
        };
        let ids = |sets: Vec<StartItemSet>| -> Vec<String> {
            sets.into_iter().map(|s| s.identifier).collect()
        };
        let files = [(0, file("a", false)), (1, file("b", false))];
        assert_eq!(ids(merge_start_item_files(&files)), ["a", "b"]);
        let files = [
            (0, file("a", false)),
            (1, file("b", true)),
            (2, file("c", false)),
        ];
        assert_eq!(ids(merge_start_item_files(&files)), ["b", "c"]);
    }

    const NAMES: &str = r#"<names format="[firstname] [lastname]!">
        <firstname value="Sam"/>
        <firstname tags="female" value="Ann"/>
        <FirstName tags="male,tall" value="Bob"/>
        <lastname value="Smith"/>
        <lastname/>
      </names>"#;

    #[test]
    fn names_follow_head_tags() {
        let names = NamesFile::parse(&element(NAMES));
        assert_eq!(names.format, "[firstname] [lastname]!");
        let tags = |t: &[&str]| t.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let mut rng = fastrand::Rng::with_seed(1);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..200 {
            seen.insert(names.random_name_with(&tags(&["head1", "Male"]), &mut rng));
        }
        assert_eq!(
            seen.into_iter().collect::<Vec<_>>(),
            ["Sam Smith!"],
            "Bob needs `tall` too, Ann needs `female`"
        );
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..200 {
            seen.insert(names.random_name_with(&tags(&["tall", "male", "x"]), &mut rng));
        }
        assert_eq!(
            seen.into_iter().collect::<Vec<_>>(),
            ["Bob Smith!", "Sam Smith!"]
        );
    }

    #[test]
    fn unknown_placeholders_become_empty() {
        let names = NamesFile::parse(&element(
            r#"<names format="[title] [lastname] [open"><lastname value="Doe"/></names>"#,
        ));
        assert_eq!(names.random_name(&[]), " Doe [open");
        assert_eq!(NamesFile::parse(&element("<names/>")).random_name(&[]), "");
    }

    #[test]
    fn reads_heads_and_names_path() {
        let root = element(
            r#"<Character speciesname="Test">
                <names path="Content/Names.xml"/>
                <Heads>
                  <Head tags="head1,Male" sheetindex="0,0"/>
                  <Head tags="head1, female" sheetindex="1,0"/>
                  <Head sheetindex="2,0"/>
                </Heads>
              </Character>"#,
        );
        assert_eq!(
            parse_head_tags(&root),
            [vec!["head1", "male"], vec!["head1", "female"], vec![]]
        );
        assert_eq!(names_path(&root).as_deref(), Some("Content/Names.xml"));
        let wrapped = element(
            r#"<Override><Character><Heads><Head tags="a"/></Heads></Character></Override>"#,
        );
        assert_eq!(parse_head_tags(&wrapped), [vec!["a"]]);
        assert_eq!(names_path(&wrapped), None);
    }

    fn install_file(relative: &str) -> Option<Element> {
        let dir = std::env::var_os("ABYSSAL_GAME_DIR")?;
        let bytes = std::fs::read(std::path::Path::new(&dir).join(relative)).unwrap();
        Some(Document::parse_bytes(&bytes).unwrap().root)
    }

    #[test]
    #[ignore = "needs ABYSSAL_GAME_DIR"]
    fn vanilla_crew_items_and_names() {
        let Some(jobs_root) = install_file("Content/Jobs.xml") else {
            return;
        };
        let jobs = parse_jobs(&jobs_root);
        let crew = crew_composition(&jobs);
        let ids: Vec<_> = crew
            .iter()
            .map(|(i, _)| jobs[*i].identifier.as_str())
            .collect();
        assert_eq!(ids, ["captain", "engineer", "mechanic"]);
        let variants: Vec<_> = crew.iter().map(|(i, _)| jobs[*i].variants).collect();
        assert_eq!(variants, [3, 2, 2]);
        assert!(crew.iter().all(|(i, v)| *v < jobs[*i].variants));

        let sets = parse_start_item_sets(&install_file("Content/Items/StartItems.xml").unwrap());
        // `initial-supplies.md` §5.1: `normal` has 27 entries, 61 items, 60
        // without the multiplayer-only book.
        let normal = find_start_item_set(&sets, "Normal").unwrap();
        assert_eq!(normal.entries.len(), 27);
        let total: i32 = normal.entries.iter().map(|e| e.amount).sum();
        let single: i32 = normal
            .entries
            .iter()
            .filter(|e| !e.multiplayer_only)
            .map(|e| e.amount)
            .sum();
        assert_eq!((total, single), (61, 60));
        let sets: Vec<_> = sets
            .iter()
            .map(|s| (s.identifier.as_str(), s.order))
            .collect();
        assert_eq!(sets, [("easy", 2), ("normal", 1), ("hard", 0)]);

        let human = install_file("Content/Characters/Human/Human.xml").unwrap();
        let path = names_path(&human).unwrap();
        assert_eq!(path, "Content/Characters/Human/names.xml");
        let heads = parse_head_tags(&human);
        assert_eq!(heads.len(), 32);
        let names = NamesFile::parse(&install_file(&path).unwrap());
        assert_eq!(names.format, "[firstname] [lastname]");
        for head in &heads {
            let name = names.random_name(head);
            assert!(name.split(' ').all(|part| !part.is_empty()), "{name:?}");
        }
    }
}
