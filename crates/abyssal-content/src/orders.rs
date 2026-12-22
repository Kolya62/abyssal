// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Order prefabs and order categories from `Orders` content files.
//! Rules: docs/specs/ai-human.md §12.1, docs/specs/crew-and-orders.md §13.1.
//!
//! Display names never come from the XML: order and option names are game
//! texts (`OrderName.<id>`, `OrderOptions.<id>`); the client looks them up.

use std::sync::Arc;

use abyssal_xml::Element;
use abyssal_xml::color::parse_color_or_white;
use abyssal_xml::values;

/// An order category (`docs/specs/ai-human.md` §12.1), in UI order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OrderCategory {
    /// `Emergency`.
    Emergency,
    /// `Movement`.
    Movement,
    /// `Power`.
    Power,
    /// `Maintenance`.
    Maintenance,
    /// `Operate`.
    Operate,
}

impl OrderCategory {
    /// Every category in UI order.
    pub const ALL: [Self; 5] = [
        Self::Emergency,
        Self::Movement,
        Self::Power,
        Self::Maintenance,
        Self::Operate,
    ];

    /// Parses a category name (case-insensitive).
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(value.trim()))
    }

    /// The enum name used in text keys (`ordercategorytitle.<name>`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Emergency => "Emergency",
            Self::Movement => "Movement",
            Self::Power => "Power",
            Self::Maintenance => "Maintenance",
            Self::Operate => "Operate",
        }
    }
}

/// An order prefab (`<Order>`).
#[derive(Debug, Clone, PartialEq)]
pub struct OrderPrefab {
    /// Identifier (lower case as written).
    pub identifier: String,
    /// Category.
    pub category: Option<OrderCategory>,
    /// `targetitemtype`: component type name the target must have.
    pub target_item_type: Option<String>,
    /// `cantypebesubclass`.
    pub can_type_be_subclass: bool,
    /// `targetitems` without option-specific lists.
    pub target_items: Vec<String>,
    /// Option-specific target item lists (`;`-separated `targetitems`).
    pub option_target_items: Vec<Vec<String>>,
    /// `requireitems`.
    pub require_items: Vec<String>,
    /// Visible options.
    pub options: Vec<String>,
    /// Hidden options.
    pub hidden_options: Vec<String>,
    /// The order's own `color`.
    pub color: Option<[u8; 4]>,
    /// `fadeouttime` (s).
    pub fade_out_time: f32,
    /// `usecontroller`.
    pub use_controller: bool,
    /// `controllertags`.
    pub controller_tags: Vec<String>,
    /// `targetallcharacters` (crew-wide).
    pub target_all_characters: bool,
    /// `displayiconwhencontained`: the icon also shows on an item inside
    /// another.
    pub draw_icon_when_contained: bool,
    /// `appropriatejobs`.
    pub appropriate_jobs: Vec<String>,
    /// `preferredjobs`.
    pub preferred_jobs: Vec<String>,
    /// `appropriateskill`.
    pub appropriate_skill: Option<String>,
    /// `mustsettarget`.
    pub must_set_target: bool,
    /// `canbegeneralized`.
    pub can_be_generalized: bool,
    /// `hidden`.
    pub hidden: bool,
    /// `ignoreatoutpost`.
    pub ignore_at_outpost: bool,
    /// `mustmanuallyassign`.
    pub must_manually_assign: bool,
    /// `autodismiss`.
    pub auto_dismiss: bool,
    /// `assignmentpriority` (0–100).
    pub assignment_priority: i32,
    /// `traitormodeonly`.
    pub traitor_mode_only: bool,
    /// `coloredwhencontrollinggiver`.
    pub colored_when_controlling_giver: bool,
    /// `displaygiverintooltip`.
    pub display_giver_in_tooltip: bool,
    /// The symbol `<sprite>`.
    pub symbol: Option<Element>,
    /// `<optionsprites>`: one sprite per visible option, in order.
    pub option_sprites: Vec<Element>,
}

/// The dismissal order's identifier.
pub const DISMISSED: &str = "dismissed";

