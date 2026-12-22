// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Input → simulation call mapping (`docs/specs/inventory-hud.md` §15.1):
//! a mock backend records what the interface asks for.

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::inventory::slot;

use super::*;

const HUMAN: [u32; 23] = [
    slot::CARD,
    slot::HEADSET,
    slot::HEAD,
    slot::INNER_CLOTHES,
    slot::OUTER_CLOTHES,
    slot::LEFT_HAND,
    slot::RIGHT_HAND,
    slot::BAG,
    slot::ANY,
    slot::ANY,
    slot::ANY,
    slot::ANY,
    slot::ANY,
    slot::ANY,
    slot::ANY,
    slot::ANY,
    slot::ANY,
    slot::ANY,
    slot::HEALTH_INTERFACE,
    slot::RIGHT_HAND_PROSTHETIC,
    slot::LEFT_HAND_PROSTHETIC,
    slot::RIGHT_LEG_PROSTHETIC,
    slot::LEFT_LEG_PROSTHETIC,
];

const OWN: InvKey = InvKey(1);
const BELT_INV: InvKey = InvKey(2);
const CARD: ItemId = 10;
const BELT: ItemId = 11;
const WRENCH: ItemId = 12;
const ROUNDS: std::ops::Range<ItemId> = 20..32;
const CRATE: ItemId = 50;
const ME: ItemId = 1;

#[derive(Debug, Clone, PartialEq)]
enum Call {
    Quick(ItemId, Vec<ItemId>, QuickKind),
    DropOnSlot(Vec<ItemId>, InvKey, usize),
    PutInto(Vec<ItemId>, ItemId),
    Floor(Vec<ItemId>),
}

#[derive(Default)]
struct Mock {
    calls: Vec<Call>,
    choice: Option<QuickUse>,
    takes: bool,
    installs: bool,
}

impl InventoryBackend for Mock {
    fn can_put(&self, _inv: InvKey, _slot: usize, _item: ItemId) -> bool {
        true
    }
    fn container_can_take(&self, _container: ItemId, _item: ItemId) -> bool {
        self.takes
    }
    fn character_can_take(&self, _c: ItemId, _item: ItemId) -> bool {
        true
    }
    fn can_give_to(&self, _c: ItemId, _item: ItemId) -> bool {
        true
    }
    fn slot_limit(&self, _item: ItemId, _inv: InvKey, _slot: usize) -> i32 {
        12
    }
    fn quick_choice(
        &self,
        _actor: ItemId,
        _selector: Option<ItemId>,
        _item: ItemId,
        _kind: QuickKind,
        _open: &[ItemId],
    ) -> QuickUse {
        self.choice.unwrap_or(QuickUse::Equip)
    }
    fn quick_use(
        &mut self,
        actor: ItemId,
        _selector: Option<ItemId>,
        items: &[ItemId],
        kind: QuickKind,
        _open: &[ItemId],
    ) -> QuickResult {
        self.calls.push(Call::Quick(actor, items.to_vec(), kind));
        let action = self.choice.unwrap_or(QuickUse::Equip);
        QuickResult {
            action: Some(action),
            moved: if matches!(action, QuickUse::Drop | QuickUse::OpenProstheticInterface) {
                Vec::new()
            } else {
                items.to_vec()
            },
            receivers: Vec::new(),
        }
    }
    fn drop_on_slot(&mut self, items: &[ItemId], inv: InvKey, slot: usize) -> DropResult {
        self.calls.push(Call::DropOnSlot(items.to_vec(), inv, slot));
        DropResult {
            moved: items.to_vec(),
            redirected: false,
            installed: self.installs,
        }
    }
    fn put_into(&mut self, items: &[ItemId], target: ItemId) -> usize {
        self.calls.push(Call::PutInto(items.to_vec(), target));
        items.len()
    }
    fn drop_to_floor(&mut self, items: &[ItemId]) {
        self.calls.push(Call::Floor(items.to_vec()));
    }
    fn sort(&mut self, _container: ItemId) {}
    fn merge(&mut self, _container: ItemId) {}
    fn slots_of(&self, _item: ItemId) -> Vec<(InvKey, usize)> {
        vec![(OWN, 8)]
    }
    fn can_interact(&self, _item: ItemId) -> bool {
        true
    }
}

