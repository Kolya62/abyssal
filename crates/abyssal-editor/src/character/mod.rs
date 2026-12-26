// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Editing the files of a character: the character file, its ragdoll and
//! its animations (ADR 0039). Nothing here knows the interface or a running
//! character.
//! Rules: `docs/specs/character-editor/`.

pub mod field;
pub mod table;

use std::path::{Path, PathBuf};

use abyssal_xml::lossless::{RawDocument, RawElement, RawNode};

use crate::package::{SaveError, checked_name, write_whole};
use field::{Field, Mode, set, settle};
use table as t;

/// Which of the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum File {
    /// The character.
    Character,
    /// Its ragdoll.
    Ragdoll,
    /// One of its animations.
    Animation(usize),
}

/// What the panel is about (`01-screen.md` §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// The character file.
    Character,
    /// The ragdoll as a whole and its colliders.
    Ragdoll,
    /// Limbs.
    Limbs,
    /// Joints.
    Joints,
    /// An animation.
    Animation(usize),
}

/// A document and where it is from.
#[derive(Debug, Clone)]
pub struct Doc {
    /// The file.
    pub path: PathBuf,
    document: RawDocument,
    /// It is not as in the file.
    pub changed: bool,
}

impl Doc {
    /// Reads a file.
    pub fn read(path: &Path) -> Result<Self, SaveError> {
        let bytes = std::fs::read(path).map_err(|source| SaveError::Io {
            path: path.to_owned(),
            source,
        })?;
        let document = RawDocument::parse_bytes(&bytes).map_err(|source| SaveError::Xml {
            path: path.to_owned(),
            source,
        })?;
        Ok(Self {
            path: path.to_owned(),
            document,
            changed: false,
        })
    }

    /// The element that has the values; an override has it within.
    #[must_use]
    pub fn root(&self) -> &RawElement {
        let root = &self.document.root;
        if !root.is("override") {
            return root;
        }
        root.elements().next().map_or(root, |(_, e)| e)
    }

    /// The same, to be changed.
    pub fn root_mut(&mut self) -> &mut RawElement {
        let root = &mut self.document.root;
        let within = root.elements().next().map(|(i, _)| i);
        match within.filter(|_| root.is("override")) {
            Some(place) => element_at(root, &[place]),
            None => root,
        }
    }

    /// Its text.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        self.document.to_bytes()
    }
}

fn element_at<'a>(root: &'a mut RawElement, path: &[usize]) -> &'a mut RawElement {
    let Some((first, rest)) = path.split_first() else {
        return root;
    };
    let is = matches!(
        root.children().get(*first).map(|c| &c.node),
        Some(RawNode::Element(_))
    );
    if !is {
        return root;
    }
    match &mut root.children_mut()[*first].node {
        RawNode::Element(e) => element_at(e, rest),
        // Looked at above.
        _ => unreachable!("the child is an element"),
    }
}

/// Paths into a package's own folder, as another package writes them.
fn name_folder(element: &mut RawElement, owner: &str) {
    const OWN: &str = "%ModDir%";
    let all: Vec<(String, String)> = { element.attrs().iter() }
        .filter_map(|a| {
            let (start, rest) = a.value().trim_start().split_at_checked(OWN.len())?;
            let is = start.eq_ignore_ascii_case(OWN);
            is.then(|| (a.name.clone(), format!("%ModDir:{owner}%{rest}")))
        })
        .collect();
    for (name, value) in all {
        element.set_attr(&name, value);
    }
    let places: Vec<usize> = element.elements().map(|(i, _)| i).collect();
    for place in places {
        name_folder(element_at(element, &[place]), owner);
    }
}

/// What can be added to a block or to the panel (`04-params-panel.md` §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Add {
    /// Something the character reacts to.
    Target,
    /// Blood when it is hurt.
    BloodEmitter,
    /// Pieces when it bursts.
    GibEmitter,
    /// Particles when it is hurt.
    DamageEmitter,
    /// A sound.
    Sound,
    /// What it may carry when it appears.
    Inventory,
    /// An item in that.
    InventoryItem,
    /// The attack of a limb.
    Attack,
    /// What an attack does to its victim.
    Affliction,
    /// Armour, or a weak place.
    DamageModifier,
    /// A light.
    LightSource,
}