impl OrderPrefab {
    /// Is this the dismissal (`dismissed`)?
    pub fn is_dismissal(&self) -> bool {
        self.identifier.eq_ignore_ascii_case(DISMISSED)
    }

    /// A report: crew-wide and not must-set-target (§12.1).
    pub fn is_report(&self) -> bool {
        self.target_all_characters && !self.must_set_target
    }

    /// More than one visible option.
    pub fn has_options(&self) -> bool {
        self.options.len() > 1
    }

    /// The order's UI colour (own, else the category's, else white).
    pub fn color_with(&self, categories: &[OrderCategoryDef]) -> [u8; 4] {
        self.color
            .or_else(|| {
                let c = self.category?;
                categories.iter().find(|d| d.category == c).map(|d| d.color)
            })
            .unwrap_or([255; 4])
    }

    /// Is the order shown as a report button (`crew-and-orders.md` §8.1,
    /// `status-monitor.md` §9.7)?
    pub fn is_report_button(&self, traitors: bool) -> bool {
        self.is_report()
            && !self.hidden
            && self.symbol.is_some()
            && (!self.traitor_mode_only || traitors)
    }

    /// The option sprite of a visible option, if any.
    pub fn option_sprite(&self, option: &str) -> Option<&Element> {
        let i = self
            .options
            .iter()
            .position(|o| o.eq_ignore_ascii_case(option))?;
        self.option_sprites.get(i)
    }

    fn parse(el: &Element) -> Option<Self> {
        let identifier = el.attr("identifier")?.trim().to_lowercase();
        if identifier.is_empty() {
            return None;
        }
        let b = |name: &str, default: bool| {
            el.attr(name)
                .map_or(default, |v| values::parse_bool(v).unwrap_or(default))
        };
        let list = |name: &str| -> Vec<String> {
            el.attr(name)
                .map(|v| {
                    values::string_list(v)
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default()
        };
        let category = el.attr("category").and_then(OrderCategory::parse);
        let (target_items, option_target_items) = match el.attr("targetitems") {
            Some(v) if v.contains(';') => (
                Vec::new(),
                v.split(';')
                    .map(|part| {
                        part.split(',')
                            .map(|s| s.trim().to_owned())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .collect(),
            ),
            _ => (list("targetitems"), Vec::new()),
        };
        let must_set_target = b("mustsettarget", false);
        let operate_or_move = matches!(
            category,
            Some(OrderCategory::Operate | OrderCategory::Movement)
        );
        let symbol = el.children_named("sprite").next().cloned();
        let option_sprites = el
            .children_named("optionsprites")
            .next()
            .map(|o| o.children_named("sprite").cloned().collect())
            .unwrap_or_default();
        Some(Self {
            identifier,
            category,
            target_item_type: el
                .attr("targetitemtype")
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty()),
            can_type_be_subclass: b("cantypebesubclass", false),
            target_items,
            option_target_items,
            require_items: list("requireitems"),
            options: list("options"),
            hidden_options: list("hiddenoptions"),
            color: el.attr("color").map(parse_color_or_white),
            fade_out_time: el
                .attr("fadeouttime")
                .and_then(|v| values::parse_f32(v).ok())
                .unwrap_or(0.0),
            use_controller: b("usecontroller", false),
            controller_tags: list("controllertags"),
            target_all_characters: b("targetallcharacters", false),
            draw_icon_when_contained: b("displayiconwhencontained", false),
            appropriate_jobs: list("appropriatejobs"),
            preferred_jobs: list("preferredjobs"),
            appropriate_skill: el
                .attr("appropriateskill")
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty()),
            must_set_target,
            can_be_generalized: !must_set_target && b("canbegeneralized", true),
            hidden: b("hidden", false),
            ignore_at_outpost: b("ignoreatoutpost", false),
            must_manually_assign: b("mustmanuallyassign", false),
            auto_dismiss: b("autodismiss", operate_or_move),
            assignment_priority: el
                .attr("assignmentpriority")
                .and_then(|v| values::parse_i32(v).ok())
                .unwrap_or(100)
                .clamp(0, 100),
            traitor_mode_only: b("traitormodeonly", false),
            colored_when_controlling_giver: b("coloredwhencontrollinggiver", false),
            display_giver_in_tooltip: b("displaygiverintooltip", false),
            symbol,
            option_sprites,
        })
    }
}

/// An `<OrderCategory>`: icon and colour.
#[derive(Debug, Clone, PartialEq)]
pub struct OrderCategoryDef {
    /// The category.
    pub category: OrderCategory,
    /// `color`.
    pub color: [u8; 4],
    /// The icon `<sprite>`.
    pub sprite: Option<Element>,
}

/// Every order prefab and category of the enabled packages.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OrderPrefabs {
    /// Order prefabs in load order (overrides replace in place).
    pub orders: Vec<Arc<OrderPrefab>>,
    /// Category definitions.
    pub categories: Vec<OrderCategoryDef>,
}

impl OrderPrefabs {
    /// Adds the elements of one `Orders` file (packages in load order).
    /// `<Override>` children replace earlier definitions; a `<Clear>`
    /// element drops everything loaded so far.
    pub fn add_file(&mut self, root: &Element) {
        self.add_children(root, root.is("override"));
    }