fn item(id: ItemId, identifier: &str, slots: &[u32]) -> HudItem {
    HudItem {
        id,
        identifier: identifier.to_owned(),
        name: identifier.to_owned(),
        icon: None,
        color: Color::WHITE,
        condition: 100.0,
        max_condition: 100.0,
        hide_condition_bar: false,
        hide_condition_in_tooltip: false,
        prefab_max_stack: 1,
        allowed_slots: slots.to_vec(),
        interactable: true,
        stuck_in_hand: false,
        cannot_be_unheld: false,
        medical: false,
        quality: 0,
        has_quality: false,
        illegitimate: false,
        container: None,
        description: String::new(),
        equipment: Vec::new(),
        contents: Vec::new(),
        package: None,
        recipes_known: None,
        skill_hints: Vec::new(),
        mark: None,
        dimmed: false,
    }
}

/// Scenario A of §15.2: ID card, toolbelt, wrench, 12 rounds.
fn model() -> HudModel {
    let mut items = HashMap::default();
    items.insert(CARD, item(CARD, "idcard", &[slot::CARD, slot::ANY]));
    let mut belt = item(BELT, "toolbelt", &[slot::BAG, slot::HANDS]);
    belt.container = Some(HudContainer {
        inv: BELT_INV,
        slots: vec![Vec::new(); 6],
        slot_limits: vec![0; 6],
        slots_per_row: 5,
        draw_inventory: true,
        allow_drag_and_drop: true,
        locked: false,
        keep_open_when_equipped: false,
        movable_frame: false,
        indicator: Some(Indicator {
            value: 1.0,
            style: "Default".into(),
            custom_style: false,
        }),
        condition_in_indicator: false,
        slot_icons: vec![None; 6],
        non_interactable: false,
    });
    items.insert(BELT, belt);
    items.insert(
        WRENCH,
        item(
            WRENCH,
            "wrench",
            &[slot::ANY, slot::RIGHT_HAND, slot::LEFT_HAND],
        ),
    );
    for r in ROUNDS {
        let mut x = item(r, "revolverround", &[slot::ANY]);
        x.prefab_max_stack = 32;
        items.insert(r, x);
    }
    let mut slots = vec![Vec::new(); HUMAN.len()];
    slots[0] = vec![CARD];
    slots[7] = vec![BELT];
    slots[8] = vec![WRENCH];
    slots[9] = ROUNDS.collect();
    let mut limits = vec![1; HUMAN.len()];
    limits[9] = 12;
    HudModel {
        items,
        own: Some(HudCharacter {
            owner: ME,
            inv: OWN,
            types: HUMAN.to_vec(),
            slots,
            slot_limits: limits,
            locked: false,
            handcuffed: false,
            dead: false,
            intact_limbs: slot::PROSTHETICS,
        }),
        hotkey_names: (1..=10).map(|k| (k % 10).to_string()).collect(),
        ..HudModel::default()
    }
}

fn hud() -> InventoryHud {
    InventoryHud::new(1920, 1080, 1.0, 1.0)
}

fn at(x: f32, y: f32) -> HudInput {
    HudInput {
        mouse: [x, y],
        dt: 1.0 / 60.0,
        ..HudInput::default()
    }
}

fn press(x: f32, y: f32) -> HudInput {
    HudInput {
        primary_down: true,
        primary_held: true,
        ..at(x, y)
    }
}

fn hold(x: f32, y: f32) -> HudInput {
    HudInput {
        primary_held: true,
        ..at(x, y)
    }
}

fn release(x: f32, y: f32) -> HudInput {
    HudInput {
        primary_clicked: true,
        ..at(x, y)
    }
}

/// Centre of slot `k` of scenario A (x from §15.2).
fn slot_centre(k: usize) -> (f32, f32) {
    let xs = [
        1697, 1638, 1579, 1520, 1461, 606, 665, 1402, 724, 783, 842, 901, 960, 1019, 1078, 1137,
        1196, 1255,
    ];
    (xs[k] as f32 + 27.0, 1030.0)
}