impl Add {
    /// The key of the button's text.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Target => "charactereditor.addaitarget",
            Self::BloodEmitter => "charactereditor.addbloodemitter",
            Self::GibEmitter => "charactereditor.addgibemitter",
            Self::DamageEmitter => "charactereditor.adddamageemitter",
            Self::Sound => "charactereditor.addsound",
            Self::Inventory => "charactereditor.addinventory",
            Self::InventoryItem => "charactereditor.addinventoryitem",
            Self::Attack => "charactereditor.addattack",
            Self::Affliction => "charactereditor.addaffliction",
            Self::DamageModifier => "charactereditor.adddamagemodifier",
            Self::LightSource => "charactereditor.addlightsource",
        }
    }
}

/// A title within an element, unless there is none, and the fields under it with their values.
pub type Section = (Option<&'static str>, Vec<(&'static Field, String)>);

/// An element with its fields, as the panel shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// The file.
    pub file: File,
    /// The way to the element: places among the children.
    pub path: Vec<usize>,
    /// Its title.
    pub title: String,
    /// Titles within it and the fields under them, with their values.
    pub sections: Vec<Section>,
    /// It can be taken away.
    pub removable: bool,
    /// What can be put into it.
    pub adds: Vec<Add>,
    mode: Mode,
}

/// What an element is written with: its tables and its mode.
fn tables(name: &str, parent: &str) -> (Vec<&'static [Field]>, Mode) {
    let is = |a: &str| name.eq_ignore_ascii_case(a);
    let limb = parent.eq_ignore_ascii_case("limb");
    let p = |t: &'static [Field]| (vec![t], Mode::Params);
    let e = |t: &'static [Field]| (vec![t], Mode::Entity);
    match () {
        () if is("health") => p(&t::HEALTH),
        () if is("ai") => p(&t::AI),
        () if is("target") => p(&t::TARGET),
        () if is("bloodemitter") || is("gibemitter") || is("damageemitter") => p(&t::EMITTER),
        () if is("sound") && limb => p(&t::LIMB_SOUND),
        () if is("sound") => p(&t::SOUND),
        () if is("inventory") => p(&t::INVENTORY),
        () if is("item") => p(&t::INVENTORY_ITEM),
        () if is("collider") => p(&t::COLLIDER),
        () if is("limb") => p(&t::LIMB),
        () if is("joint") => p(&t::JOINT),
        () if is("sprite") || is("deformablesprite") => p(&t::SPRITE),
        () if is("decorativesprite") => (vec![&t::SPRITE, &t::DECORATIVE_SPRITE], Mode::Params),
        () if is("spritedeformation") => e(&t::DEFORMATION),
        () if is("attack") => (vec![&t::ATTACK], Mode::Full),
        () if is("affliction") => e(&t::AFFLICTION),
        () if is("damagemodifier") => e(&t::DAMAGE_MODIFIER),
        () if is("lightsource") => (vec![&t::LIGHT], Mode::Full),
        () if is("lighttexture") => p(&t::LIGHT_TEXTURE),
        () => (Vec::new(), Mode::Params),
    }
}

/// The tables of an animation, the most special first (`fields.md` §D).
fn animation_tables(root: &RawElement, humanoid: bool) -> Vec<&'static [Field]> {
    let kind = root
        .attr("animationtype")
        .unwrap_or("Walk")
        .to_ascii_lowercase();
    let mut all: Vec<&'static [Field]> = Vec::new();
    let swims = kind.starts_with("swim");
    match (humanoid, swims) {
        (true, true) => all.push(&t::HUMAN_SWIM),
        (true, false) => {
            if kind == "crouch" {
                all.push(&t::HUMAN_CROUCH);
            }
            all.push(&t::HUMAN_GROUNDED);
        }
        (false, true) => all.push(&t::FISH_SWIM),
        (false, false) => all.push(&t::FISH_GROUNDED),
    }
    all.push(if swims { &t::SWIM } else { &t::GROUNDED });
    all.push(&t::ANIMATION);
    all
}

