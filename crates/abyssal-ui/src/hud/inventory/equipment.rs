// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The equipment lines a worn item adds to its tooltip: damage protection
//! per affliction entry and skill bonuses.
//! Rules: `docs/specs/inventory-hud.md` §9.4.1–§9.4.4, §14 quirks 16–19.

use abyssal_content::prefabs::wearable::WearableDef;
use abyssal_content::status_effects::nearly_equal;

use super::model::HudTexts;

/// One equipment line: the number text (drawn in `Green`) and the label
/// (drawn in the tooltip's text colour).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquipmentLine {
    /// `-10%`, `+50%`, `+5`, …
    pub number: String,
    /// The affliction or skill name.
    pub label: String,
}

/// Rounds an f32 to the nearest integer with ties to even, widened to f64
/// first (§9.4.2 step 3, §9.4.3 step 1). NaN gives 0.
fn round_even(v: f32) -> i64 {
    // `as` saturates and maps NaN to 0.
    f64::from(v).round_ties_even() as i64
}

/// The protection value of a damage modifier (§9.4.2 steps 1 and 3): `None`
/// when the modifier is skipped (damage × probability multiplier nearly 1)
/// or the rounded value is 0. Positive = protection.
pub fn damage_value(damage: f32, probability: f32) -> Option<i64> {
    // Matches original behaviour: the skip test uses the product, the value
    // the minimum (quirk 16).
    if nearly_equal(damage * probability, 1.0) {
        return None;
    }
    let v = round_even((1.0 - damage.min(probability)) * 100.0);
    (v != 0).then_some(v)
}

/// The number text of a damage line (§9.4.2 step 4): protection is shown
/// negative, extra damage positive, always with `%`.
pub fn damage_number(v: i64) -> String {
    if v > 0 {
        format!("-{v}%")
    } else {
        format!("+{}%", v.unsigned_abs())
    }
}

/// The rounded skill bonus (§9.4.3 step 1); `None` when it rounds to 0.
pub fn skill_value(sum: f32) -> Option<i64> {
    let v = round_even(sum);
    (v != 0).then_some(v)
}

/// The number text of a skill line (§9.4.3 step 2): signed, no `%`.
pub fn skill_number(v: i64) -> String {
    if v > 0 {
        format!("+{v}")
    } else {
        format!("-{}", v.unsigned_abs())
    }
}

/// The label of a damage entry (§9.4.2 step 5): the name of the affliction
/// whose identifier equals the entry (also for type entries), else
/// `afflictiontype.<entry>`, else the entry as written.
fn damage_label(
    entry: &str,
    affliction_name: &dyn Fn(&str) -> Option<String>,
    texts: &dyn HudTexts,
) -> String {
    affliction_name(entry)
        .or_else(|| texts.text(&format!("afflictiontype.{entry}")))
        .unwrap_or_else(|| entry.to_owned())
}