#[test]
fn mouse_on_inventory_consumes_the_mouse() {
    let mut h = hud();
    let m = model();
    let mut b = Mock::default();
    let (x, y) = slot_centre(8);
    assert!(h.update(&at(x, y), &m, &mut b).mouse_on_inventory);
    // Over an equip button of a filled slot.
    assert!(h.update(&at(x, 990.0), &m, &mut b).mouse_on_inventory);
    // The world.
    assert!(!h.update(&at(900.0, 400.0), &m, &mut b).mouse_on_inventory);
    // Hidden (empty) hand slots are not part of the inventory.
    let (hx, hy) = slot_centre(5);
    assert!(!h.update(&at(hx, hy), &m, &mut b).mouse_on_inventory);
}

#[test]
fn drag_and_drop_onto_a_slot() {
    let mut h = hud();
    let m = model();
    let mut b = Mock::default();
    let (x, y) = slot_centre(8);
    h.update(&at(x, y), &m, &mut b);
    h.update(&press(x, y), &m, &mut b);
    assert_eq!(h.dragged(), &[WRENCH]);
    // The press does nothing else (no drag threshold).
    assert!(b.calls.is_empty());
    let (tx, ty) = slot_centre(12);
    h.update(&hold(tx, ty), &m, &mut b);
    let out = h.update(&release(tx, ty), &m, &mut b);
    assert_eq!(b.calls, vec![Call::DropOnSlot(vec![WRENCH], OWN, 12)]);
    assert!(out.clear_inputs);
    assert_eq!(out.sounds, vec![UiSound::PickItem]);
    assert!(h.dragged().is_empty());
}

#[test]
fn shift_and_ctrl_take_half_or_one() {
    let m = model();
    let (x, y) = slot_centre(9);
    for (half, one, expected) in [(true, false, 6), (false, true, 1), (false, false, 12)] {
        let mut h = hud();
        let mut b = Mock::default();
        h.update(&at(x, y), &m, &mut b);
        let input = HudInput {
            take_half: half,
            take_one: one,
            ..press(x, y)
        };
        h.update(&input, &m, &mut b);
        assert_eq!(h.dragged().len(), expected);
        // Half = the stack after its first ⌊n/2⌋ items.
        if half {
            assert_eq!(h.dragged()[0], 26);
        }
    }
}

#[test]
fn releasing_on_the_source_slot_does_nothing() {
    let mut h = hud();
    let m = model();
    let mut b = Mock::default();
    let (x, y) = slot_centre(8);
    h.update(&at(x, y), &m, &mut b);
    h.update(&press(x, y), &m, &mut b);
    h.update(&release(x, y), &m, &mut b);
    assert!(b.calls.is_empty());
}

#[test]
fn releasing_in_the_world_drops_puts_or_gives() {
    let (x, y) = slot_centre(8);
    // Nothing focused: dropped to the floor.
    let mut h = hud();
    let m = model();
    let mut b = Mock::default();
    h.update(&at(x, y), &m, &mut b);
    h.update(&press(x, y), &m, &mut b);
    h.update(&hold(900.0, 400.0), &m, &mut b);
    let out = h.update(&release(900.0, 400.0), &m, &mut b);
    assert_eq!(b.calls, vec![Call::Floor(vec![WRENCH])]);
    assert_eq!(out.sounds, vec![UiSound::DropItem]);
    // A focused container that can take it.
    let mut h = hud();
    let mut m = model();
    m.focused_item = Some((CRATE, "Crate".into()));
    let mut b = Mock {
        takes: true,
        ..Mock::default()
    };
    h.update(&at(x, y), &m, &mut b);
    h.update(&press(x, y), &m, &mut b);
    h.update(&release(900.0, 400.0), &m, &mut b);
    assert_eq!(b.calls, vec![Call::PutInto(vec![WRENCH], CRATE)]);
    // A focused character: drag-and-drop give.
    let mut h = hud();
    let mut m = model();
    m.focused_character = Some((77, "Bob".into()));
    let mut b = Mock::default();
    h.update(&at(x, y), &m, &mut b);
    h.update(&press(x, y), &m, &mut b);
    h.update(&release(900.0, 400.0), &m, &mut b);
    assert_eq!(b.calls, vec![Call::PutInto(vec![WRENCH], 77)]);
    // With an item selected (a container window open), no world targets.
    let mut h = hud();
    let mut m = model();
    m.focused_item = Some((CRATE, "Crate".into()));
    m.has_selected_item = true;
    let mut b = Mock {
        takes: true,
        ..Mock::default()
    };
    h.update(&at(x, y), &m, &mut b);
    h.update(&press(x, y), &m, &mut b);
    h.update(&release(900.0, 400.0), &m, &mut b);
    assert_eq!(b.calls, vec![Call::Floor(vec![WRENCH])]);
}