/// Fields that a file may have in two tables count once, where the more special one has them.
fn sections(element: &RawElement, tables: &[&'static [Field]]) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    let mut under = None;
    let mut seen: Vec<&str> = Vec::new();
    for field in tables.iter().flat_map(|t| t.iter()) {
        if seen.contains(&field.name) {
            continue;
        }
        seen.push(field.name);
        under = field.section.or(under);
        if !field.shown {
            continue;
        }
        let line = (field, field.value(element));
        match out.iter_mut().find(|(s, _)| *s == under) {
            Some((_, lines)) => lines.push(line),
            None => out.push((under, vec![line])),
        }
    }
    // What has no title comes first.
    out.sort_by_key(|(s, _)| s.is_some());
    out
}

/// The files of a character that is being edited.
#[derive(Debug, Clone)]
pub struct Files {
    /// The species.
    pub species: String,
    /// It has two arms and two legs.
    pub humanoid: bool,
    /// The character file.
    pub character: Doc,
    /// The ragdoll file.
    pub ragdoll: Doc,
    /// The animations: what they are for, and their files.
    pub animations: Vec<(String, Doc)>,
    undo: Vec<Files>,
    redo: Vec<Files>,
}

/// How many changes can be taken back.
const UNDO: usize = 100;

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
}

/// A name with spaces before its large letters.
fn spaced(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

impl Files {
    /// The documents of a species.
    #[must_use]
    pub fn new(
        species: &str,
        humanoid: bool,
        character: Doc,
        ragdoll: Doc,
        animations: Vec<(String, Doc)>,
    ) -> Self {
        Self {
            species: species.to_owned(),
            humanoid,
            character,
            ragdoll,
            animations,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// One of the documents.
    #[must_use]
    pub fn doc(&self, file: File) -> &Doc {
        match file {
            File::Character => &self.character,
            File::Ragdoll => &self.ragdoll,
            File::Animation(i) => &self.animations[i].1,
        }
    }

    fn doc_mut(&mut self, file: File) -> &mut Doc {
        match file {
            File::Character => &mut self.character,
            File::Ragdoll => &mut self.ragdoll,
            File::Animation(i) => &mut self.animations[i].1,
        }
    }

    /// Whether something is not saved.
    #[must_use]
    pub fn is_changed(&self) -> bool {
        self.character.changed
            || self.ragdoll.changed
            || self.animations.iter().any(|(_, d)| d.changed)
    }

    fn remember(&mut self) {
        let mut now = self.clone();
        now.undo.clear();
        now.redo.clear();
        self.redo.clear();
        self.undo.push(now);
        if self.undo.len() > UNDO {
            self.undo.remove(0);
        }
    }

    fn swap(&mut self, back: bool) -> bool {
        let from = if back { &mut self.undo } else { &mut self.redo };
        let Some(old) = from.pop() else { return false };
        let (undo, redo) = (
            std::mem::take(&mut self.undo),
            std::mem::take(&mut self.redo),
        );
        let now = std::mem::replace(self, old);
        (self.undo, self.redo) = (undo, redo);
        if back { &mut self.redo } else { &mut self.undo }.push(now);
        true
    }

    /// Takes the last change back.
    pub fn undo(&mut self) -> bool {
        self.swap(true)
    }

    /// Does it again.
    pub fn redo(&mut self) -> bool {
        self.swap(false)
    }

    /// The places of the ragdoll's elements of a kind.
    #[must_use]
    pub fn places(&self, kind: &str) -> Vec<usize> {
        let all = self.ragdoll.root().elements();
        all.filter(|(_, e)| e.is(kind)).map(|(i, _)| i).collect()
    }

    fn block(&self, file: File, path: Vec<usize>, title: String) -> Block {
        let mut element = self.doc(file).root();
        let mut parent = "";
        for place in &path {
            if let Some((_, e)) = element.elements().find(|(i, _)| i == place) {
                parent = element.name();
                element = e;
            }
        }
        let name = element.name();
        let (tables, mode) = match (path.is_empty(), file) {
            (true, File::Character) => (vec![&t::CHARACTER[..]], Mode::Params),
            (true, File::Ragdoll) => (vec![&t::RAGDOLL[..]], Mode::Params),
            (true, File::Animation(_)) => (animation_tables(element, self.humanoid), Mode::Params),
            _ => tables(name, parent),
        };
        let mut tables = tables;
        if name.eq_ignore_ascii_case("spritedeformation") {
            match element
                .attr("type")
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "custom" => tables.push(&t::DEFORMATION_CUSTOM),
                "inflate" => tables.push(&t::DEFORMATION_INFLATE),
                "noise" => tables.push(&t::DEFORMATION_NOISE),
                "reacttotriggerers" => tables.push(&t::DEFORMATION_REACT),
                _ => {}
            }
        }
        let is = |a: &str| name.eq_ignore_ascii_case(a);
        let removable = !path.is_empty()
            && [
                "target",
                "bloodemitter",
                "gibemitter",
                "damageemitter",
                "sound",
                "inventory",
                "item",
                "damagemodifier",
                "lightsource",
                "attack",
                "affliction",
            ]
            .iter()
            .any(|k| is(k));
        let adds = match () {
            () if is("ai") => vec![Add::Target],
            () if is("inventory") => vec![Add::InventoryItem],
            () if is("attack") => vec![Add::Affliction],
            () if is("limb") => {
                let has = |k: &str| element.child(k).is_some();
                let mut adds = Vec::new();
                for (add, there) in [
                    (Add::Attack, has("attack")),
                    (Add::Sound, has("sound")),
                    (Add::LightSource, has("lightsource")),
                    (Add::DamageModifier, false),
                ] {
                    if !there {
                        adds.push(add);
                    }
                }
                adds
            }
            () if path.is_empty() && file == File::Character => {
                vec![
                    Add::BloodEmitter,
                    Add::GibEmitter,
                    Add::DamageEmitter,
                    Add::Sound,
                    Add::Inventory,
                ]
            }
            () => Vec::new(),
        };
        Block {
            file,
            title,
            sections: sections(element, &tables),
            path,
            removable,
            adds,
            mode,
        }
    }

    /// An element and all of its parts that have fields.
    fn with_parts(&self, file: File, path: Vec<usize>, title: String, out: &mut Vec<Block>) {
        let mut element = self.doc(file).root();
        for place in &path {
            if let Some((_, e)) = element.elements().find(|(i, _)| i == place) {
                element = e;
            }
        }
        let children: Vec<(usize, String, String)> = { element.elements() }
            .filter(|(_, e)| !tables(e.name(), element.name()).0.is_empty())
            .map(|(i, e)| {
                let name = spaced(&capital(e.name()));
                let title = match e.name().to_ascii_lowercase().as_str() {
                    "affliction" => format!("Affliction ({})", e.attr("identifier").unwrap_or("?")),
                    "spritedeformation" => {
                        format!("Deformation ({})", e.attr("type").unwrap_or("?"))
                    }
                    "damagemodifier" => "Damage Modifier".to_owned(),
                    "lightsource" => "Light Source".to_owned(),
                    "lighttexture" => "Light Texture".to_owned(),
                    "decorativesprite" => "Decorative Sprite".to_owned(),
                    "ai" => "AI".to_owned(),
                    _ => name,
                };
                (i, e.name().to_ascii_lowercase(), title)
            })
            .collect();
        out.push(self.block(file, path.clone(), title));
        for (place, _, title) in children {
            let mut path = path.clone();
            path.push(place);
            self.with_parts(file, path, title, out);
        }
    }

    /// The name of a limb, a joint or a collider (`fields.md` §B.3).
    #[must_use]
    pub fn name_of(&self, place: usize) -> String {
        let Some((_, e)) = self.ragdoll.root().elements().find(|(i, _)| *i == place) else {
            return String::new();
        };
        if let Some(name) = e.attr("name").filter(|n| !n.trim().is_empty()) {
            return name.to_owned();
        }
        let get = |n: &str| e.attr(n).unwrap_or("0").trim().to_owned();
        if e.is("limb") {
            let kind = e.attr("type").unwrap_or("None");
            return match kind {
                k if k.eq_ignore_ascii_case("none") => format!("Limb {}", get("id")),
                k => format!("{k} ({})", get("id")),
            };
        }
        if e.is("joint") {
            return format!("Joint {} - {}", get("limb1"), get("limb2"));
        }
        let first = self.places("collider").first() == Some(&place);
        if first {
            "Main Collider"
        } else {
            "Secondary Collider"
        }
        .to_owned()
    }

    /// Everything the panel shows (`04-params-panel.md` §2); `chosen`: places of limbs or joints, none: all of them.
    #[must_use]
    pub fn blocks(&self, view: View, chosen: &[usize]) -> Vec<Block> {
        let mut out = Vec::new();
        let file_title = |d: &Doc| {
            let stem = d.path.file_stem().map(|s| s.to_string_lossy().into_owned());
            spaced(&stem.unwrap_or_default())
        };
        match view {
            View::Character => {
                self.with_parts(
                    File::Character,
                    Vec::new(),
                    file_title(&self.character),
                    &mut out,
                );
            }
            View::Ragdoll => {
                out.push(self.block(File::Ragdoll, Vec::new(), file_title(&self.ragdoll)));
                for place in self.places("collider") {
                    out.push(self.block(File::Ragdoll, vec![place], self.name_of(place)));
                }
            }
            View::Limbs | View::Joints => {
                let kind = if view == View::Limbs { "limb" } else { "joint" };
                let all = self.places(kind);
                let some: Vec<usize> = chosen.iter().copied().filter(|p| all.contains(p)).collect();
                if some.is_empty() {
                    for place in all {
                        let mut block = self.block(File::Ragdoll, vec![place], self.name_of(place));
                        block.adds.clear();
                        out.push(block);
                    }
                } else {
                    for place in some {
                        self.with_parts(File::Ragdoll, vec![place], self.name_of(place), &mut out);
                    }
                }
            }
            View::Animation(i) => {
                if let Some((_, doc)) = self.animations.get(i) {
                    out.push(self.block(File::Animation(i), Vec::new(), file_title(doc)));
                }
            }
        }
        out
    }

    /// Changes a field of a block; whether the value was one.
    pub fn set(&mut self, block: &Block, field: &Field, value: &str) -> bool {
        let Some(text) = field.text(value) else {
            return false;
        };
        let element = self.element(block.file, &block.path);
        if element.is_some_and(|e| field.value(e) == text) {
            return true;
        }
        self.remember();
        let doc = self.doc_mut(block.file);
        doc.changed = true;
        let element = element_at(doc.root_mut(), &block.path);
        // Without these a file of a run gets other values than the usual ones (`fields.md` §B.1).
        let runs = element
            .attr("animationtype")
            .is_some_and(|t| t.trim().eq_ignore_ascii_case("run"));
        let mode = if runs && ["ClimbSpeed", "ClimbStepHeight", "SlideSpeed"].contains(&field.name)
        {
            Mode::Full
        } else {
            block.mode
        };
        set(element, field, &text, mode)
    }

    /// An element of a file.
    #[must_use]
    pub fn element(&self, file: File, path: &[usize]) -> Option<&RawElement> {
        let mut element = self.doc(file).root();
        for place in path {
            element = element.elements().find(|(i, _)| i == place)?.1;
        }
        Some(element)
    }

    /// Sets an attribute of a limb, a joint or one of their sprites as a handle does (`04-params-panel.md` §4). Many of
    /// these in a row are one change: `begins` tells the first.
    pub fn drag(&mut self, place: usize, field: &str, value: &str, begins: bool) -> bool {
        let Some(element) = self.element(File::Ragdoll, &[place]) else {
            return false;
        };
        let find = |e: &RawElement, parent: &str| {
            let (tables, mode) = tables(e.name(), parent);
            let mut all = tables.into_iter().flat_map(|t| t.iter());
            all.find(|f| f.name.eq_ignore_ascii_case(field))
                .map(|f| (f, mode))
        };
        let own = find(element, "ragdoll").map(|(f, m)| (vec![place], f, m));
        let found = own.or_else(|| {
            element.elements().find_map(|(i, e)| {
                let (f, m) = find(e, element.name())?;
                Some((vec![place, i], f, m))
            })
        });
        let Some((path, field, mode)) = found else {
            return false;
        };
        if begins {
            self.remember();
        }
        self.ragdoll.changed = true;
        set(
            element_at(self.ragdoll.root_mut(), &path),
            field,
            value,
            mode,
        )
    }

    /// Puts something new into a block (§5.2, §5.3).
    pub fn add(&mut self, block: &Block, what: Add) {
        self.remember();
        let doc = self.doc_mut(block.file);
        doc.changed = true;
        let into = element_at(doc.root_mut(), &block.path);
        let mut new = RawElement::new(match what {
            Add::Target => "target",
            Add::BloodEmitter => "bloodemitter",
            Add::GibEmitter => "gibemitter",
            Add::DamageEmitter => "damageemitter",
            Add::Sound => "sound",
            Add::Inventory => "inventory",
            Add::InventoryItem => "item",
            Add::Attack => "attack",
            Add::Affliction => "affliction",
            Add::DamageModifier => "damagemodifier",
            Add::LightSource => "lightsource",
        });
        match what {
            Add::Target => {
                let count = into.elements().filter(|(_, e)| e.is("target")).count();
                for (name, value) in [
                    ("tag", format!("newtarget{count}")),
                    ("state", "Attack".into()),
                    ("priority", "0".into()),
                ] {
                    new.set_attr(name, value);
                }
            }
            Add::Inventory => new.push(RawElement::new("item")),
            Add::InventoryItem => {
                new.set_attr("identifier", "");
            }
            Add::Affliction => {
                for (name, value) in [
                    ("identifier", "internaldamage"),
                    ("strength", "0"),
                    ("probability", "1"),
                ] {
                    new.set_attr(name, value);
                }
            }
            Add::LightSource => {
                let mut texture = RawElement::new("lighttexture");
                texture.set_attr("texture", "Content/Lights/pointlight_bright.png");
                new.push(texture);
            }
            _ => {}
        }
        let (tables, mode) = tables(new.name(), into.name());
        let fields: Vec<&Field> = tables.iter().flat_map(|t| t.iter()).collect();
        settle(&mut new, &fields, mode);
        into.push(new);
    }

    /// Takes a block's element away.
    pub fn remove(&mut self, block: &Block) {
        let Some((place, parent)) = block.path.split_last() else {
            return;
        };
        self.remember();
        let doc = self.doc_mut(block.file);
        doc.changed = true;
        let parent = element_at(doc.root_mut(), parent);
        parent.take_element(*place);
        parent.drop_holes();
    }

    /// Copies a limb with the joints that lead to it, or a joint (`02-ragdoll-editing.md` §9).
    pub fn duplicate(&mut self, place: usize) -> Option<usize> {
        let element = self.element(File::Ragdoll, &[place])?.clone();
        self.remember();
        let ids: Vec<i32> = { self.ragdoll.root().elements() }
            .filter(|(_, e)| e.is("limb"))
            .filter_map(|(_, e)| e.attr("id")?.trim().parse().ok())
            .collect();
        self.ragdoll.changed = true;
        let joints: Vec<RawElement> = { self.ragdoll.root().elements() }
            .filter(|(_, e)| e.is("joint") && element.is("limb"))
            .map(|(_, e)| e.clone())
            .collect();
        let root = self.ragdoll.root_mut();
        let mut new = element.clone();
        new.remove_attr("name");
        if element.is("limb") {
            let old = element.attr("id").unwrap_or("0").trim().to_owned();
            let id = ids.iter().max().map_or(0, |m| m + 1).to_string();
            new.set_attr("ID", id.clone());
            root.push(new);
            for mut joint in joints {
                if joint.attr("limb2").is_some_and(|l| l.trim() == old) {
                    joint.remove_attr("name");
                    joint.set_attr("Limb2", id.clone());
                    root.push(joint);
                }
            }
        } else {
            root.push(new);
        }
        // Behind what was there, before the joints that came with it.
        let kind = element.name().to_owned();
        self.places(&kind).last().copied()
    }

    /// Deletes a limb with its joints, or a joint (§9, §11). The limb the others hang on stays.
    pub fn delete(&mut self, place: usize) -> bool {
        let Some(element) = self.element(File::Ragdoll, &[place]).cloned() else {
            return false;
        };
        if element.is("limb") && self.places("limb").len() <= 1 {
            return false;
        }
        self.remember();
        self.ragdoll.changed = true;
        let id = element.attr("id").unwrap_or_default().trim().to_owned();
        let root = self.ragdoll.root_mut();
        let gone: Vec<usize> = { root.elements() }
            .filter(|(i, e)| {
                let at = |n: &str| e.attr(n).is_some_and(|v| v.trim() == id);
                *i == place || (element.is("limb") && e.is("joint") && (at("limb1") || at("limb2")))
            })
            .map(|(i, _)| i)
            .collect();
        for place in gone {
            root.take_element(place);
        }
        root.drop_holes();
        true
    }

    /// Writes everything that is not saved.
    pub fn save(&mut self) -> Result<Vec<PathBuf>, SaveError> {
        let mut written = Vec::new();
        let animations = self.animations.iter_mut().map(|(_, d)| d);
        for doc in [&mut self.character, &mut self.ragdoll]
            .into_iter()
            .chain(animations)
        {
            if doc.changed {
                write_whole(&doc.path, &doc.to_bytes())?;
                doc.changed = false;
                written.push(doc.path.clone());
            }
        }
        Ok(written)
    }

    /// Writes the character under another name into a package of its own, which becomes what is edited (`06-wizard.md` §5, §6). Returns the
    /// package's manifest. `owner`: the package the character is from, unless it is the game's own: its files are
    /// used on.
    pub fn copy_to(
        &mut self,
        mods: &Path,
        name: &str,
        owner: Option<&str>,
    ) -> Result<PathBuf, SaveError> {
        let name = checked_name(name)?.replace(' ', "");
        let folder = mods.join(&name);
        if folder.exists() {
            return Err(SaveError::Exists(name));
        }
        let home = folder.join("Characters").join(&name);
        let mut copy = self.clone();
        copy.species.clone_from(&name);
        copy.undo.clear();
        copy.redo.clear();
        if let Some(owner) = owner {
            let animations = copy.animations.iter_mut().map(|(_, d)| d);
            for doc in [&mut copy.character, &mut copy.ragdoll]
                .into_iter()
                .chain(animations)
            {
                name_folder(doc.root_mut(), owner);
            }
        }
        let within = |kind: &str| format!("%ModDir%/Characters/{name}/{kind}/");
        let root = copy.character.root_mut();
        root.set_attr("speciesname", name.clone());
        for (element, kind) in [("ragdolls", "Ragdolls"), ("animations", "Animations")] {
            let places: Vec<usize> = root
                .elements()
                .filter(|(_, e)| e.is(element))
                .map(|(i, _)| i)
                .collect();
            for place in places {
                element_at(root, &[place]).set_attr("folder", within(kind));
            }
            if root.child(element).is_none() {
                let mut e = RawElement::new(element);
                e.set_attr("folder", within(kind));
                root.push(e);
            }
        }
        // It is no override any more: it is another species.
        let character = copy.character.root().clone();
        copy.character.document = RawDocument::with_declaration(character);
        copy.character.path = home.join(format!("{name}.xml"));
        copy.ragdoll.root_mut().set_attr("type", name.clone());
        copy.ragdoll.path = home
            .join("Ragdolls")
            .join(format!("{name}DefaultRagdoll.xml"));
        for (kind, doc) in &mut copy.animations {
            doc.path = home.join("Animations").join(format!("{name}{kind}.xml"));
        }
        let animations = copy.animations.iter_mut().map(|(_, d)| d);
        for doc in [&mut copy.character, &mut copy.ragdoll]
            .into_iter()
            .chain(animations)
        {
            doc.changed = true;
        }
        let mut package = RawElement::new("contentpackage");
        package.set_attr("name", name.clone());
        package.set_attr("modversion", "1.0.0");
        package.set_attr("corepackage", "False");
        package.set_attr("gameversion", crate::document::GAME_VERSION);
        let mut entry = RawElement::new("Character");
        entry.set_attr("file", format!("%ModDir%/Characters/{name}/{name}.xml"));
        package.push(entry);
        copy.save()?;
        let manifest = folder.join("filelist.xml");
        write_whole(
            &manifest,
            &RawDocument::with_declaration(package).to_bytes(),
        )?;
        *self = copy;
        Ok(manifest)
    }
}

#[cfg(test)]
mod tests;