    fn add_children(&mut self, parent: &Element, overriding: bool) {
        for el in &parent.children {
            if el.is("override") {
                self.add_children(el, true);
            } else if el.is("clear") {
                self.orders.clear();
                self.categories.clear();
            } else if el.is("order") {
                let Some(prefab) = OrderPrefab::parse(el) else {
                    tracing::error!("Orders: <Order> without an identifier (line {})", el.line);
                    continue;
                };
                match self
                    .orders
                    .iter_mut()
                    .find(|o| o.identifier == prefab.identifier)
                {
                    Some(existing) => {
                        if !overriding {
                            tracing::warn!(
                                "Orders: duplicate order \"{}\" replaces the earlier one",
                                prefab.identifier
                            );
                        }
                        *existing = Arc::new(prefab);
                    }
                    None => self.orders.push(Arc::new(prefab)),
                }
            } else if el.is("ordercategory") {
                let Some(category) = el.attr("category").and_then(OrderCategory::parse) else {
                    tracing::error!("Orders: unknown order category (line {})", el.line);
                    continue;
                };
                let def = OrderCategoryDef {
                    category,
                    color: el.attr("color").map_or([255; 4], parse_color_or_white),
                    sprite: el.children_named("sprite").next().cloned(),
                };
                match self.categories.iter_mut().find(|c| c.category == category) {
                    Some(existing) => *existing = def,
                    None => self.categories.push(def),
                }
            } else {
                tracing::error!(
                    "Orders: unexpected element <{}> (line {})",
                    el.name,
                    el.line
                );
            }
        }
    }

    /// An order prefab by identifier (case-insensitive).
    pub fn get(&self, identifier: &str) -> Option<&Arc<OrderPrefab>> {
        self.orders
            .iter()
            .find(|o| o.identifier.eq_ignore_ascii_case(identifier))
    }

    /// The dismissal prefab.
    pub fn dismissal(&self) -> Option<&Arc<OrderPrefab>> {
        self.get(DISMISSED)
    }

    /// A category definition.
    pub fn category(&self, category: OrderCategory) -> Option<&OrderCategoryDef> {
        self.categories.iter().find(|c| c.category == category)
    }

    /// The colour of an order (own, category, white).
    pub fn color_of(&self, prefab: &OrderPrefab) -> [u8; 4] {
        prefab.color_with(&self.categories)
    }

    /// Categories with at least one non-report order, in UI order
    /// (`crew-and-orders.md` §7.4.1).
    pub fn available_categories(&self) -> Vec<OrderCategory> {
        OrderCategory::ALL
            .into_iter()
            .filter(|c| {
                self.orders
                    .iter()
                    .any(|o| o.category == Some(*c) && !o.is_report())
            })
            .collect()
    }

