// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use super::*;

const CHARACTER: &str = r#"<Character speciesname="Snail" odd="kept">
  <!-- a slow one -->
  <health vitality="50"/>
  <ai combatstrength="10"><target tag="food" state="Eat" priority="5"/></ai>
  <ragdolls folder="%ModDir%/Snail/Ragdolls/"/>
</Character>"#;
const RAGDOLL: &str = r#"<Ragdoll type="Snail" limbscale="0.5" texture="%ModDir%/snail.png">
  <collider radius="20" height="10"/>
  <limb id="0" type="Head" radius="10"><sprite sourcerect="0,0,32,32" origin="0.5,0.5"/>
    <attack damage="1"><affliction identifier="bitewounds" strength="3"/></attack></limb>
  <limb id="1" type="Tail" radius="8"><sprite sourcerect="32,0,32,32"/></limb>
  <joint limb1="0" limb2="1" limb1anchor="-10,0" limb2anchor="8,0"/>
</Ragdoll>"#;
const WALK: &str = r#"<SnailWalk animationtype="Walk" movementspeed="1.5" stepsize="0,0"/>"#;
const RUN: &str = r#"<SnailRun animationtype="Run" movementspeed="3"/>"#;

/// A folder of its own that goes with the test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("abyssal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn doc(&self, name: &str, text: &str) -> Doc {
        let path = self.0.join(name);
        std::fs::write(&path, text).expect("a file");
        Doc::read(&path).expect("a document")
    }

    fn files(&self) -> Files {
        Files::new(
            "Snail",
            false,
            self.doc("Snail.xml", CHARACTER),
            self.doc("SnailDefaultRagdoll.xml", RAGDOLL),
            vec![
                ("Walk".to_owned(), self.doc("SnailWalk.xml", WALK)),
                ("Run".to_owned(), self.doc("SnailRun.xml", RUN)),
            ],
        )
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn field(block: &Block, name: &str) -> &'static Field {
    let mut all = block.sections.iter().flat_map(|(_, lines)| lines);
    all.find(|(f, _)| f.name == name)
        .unwrap_or_else(|| panic!("{name}"))
        .0
}

fn text(doc: &Doc) -> String {
    String::from_utf8(doc.to_bytes()).expect("a text")
}

#[test]
fn the_panel_lists_what_a_view_is_about() {
    let folder = Folder::new("character-blocks");
    let files = folder.files();
    let titles = |view, chosen: &[usize]| -> Vec<String> {
        files
            .blocks(view, chosen)
            .into_iter()
            .map(|b| b.title)
            .collect()
    };
    assert_eq!(
        titles(View::Character, &[]),
        ["Snail", "Health", "AI", "Target"]
    );
    assert_eq!(
        titles(View::Ragdoll, &[]),
        ["Snail Default Ragdoll", "Main Collider"]
    );
    assert_eq!(titles(View::Limbs, &[]), ["Head (0)", "Tail (1)"]);
    let limbs = files.places("limb");
    assert_eq!(
        titles(View::Limbs, &limbs[..1]),
        ["Head (0)", "Sprite", "Attack", "Affliction (bitewounds)"]
    );
    assert_eq!(titles(View::Joints, &[]), ["Joint 0 - 1"]);
    assert_eq!(titles(View::Animation(0), &[]), ["Snail Walk"]);
    let walk = &files.blocks(View::Animation(0), &[])[0];
    let (_, speed) = { walk.sections.iter() }
        .flat_map(|(_, l)| l)
        .find(|(f, _)| f.name == "MovementSpeed")
        .expect("a speed");
    assert_eq!(speed, "1.5");
}

