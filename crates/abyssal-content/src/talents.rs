// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Talent prefabs (`Talents` content) and talent trees (`TalentTrees`
//! content), the rules of the trees ([`rules`]), what a character remembers
//! ([`record`], [`stats`]) and what talents do ([`program`]).
//! Rules: docs/specs/tab-menu.md §8.3, §8.3.1; docs/specs/talents/.

pub mod program;
pub mod record;
pub mod rules;
pub mod stats;

use std::cmp::Ordering;
use std::sync::Arc;

use abyssal_xml::{Element, color, values};

use crate::prefab_files::{PrefabSource, Shape, active};
use record::{Migration, MigrationKind};
use stats::StatType;

/// A `<Replace>` of a talent description (§8.3.1 step 2).
#[derive(Debug, Clone, PartialEq)]
pub struct DescriptionReplace {
    /// The text replaced in the line, e.g. `[duration]`.
    pub tag: String,
    /// `value` split on commas: text keys or literals.
    pub values: Vec<String>,
    /// `color` as written.
    pub color: Option<String>,
}

/// One `<Description>` line of a talent.
#[derive(Debug, Clone, PartialEq)]
pub struct DescriptionPart {
    /// The text key (the literal tag when the text is missing).
    pub tag: String,
    /// Its replacements.
    pub replaces: Vec<DescriptionReplace>,
}

/// One `<Talent>`.
#[derive(Debug, Clone, PartialEq)]
pub struct TalentPrefab {
    /// `identifier`.
    pub identifier: String,
    /// `nameidentifier`: a full text key for the name.
    pub name_identifier: Option<String>,
    /// The `<Icon>` sprite element (the last one wins).
    pub icon: Option<Element>,
    /// `coloroverride` ((0, 0, 0, 0) = none).
    pub color_override: Option<[u8; 4]>,
    /// `trackedstat` and `trackedmax` (default 100).
    pub tracked_stat: Option<(String, f32)>,
    /// `<Description>` lines in order.
    pub description: Vec<DescriptionPart>,
    /// `ishiddenextratalent`: not listed and not announced.
    pub hidden_extra: bool,
    /// `abilityeffectsstackwithsametalent`: false = a crew-wide trigger
    /// reaches only the first crew member who has it.
    pub stacks: bool,
    /// What old saves need.
    pub migrations: Vec<Migration>,
    /// The element, for [`program::TalentProgram`].
    pub element: Arc<Element>,
}

fn read_migrations(el: &Element, talent: &str, errors: &mut Vec<String>) -> Vec<Migration> {
    let text = |c: &Element, name: &str| c.attr(name).unwrap_or("").trim().to_owned();
    let mut out = Vec::new();
    for c in el.children_named("migrations").flat_map(|m| &m.children) {
        let version = text(c, "version");
        let kind = if c.is("addstat") {
            MigrationKind::AddStat {
                stat: StatType::parse(&text(c, "stattype")).unwrap_or(StatType::None),
                identifier: text(c, "statidentifier"),
                value: values::parse_f32(&text(c, "value")).unwrap_or(0.0),
                remove_on_death: values::parse_bool(&text(c, "removeondeath")).unwrap_or(false),
            }
        } else if c.is("updatestatidentifier") {
            MigrationKind::Rename {
                old: text(c, "old"),
                new: text(c, "new"),
            }
        } else {
            errors.push(format!(
                "talent \"{talent}\": unknown migration <{}>",
                c.name
            ));
            continue;
        };
        if version.is_empty() {
            errors.push(format!(
                "talent \"{talent}\": a migration without a version"
            ));
            continue;
        }
        out.push(Migration { version, kind });
    }
    out
}