#[test]
fn double_click_runs_the_quick_action() {
    let mut h = hud();
    let m = model();
    let mut b = Mock::default();
    let (x, y) = slot_centre(8);
    h.update(&at(x, y), &m, &mut b);
    h.update(&press(x, y), &m, &mut b);
    h.update(&release(x, y), &m, &mut b);
    h.update(&press(x, y), &m, &mut b);
    let out = h.update(&release(x, y), &m, &mut b);
    assert_eq!(
        b.calls,
        vec![Call::Quick(ME, vec![WRENCH], QuickKind::DoubleClick)]
    );
    assert_eq!(out.sounds, vec![UiSound::PickItem]);
    // Too slow: no double click.
    let mut h = hud();
    let mut b = Mock::default();
    h.update(&at(x, y), &m, &mut b);
    h.update(&press(x, y), &m, &mut b);
    h.update(&release(x, y), &m, &mut b);
    let mut wait = at(x, y);
    wait.dt = 0.5;
    h.update(&wait, &m, &mut b);
    h.update(&press(x, y), &m, &mut b);
    h.update(&release(x, y), &m, &mut b);
    assert!(b.calls.is_empty());
}

#[test]
fn drop_quick_action_is_silent() {
    let mut h = hud();
    let m = model();
    let mut b = Mock {
        choice: Some(QuickUse::Drop),
        ..Mock::default()
    };
    let (x, y) = slot_centre(8);
    h.update(&at(x, y), &m, &mut b);
    h.update(&press(x, y), &m, &mut b);
    h.update(&release(x, y), &m, &mut b);
    h.update(&press(x, y), &m, &mut b);
    let out = h.update(&release(x, y), &m, &mut b);
    assert_eq!(b.calls.len(), 1);
    assert!(out.sounds.is_empty());
}

#[test]
fn number_keys_use_the_general_slots() {
    let mut h = hud();
    let m = model();
    let mut b = Mock::default();
    let mut input = at(900.0, 400.0);
    input.hotkeys[1] = true;
    let out = h.update(&input, &m, &mut b);
    let rounds: Vec<ItemId> = ROUNDS.collect();
    assert_eq!(b.calls, vec![Call::Quick(ME, rounds, QuickKind::Hotkey)]);
    assert!(!out.mouse_on_inventory);
    // Key 3 (slot 10) is empty: nothing.
    let mut b = Mock::default();
    let mut input = at(900.0, 400.0);
    input.hotkeys[2] = true;
    h.update(&input, &m, &mut b);
    assert!(b.calls.is_empty());
}

#[test]
fn equip_button_click() {
    let mut h = hud();
    let m = model();
    let mut b = Mock::default();
    let (x, _) = slot_centre(8);
    // The wrench's button (Any, RightHand, LeftHand: 3 combinations).
    let s = SlotRef { inv: OWN, slot: 8 };
    h.update(&at(x, 990.0), &m, &mut b);
    assert_eq!(h.equip_rect(s), Some(Rect::new(724, 984, 54, 12)));
    h.update(&press(x, 990.0), &m, &mut b);
    h.update(&release(x, 990.0), &m, &mut b);
    assert_eq!(
        b.calls,
        vec![Call::Quick(ME, vec![WRENCH], QuickKind::EquipButton)]
    );
    // The rounds (Any only) have no button: a click there does nothing.
    let (rx, _) = slot_centre(9);
    let mut b = Mock::default();
    h.update(&press(rx, 990.0), &m, &mut b);
    h.update(&release(rx, 990.0), &m, &mut b);
    assert!(b.calls.is_empty());
}

