// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `<petbehavior>`: what makes a creature a pet.
//!
//! Rules: `docs/specs/pets.md` §1.

use abyssal_xml::{Element, values};

use super::read::Reader;

/// A closed range of hunger or happiness.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    /// Lower end.
    pub min: f32,
    /// Upper end.
    pub max: f32,
}

impl Range {
    /// `min-max`; a part that is no number keeps 0 or 100.
    fn parse(text: Option<&str>) -> Self {
        let mut parts = text.unwrap_or("").split('-');
        let number = |p: Option<&str>| p.and_then(|p| values::parse_f32(p.trim()).ok());
        let (a, b) = (parts.next(), parts.next());
        match (a, b) {
            (Some(_), Some(_)) => Self {
                min: number(a).unwrap_or(0.0),
                max: number(b).unwrap_or(100.0),
            },
            _ => Self {
                min: 0.0,
                max: 100.0,
            },
        }
    }

    /// Both ends belong to it.
    pub fn contains(self, v: f32) -> bool {
        v >= self.min && v <= self.max
    }

    /// Where in the range a value is (0–1); 0 in an empty range.
    fn place(self, v: f32) -> f32 {
        let width = self.max - self.min;
        if width == 0.0 {
            0.0
        } else {
            (v - self.min) / width
        }
    }
}

/// Something a pet eats (`<eat>`).
#[derive(Debug, Clone, PartialEq)]
pub struct PetFood {
    /// Item tag (lower-case), `dead` for corpses.
    pub tag: String,
    /// Added to the hunger.
    pub hunger: f32,
    /// Added to the happiness.
    pub happiness: f32,
    /// Priority of the target entry.
    pub priority: f32,
    /// Food in containers is left alone.
    pub ignore_contained: bool,
    /// The hunger that makes the pet want it.
    pub hunger_range: Range,
}

/// Something a pet produces (`<itemproduction>`).
#[derive(Debug, Clone, PartialEq)]
pub struct PetProduct {
    /// Items with their commonness; an empty identifier is "nothing".
    pub items: Vec<(String, f32)>,
    /// Happiness it needs.
    pub happiness: Range,
    /// Hunger it needs.
    pub hunger: Range,
    /// Base rate (1/s).
    pub rate: f32,
    /// Added at the upper end of the hunger range.
    pub hunger_rate: f32,
    /// Added at the lower end of the hunger range.
    pub inv_hunger_rate: f32,
    /// Added at the upper end of the happiness range.
    pub happiness_rate: f32,
    /// Added at the lower end of the happiness range.
    pub inv_happiness_rate: f32,
}

impl PetProduct {
    /// How fast it is made (1/s) at a hunger and happiness; `None` outside
    /// its ranges.
    pub fn speed(&self, hunger: f32, happiness: f32) -> Option<f32> {
        if !self.happiness.contains(happiness) || !self.hunger.contains(hunger) {
            return None;
        }
        let (h, g) = (self.happiness.place(happiness), self.hunger.place(hunger));
        Some(
            self.rate
                + self.happiness_rate * h
                + self.inv_happiness_rate * (1.0 - h)
                + self.hunger_rate * g
                + self.inv_hunger_rate * (1.0 - g),
        )
    }

    /// Sum of the commonness of its items.
    pub fn total(&self) -> f32 {
        self.items.iter().map(|i| i.1).sum()
    }

    /// The item of a draw `r` from 0 to [`Self::total`]: the first real one
    /// at which the running sum reaches it.
    pub fn pick(&self, r: f32, exists: impl Fn(&str) -> bool) -> Option<&str> {
        let mut sum = 0.0;
        self.items.iter().find_map(|(id, commonness)| {
            sum += commonness;
            (sum >= r && !id.is_empty() && exists(id)).then_some(id.as_str())
        })
    }
}

/// `<petbehavior>` (§1).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)] // Fields mirror the attributes of §1.
pub struct PetParams {
    pub max_happiness: f32,
    pub unhappy_threshold: f32,
    pub happy_threshold: f32,
    pub hide_status_indicators: bool,
    pub max_hunger: f32,
    pub hungry_threshold: f32,
    pub happiness_decrease_rate: f32,
    pub hunger_increase_rate: f32,
    pub play_force: f32,
    pub play_cooldown: f32,
    pub toggle_owner: bool,
    pub foods: Vec<PetFood>,
    pub products: Vec<PetProduct>,
}