impl TalentPrefab {
    fn read(el: &Element, identifier: String, errors: &mut Vec<String>) -> Self {
        let flag = |name: &str, default: bool| {
            let v = el.attr(name).and_then(|v| values::parse_bool(v).ok());
            v.unwrap_or(default)
        };
        let tracked_stat = el
            .attr("trackedstat")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                let max = el
                    .attr("trackedmax")
                    .and_then(|v| values::parse_f32(v).ok())
                    .unwrap_or(100.0);
                (s.to_owned(), max)
            });
        Self {
            name_identifier: el
                .attr("nameidentifier")
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            icon: el.children_named("icon").last().cloned(),
            color_override: el
                .attr("coloroverride")
                .map(color::parse_color_or_white)
                .filter(|c| *c != [0, 0, 0, 0]),
            tracked_stat,
            description: el
                .children_named("description")
                .map(|d| DescriptionPart {
                    tag: d.attr("tag").unwrap_or("").trim().to_owned(),
                    replaces: d
                        .children_named("replace")
                        .map(|r| DescriptionReplace {
                            tag: r.attr("tag").unwrap_or("").to_owned(),
                            values: r
                                .attr("value")
                                .unwrap_or("")
                                .split(',')
                                .map(|v| v.trim().to_owned())
                                .collect(),
                            color: r.attr("color").map(str::to_owned),
                        })
                        .collect(),
                })
                .collect(),
            hidden_extra: flag("ishiddenextratalent", false),
            stacks: flag("abilityeffectsstackwithsametalent", true),
            migrations: read_migrations(el, &identifier, errors),
            element: Arc::new(el.clone()),
            identifier,
        }
    }

    /// The display name (§8.3.1): text `nameidentifier`, else text
    /// `talentname.<id>`; either falls back to the identifier.
    pub fn display_name(&self, text: &dyn Fn(&str) -> Option<String>) -> String {
        let key = self
            .name_identifier
            .clone()
            .unwrap_or_else(|| format!("talentname.{}", self.identifier));
        text(&key).unwrap_or_else(|| self.identifier.clone())
    }

    /// The description (§8.3.1): one line per `<Description>`, joined with
    /// "\n"; each `<Replace>` value is its comma list's texts joined with
    /// ", ", wrapped in rich-text colour when `color` is given. Empty
    /// without `<Description>` elements (quirk).
    pub fn description_text(&self, text: &dyn Fn(&str) -> Option<String>) -> String {
        let mut out = String::new();
        for (i, d) in self.description.iter().enumerate() {
            let mut line = text(&d.tag).unwrap_or_else(|| d.tag.clone());
            for r in &d.replaces {
                let mut v = r
                    .values
                    .iter()
                    .map(|p| text(p).unwrap_or_else(|| p.clone()))
                    .collect::<Vec<_>>()
                    .join(", ");
                if let Some(c) = &r.color {
                    v = format!("‖color:{c}‖{v}‖color:end‖");
                }
                if !r.tag.is_empty() {
                    line = line.replace(&r.tag, &v);
                }
            }
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&line);
        }
        out
    }
}

/// The kind of a sub-tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubTreeKind {
    /// `primary` (or 1).
    Primary,
    /// `specialization` (or 0; the default).
    Specialization,
}

/// A `<ShowCaseTalent>`: one icon standing for a group of talents.
#[derive(Debug, Clone, PartialEq)]
pub struct Showcase {
    /// The showcase talent (its icon is shown).
    pub identifier: String,
    /// The talents it groups (children of any element name).
    pub talents: Vec<String>,
}

/// One option stage (`<TalentOptions>`).
#[derive(Debug, Clone, PartialEq)]
pub struct OptionStage {
    /// `requiredtalents` (default = `maxchosentalents`).
    pub required_talents: u32,
    /// `maxchosentalents` (default 1).
    pub max_chosen_talents: u32,
    /// The stage's talents, distinct, in file order: `TalentOption`s and
    /// the showcase children (not the showcase identifiers).
    pub talents: Vec<String>,
    /// Showcases in file order.
    pub showcases: Vec<Showcase>,
}

/// The culture-invariant, case-insensitive order of identifiers used for
/// talent slots (§8.3): `_` sorts before digits and letters.
pub fn compare_identifiers(a: &str, b: &str) -> Ordering {
    let key = |s: &str| -> Vec<char> {
        s.chars()
            .flat_map(char::to_lowercase)
            .map(|c| if c == '_' { '\u{1}' } else { c })
            .collect()
    };
    key(a).cmp(&key(b))
}

impl OptionStage {
    /// The row's slots (§8.3): talents outside showcases with a prefab,
    /// sorted, then the showcase identifiers in file order (those with a
    /// prefab).
    pub fn slots(&self, has_prefab: &dyn Fn(&str) -> bool) -> Vec<String> {
        let in_showcase = |t: &str| {
            self.showcases
                .iter()
                .any(|s| s.talents.iter().any(|x| x.eq_ignore_ascii_case(t)))
        };
        let mut plain: Vec<String> = self
            .talents
            .iter()
            .filter(|t| !in_showcase(t) && has_prefab(t))
            .cloned()
            .collect();
        plain.sort_by(|a, b| compare_identifiers(a, b));
        plain.extend(
            self.showcases
                .iter()
                .filter(|s| has_prefab(&s.identifier))
                .map(|s| s.identifier.clone()),
        );
        plain
    }
}