#[test]
fn toolbelt_popup_opens_and_closes() {
    let mut h = hud();
    let m = model();
    let mut b = Mock::default();
    let (x, y) = slot_centre(7);
    h.update(&at(x, y), &m, &mut b);
    assert_eq!(h.open_subs().len(), 1);
    // Fully open after ≥ 0.125 s at 8/s; scenario B rects.
    for _ in 0..20 {
        h.update(&at(x, y), &m, &mut b);
    }
    let sub0 = SlotRef {
        inv: BELT_INV,
        slot: 0,
    };
    assert_eq!(h.slot_rect(sub0), Some(Rect::new(1371, 901, 54, 55)));
    // Hovering a pop-up slot keeps it open and selects the sub slot.
    let out = h.update(&at(1371.0 + 27.0, 901.0 + 27.0), &m, &mut b);
    assert!(out.mouse_on_inventory);
    assert_eq!(h.selected_slot(), Some(sub0));
    // Leaving: stays for 0.5 s, removed after 0.75 s.
    let mut away = at(300.0, 300.0);
    away.dt = 0.4;
    h.update(&away, &m, &mut b);
    assert_eq!(h.open_subs().len(), 1);
    h.update(&away, &m, &mut b);
    assert!(h.open_subs().is_empty());
}

#[test]
fn hotkey_indices_and_visibility() {
    let m = model();
    let own = m.own.as_ref().unwrap();
    let hidden = hidden_slots(own, None);
    // Empty hands and health-interface slots are hidden.
    assert!(hidden[5] && hidden[6] && hidden[18]);
    assert!(!hidden[0] && !hidden[8]);
    // A tool held from a general slot shows only there (§2.10 rule 5),
    // a two-handed item only in the left hand slot (rule 4).
    let mut c = own.clone();
    c.slots[6] = vec![WRENCH];
    c.slots[5] = vec![BELT];
    c.slots[6] = vec![BELT];
    let hidden = hidden_slots(&c, None);
    assert!(hidden[6] && !hidden[5]);
    c.slots[5] = Vec::new();
    c.slots[6] = vec![WRENCH];
    let hidden = hidden_slots(&c, None);
    assert!(hidden[6], "wrench is in slot 8 too");
    // Keys: the ten general slots in order.
    let mut h = hud();
    let mut b = Mock::default();
    h.update(&at(0.0, 0.0), &m, &mut b);
    let view = h.own.as_ref().unwrap();
    let keys: Vec<usize> = (8..18).filter_map(|i| view.keys[i]).collect();
    assert_eq!(keys, (0..10).collect::<Vec<_>>());
    assert!(view.keys[0].is_none());
}

#[test]
fn tooltip_lines() {
    struct T;
    impl HudTexts for T {
        fn text(&self, tag: &str) -> Option<String> {
            Some(match tag {
                "inputtype.takeonefrominventoryslot" => "One".into(),
                "inputtype.takehalffrominventoryslot" => "Half".into(),
                "itemmsg.morreoptionsavailable" => "More".into(),
                "itemmsgcontextualorders" => "[command] Orders".into(),
                "slottype.Head" => "Head".into(),
                _ => return None,
            })
        }
    }
    let mut m = model();
    m.take_keys = ["LeftControl".into(), "LeftShift".into()];
    m.command_key = "Mouse3".into();
    let rounds: Vec<&HudItem> = ROUNDS.map(|r| &m.items[&r]).collect();
    let mut damaged = m.items[&WRENCH].clone();
    damaged.condition = 50.0;
    damaged.description = "Desc".into();
    let tip = tooltip::item_tooltip(&damaged, &[&damaged], &m, &T, false, &|_| Color::WHITE);
    assert!(tip.contains("wrench") && tip.contains(" (50 %)") && tip.contains("\nDesc"));
    assert!(tip.ends_with("More\u{2016}end\u{2016}"));
    let tip = tooltip::item_tooltip(rounds[0], &rounds, &m, &T, true, &|_| Color::WHITE);
    assert!(tip.contains("[LeftControl] One\n[LeftShift] Half"));
    assert!(tip.contains("Mouse3 Orders"));
    // An empty Head slot names its type.
    let mut h = hud();
    let mut b = Mock::default();
    h.update(&at(0.0, 0.0), &m, &mut b);
    let tip = h.slot_tooltip(&m, &T, SlotRef { inv: OWN, slot: 2 });
    assert!(tip.contains("Head"));
}