/// The equipment lines of an item's `Wearable` components, given in
/// component order (§9.4.4): per component its damage lines, then its skill
/// lines. Only the first `Wearable` lists damage lines, unless it has no
/// damage modifiers at all (quirk 17); every `Wearable` lists its skill
/// lines. `affliction_name` gives the display name of the affliction prefab
/// with an identifier (ignoring case), if one exists.
pub fn wearable_lines(
    wearables: &[WearableDef],
    affliction_name: &dyn Fn(&str) -> Option<String>,
    texts: &dyn HudTexts,
) -> Vec<EquipmentLine> {
    let first_has_damage = wearables
        .first()
        .is_some_and(|w| !w.damage_modifiers.is_empty());
    let mut out = Vec::new();
    for (i, w) in wearables.iter().enumerate() {
        if i == 0 || !first_has_damage {
            for m in &w.damage_modifiers {
                let Some(v) = damage_value(m.damage_multiplier, m.probability_multiplier) else {
                    continue;
                };
                // Identifier entries first, then type entries (step 2).
                for entry in m.written_identifiers.iter().chain(&m.written_types) {
                    out.push(EquipmentLine {
                        number: damage_number(v),
                        label: damage_label(entry, affliction_name, texts),
                    });
                }
            }
        }
        for (id, sum) in &w.skill_modifiers {
            let Some(v) = skill_value(*sum) else {
                continue;
            };
            out.push(EquipmentLine {
                number: skill_number(v),
                label: texts
                    .text(&format!("SkillName.{id}"))
                    .unwrap_or_else(|| id.clone()),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::prefabs::sprite::TextureContext;
    use abyssal_content::prefabs::wearable::parse_wearable;
    use abyssal_xml::Document;

    struct T;
    impl HudTexts for T {
        fn text(&self, tag: &str) -> Option<String> {
            Some(
                match tag.to_ascii_lowercase().as_str() {
                    "afflictiontype.kinetic" => "Kinetic damage",
                    "skillname.piloting" => "Piloting",
                    "skillname.repairs" => "Repairs",
                    _ => return None,
                }
                .to_owned(),
            )
        }
    }

    fn afflictions(id: &str) -> Option<String> {
        Some(
            match id.to_ascii_lowercase().as_str() {
                "scorch" => "Scorching",
                "bruise" => "Bruising",
                "cut" => "Cuts",
                _ => return None,
            }
            .to_owned(),
        )
    }

    fn wearable(xml: &str, component: usize) -> WearableDef {
        let doc = Document::parse(xml).expect("fixture parses");
        let resolve = |_: &str| None;
        let ctx = TextureContext {
            folder: "",
            resolve: &resolve,
        };
        parse_wearable(&doc.root, component, ctx)
    }

    fn lines(ws: &[WearableDef]) -> Vec<(String, String)> {
        wearable_lines(ws, &afflictions, &T)
            .into_iter()
            .map(|l| (l.number, l.label))
            .collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    #[test]
    fn skip_by_product_value_from_minimum() {
        // d 0.5 / p 2 and d 2 / p 0.5: the product is 1, skipped.
        assert_eq!(damage_value(0.5, 2.0), None);
        assert_eq!(damage_value(2.0, 0.5), None);
        assert_eq!(damage_value(1.0, 1.0), None);
        // d 1 / p 0.5: shown from the minimum.
        assert_eq!(damage_value(1.0, 0.5), Some(50));
        assert_eq!(damage_value(0.25, 0.5), Some(75));
        assert_eq!(damage_value(0.5, 0.25), Some(75));
    }

    #[test]
    fn rounding_and_number_text() {
        // 1 − 0.9 in f32 × 100 = 10.000002 → 10.
        assert_eq!(damage_value(0.9, 1.0), Some(10));
        // Ties to even: 87.5 → 88, 12.5 → 12.
        assert_eq!(damage_value(0.125, 1.0), Some(88));
        assert_eq!(damage_value(0.875, 1.0), Some(12));
        // 0.4 rounds to 0: dropped.
        assert_eq!(damage_value(0.996, 1.0), None);
        // An increase needs both multipliers above 1: with the default
        // probability multiplier the minimum is 1 and the line is dropped.
        assert_eq!(damage_value(1.5, 1.0), None);
        assert_eq!(damage_number(damage_value(1.5, 1.5).unwrap()), "+50%");
        assert_eq!(damage_number(damage_value(0.0, 1.0).unwrap()), "-100%");
        assert_eq!(damage_number(damage_value(-10.0, 1.0).unwrap()), "-1100%");
        assert_eq!(skill_value(0.4), None);
        assert_eq!(skill_value(2.5), Some(2));
        assert_eq!(skill_value(3.5), Some(4));
        assert_eq!(skill_number(10), "+10");
        assert_eq!(skill_number(-3), "-3");
    }

    #[test]
    fn entries_labels_and_order() {
        let w = wearable(
            r#"<Wearable>
                 <skillmodifier skillidentifier="Piloting" skillvalue="5"/>
                 <damagemodifier afflictiontypes="scorch, kinetic" afflictionidentifiers=" Cut ,bruise,cut,"
                   damagemultiplier="0.75"/>
                 <damagemodifier damagemultiplier="0.5"/>
                 <damagemodifier afflictionidentifiers="Mystery" damagemultiplier="1.5"
                   probabilitymultiplier="2"/>
                 <skillmodifier skillidentifier="repairs" skillvalue="-2"/>
                 <skillmodifier skillidentifier="PILOTING" skillvalue="2"/>
                 <skillmodifier skillidentifier="Unknown" skillvalue="1"/>
                 <skillmodifier skillidentifier="nothing" skillvalue="0.4"/>
               </Wearable>"#,
            0,
        );
        assert_eq!(
            lines(&[w]),
            pairs(&[
                // Identifier entries (trimmed, duplicates kept), then types;
                // a type entry takes the affliction with that identifier.
                ("-25%", "Cuts"),
                ("-25%", "Bruising"),
                ("-25%", "Cuts"),
                ("-25%", "Scorching"),
                ("-25%", "Kinetic damage"),
                // Empty lists: no line. Unknown entry: as written.
                ("+50%", "Mystery"),
                // Skills after damage, summed per identifier with the first
                // casing; 0 dropped; label falls back to the identifier.
                ("+7", "Piloting"),
                ("-2", "Repairs"),
                ("+1", "Unknown"),
            ])
        );
    }

    #[test]
    fn first_wearable_rule() {
        let a = wearable(
            r#"<Wearable><damagemodifier afflictionidentifiers="cut" damagemultiplier="0.5"/>
               <skillmodifier skillidentifier="piloting" skillvalue="1"/></Wearable>"#,
            1,
        );
        let b = wearable(
            r#"<Wearable><damagemodifier afflictionidentifiers="bruise" damagemultiplier="0.5"/>
               <skillmodifier skillidentifier="repairs" skillvalue="2"/></Wearable>"#,
            3,
        );
        let plain = wearable(
            r#"<Wearable><StatValue stattype="walkingspeed" value="0.1"/></Wearable>"#,
            0,
        );
        // The first has modifiers: the second's damage lines are hidden, its
        // skill lines are still listed.
        assert_eq!(
            lines(&[a.clone(), b.clone()]),
            pairs(&[("-50%", "Cuts"), ("+1", "Piloting"), ("+2", "Repairs")])
        );
        // The first has none: the second's damage lines are shown.
        assert_eq!(
            lines(&[plain.clone(), b]),
            pairs(&[("-50%", "Bruising"), ("+2", "Repairs")])
        );
        assert!(lines(&[plain]).is_empty());
    }
}