/// A `<SubTree>`.
#[derive(Debug, Clone, PartialEq)]
pub struct SubTree {
    /// `identifier`.
    pub identifier: String,
    /// `nameidentifier` (empty → `talenttree.<id>`).
    pub name_identifier: Option<String>,
    /// `type`.
    pub kind: SubTreeKind,
    /// `requires` identifiers.
    pub requires: Vec<String>,
    /// `blocks` identifiers.
    pub blocks: Vec<String>,
    /// Option stages in order.
    pub stages: Vec<OptionStage>,
}

impl SubTree {
    /// The text key of the name.
    pub fn name_key(&self) -> String {
        self.name_identifier
            .clone()
            .unwrap_or_else(|| format!("talenttree.{}", self.identifier))
    }

    /// The display name: the text, else the identifier.
    pub fn display_name(&self, text: &dyn Fn(&str) -> Option<String>) -> String {
        text(&self.name_key()).unwrap_or_else(|| self.identifier.clone())
    }
}

/// A job's `<TalentTree>`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TalentTree {
    /// `jobidentifier`.
    pub job: String,
    /// Sub-trees in order.
    pub subtrees: Vec<SubTree>,
}

fn list(el: &Element, name: &str) -> Vec<String> {
    el.attr(name)
        .map(|v| values::identifier_list(v).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn count(el: &Element, name: &str, errors: &mut Vec<String>) -> Option<u32> {
    let v = el.attr(name)?;
    match values::parse_i32(v)
        .ok()
        .and_then(|v| u32::try_from(v).ok())
    {
        Some(n) => Some(n),
        None => {
            errors.push(format!("{name}: invalid value {v:?} (line {})", el.line));
            None
        }
    }
}

fn read_stage(o: &Element, sub: &str, errors: &mut Vec<String>) -> OptionStage {
    let max = count(o, "maxchosentalents", errors).unwrap_or(1);
    let required = count(o, "requiredtalents", errors).unwrap_or(max);
    let mut stage = OptionStage {
        required_talents: required,
        max_chosen_talents: max,
        talents: Vec::new(),
        showcases: Vec::new(),
    };
    let add = |talents: &mut Vec<String>, id: String| {
        if !id.is_empty() && !talents.iter().any(|t| t.eq_ignore_ascii_case(&id)) {
            talents.push(id);
        }
    };
    for c in &o.children {
        let id = c.attr("identifier").unwrap_or("").trim().to_owned();
        if c.is("talentoption") {
            add(&mut stage.talents, id);
        } else if c.is("showcasetalent") {
            let talents: Vec<String> = c
                .children
                .iter()
                .map(|t| t.attr("identifier").unwrap_or("").trim().to_owned())
                .filter(|t| !t.is_empty())
                .collect();
            for t in &talents {
                add(&mut stage.talents, t.clone());
            }
            stage.showcases.push(Showcase {
                identifier: id,
                talents,
            });
        }
    }
    let n = stage.talents.len() as u32;
    let line = o.line;
    if required > max {
        errors.push(format!(
            "sub-tree \"{sub}\": a stage (line {line}) requires more talents ({required}) than can be chosen ({max})"
        ));
    }
    if required > n {
        errors.push(format!(
            "sub-tree \"{sub}\": a stage (line {line}) requires more talents ({required}) than it has ({n})"
        ));
    }
    if max > n {
        errors.push(format!(
            "sub-tree \"{sub}\": a stage (line {line}) allows choosing more talents ({max}) than it has ({n})"
        ));
    }
    stage
}

impl TalentTree {
    fn read(el: &Element, job: String, errors: &mut Vec<String>) -> Self {
        let mut subtrees = Vec::new();
        for s in el.children_named("subtree") {
            let identifier = s.attr("identifier").unwrap_or("").trim().to_owned();
            let kind = match s.attr("type").map(|t| t.trim().to_ascii_lowercase()) {
                None => SubTreeKind::Specialization,
                Some(t) => match t.as_str() {
                    "primary" | "1" => SubTreeKind::Primary,
                    "specialization" | "0" => SubTreeKind::Specialization,
                    other => {
                        errors.push(format!("sub-tree \"{identifier}\": invalid type {other:?}"));
                        SubTreeKind::Specialization
                    }
                },
            };
            let stages = s
                .children_named("talentoptions")
                .map(|o| read_stage(o, &identifier, errors))
                .collect();
            subtrees.push(SubTree {
                name_identifier: s
                    .attr("nameidentifier")
                    .map(|v| v.trim().to_owned())
                    .filter(|v| !v.is_empty()),
                kind,
                requires: list(s, "requires"),
                blocks: list(s, "blocks"),
                stages,
                identifier,
            });
        }
        Self { job, subtrees }
    }

    /// Every talent identifier of the tree (stage talents, then the
    /// showcase identifiers).
    pub fn talents(&self) -> impl Iterator<Item = &str> {
        self.subtrees.iter().flat_map(|s| &s.stages).flat_map(|o| {
            o.talents
                .iter()
                .map(String::as_str)
                .chain(o.showcases.iter().map(|s| s.identifier.as_str()))
        })
    }
}

/// Talent prefabs and trees.
#[derive(Debug, Clone, Default)]
pub struct TalentContent {
    /// Talents in load order.
    pub talents: Vec<Arc<TalentPrefab>>,
    /// Talent trees in load order.
    pub trees: Vec<Arc<TalentTree>>,
    /// Content errors with the package priority (each refuses the package
    /// in the original, `content-packages.md` §6.3).
    pub errors: Vec<(usize, String)>,
}

impl TalentContent {
    /// Builds the content from `Talents` and `TalentTrees` files.
    pub fn build(talents: &[PrefabSource<'_>], trees: &[PrefabSource<'_>]) -> Self {
        let mut out = Self::default();
        let talent_shape = Shape {
            plural: &["talents"],
            prefab: "talent",
            id_attr: "identifier",
        };
        for c in active(talents, talent_shape, &mut out.errors) {
            let mut errors = Vec::new();
            let talent = TalentPrefab::read(c.element, c.identifier, &mut errors);
            out.errors
                .extend(errors.into_iter().map(|e| (c.priority, e)));
            out.talents.push(Arc::new(talent));
        }
        let tree_shape = Shape {
            plural: &["talenttrees"],
            prefab: "talenttree",
            id_attr: "jobidentifier",
        };
        for c in active(trees, tree_shape, &mut out.errors) {
            let mut errors = Vec::new();
            let tree = TalentTree::read(c.element, c.identifier, &mut errors);
            out.errors
                .extend(errors.into_iter().map(|e| (c.priority, e)));
            out.trees.push(Arc::new(tree));
        }
        out
    }

    /// A talent by identifier (letter case ignored).
    pub fn talent(&self, identifier: &str) -> Option<&Arc<TalentPrefab>> {
        self.talents
            .iter()
            .find(|t| t.identifier.eq_ignore_ascii_case(identifier))
    }

    /// A job's tree (letter case ignored).
    pub fn tree(&self, job: &str) -> Option<&Arc<TalentTree>> {
        self.trees.iter().find(|t| t.job.eq_ignore_ascii_case(job))
    }
}

/// Builds the talent content from the load reports.
pub fn build_from_reports(reports: &[crate::PackageLoadReport]) -> TalentContent {
    TalentContent::build(
        &crate::prefab_files::sources(reports, "talents"),
        &crate::prefab_files::sources(reports, "talenttrees"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    const TALENTS: &str = r#"<Talents>
        <Talent identifier="alpha" coloroverride="10,20,30,255" trackedstat="kills" trackedmax="5">
          <Icon texture="a.png"/>
          <Icon texture="t.png" sheetindex="1,2" sheetelementsize="128,128"/>
          <Description tag="talentdescription.alpha"><Replace tag="[n]" value="skillname.helm,skillname.weapons" color="gui.green"/></Description>
          <Description tag="talentdescription.extra"/>
        </Talent>
        <Talent identifier="beta" nameidentifier="jobname.cook" trackedstat="x" coloroverride="0,0,0,0"/>
        <Talent identifier="gamma" nameidentifier="missing.key" description="ignored"/>
        <Talent identifier="x"/><Talent identifier="show"/><Talent identifier="a_1"/><Talent identifier="a1"/>
      </Talents>"#;

    const TREES: &str = r#"<TalentTrees>
        <TalentTree jobidentifier="cook">
          <SubTree identifier="cook_primary" nameidentifier="talenttree.primary" type="Primary">
            <TalentOptions requiredtalents="2" maxchosentalents="3">
              <TalentOption identifier="beta"/><TalentOption identifier="alpha"/><TalentOption identifier="ALPHA"/>
              <TalentOption identifier="a1"/><TalentOption identifier="a_1"/><TalentOption identifier="nope"/>
            </TalentOptions>
          </SubTree>
          <SubTree identifier="baker" type="1" requires="cook_primary" blocks="a,b">
            <TalentOptions>
              <ShowCaseTalent identifier="show"><TalentOption identifier="x"/><Foo identifier="y"/></ShowCaseTalent>
            </TalentOptions>
            <TalentOptions maxchosentalents="3"><TalentOption identifier="gamma"/></TalentOptions>
            <TalentOptions requiredtalents="2"><TalentOption identifier="gamma"/></TalentOptions>
          </SubTree>
          <SubTree identifier="odd" type="weird"/>
        </TalentTree>
      </TalentTrees>"#;

    fn content() -> TalentContent {
        let t = Document::parse(TALENTS).unwrap();
        let tr = Document::parse(TREES).unwrap();
        TalentContent::build(
            &[PrefabSource {
                root: &t.root,
                priority: 0,
            }],
            &[PrefabSource {
                root: &tr.root,
                priority: 0,
            }],
        )
    }

    fn texts(key: &str) -> Option<String> {
        Some(
            match key {
                "talentdescription.alpha" => "Gives [n].",
                "talentdescription.extra" => "More.",
                "skillname.helm" => "Helm",
                "skillname.weapons" => "Weapons",
                "jobname.cook" => "Cook",
                "talentname.x" => "Ex",
                "talenttree.primary" => "Primary",
                _ => return None,
            }
            .to_owned(),
        )
    }

    #[test]
    fn talents_names_descriptions_and_attributes() {
        let c = content();
        let a = c.talent("ALPHA").unwrap();
        assert_eq!(a.color_override, Some([10, 20, 30, 255]));
        assert_eq!(a.tracked_stat, Some(("kills".into(), 5.0)));
        assert_eq!(a.icon.as_ref().unwrap().attr("texture"), Some("t.png"));
        assert_eq!(
            a.description_text(&texts),
            "Gives ‖color:gui.green‖Helm, Weapons‖color:end‖.\nMore."
        );
        let b = c.talent("beta").unwrap();
        assert_eq!(b.display_name(&texts), "Cook");
        assert_eq!(b.tracked_stat, Some(("x".into(), 100.0)));
        assert_eq!(b.color_override, None, "(0,0,0,0) means none");
        // A missing nameidentifier text falls back to the identifier.
        let g = c.talent("gamma").unwrap();
        assert_eq!(g.display_name(&texts), "gamma");
        // Only a `description` attribute: empty description (quirk).
        assert_eq!(g.description_text(&texts), "");
        assert_eq!(c.talent("x").unwrap().display_name(&texts), "Ex");
        assert_eq!(c.talent("show").unwrap().display_name(&texts), "show");
    }

    #[test]
    fn trees_stages_defaults_showcases_and_errors() {
        let c = content();
        let tree = c.tree("Cook").unwrap();
        assert_eq!(tree.subtrees.len(), 3);
        let p = &tree.subtrees[0];
        assert_eq!(p.kind, SubTreeKind::Primary);
        assert_eq!(p.display_name(&texts), "Primary");
        let st = &p.stages[0];
        assert_eq!((st.required_talents, st.max_chosen_talents), (2, 3));
        assert_eq!(st.talents.len(), 5, "duplicates count once");
        // Slots: sorted, `_` before digits; no prefab → no slot.
        let has = |id: &str| c.talent(id).is_some();
        assert_eq!(st.slots(&has), ["a_1", "a1", "alpha", "beta"]);
        let s = &tree.subtrees[1];
        assert_eq!(s.kind, SubTreeKind::Primary, "type=\"1\"");
        assert_eq!(s.name_key(), "talenttree.baker");
        assert_eq!(s.display_name(&texts), "baker");
        assert_eq!(s.requires, ["cook_primary"]);
        let show = &s.stages[0];
        assert_eq!((show.required_talents, show.max_chosen_talents), (1, 1));
        assert_eq!(show.talents, ["x", "y"], "children of any name");
        assert_eq!(show.showcases[0].talents, ["x", "y"]);
        assert_eq!(show.slots(&has), ["show"]);
        assert_eq!(
            (s.stages[1].required_talents, s.stages[1].max_chosen_talents),
            (3, 3)
        );
        assert_eq!(tree.subtrees[2].kind, SubTreeKind::Specialization);
        // Errors: max 3 > 1 talent, required 3 > 1 (stage 2); required 2 >
        // max 1 and > 1 talent (stage 3); invalid type.
        let errors: Vec<&String> = c.errors.iter().map(|(_, e)| e).collect();
        assert_eq!(errors.len(), 5, "{errors:?}");
        assert!(errors.iter().any(|e| e.contains("invalid type")));
    }
}
