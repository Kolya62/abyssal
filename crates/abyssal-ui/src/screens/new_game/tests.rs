// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! New Game panel tests with hand-written fixtures (`campaign-setup.md`
//! §13).

use super::*;

#[test]
fn save_names() {
    let dir = std::env::temp_dir().join(format!("abyssal-newgame-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    assert_eq!(numbered_save_name(&dir, "Save"), "Save");
    std::fs::write(dir.join("Save.save"), b"").expect("fixture");
    assert_eq!(numbered_save_name(&dir, "Save"), "Save 0");
    std::fs::write(dir.join("Save 0.save"), b"").expect("fixture");
    assert_eq!(numbered_save_name(&dir, "Save"), "Save 1");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(filter_save_name("a:b/c\u{1}d?"), "abcd");
}

#[test]
fn seed_and_numbers() {
    let s = random_seed();
    assert_eq!(s.len(), 8);
    assert!(s.chars().all(|c| c.is_ascii_alphanumeric()));
    assert_eq!(group_thousands(8500), "8,500");
    assert_eq!(group_thousands(999), "999");
    assert_eq!(group_thousands(1_234_567), "1,234,567");
    assert_eq!(
        compare_names("Azimuth", "azimuth"),
        std::cmp::Ordering::Less
    );
    // UTF-16 order, not code point order: U+FF21 sorts after a surrogate pair.
    assert_eq!(
        compare_names("\u{1F600}", "\u{FF21}"),
        std::cmp::Ordering::Less
    );
    assert_eq!(compare_names("Humpback", "Orca2"), std::cmp::Ordering::Less);
}

// ---- crew page (§6) --------------------------------------------------------

use abyssal_core::collections::HashMap;

use abyssal_content::characters::appearance::{AttachmentKind, HeadChoice, LimbSprite};
use abyssal_content::crew::{JobInfo, NamesFile};

use super::crew::{CrewArt, Look, Member};
use super::portrait::{HeadPainter, Sheet, Sheets, compose, placement};
use crate::draw::{DrawCmd, UiDrawList};
use crate::input::{InputEvent, MouseButton};
use crate::rect::Rect;
use crate::style::{StyleRegistry, StyleSource};
use crate::ui::UiResources;

struct Keys;

impl MenuTexts for Keys {
    fn game(&self, key: &str) -> String {
        key.to_owned()
    }
    fn own(&self, key: &str, _args: &[(&str, &str)]) -> String {
        key.to_owned()
    }
}

const STYLE: &str = r#"<style>
  <GUIButton color="255,255,255,255"/>
  <GUIFrame color="255,255,255,255"/>
  <GUITextBox color="255,255,255,255"/>
  <GUIListBox color="255,255,255,255"/>
  <GUIDropDown color="255,255,255,255"/>
  <ListBoxElement color="255,255,255,51" selectedcolor="255,255,255,255"/>
  <ListBoxElementSquare color="0,0,0,0" hovercolor="169,212,187,100"/>
  <RandomizeButton color="255,255,255,255"/>
  <OuterGlow color="255,255,255,204"/>
  <InnerFrame color="255,255,255,255"/>
  <GUISlider>
    <GUIFrameHorizontal color="169,212,187,255" padding="2,2,2,2"/>
    <GUIButtonHorizontal color="169,212,187,255"/>
  </GUISlider>
</style>"#;

const HUMAN: &str = r##"<Character speciesname="human" specifiertags="true"
    haircolors="(#102030,1);(#405060,1)" facialhaircolors="(#706050,1)"
    skincolors="(#ff0000,1);(#804020,1);(#ff0000,1)">
  <Heads>
    <Head tags="head1,male" sheetindex="0,0"/>
    <Head tags="head2,male" sheetindex="1,0"/>
    <Head tags="head1,female" sheetindex="0,0"/>
  </Heads>
  <Vars><Var var="GENDER" tags="female,male"/></Vars>
  <MenuCategory var="GENDER"/>
  <HeadAttachments>
    <Wearable type="Hair" tags="male"><sprite texture="hair_[GENDER].png" sheetindex="0,0"/></Wearable>
    <Wearable type="Hair" tags="male"><sprite texture="hair_[GENDER].png" sheetindex="1,0"/></Wearable>
    <Wearable type="Hair" tags="female"><sprite texture="hair_[GENDER].png" sheetindex="0,0"/></Wearable>
    <Wearable type="Beard" tags="male"><sprite texture="beard.png" sheetindex="0,0"/></Wearable>
    <Wearable type="FaceAttachment"><sprite texture="face.png" sheetindex="0,0"/></Wearable>
  </HeadAttachments>
</Character>"##;

fn fixture_path(name: &str) -> Arc<Path> {
    Arc::from(Path::new(&format!("/fixture/{name}")))
}

fn head_sprite() -> LimbSprite {
    LimbSprite {
        texture: "heads_[GENDER].png".into(),
        source: [0.0, 0.0, 4.0, 4.0],
        origin: [0.5, 0.5],
        size: [1.0, 1.0],
        depth: 0.05,
        color: [255; 4],
        dead_color: [255; 4],
        dead_color_time: 0.0,
        ignore_tint: false,
    }
}

fn art() -> CrewArt {
    let doc = abyssal_xml::Document::parse(HUMAN).expect("character fixture");
    let resolve = |raw: &str| Some(PathBuf::from(format!("/fixture/{raw}")));
    CrewArt::new(
        &doc.root,
        Some(&head_sprite()),
        Some("mask_[GENDER].png"),
        &resolve,
    )
    .expect("art")
}

/// `w`×`h` pixels of one colour.
fn solid(w: u32, h: u32, c: [u8; 4]) -> Sheet {
    Sheet::new([w, h], c.repeat((w * h) as usize))
}

/// Hand-made textures: grey heads, masks white in the left half, white
/// hair texels at (0, 0) of each cell, a beard on the top row, a face
/// attachment texel at (3, 3).
fn fixture_sheets() -> Vec<(Arc<Path>, Sheet)> {
    let mut mask = Vec::new();
    for _y in 0..4 {
        for x in 0..8 {
            mask.extend_from_slice(if x % 4 < 2 {
                &[255; 4]
            } else {
                &[0, 0, 0, 255]
            });
        }
    }
    let mut hair = vec![0u8; 8 * 4 * 4];
    hair[..4].copy_from_slice(&[255; 4]);
    hair[16..20].copy_from_slice(&[255; 4]);
    let mut beard = vec![0u8; 4 * 4 * 4];
    for x in 0..4 {
        beard[x * 4..x * 4 + 4].copy_from_slice(&[0, 0, 0, 255]);
    }
    let mut face = vec![0u8; 4 * 4 * 4];
    face[60..64].copy_from_slice(&[255, 255, 255, 255]);
    vec![
        (
            fixture_path("heads_male.png"),
            solid(8, 4, [128, 128, 128, 255]),
        ),
        (
            fixture_path("heads_female.png"),
            solid(4, 4, [128, 128, 128, 255]),
        ),
        (
            fixture_path("mask_male.png"),
            Sheet::new([8, 4], mask.clone()),
        ),
        (fixture_path("mask_female.png"), Sheet::new([8, 4], mask)),
        (
            fixture_path("hair_male.png"),
            Sheet::new([8, 4], hair.clone()),
        ),
        (fixture_path("hair_female.png"), Sheet::new([8, 4], hair)),
        (fixture_path("beard.png"), Sheet::new([4, 4], beard)),
        (fixture_path("face.png"), Sheet::new([4, 4], face)),
    ]
}

fn pixel(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

#[test]
fn crew_art_reads_heads_categories_and_textures() {
    let art = art();
    assert_eq!(art.menu_var, "GENDER");
    assert_eq!(
        art.heads[0].as_deref(),
        Some(Path::new("/fixture/heads_male.png"))
    );
    assert_eq!(
        art.heads[2].as_deref(),
        Some(Path::new("/fixture/heads_female.png"))
    );
    assert_eq!(
        art.masks[2].as_deref(),
        Some(Path::new("/fixture/mask_female.png"))
    );
    // The female hair resolves with the female head's variable.
    assert_eq!(
        art.attachment_textures[2][0].as_deref(),
        Some(Path::new("/fixture/hair_female.png"))
    );
    assert_eq!(art.looks.attachments[3].kind, AttachmentKind::Beard);
    // List indices out of range show nothing but are kept (§6.4).
    let look = Look {
        preset: 2,
        indices: [1, 1, 0, 1],
        colors: [[0; 4]; 3],
    };
    assert_eq!(art.attachments_of(&look), [Some(2), None, None, Some(4)]);
    let choice = look.choice(&art);
    assert_eq!((choice.hair, choice.beard), (Some(2), None));
}

#[test]
fn portrait_composition_follows_the_threshold_tint() {
    let art = art();
    let mut sheets = Sheets::default();
    for (p, s) in fixture_sheets() {
        sheets.insert(p, s);
    }
    let look = Look {
        preset: 1,
        indices: [2, 1, 0, 1],
        colors: [
            [0x10, 0x20, 0x30, 255],
            [0x70, 0x60, 0x50, 255],
            [255, 0, 0, 255],
        ],
    };
    let ([w, h], rgba) = compose(&art, &mut sheets, &look).expect("portrait");
    assert_eq!([w, h], [4, 4]);
    // Masked texel (left half): grey × red skin; unmasked: the texel.
    assert_eq!(pixel(&rgba, w, 0, 2), [128, 0, 0, 255]);
    assert_eq!(pixel(&rgba, w, 3, 2), [128, 128, 128, 255]);
    // Hair (the preset's second hair: cell 1 of the hair sheet) over the
    // beard: white texel → saturate(colour + 0.32).
    assert_eq!(pixel(&rgba, w, 0, 0), [98, 114, 130, 255]);
    // Beard only: black texel → 0 × colour + 0 = black.
    assert_eq!(pixel(&rgba, w, 2, 0), [0, 0, 0, 255]);
    // Face attachment, white colour: white texel stays white.
    assert_eq!(pixel(&rgba, w, 3, 3), [255, 255, 255, 255]);
    // The quad: origin at the centre, fitted.
    assert_eq!(
        placement(&art, [w, h], [10.0, 20.0, 100.0, 40.0]),
        [40.0, 20.0, 40.0, 40.0]
    );
}

#[test]
fn a_face_is_drawn_whole_and_can_look_the_other_way() {
    let mut sheets = Sheets::default();
    for (p, s) in fixture_sheets() {
        sheets.insert(p, s);
    }
    let art = art();
    let look = Look {
        preset: 1,
        indices: [2, 1, 0, 1],
        colors: [[255; 4]; 3],
    };
    let choice = look.choice(&art);
    let mut painter = HeadPainter::with_sheets(art, sheets);
    let unknown = HeadChoice {
        preset: 99,
        ..choice
    };
    assert_eq!(painter.face(unknown), None);
    let face = painter.face(choice).expect("a face");
    assert_eq!(painter.face(choice), Some(face.clone()), "made once");
    let mut list = UiDrawList::new((200, 100));
    let place = [10.0, 20.0, 100.0, 40.0];
    face.draw(&mut list, place, false, 1.0);
    face.draw(&mut list, place, true, 1.0);
    let drawn = list.cmds.iter().map(|c| match c {
        DrawCmd::Quad { dst, src, .. } => (*dst, *src),
        other => panic!("{other:?}"),
    });
    let at = [40.0, 20.0, 40.0, 40.0];
    let expected = [(at, None), (at, Some([4.0, 0.0, -4.0, 4.0]))];
    assert_eq!(drawn.collect::<Vec<_>>(), expected);
}

struct Fixture {
    ui: Ui,
    panel: NewGamePanel,
}

fn jobs() -> Vec<JobInfo> {
    let job = |id: &str, order: i32, color: Option<&str>| JobInfo {
        identifier: id.into(),
        initial_count: 1,
        ui_order: order,
        ui_color: color.map(str::to_owned),
        variants: 2,
        hidden: false,
        is_override: false,
    };
    vec![
        job("mechanic", 2, None),
        job("captain", 0, Some("0.5,0.5,1")),
        job("engineer", 1, None),
    ]
}

fn names() -> NamesFile {
    let doc = abyssal_xml::Document::parse(
        r#"<names format="[firstname] [lastname]">
             <firstname tags="male" value="Bob"/><firstname tags="male" value="Max"/>
             <firstname tags="female" value="Ann"/>
             <lastname value="Doe"/><lastname value="Roe"/></names>"#,
    )
    .expect("names");
    NamesFile::parse(&doc.root)
}

fn fixture(w: u32, h: u32) -> Fixture {
    let doc = abyssal_xml::Document::parse(STYLE).expect("style fixture");
    let resolve = |_: &str| -> Option<PathBuf> { None };
    let styles = StyleRegistry::build(&[StyleSource {
        root: &doc.root,
        priority: 0,
        resolve: &resolve,
    }]);
    let res = UiResources {
        styles: Arc::new(styles),
        fonts: Arc::new(HashMap::default()),
        install_root: Arc::from(Path::new("/nonexistent")),
        language: "English".into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    let mut ui = Ui::new(res, (w, h)).expect("ui");
    let frame = ui.frame(
        None,
        Layout::rel(0.6, 0.75).anchor(Anchor::Center),
        StyleRef::None,
    );
    let data = NewGameData {
        jobs: jobs(),
        names: Some(Arc::new(names())),
        art: Some(Arc::new(art())),
        save_folder: std::env::temp_dir().join("abyssal-newgame-crew-none"),
        ..NewGameData::default()
    };
    let mut panel = NewGamePanel::build(&mut ui, frame, &Keys, data);
    panel.crew.set_rng(7);
    for (p, s) in fixture_sheets() {
        panel.crew.sheets_mut().insert(p, s);
    }
    panel.open(&mut ui, &Keys);
    let mut f = Fixture { ui, panel };
    // To the crew page, animation finished.
    f.panel.set_page(&mut f.ui, 1);
    for _ in 0..3 {
        f.pump(1.0);
    }
    f
}

impl Fixture {
    fn pump(&mut self, dt: f32) -> Vec<NewGameAction> {
        let events = self.ui.update(dt);
        self.panel.update(&mut self.ui, &events, dt, &Keys)
    }

    fn hover(&mut self, r: Rect) {
        let p = [(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32];
        self.ui.input(&InputEvent::PointerMoved(p));
        self.pump(0.016);
    }

    fn click(&mut self, r: Rect) -> Vec<NewGameAction> {
        self.hover(r);
        self.ui.input(&InputEvent::Button {
            button: MouseButton::Left,
            pressed: true,
        });
        let mut out = self.pump(0.016);
        self.ui.input(&InputEvent::Button {
            button: MouseButton::Left,
            pressed: false,
        });
        out.extend(self.pump(0.016));
        out
    }

    fn member(&self, i: usize) -> &Member {
        &self.panel.crew.members[i]
    }

    fn rect(&self, id: NodeId) -> Rect {
        self.ui.rect(id)
    }
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

#[test]
fn crew_columns_layout() {
    for (w, h) in [(1920, 1080), (1280, 720)] {
        let f = fixture(w, h);
        let crew = &f.panel.crew.members;
        assert_eq!(crew.len(), 3);
        // Sorted by UI order: captain, engineer, mechanic.
        let jobs: Vec<&str> = crew
            .iter()
            .map(|m| f.panel.data.jobs[m.job].identifier.as_str())
            .collect();
        assert_eq!(jobs, ["captain", "engineer", "mechanic"]);
        let row = f.rect(f.panel.crew.row);
        for m in crew {
            let portrait = f.rect(m.portrait);
            let job = f.rect(m.job_row);
            let name = f.rect(m.name_box);
            let appearance = f.rect(m.appearance);
            // One third of the row each; portrait above the job row above
            // the name box above the appearance menu.
            assert!(
                (portrait.w * 3 - row.w).abs() <= 3,
                "{w}×{h}: {portrait:?} in {row:?}"
            );
            assert!(portrait.bottom() <= job.y && job.bottom() <= name.y);
            // The parts add up to 1.025 of the column (as in the original,
            // quirk §11.11): the menu's bottom 2.5 % lies below the row.
            assert!(name.bottom() <= appearance.y);
            assert!(appearance.bottom() <= row.bottom() + row.h * 3 / 100);
            // §6.5: the randomise button is a square of 1.3 × the job row's
            // height at its bottom right, sticking out above it.
            let r = f.rect(m.menu.randomize.expect("randomise button"));
            assert_eq!(r.w, r.h);
            assert!(
                (r.h as f32 - 1.3 * job.h as f32).abs() <= 1.0,
                "{r:?} {job:?}"
            );
            assert!(r.right() <= job.right() && r.y < job.y && r.bottom() <= job.bottom());
            // Labels, category buttons, sliders and dropdowns inside the
            // appearance frame, the job name inside its row.
            assert!(inside(f.rect(m.job_name), job));
            for l in &m.menu.labels {
                let r = f.rect(*l);
                let item = f.rect(f.ui.node_parent(*l).expect("item"));
                assert!(inside(r, item), "{w}×{h}: label {r:?} in {item:?}");
                assert!(r.x >= appearance.x && r.right() <= appearance.right());
            }
            for (b, _) in &m.menu.categories {
                // Stretched buttons may round 1 px past the group.
                let r = f.rect(*b);
                let wider = Rect::new(appearance.x, appearance.y, appearance.w + 1, appearance.h);
                assert!(inside(r, wider), "{w}×{h}: {r:?} in {appearance:?}");
            }
            // A portrait was composed for the committed look.
            let (shown, image) = m.shown.as_ref().expect("portrait");
            assert_eq!(Some(*shown), m.look);
            assert_eq!(image.size, [4, 4]);
        }
    }
}

#[test]
fn category_buttons_and_sliders_follow_the_head() {
    let f = fixture(1920, 1080);
    let art = art();
    for m in &f.panel.crew.members {
        let look = m.look.expect("look");
        // Category buttons ordered by tag descending: male, female.
        let tags: Vec<&str> = m.menu.categories.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(tags, ["male", "female"]);
        let male = look.preset < 2;
        assert_eq!(f.ui.is_selected(m.menu.categories[0].0), male);
        assert_eq!(f.ui.is_selected(m.menu.categories[1].0), !male);
        // Sliders only for kinds the head has: male hair + beard + face,
        // female hair + face; colour selectors: hair, facial hair (male),
        // skin.
        let slots: Vec<usize> = m.menu.sliders.iter().map(|s| s.1).collect();
        let selectors: Vec<usize> = m.menu.colors.iter().map(|s| s.which).collect();
        if male {
            assert_eq!(slots, [0, 1, 3]);
            assert_eq!(selectors, [0, 1, 2]);
            assert_eq!(m.menu.sliders[0].2, 2);
        } else {
            assert_eq!(slots, [0, 3]);
            assert_eq!(selectors, [0, 2]);
        }
        assert_eq!(art.looks.presets.len(), 3);
    }
}

#[test]
fn randomise_rerolls_the_head_and_a_generated_name() {
    let mut f = fixture(1920, 1080);
    let before: Vec<_> = f.panel.crew.members.iter().map(|m| m.look).collect();
    // Member 1 keeps a typed name.
    let name_box = f.member(1).name_box;
    f.ui.focus_text_box(name_box);
    f.ui.set_text_box_text(name_box, "  Typed\nName ");
    f.ui.release_focus();
    f.pump(0.016);
    assert_eq!(f.member(1).name, "Typed Name");
    assert!(f.member(1).named_by_user);
    let mut changed = false;
    for _ in 0..8 {
        for i in 0..3 {
            let old_button = f.member(i).menu.randomize.expect("button");
            let r = f.rect(old_button);
            f.click(r);
            // A new button replaced the old one in the job row (§6.5).
            assert_ne!(f.member(i).menu.randomize, Some(old_button));
        }
        changed |= f
            .panel
            .crew
            .members
            .iter()
            .zip(&before)
            .any(|(m, b)| m.look != *b);
    }
    assert!(changed, "randomising changes heads");
    assert_eq!(f.member(1).name, "Typed Name");
    for i in [0, 2] {
        let m = f.member(i);
        let female = m.look.expect("look").preset == 2;
        let first = m.name.split(' ').next().unwrap_or_default();
        // Names follow the head's tags.
        assert_eq!(female, first == "Ann", "{}", m.name);
        assert_eq!(f.ui.text_box_text(m.name_box), m.name);
    }
}

#[test]
fn head_list_previews_switches_and_closes() {
    let mut f = fixture(1920, 1080);
    // Member 0 male with list indices kept across head switches.
    f.panel.crew.members[0].look = Some(Look {
        preset: 0,
        indices: [2, 1, 0, 1],
        colors: [[1, 2, 3, 255], [4, 5, 6, 255], [7, 8, 9, 255]],
    });
    f.panel.crew.build_menu(&mut f.ui, &Keys, 0);
    f.pump(0.016);
    let male = f.member(0).menu.categories[0].0;
    let r = f.rect(male);
    f.click(r);
    let heads = f.member(0).menu.heads.clone().expect("head list open");
    // Only male heads; the current one selected.
    let presets: Vec<usize> = heads.buttons.iter().map(|b| b.2).collect();
    assert_eq!(presets, [0, 1]);
    assert!(f.ui.is_selected(heads.buttons[0].0));
    // Placed at the appearance frame's left edge below the button.
    let list = f.rect(heads.root);
    let frame = f.rect(f.member(0).appearance);
    assert_eq!(list.x, frame.x);
    assert_eq!(list.y, f.rect(male).bottom());
    assert_eq!(list.w, frame.w);
    // Hovering head 2 previews it; the portrait follows.
    let other = f.rect(heads.buttons[1].0);
    f.hover(other);
    assert_eq!(f.member(0).head_preview, Some(1));
    assert_eq!(f.member(0).shown.as_ref().map(|s| s.0.preset), Some(1));
    // Off the list: restored.
    let away = f.rect(f.member(2).portrait);
    f.hover(away);
    assert_eq!(f.member(0).head_preview, None);
    assert_eq!(f.member(0).shown.as_ref().map(|s| s.0.preset), Some(0));
    // Clicking switches, keeping indices and colours; a generated name is
    // re-rolled with the new head (still male here).
    let r = f.rect(male);
    f.click(r);
    let heads = f.member(0).menu.heads.clone().expect("reopened");
    let other = f.rect(heads.buttons[1].0);
    f.click(other);
    let m = f.member(0);
    let look = m.look.expect("look");
    assert_eq!(look.preset, 1);
    assert_eq!(look.indices, [2, 1, 0, 1]);
    assert_eq!(look.colors[0], [1, 2, 3, 255]);
    assert!(m.menu.heads.is_none(), "the rebuild drops the list");
    // Female heads: beard index kept but shows nothing.
    let female = f.member(0).menu.categories[1].0;
    let r = f.rect(female);
    f.click(r);
    let heads = f.member(0).menu.heads.clone().expect("female list");
    assert_eq!(heads.buttons.iter().map(|b| b.2).collect::<Vec<_>>(), [2]);
    // A press outside closes the list.
    let away = f.rect(f.member(2).portrait);
    f.click(away);
    assert!(f.member(0).menu.heads.is_none());
    let r = f.rect(female);
    f.click(r);
    let heads = f.member(0).menu.heads.clone().expect("female list");
    let b = f.rect(heads.buttons[0].0);
    f.click(b);
    let m = f.member(0);
    assert_eq!(m.look.expect("look").indices, [2, 1, 0, 1]);
    assert!(m.name.starts_with("Ann "), "{}", m.name);
    let art = art();
    assert_eq!(m.look.expect("look").choice(&art).beard, None);
}

#[test]
fn sliders_and_colour_preview() {
    let mut f = fixture(1920, 1080);
    f.panel.crew.members[0].look = Some(Look {
        preset: 0,
        indices: [0, 0, 0, 0],
        colors: [
            [0x10, 0x20, 0x30, 255],
            [0x70, 0x60, 0x50, 255],
            [255, 0, 0, 255],
        ],
    });
    f.panel.crew.build_menu(&mut f.ui, &Keys, 0);
    f.pump(0.016);
    // Hair slider (2 hairs): to the right end → index 2.
    let (bar, slot, count) = f.member(0).menu.sliders[0];
    assert_eq!((slot, count), (0, 2));
    let r = f.rect(bar);
    f.ui.input(&InputEvent::PointerMoved([
        (r.right() - 2) as f32,
        (r.y + r.h / 2) as f32,
    ]));
    f.pump(0.016);
    f.ui.input(&InputEvent::Button {
        button: MouseButton::Left,
        pressed: true,
    });
    f.pump(0.016);
    f.ui.input(&InputEvent::Button {
        button: MouseButton::Left,
        pressed: false,
    });
    f.pump(0.016);
    let events = vec![UiEvent::Moved(bar, 1.0)];
    f.panel.update(&mut f.ui, &events, 0.016, &Keys);
    assert_eq!(f.member(0).look.expect("look").indices[0], 2);
    // Skin colours: the first cell of the current colour is selected
    // (duplicates).
    let skin = f.member(0).menu.colors.last().cloned().expect("skin");
    assert_eq!(skin.which, 2);
    assert_eq!(skin.cells.len(), 3);
    assert!(f.ui.is_selected(skin.cells[0].0));
    assert!(!f.ui.is_selected(skin.cells[2].0));
    // Hair colour selector (the skin one is scrolled out of view: seven
    // items): open, hover the second colour → preview.
    let skin = f.member(0).menu.colors[0].clone();
    assert_eq!(skin.which, 0);
    let (button, _) = f.ui.drop_down_parts(skin.drop).expect("parts");
    let r = f.rect(button);
    f.click(r);
    assert!(f.ui.drop_down_open(skin.drop));
    let cell = f.rect(skin.cells[1].0);
    // The list is 1.75 × as wide as the dropdown, 4 cells per row.
    let drop = f.rect(skin.drop);
    assert!(
        (cell.w as f32 * 4.0 - drop.w as f32 * 1.75).abs() < 16.0,
        "{cell:?} {drop:?}"
    );
    f.hover(cell);
    let new = [0x40, 0x50, 0x60, 255];
    assert_eq!(f.member(0).color_preview, Some((0, new)));
    let shown = f.member(0).shown.as_ref().expect("shown").0;
    assert_eq!(shown.colors[0], new);
    assert_eq!(
        f.member(0).look.expect("look").colors[0],
        [0x10, 0x20, 0x30, 255]
    );
    // Leaving the cells restores the colour.
    let away = f.rect(f.member(2).portrait);
    f.hover(away);
    assert_eq!(f.member(0).color_preview, None);
    assert_eq!(
        f.member(0).shown.as_ref().expect("shown").0.colors[0],
        [0x10, 0x20, 0x30, 255]
    );
    // Still open (moving away does not close it); selecting sets the
    // colour and closes the list.
    assert!(f.ui.drop_down_open(skin.drop));
    let cell = f.rect(skin.cells[1].0);
    f.click(cell);
    assert!(!f.ui.drop_down_open(skin.drop));
    assert_eq!(f.member(0).look.expect("look").colors[0], new);
    assert!(f.ui.is_selected(skin.cells[1].0));
    assert!(!f.ui.is_selected(skin.cells[0].0));
}

#[test]
fn start_hands_over_the_chosen_appearance() {
    let mut f = fixture(1920, 1080);
    let dir = std::env::temp_dir().join(format!("abyssal-newgame-start-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    // A readable minimal sub (root element only, gzip not required).
    let sub = dir.join("Fixture.sub");
    let xml = br#"<Submarine name="Fixture" price="100" class="Scout"><Hull/></Submarine>"#;
    std::fs::write(&sub, abyssal_formats::save::write::gzip(xml)).expect("sub");
    let info = SubInfo::read(&sub).expect("sub info");
    f.panel.data.subs = vec![SubEntry {
        info,
        origin: SubOrigin::Vanilla,
        vanilla: true,
        downloaded: false,
        preview: None,
    }];
    f.panel.selected = Some(0);
    f.ui.set_text_box_text(f.panel.save_name, "Crew test");
    let actions = f.panel.start_checks(&mut f.ui, &Keys);
    let _ = std::fs::remove_dir_all(&dir);
    let Some(NewGameAction::Start(request)) = actions.first() else {
        panic!("{actions:?}");
    };
    let art = art();
    assert_eq!(request.crew.len(), 3);
    for (c, m) in request.crew.iter().zip(&f.panel.crew.members) {
        assert_eq!(c.job, f.panel.data.jobs[m.job].identifier);
        assert_eq!(c.name, m.name);
        assert_eq!(c.variant, m.variant as i32);
        assert_eq!(c.head, Some(m.look.expect("look").choice(&art)));
    }
}

// ---- with the install (ignored) ---------------------------------------------

/// Long made-up texts per language (no game texts in the repository).
struct LongTexts(&'static str);

impl MenuTexts for LongTexts {
    fn game(&self, key: &str) -> String {
        let (en, ru, de) = match key.to_ascii_lowercase().as_str() {
            "jobname.captain" => (
                "Captain of the Deep Submarine Fleet",
                "Капитан глубоководного подводного флота",
                "Tiefseeunterseebootflottenkapitän",
            ),
            "jobname.engineer" => (
                "Chief Reactor Engineer",
                "Главный инженер реакторного отсека",
                "Reaktorbetriebsoberingenieur",
            ),
            "jobname.mechanic" => ("Mechanic", "Механик", "Instandhaltungsmechaniker"),
            "gender" => ("Gender", "Пол персонажа", "Geschlechtszugehörigkeit"),
            "male" => ("Male", "Мужской", "Männlich"),
            "female" => ("Female", "Женский", "Weiblich"),
            "faceattachment.hair" => ("Hairstyle", "Причёска", "Haarschnittvariante"),
            "faceattachment.beard" => ("Beard", "Борода", "Bartwuchsvariante"),
            "faceattachment.moustache" => ("Moustache", "Усы", "Schnurrbartvariante"),
            "faceattachment.accessories" => (
                "Face accessories and decorations",
                "Аксессуары и украшения для лица",
                "Gesichtsaccessoiresauswahlmöglichkeiten",
            ),
            "customization.haircolor" => ("Hair colour", "Цвет волос", "Haarfarbenauswahl"),
            "customization.facialhaircolor" => (
                "Facial hair colour",
                "Цвет волос на лице",
                "Gesichtsbehaarungsfarbe",
            ),
            "customization.skincolor" => ("Skin colour", "Цвет кожи", "Hautfarbenauswahl"),
            _ => return key.to_owned(),
        };
        match self.0 {
            "Russian" => ru.to_owned(),
            "German" => de.to_owned(),
            _ => en.to_owned(),
        }
    }
    fn own(&self, key: &str, _args: &[(&str, &str)]) -> String {
        key.to_owned()
    }
}

fn install_root() -> Option<PathBuf> {
    std::env::var_os("ABYSSAL_GAME_DIR").map(PathBuf::from)
}

/// The vanilla human's crew art from the install.
fn install_art(root: &Path) -> CrewArt {
    use abyssal_content::characters::RagdollParams;
    use abyssal_content::characters::appearance::RagdollAppearance;
    let read = |rel: &str| {
        abyssal_xml::Document::parse_bytes(&std::fs::read(root.join(rel)).expect(rel)).expect(rel)
    };
    let human = read("Content/Characters/Human/Human.xml");
    let ragdoll_doc = read("Content/Characters/Human/Ragdolls/HumanDefaultRagdoll.xml");
    let mut errors = Vec::new();
    let ragdoll = RagdollParams::read(&ragdoll_doc.root, &mut errors);
    let looks = RagdollAppearance::read(&human.root, &ragdoll, None);
    let k = ragdoll
        .limbs
        .iter()
        .position(|l| l.limb_type == abyssal_content::characters::LimbType::Head)
        .expect("head limb");
    let head = &looks.limbs[k];
    let resolve = |raw: &str| {
        let p = root.join(raw);
        p.exists().then_some(p)
    };
    CrewArt::new(
        &human.root,
        head.sprite.as_ref(),
        head.tint_mask.as_deref(),
        &resolve,
    )
    .expect("human art")
}

fn install_ui(root: &Path, language: &str, size: (u32, u32)) -> Ui {
    let bytes = std::fs::read(root.join("Content/UI/style.xml")).expect("style.xml");
    let doc = abyssal_xml::Document::parse_bytes(&bytes).expect("parse style.xml");
    let resolve_root = root.to_path_buf();
    let resolve = move |p: &str| -> Option<PathBuf> {
        let path = resolve_root.join(p);
        path.exists().then_some(path)
    };
    let styles = StyleRegistry::build(&[StyleSource {
        root: &doc.root,
        priority: 0,
        resolve: &resolve,
    }]);
    let fonts: HashMap<_, _> = abyssal_font::collect_fonts(&[abyssal_font::StyleFile {
        root: &doc.root,
        priority: 0,
        resolve: &resolve,
    }]);
    let res = UiResources {
        styles: Arc::new(styles),
        fonts: Arc::new(fonts),
        install_root: Arc::from(root),
        language: language.into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    Ui::new(res, size).expect("ui")
}

/// §5 text rule: every crew page text lies inside its element at both
/// resolutions in English, Russian and German with long values; the
/// vanilla portraits are composed from the install's textures.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn crew_page_texts_fit_with_the_install() {
    let Some(root) = install_root() else { return };
    let art = Arc::new(install_art(&root));
    assert_eq!(art.looks.presets.len(), 32);
    assert_eq!(art.head_size, [128.0, 128.0]);
    for language in ["English", "Russian", "German"] {
        for size in [(1920, 1080), (1280, 720)] {
            let t = LongTexts(language);
            let mut ui = install_ui(&root, language, size);
            let frame = ui.frame(
                None,
                Layout::rel(0.6, 0.75).anchor(Anchor::Center),
                StyleRef::Named("GUIFrame"),
            );
            let data = NewGameData {
                jobs: jobs(),
                names: Some(Arc::new(names())),
                art: Some(Arc::clone(&art)),
                save_folder: std::env::temp_dir().join("abyssal-newgame-crew-none"),
                ..NewGameData::default()
            };
            let mut panel = NewGamePanel::build(&mut ui, frame, &t, data);
            panel.open(&mut ui, &t);
            panel.set_page(&mut ui, 1);
            for _ in 0..3 {
                let events = ui.update(1.0);
                panel.update(&mut ui, &events, 1.0, &t);
            }
            let mut shrunk = 0;
            for m in &panel.crew.members {
                let ctx = format!("{language} {size:?}");
                let fits = |id: NodeId, what: &str| {
                    let r = ui.rect(id);
                    let w = ui.text_width(id);
                    assert!(w > 0.0, "{ctx}: {what} measured");
                    assert!(w <= r.w as f32 + 0.5, "{ctx}: {what} {w} > {}", r.w);
                };
                fits(m.job_name, "job name");
                shrunk += m
                    .menu
                    .labels
                    .iter()
                    .chain([&m.job_name])
                    .filter(|l| ui.text_scale(**l) < 1.0)
                    .count();
                assert!(inside(ui.rect(m.job_name), ui.rect(m.job_row)));
                for l in &m.menu.labels {
                    fits(*l, "label");
                }
                for (b, tag) in &m.menu.categories {
                    fits(*b, tag);
                }
                // The portrait: one head cell, composed from the install.
                let (_, image) = m.shown.as_ref().expect("portrait");
                assert_eq!(image.size, [128, 128]);
                assert!(image.rgba.chunks(4).any(|p| p[3] == 255), "opaque texels");
            }
            if language == "German" && size.0 == 1280 {
                assert!(shrunk > 0, "the long German texts needed shrinking");
            }
        }
    }
}

/// §5.2: every control of the settings window lies inside its list, beside the scroll bar.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_campaign_settings_fit_with_the_install() {
    use crate::screens::campaign_settings::SettingsWindow;
    let Some(root) = install_root() else { return };
    let mut problems = Vec::new();
    for language in ["English", "Russian", "German"] {
        for size in [(1920, 1080), (1280, 720), (2560, 1440)] {
            let mut ui = install_ui(&root, language, size);
            let t = LongTexts(language);
            let mut window =
                SettingsWindow::open(&mut ui, &t, &Default::default(), Arc::default(), &[]);
            for _ in 0..4 {
                let events = ui.update(0.016);
                window.update(&mut ui, &events, &t, 0.016);
            }
            let found = window.sticking_out(&ui);
            problems.extend(found.iter().map(|p| format!("{language} {size:?}: {p}")));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