#[test]
fn tooltip_equipment_lines() {
    struct T;
    impl HudTexts for T {
        fn text(&self, _tag: &str) -> Option<String> {
            None
        }
    }
    let m = model();
    let line = |number: &str, label: &str| EquipmentLine {
        number: number.into(),
        label: label.into(),
    };
    let mut suit = m.items[&WRENCH].clone();
    suit.name = "Suit".into();
    suit.description = "Desc".into();
    suit.equipment = vec![line("-10%", "Cuts"), line("+5", "Piloting")];
    suit.contents = vec![("Tank".into(), 2)];
    let tip = tooltip::item_tooltip(&suit, &[&suit], &m, &T, false, &|_| Color::WHITE);
    // §9.4.4–§9.4.5: after the description, no blank line, before the
    // contents; the colour covers exactly the number and `%`.
    let green = |n: &str| format!("\u{2016}color:gui.Green\u{2016}{n}\u{2016}end\u{2016}");
    let expected = format!(
        "\nDesc\n  {} Cuts\n  {} Piloting\n    Tank x2",
        green("-10%"),
        green("+5")
    );
    assert!(tip.contains(&expected), "{tip}");
    // A blank description: the first line follows the name directly.
    suit.description = " ".into();
    suit.contents.clear();
    let tip = tooltip::item_tooltip(&suit, &[&suit], &m, &T, false, &|_| Color::WHITE);
    let expected = format!(
        "Suit\u{2016}end\u{2016}\n   {} Cuts\n  {} Piloting",
        green("-10%"),
        green("+5")
    );
    assert!(tip.contains(&expected), "{tip}");
    suit.description.clear();
    let tip = tooltip::item_tooltip(&suit, &[&suit], &m, &T, false, &|_| Color::WHITE);
    let expected = format!("Suit\u{2016}end\u{2016}\n  {} Cuts\n", green("-10%"));
    assert!(tip.contains(&expected), "{tip}");
}

/// §9.3 step 9: the skills an item asks for, coloured by the character's.
#[test]
fn tooltips_name_the_skills_an_item_asks_for() {
    struct T;
    impl HudTexts for T {
        fn text(&self, tag: &str) -> Option<String> {
            (tag == "requiredrepairskills").then(|| "Required skills:".into())
        }
    }
    let m = model();
    let mut gun = m.items[&WRENCH].clone();
    gun.skill_hints = vec![
        ("Weapons".into(), 50.0, 50),
        ("Medical".into(), 50.0, 30),
        ("Helm".into(), 50.0, 24),
    ];
    let tip = tooltip::item_tooltip(&gun, &[&gun], &m, &T, false, &|_| Color::WHITE);
    let own =
        |color: &str, n: i32| format!("(\u{2016}color:gui.{color}\u{2016}{n}\u{2016}end\u{2016})");
    let expected = format!(
        "\n\n\u{2016}color:gui.Orange\u{2016}Required skills:\u{2016}end\u{2016}\
         \nWeapons 50 {}\nMedical 50 {}\nHelm 50 {}",
        own("Green", 50),
        own("Yellow", 30),
        own("Red", 24)
    );
    assert!(tip.ends_with(&expected), "{tip}");
}

/// §5.6: a click on the icon of an order takes it back, and picks nothing
/// up.
#[test]
fn a_mark_is_taken_back_by_a_click() {
    let mut m = model();
    m.items.get_mut(&WRENCH).unwrap().mark = Some(ItemMark::Ignored);
    let mut h = hud();
    let mut b = Mock::default();
    h.update(&at(0.0, 0.0), &m, &mut b);
    let slot = m.own.as_ref().unwrap().slots.iter();
    let k = slot.clone().position(|s| s.contains(&WRENCH)).unwrap();
    let r = h.slot_rect(SlotRef { inv: OWN, slot: k }).unwrap();
    let ([x, y], size) = h.order_mark(r);
    assert!(size > 20.0 && r.contains([x - 1.0, y]));
    h.update(&at(x - 1.0, y), &m, &mut b);
    h.update(&press(x - 1.0, y), &m, &mut b);
    assert!(h.dragged().is_empty(), "not picked up");
    let click = HudInput {
        primary_clicked: true,
        ..at(x - 1.0, y)
    };
    let out = h.update(&click, &m, &mut b);
    assert_eq!(out.order, Some((WRENCH, "unignorethis")));
    // Elsewhere in the slot the item is picked up as ever.
    let c = r.center();
    let at_centre = [c[0] as f32, c[1] as f32];
    h.update(&at(at_centre[0], at_centre[1]), &m, &mut b);
    h.update(&press(at_centre[0], at_centre[1]), &m, &mut b);
    assert_eq!(h.dragged(), [WRENCH]);
}

