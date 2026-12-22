// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Husk appendages: extra limbs a husk species' file describes and where
//! they go on a body.
//!
//! Rules: `docs/specs/afflictions.md` §7.2.1.

use abyssal_core::collections::HashMap;

use abyssal_xml::{Element, values};

use super::ragdoll::{JointParams, LimbParams, LimbType};
use crate::afflictions::AttachLimb;

/// One `<huskappendage>` of a husk species with the contents of its file.
#[derive(Debug, Clone, PartialEq)]
pub struct HuskAppendage {
    /// The husk affliction it belongs to.
    pub affliction: String,
    /// Not on a husk by nature, only by the affliction.
    pub only_from_afflictions: bool,
    /// Limbs with the ids of the file.
    pub limbs: Vec<LimbParams>,
    /// Joints in file order.
    pub joints: Vec<JointParams>,
}

/// An appendage fitted to a body: ids are the ones it gets there.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FittedAppendage {
    /// The new limbs in the order they are appended, each with the limb of
    /// the body it starts at.
    pub limbs: Vec<(LimbParams, usize)>,
    /// Joints between limbs of the grown body.
    pub joints: Vec<JointParams>,
}

impl HuskAppendage {
    /// The attributes of the element: affliction, file, only by affliction.
    pub(super) fn reference(el: &Element) -> (String, Option<String>, bool) {
        let text = |name: &str| el.attr(name).map(|v| v.trim().to_owned());
        (
            text("affliction").unwrap_or_default(),
            text("path").filter(|p| !p.is_empty()),
            el.attr("onlyfromafflictions")
                .and_then(|v| values::parse_bool(v).ok())
                .unwrap_or(false),
        )
    }

    /// Reads the file's root.
    pub(super) fn read(
        affliction: String,
        only_from_afflictions: bool,
        root: &Element,
        errors: &mut Vec<String>,
    ) -> Self {
        let of = |name: &'static str| root.children.iter().filter(move |c| c.is(name));
        Self {
            affliction,
            only_from_afflictions,
            limbs: of("limb")
                .enumerate()
                .map(|(i, l)| LimbParams::read(l, i, errors))
                .collect(),
            joints: of("joint")
                .enumerate()
                .map(|(i, j)| JointParams::read(j, i, errors))
                .collect(),
        }
    }

    /// Fits the appendage to a body with `host` limbs (indexed by limb);
    /// `severed` limbs hold nothing.
    pub fn fit(
        &self,
        host: &[LimbParams],
        attach: Option<&AttachLimb>,
        severed: &dyn Fn(usize) -> bool,
    ) -> FittedAppendage {
        let mut out = FittedAppendage::default();
        // Ids of the file → limbs of the grown body.
        let mut grown: HashMap<i32, usize> = HashMap::default();
        let find =
            |f: &dyn Fn(&LimbParams) -> bool| (0..host.len()).find(|&i| !severed(i) && f(&host[i]));
        let wanted = attach.and_then(|a| {
            if a.id > -1 {
                find(&|l| l.id == a.id)
            } else if !a.name.is_empty() {
                find(&|l| l.name == a.name)
            } else if a.limb_type != LimbType::None {
                find(&|l| l.limb_type == a.limb_type)
            } else {
                None
            }
        });
        for j in &self.joints {
            let Some(limb) = self.limbs.iter().find(|l| l.id == j.limb2) else {
                continue;
            };
            let holder = wanted
                .or_else(|| grown.get(&j.limb1).copied())
                .or_else(|| find(&|l| l.id == j.limb1));
            let Some(holder) = holder else {
                continue;
            };
            let index = *grown.entry(limb.id).or_insert_with(|| {
                let index = host.len() + out.limbs.len();
                let mut limb = limb.clone();
                limb.id = index as i32;
                // A limb held by a new limb starts where that one starts.
                let at = if holder < host.len() {
                    holder
                } else {
                    out.limbs[holder - host.len()].1
                };
                out.limbs.push((limb, at));
                index
            });
            let mut joint = j.clone();
            joint.limb1 = holder as i32;
            joint.limb2 = index as i32;
            out.joints.push(joint);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use abyssal_xml::Document;

    use super::*;

    fn appendage() -> HuskAppendage {
        let doc = Document::parse(
            r#"<huskappendage>
                <limb id="15" radius="5"/><limb id="16" radius="5"/><limb id="17" radius="5"/>
                <joint limb1="1" limb2="15"/>
                <joint limb1="15" limb2="16"/>
                <joint limb1="9" limb2="17"/>
                <joint limb1="1" limb2="40"/>
            </huskappendage>"#,
        )
        .unwrap();
        HuskAppendage::read("husk".to_owned(), false, &doc.root, &mut Vec::new())
    }

    fn body(n: i32) -> Vec<LimbParams> {
        (0..n)
            .map(|i| {
                let doc = Document::parse(&format!(
                    r#"<limb id="{i}" name="limb {i}" type="{}" radius="5"/>"#,
                    if i == 1 { "Head" } else { "Torso" }
                ))
                .unwrap();
                LimbParams::read(&doc.root, 0, &mut Vec::new())
            })
            .collect()
    }

    fn ends(f: &FittedAppendage) -> Vec<(i32, i32)> {
        f.joints.iter().map(|j| (j.limb1, j.limb2)).collect()
    }

    #[test]
    fn ids_shift_to_the_end_of_the_body() {
        let f = appendage().fit(&body(4), None, &|_| false);
        // Limb 9 does not exist on this body, limb 40 not in the file.
        assert_eq!(ends(&f), [(1, 4), (4, 5)]);
        let placed: Vec<_> = f.limbs.iter().map(|(l, at)| (l.id, *at)).collect();
        assert_eq!(placed, [(4, 1), (5, 1)]);
        assert!(
            appendage()
                .fit(&body(4), None, &|i| i == 1)
                .limbs
                .is_empty()
        );
    }

    #[test]
    fn the_affliction_can_name_the_limb() {
        let at = |id: i32, name: &str, limb_type| AttachLimb {
            id,
            name: name.to_owned(),
            limb_type,
        };
        for a in [at(2, "", LimbType::Head), at(-1, "limb 2", LimbType::Head)] {
            let f = appendage().fit(&body(3), Some(&a), &|_| false);
            // The original hangs every joint on the named limb.
            assert_eq!(ends(&f), [(2, 3), (2, 4), (2, 5)]);
        }
        let head = at(-1, "", LimbType::Head);
        let f = appendage().fit(&body(3), Some(&head), &|_| false);
        assert_eq!(f.joints[0].limb1, 1);
    }
}