impl PetParams {
    /// Reads the element.
    pub fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let mut r = Reader::new(el, "petbehavior".to_owned(), errors);
        let max_happiness = r.f32("maxhappiness", 100.0);
        let max_hunger = r.f32("maxhunger", 100.0);
        let mut out = Self {
            max_happiness,
            unhappy_threshold: r.f32("unhappythreshold", max_happiness * 0.25),
            happy_threshold: r.f32("happythreshold", max_happiness * 0.8),
            hide_status_indicators: r.bool("hidestatusindicators", false),
            max_hunger,
            hungry_threshold: r.f32("hungrythreshold", max_hunger * 0.5),
            happiness_decrease_rate: r.f32("happinessdecreaserate", 0.1),
            hunger_increase_rate: r.f32("hungerincreaserate", 0.25),
            play_force: r.f32("playforce", 15.0),
            play_cooldown: r.f32("playcooldown", 5.0),
            toggle_owner: r.bool("toggleowner", false),
            foods: Vec::new(),
            products: Vec::new(),
        };
        for c in &el.children {
            if c.is("eat") {
                let mut r = Reader::new(c, "eat".to_owned(), errors);
                out.foods.push(PetFood {
                    tag: r.string("tag", "").trim().to_lowercase(),
                    hunger: r.f32("hunger", -1.0),
                    happiness: r.f32("happiness", 1.0),
                    priority: r.f32("priority", 100.0),
                    ignore_contained: r.bool("ignorecontained", true),
                    hunger_range: Range::parse(c.attr("requiredhunger")),
                });
            } else if c.is("itemproduction") {
                let mut r = Reader::new(c, "itemproduction".to_owned(), errors);
                let mut p = PetProduct {
                    items: Vec::new(),
                    happiness: Range::parse(c.attr("requiredhappiness")),
                    hunger: Range::parse(c.attr("requiredhunger")),
                    rate: r.f32("rate", 0.016),
                    hunger_rate: r.f32("hungerrate", 0.0),
                    inv_hunger_rate: r.f32("invhungerrate", 0.0),
                    happiness_rate: r.f32("happinessrate", 0.0),
                    inv_happiness_rate: r.f32("invhappinessrate", 0.0),
                };
                for i in c.children.iter().filter(|i| i.is("item")) {
                    let mut r = Reader::new(i, "item".to_owned(), errors);
                    let id = r.string("identifier", "").trim().to_lowercase();
                    p.items.push((id, r.f32("commonness", 0.0)));
                }
                out.products.push(p);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use abyssal_xml::Document;

    use super::*;

    fn pet(xml: &str) -> PetParams {
        let doc = Document::parse(xml).unwrap();
        let mut errors = Vec::new();
        let p = PetParams::read(&doc.root, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        p
    }

    #[test]
    fn thresholds_follow_the_maxima() {
        let p = pet(r#"<petbehavior maxhappiness="40" maxhunger="80"/>"#);
        assert_eq!(
            [p.unhappy_threshold, p.happy_threshold, p.hungry_threshold],
            [10.0, 32.0, 40.0]
        );
        assert_eq!([p.play_force, p.play_cooldown], [15.0, 5.0]);
    }

    #[test]
    fn ranges_forgive_broken_parts() {
        let p = pet(
            r#"<petbehavior><eat tag="A" requiredhunger="x-60"/><eat tag="b" requiredhunger="70"/></petbehavior>"#,
        );
        let r: Vec<_> = p
            .foods
            .iter()
            .map(|f| (f.hunger_range.min, f.hunger_range.max))
            .collect();
        assert_eq!(r, [(0.0, 60.0), (0.0, 100.0)]);
        assert_eq!(p.foods[0].tag, "a");
    }

    #[test]
    fn products_speed_up_inside_their_ranges() {
        let p = pet(
            r#"<petbehavior><itemproduction rate="0.5" invhungerrate="2" happinessrate="1"
                requiredhunger="0-30" requiredhappiness="50-100">
                <item identifier="real" commonness="30"/><item commonness="70"/></itemproduction>
                <itemproduction rate="1"><item commonness="70"/><item identifier="real" commonness="30"/></itemproduction>
            </petbehavior>"#,
        );
        let a = &p.products[0];
        assert_eq!(a.speed(30.0, 50.0), Some(0.5));
        assert_eq!(a.speed(0.0, 100.0), Some(3.5));
        assert_eq!(a.speed(30.1, 50.0), None);
        assert_eq!(a.speed(0.0, 49.0), None);
        let known = |id: &str| id == "real";
        assert_eq!(a.total(), 100.0);
        assert_eq!(a.pick(30.0, known), Some("real"));
        assert_eq!(a.pick(31.0, known), None);
        // "Nothing" first passes the draw on to the next entry.
        assert_eq!(p.products[1].pick(10.0, known), Some("real"));
    }
}