    /// The report buttons sorted by identifier (§8.1).
    pub fn report_buttons(&self, traitors: bool) -> Vec<Arc<OrderPrefab>> {
        let mut out: Vec<Arc<OrderPrefab>> = self
            .orders
            .iter()
            .filter(|o| o.is_report_button(traitors))
            .cloned()
            .collect();
        out.sort_by(|a, b| a.identifier.cmp(&b.identifier));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    const FIXTURE: &str = r#"<Orders>
  <Order identifier="dismissed" mustmanuallyassign="true">
    <Sprite texture="a.png" sourcerect="0,0,8,8"/>
  </Order>
  <Order identifier="follow" category="movement" assignmentpriority="90" mustmanuallyassign="true"/>
  <Order identifier="steer" category="Operate" mustsettarget="true" targetitems="nav" options="hold,back">
    <Sprite texture="a.png" sourcerect="0,0,8,8"/>
    <OptionSprites><Sprite texture="a.png"/><Sprite texture="b.png"/></OptionSprites>
  </Order>
  <Order identifier="loaditems" category="maintenance" options="a,b" targetitems="x,y;z"/>
  <Order identifier="reportfire" targetallcharacters="true" fadeouttime="20" color="255,120,0,200">
    <Sprite texture="a.png" sourcerect="0,0,8,8"/>
  </Order>
  <Order identifier="reporthidden" targetallcharacters="true" hidden="true">
    <Sprite texture="a.png"/>
  </Order>
  <OrderCategory category="movement" color="156,125,236,250"><Sprite texture="c.png"/></OrderCategory>
  <OrderCategory category="operate" color="125,236,167,250"/>
</Orders>"#;

    fn load() -> OrderPrefabs {
        let doc = Document::parse(FIXTURE).expect("fixture");
        let mut p = OrderPrefabs::default();
        p.add_file(&doc.root);
        p
    }

    #[test]
    fn parses_orders_and_defaults() {
        let p = load();
        assert_eq!(p.orders.len(), 6);
        let follow = p.get("FOLLOW").expect("follow");
        assert_eq!(follow.category, Some(OrderCategory::Movement));
        assert_eq!(follow.assignment_priority, 90);
        assert!(
            follow.auto_dismiss,
            "movement orders auto-dismiss by default"
        );
        let steer = p.get("steer").expect("steer");
        assert!(steer.has_options());
        assert!(!steer.can_be_generalized);
        assert_eq!(steer.option_sprites.len(), 2);
        assert!(steer.option_sprite("back").is_some());
        let load_items = p.get("loaditems").expect("loaditems");
        assert!(load_items.target_items.is_empty());
        assert_eq!(load_items.option_target_items.len(), 2);
        assert!(!load_items.auto_dismiss);
        assert_eq!(p.dismissal().map(|d| d.assignment_priority), Some(100));
    }

    #[test]
    fn colours_reports_and_categories() {
        let p = load();
        let follow = p.get("follow").expect("follow");
        assert_eq!(p.color_of(follow), [156, 125, 236, 250]);
        let fire = p.get("reportfire").expect("fire");
        assert!(fire.is_report());
        assert_eq!(p.color_of(fire), [255, 120, 0, 200]);
        assert_eq!(p.color_of(p.dismissal().expect("d")), [255; 4]);
        let reports: Vec<_> = p
            .report_buttons(false)
            .iter()
            .map(|o| o.identifier.clone())
            .collect();
        assert_eq!(reports, vec!["reportfire"]);
        assert_eq!(
            p.available_categories(),
            vec![
                OrderCategory::Movement,
                OrderCategory::Maintenance,
                OrderCategory::Operate
            ]
        );
    }

    #[test]
    fn override_replaces_in_place() {
        let mut p = load();
        let doc = Document::parse(
            r#"<Override><Order identifier="follow" category="emergency"/></Override>"#,
        )
        .expect("doc");
        p.add_file(&doc.root);
        assert_eq!(p.orders.len(), 6);
        assert_eq!(p.orders[1].category, Some(OrderCategory::Emergency));
    }
}