#[test]
fn a_value_is_written_and_taken_back() {
    let folder = Folder::new("character-values");
    let mut files = folder.files();
    let block = files.blocks(View::Character, &[]).remove(1);
    let vitality = field(&block, "Vitality");
    assert!(files.set(&block, vitality, "75"));
    assert!(files.is_changed() && !files.ragdoll.changed);
    let now = text(&files.character);
    // What the editor does not know stays, comments too.
    assert!(
        now.contains(r#"Vitality="75""#)
            && now.contains("a slow one")
            && now.contains(r#"odd="kept""#),
        "{now}"
    );
    assert!(!files.set(&block, vitality, "much"));
    // The usual value is not written.
    assert!(files.set(&block, vitality, "100"));
    assert!(!text(&files.character).to_lowercase().contains("vitality"));
    assert!(files.undo() && text(&files.character).contains(r#"Vitality="75""#));
    assert!(files.undo() && !files.is_changed() && !files.undo());
    assert!(files.redo() && files.is_changed());
}

#[test]
fn a_run_keeps_the_values_it_needs() {
    let folder = Folder::new("character-run");
    let mut files = folder.files();
    let block = files.blocks(View::Animation(1), &[]).remove(0);
    let climb = field(&block, "ClimbSpeed");
    assert!(files.set(&block, climb, "5"));
    assert!(files.set(&block, climb, climb.default));
    assert!(text(&files.animations[1].1).contains("ClimbSpeed="));
}

#[test]
fn parts_are_added_and_removed() {
    let folder = Folder::new("character-parts");
    let mut files = folder.files();
    let ai = files.blocks(View::Character, &[]).remove(2);
    assert_eq!(ai.adds, [Add::Target]);
    files.add(&ai, Add::Target);
    let titles = |f: &Files| {
        f.blocks(View::Character, &[])
            .iter()
            .filter(|b| b.title == "Target")
            .count()
    };
    assert_eq!(titles(&files), 2);
    assert!(text(&files.character).contains(r#"newtarget1""#));
    let first = files.blocks(View::Character, &[]).remove(3);
    assert!(first.removable);
    files.remove(&first);
    assert_eq!(titles(&files), 1);
    assert!(!text(&files.character).contains(r#"tag="food""#));

    let head = files.places("limb")[0];
    let limb = files.blocks(View::Limbs, &[head]).remove(0);
    assert_eq!(
        limb.adds,
        [Add::Sound, Add::LightSource, Add::DamageModifier]
    );
    files.add(&limb, Add::LightSource);
    let now = text(&files.ragdoll);
    assert!(
        now.contains("<lightsource") && now.contains("pointlight_bright.png"),
        "{now}"
    );
}

#[test]
fn limbs_go_with_their_joints() {
    let folder = Folder::new("character-limbs");
    let mut files = folder.files();
    let limbs = files.places("limb");
    let new = files.duplicate(limbs[1]).expect("a copy");
    assert_eq!(files.name_of(new), "Tail (2)");
    let names: Vec<String> = files
        .places("joint")
        .into_iter()
        .map(|j| files.name_of(j))
        .collect();
    assert_eq!(names, ["Joint 0 - 1", "Joint 0 - 2"]);
    assert!(files.delete(new));
    assert_eq!(
        (files.places("limb").len(), files.places("joint").len()),
        (2, 1)
    );
    assert!(files.delete(files.places("limb")[1]));
    assert!(files.places("joint").is_empty());
    let last = files.places("limb")[0];
    assert!(!files.delete(last), "the last limb stays");
}

#[test]
fn a_handle_finds_the_sprite_of_a_limb() {
    let folder = Folder::new("character-drag");
    let mut files = folder.files();
    let head = files.places("limb")[0];
    for (i, w) in [33, 34, 35].into_iter().enumerate() {
        assert!(files.drag(head, "SourceRect", &format!("0,0,{w},32"), i == 0));
    }
    assert!(text(&files.ragdoll).contains(r#"SourceRect="0,0,35,32""#));
    assert!(!files.drag(head, "Nothing", "1", true));
    // One drag is one change.
    assert!(files.undo() && text(&files.ragdoll).contains(r#"sourcerect="0,0,32,32""#));
}

#[test]
fn a_copy_is_a_species_in_a_package_of_its_own() {
    let folder = Folder::new("character-copy");
    let mut files = folder.files();
    let mods = folder.0.join("mods");
    let manifest = files
        .copy_to(&mods, "Big Snail", Some("Slow Things"))
        .expect("a copy");
    assert_eq!(manifest, mods.join("BigSnail/filelist.xml"));
    let list = std::fs::read_to_string(&manifest).expect("a manifest");
    assert!(
        list.contains("%ModDir%/Characters/BigSnail/BigSnail.xml"),
        "{list}"
    );
    assert_eq!(files.species, "BigSnail");
    assert!(!files.is_changed());
    let read = Doc::read(&files.character.path).expect("the character");
    assert_eq!(read.root().attr("speciesname"), Some("BigSnail"));
    let folder_of = |k: &str| {
        read.root()
            .child(k)
            .and_then(|e| e.attr("folder"))
            .map(str::to_owned)
    };
    assert_eq!(
        folder_of("ragdolls").as_deref(),
        Some("%ModDir%/Characters/BigSnail/Ragdolls/")
    );
    assert_eq!(
        folder_of("animations").as_deref(),
        Some("%ModDir%/Characters/BigSnail/Animations/")
    );
    assert!(
        files
            .ragdoll
            .path
            .ends_with("BigSnail/Ragdolls/BigSnailDefaultRagdoll.xml")
    );
    assert!(files.animations[0].1.path.is_file());
    // The picture stays in the package it is from.
    assert!(text(&files.ragdoll).contains("%ModDir:Slow Things%/snail.png"));
    // The old files are as they were, and a second copy of the name is refused.
    assert_eq!(
        std::fs::read_to_string(folder.0.join("Snail.xml")).expect("the old one"),
        CHARACTER
    );
    assert!(matches!(
        files.copy_to(&mods, "BigSnail", None),
        Err(SaveError::Exists(_))
    ));
}