struct Keys;

impl HudTexts for Keys {
    fn text(&self, tag: &str) -> Option<String> {
        Some(format!("<{tag}>"))
    }
}

/// The slots of the prosthesis panel (§2.8, §2.10): shown only while the
/// panel is on, under their limbs, the head's from the top left; they take
/// drops like other slots, and an install sound stands for the pick sound.
#[test]
fn the_prosthesis_panel_shows_slots_under_the_limbs() {
    const HAND: usize = 19;
    const HEAD: usize = 18;
    let mut m = model();
    let mut h = hud();
    let mut b = Mock::default();
    h.update(&at(0.0, 0.0), &m, &mut b);
    m.health_window_open = true;
    m.health_panel = Some(HealthPanel {
        owner: ME,
        area: Rect::new(1550, 280, 340, 365),
        limbs: vec![(slot::RIGHT_HAND_PROSTHETIC, Rect::new(1700, 400, 40, 60))],
        overlay: None,
    });
    let own = m.own.as_mut().unwrap();
    own.intact_limbs = slot::LEFT_LEG_PROSTHETIC;
    let hidden = hidden_slots(own, m.health_panel.as_ref());
    assert!((HEAD..HEAD + 5).all(|k| !hidden[k]));
    // Nothing is taken off a corpse that it does not wear.
    let mut corpse = own.clone();
    corpse.dead = true;
    assert!(hidden_slots(&corpse, m.health_panel.as_ref())[HEAD]);
    h.update(&at(0.0, 0.0), &m, &mut b);
    let slot_at = |h: &InventoryHud, k: usize| h.slot_rect(SlotRef { inv: OWN, slot: k }).unwrap();
    // 54 × 55: centred below the limb area, a slot and a half above its
    // bottom.
    assert_eq!(slot_at(&h, HAND), Rect::new(1693, 377, 54, 55));
    assert_eq!(slot_at(&h, HEAD), Rect::new(1550, 280, 54, 55));
    // Without a limb: below the head's.
    assert_eq!(slot_at(&h, HAND + 1), Rect::new(1550, 340, 54, 55));
    // The tooltips tell whether the limb is in the way.
    let tip = |h: &InventoryHud, k| h.slot_tooltip(&m, &Keys, SlotRef { inv: OWN, slot: k });
    assert!(tip(&h, HAND).ends_with("<slottype.prosthetic.tooltip>"));
    assert!(tip(&h, 22).ends_with("<slottype.prosthetic.limbintact>"));
    assert!(!tip(&h, HEAD).contains("prosthetic."));
    // Dragging the wrench there.
    let from = slot_at(&h, 8).center();
    h.update(&press(from[0] as f32, from[1] as f32), &m, &mut b);
    assert_eq!(h.dragged(), [WRENCH]);
    let to = slot_at(&h, HAND).center();
    let mut held = at(to[0] as f32, to[1] as f32);
    held.primary_held = true;
    h.update(&held, &m, &mut b);
    b.installs = true;
    let out = h.update(&at(to[0] as f32, to[1] as f32), &m, &mut b);
    assert_eq!(b.calls, [Call::DropOnSlot(vec![WRENCH], OWN, HAND)]);
    assert!(out.sounds.is_empty(), "{:?}", out.sounds);
    // The panel goes: so do the slots.
    m.health_panel = None;
    h.update(&at(to[0] as f32, to[1] as f32), &m, &mut b);
    assert!(!h.mouse_on_inventory());
}

/// The equip button of a prosthesis asks for the health window (§8.6).
#[test]
fn a_prosthesis_opens_the_panel() {
    let m = model();
    let mut h = hud();
    let mut b = Mock {
        choice: Some(QuickUse::OpenProstheticInterface),
        ..Mock::default()
    };
    h.update(&at(0.0, 0.0), &m, &mut b);
    let r = h.equip_rect(SlotRef { inv: OWN, slot: 8 }).unwrap();
    let [x, y] = r.center();
    let mut click = at(x as f32, y as f32);
    click.primary_clicked = true;
    let out = h.update(&click, &m, &mut b);
    assert!(out.open_prosthetics);
    assert_eq!(out.sounds, [UiSound::PickItemFail], "as in the original");
}
