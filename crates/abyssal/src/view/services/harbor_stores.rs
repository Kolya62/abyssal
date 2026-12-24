// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The resources and goods the management window shows: the summary, who
//! makes what, and what lies in the outpost's cabinets.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §4.

use std::collections::BTreeMap;

use abyssal_content::home_harbor::generators::{Ingredient, Product, Yield};
use abyssal_ui::Color;
use abyssal_ui::hud::inventory::Icon;
use abyssal_ui::screens::harbor::{
    Behind, Good, Listed, LogLine, Making, RecipeRow, Shelf, Stores, Works,
};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_world::home_harbor::Generator;
use abyssal_world::round::RoundView;

use super::Shared;
use super::harbor::{At, amount_words, arrows, meaning_of, name_of, number};

/// Two decimals at most.
fn fine(n: f32) -> String {
    ((n * 100.0).round() / 100.0).to_string()
}

/// The picture of an item.
pub(super) fn picture(at: &At<'_>, sh: &mut Shared, item: usize) -> Option<(Icon, Color)> {
    let p = at.content.prefabs.items.get(item)?;
    let bytes = |c: [u8; 4]| Color::rgba(c[0], c[1], c[2], c[3]);
    match &p.inventory_ui.icon {
        Some(i) => Some((sh.sprite(i)?, bytes(p.inventory_ui.icon_color))),
        None => Some((sh.sprite(p.sprite.as_ref()?)?, bytes(p.sprite_color))),
    }
}

/// The picture of the first item with this name or tag.
fn picture_of(at: &At<'_>, sh: &mut Shared, name: &str) -> Option<(Icon, Color)> {
    let data = &at.content.map.home_harbor;
    let first = *data.items.named(name).first()?;
    let item = at.content.prefabs.item(data.items.identifier(first))?;
    picture(at, sh, item)
}

/// The name of an item or of a tag.
pub(super) fn item_name(at: &At<'_>, t: &dyn MenuTexts, own: &str, id: &str) -> String {
    let own = Some(own).filter(|o| !o.is_empty()).map(|o| t.game(o));
    own.or_else(|| t.game_opt(&format!("entityname.{id}")))
        .or_else(|| t.game_opt(&format!("tagname.{id}")))
        .or_else(|| {
            let item = at.content.prefabs.item(id)?;
            Some(at.content.prefabs.items.get(item)?.name.clone())
        })
        .unwrap_or_else(|| id.to_owned())
}

/// A yield in words: one number, or a range when it depends on a skill.
fn range(t: &dyn MenuTexts, y: Yield, times: f32, show: fn(f32) -> String) -> String {
    match y.by_skill {
        Some([low, high]) => t
            .game("rangeformat")
            .replace("[min]", &show(low * times))
            .replace("[max]", &show(high * times)),
        None => show(y.flat * times),
    }
}

/// Everything of the tab for the outpost the player is at.
pub(super) fn stores(at: &At<'_>, view: &RoundView<'_>, sh: &mut Shared) -> Stores {
    let map = &at.content.map;
    let mut out = Stores::default();
    for s in at.o.listed(at.map, map, at.index) {
        let r = s.resource;
        let icon = r.icon.as_ref();
        let icon = icon.and_then(|el| sh.icon(&format!("resource {}", r.identifier), el));
        let t = &sh.texts;
        out.list.push(Listed {
            id: s.tracked.identifier.clone(),
            icon,
            name: name_of(t, r),
            amount: amount_words(t, r, s.amount),
            change: arrows(s.last),
            tooltip: meaning_of(t, r),
        });
        out.behind.push(behind(at, view, sh, &s.tracked.identifier));
    }
    out.shelves = shelves(at, view, sh);
    out
}

fn behind(at: &At<'_>, view: &RoundView<'_>, sh: &mut Shared, id: &str) -> Behind {
    let map = &at.content.map;
    let parts = at.o.parts_of(map, id);
    let is_part = |r: &str| parts.iter().any(|p| p.eq_ignore_ascii_case(r));
    let shown = |p: &Product| {
        // Items of its own, or a resource somebody can see.
        let resource = { map.home_harbor.resources.iter() }
            .find(|r| r.identifier.eq_ignore_ascii_case(&p.resource));
        !p.items.is_empty()
            || resource.is_some_and(|r| r.shown || !at.o.is_hidden(map, &r.identifier))
    };
    let makes_it = |g: &&Generator| {
        let cooks = g
            .def
            .recipes
            .iter()
            .any(|r| is_part(&r.from) || is_part(&r.to));
        cooks || g.def.products.iter().any(|p| is_part(&p.resource))
    };
    let (mut stations, mut others) = (Vec::new(), Vec::new());
    for g in at.o.generators.iter().filter(makes_it) {
        if g.is_station() {
            stations.push(works(at, view, sh, g));
        } else if g.active && g.def.products.iter().any(shown) {
            others.push(works(at, view, sh, g));
        }
    }
    let told = at.o.told_as(map, id).unwrap_or_else(|| id.to_owned());
    let mut log = Vec::new();
    if let Some(stock) = &at.o.stock {
        for (step, lines) in stock.log.steps() {
            let ago = at.map.world_step_count - step;
            let ago = sh
                .texts
                .game("timestepago")
                .replace("[amount]", &ago.to_string());
            let about = lines.iter().rev();
            let about =
                about.filter(|e| is_part(&e.resource) || e.resource.eq_ignore_ascii_case(&told));
            log.extend(about.map(|e| LogLine {
                text: at.line(&sh.texts, e),
                ago: ago.clone(),
            }));
        }
    }
    let key = if id.eq_ignore_ascii_case("happiness") {
        "outpostbuilderui.history.happiness"
    } else {
        "outpostbuilderui.history"
    };
    Behind {
        id: id.to_owned(),
        stations,
        others,
        history: sh.texts.game(key),
        log,
    }
}

/// A workstation or a device.
fn works(at: &At<'_>, view: &RoundView<'_>, sh: &mut Shared, g: &Generator) -> Works {
    let map = &at.content.map;
    let item = at.content.prefabs.item(g.item());
    let icon = item.and_then(|i| picture(at, sh, i));
    let people: Vec<String> = { view.campaign.dwellers.iter() }
        .filter(|d| g.id != 0 && view.sim.workplace(d.character).is_some_and(|w| w.1 == g.id))
        .filter_map(|d| Some(view.sim.character_info(d.character)?.name.clone()))
        .collect();
    let limit = (g.def.most >= 0.0).then(|| {
        let one = (g.def.most - 1.0).abs() < 0.001;
        let key = if one { "singular" } else { "plural" };
        let text = sh
            .texts
            .game(&format!("outpostbuilderui.workstationcapped.{key}"));
        text.replace("[amount]", &fine(g.def.most))
    });
    let mut makes = Vec::new();
    for p in &g.def.products {
        let biome = at.map.locations[at.index].biome.as_deref().unwrap_or("");
        let here = |b: &String| b.eq_ignore_ascii_case(biome);
        if p.biomes.is_empty() || p.biomes.iter().any(here) {
            product(at, sh, g, p, &mut makes);
        }
    }
    let mut recipes = Vec::new();
    for r in &g.def.recipes {
        let to = if r.to.is_empty() { &r.from } else { &r.to };
        let ratio = |id: &str| at.o.items_per_unit(map, id).unwrap_or(1.0);
        let (from, to) = (ratio(&r.from), ratio(to));
        let t = &sh.texts;
        let list = |all: &[Ingredient], times: f32, bright: bool| -> String {
            let one = |i: &Ingredient| {
                let mut name = item_name(at, t, &i.name, &i.item);
                if bright {
                    name = format!("‖color:gui.orange‖{name}‖end‖");
                }
                t.game("outpostbuilderui.inputcraftinglayout")
                    .replace("[amount]", &range(t, i.amount, times, number))
                    .replace("[item]", &name)
            };
            all.iter().map(one).collect::<Vec<_>>().join(", ")
        };
        let on = g.is_on(r);
        let mut tooltip = t
            .game("outpostbuilderui.converteditemtooltip")
            .replace("[input]", &list(&r.uses, from, true))
            .replace("[output]", &list(&r.makes, to, true));
        if !on {
            let off = t.game("outpostbuilderui.converteditemdisable");
            tooltip += &format!("\n\n‖color:gui.red‖{off}‖end‖");
        }
        let owned = at.o.uses_left(map, g, r).to_string();
        let owned = t.game("campaignstore.owned").replace("[amount]", &owned);
        let (input, output) = (list(&r.uses, from, false), list(&r.makes, to, false));
        let mut first = |all: &[Ingredient]| picture_of(at, sh, &all.first()?.item);
        recipes.push(RecipeRow {
            hash: r.hash,
            on,
            input: (first(&r.uses), input),
            owned,
            output: (first(&r.makes), output),
            tooltip,
        });
    }
    Works {
        id: g.id,
        icon,
        name: item_name(at, &sh.texts, "", g.item()),
        people,
        station: g.is_station(),
        limit,
        makes,
        recipes,
    }
}

/// The lines about something that is made.
fn product(at: &At<'_>, sh: &mut Shared, g: &Generator, p: &Product, out: &mut Vec<Making>) {
    let map = &at.content.map;
    let t = &sh.texts;
    let share = at.o.share_of(g);
    let stock = at.o.stock.as_ref();
    let names = p.items.iter().map(|i| i.0.as_str());
    let there = stock.map_or(0.0, |s| s.count_items(&map.home_harbor, names));
    let full = p.max_items.filter(|most| there >= *most);
    let several = p.items.len() > 1;
    // Items are shown as items, the rest in units of the resource.
    let ratio = if p.items.is_empty() {
        1.0
    } else {
        at.o.items_per_unit(map, &p.resource).unwrap_or(1.0)
    };
    let scaled = p
        .scaled_by
        .as_ref()
        .map_or(1.0, |(by, times)| at.amount(by).max(0.0) * times);
    let times = share * ratio * scaled;
    let amount = if p.items.is_empty() {
        fine(p.amount.at(g.skill_level) * times)
    } else {
        range(t, p.amount, times, fine)
    };
    let tooltip = |item: &str| {
        let mut s = if several {
            t.game("outpostbuilderui.generateditemtooltipmultiple")
        } else {
            t.game("outpostbuilderui.generateditemtooltip")
                .replace("[item]", item)
        };
        s = s.replace("[amount]", &amount);
        if p.amount.by_skill.is_some() && !p.items.is_empty() {
            let more = t.game("outpostbuilderui.generationdisclaimer");
            s += &format!("\n‖color:gui.orange‖{more}‖end‖");
        }
        if share < 1.0 {
            let percent = ((1.0 - share) * 100.0).round() as i32;
            let more = t.game("outpostbuilderui.diminishingreturndisclaimer");
            let more = more.replace("[percentage]", &percent.to_string());
            s += &format!("\n‖color:gui.orange‖{more}‖end‖");
        }
        if let Some(most) = full {
            let more = t.game("outpostbuilderui.producedresourcemaxitemcountreached");
            let more = more.replace("[max]", &fine(most));
            s += &format!("\n‖color:gui.red‖{more}‖end‖");
        }
        s
    };
    let layout = |item: &str| {
        t.game("outpostbuilderui.generationlayout")
            .replace("[amount]", &amount)
            .replace("[item]", item)
    };
    let resource = { map.home_harbor.resources.iter() }
        .find(|r| r.identifier.eq_ignore_ascii_case(&p.resource));
    let called = resource.map_or_else(|| p.resource.clone(), |r| name_of(t, r));
    if p.items.is_empty() {
        if at.o.is_hidden(map, &p.resource) {
            return;
        }
        let icon = t.game_opt(&format!("resourceicon.{}", p.resource));
        let name = icon.map_or(called.clone(), |i| format!("{i} {called}"));
        out.push(Making {
            icon: None,
            text: layout(&name),
            tooltip: tooltip(&called),
            idle: full.is_some(),
            deeper: false,
        });
        return;
    }
    if several {
        let name = Some(&p.name).filter(|n| !n.is_empty()).map(|n| t.game(n));
        out.push(Making {
            icon: None,
            text: layout(&name.unwrap_or(called)),
            tooltip: tooltip(""),
            idle: full.is_some(),
            deeper: false,
        });
    }
    let lines: Vec<(&String, String, String)> = { p.items.iter() }
        .map(|(id, _)| {
            let name = item_name(at, t, &p.name, id);
            let text = if several { name.clone() } else { layout(&name) };
            (
                id,
                text,
                if several {
                    String::new()
                } else {
                    tooltip(&name)
                },
            )
        })
        .collect();
    for (id, text, tooltip) in lines {
        out.push(Making {
            icon: picture_of(at, sh, id),
            text,
            tooltip,
            idle: full.is_some(),
            deeper: several,
        });
    }
}

/// The goods in the outpost's cabinets by the resource they count for.
fn shelves(at: &At<'_>, view: &RoundView<'_>, sh: &mut Shared) -> Vec<Shelf> {
    let map = &at.content.map;
    let data = &map.home_harbor;
    let here = view.level.start_outpost_record().map(|r| r.submarine);
    // By name; used up ones apart.
    let mut goods: BTreeMap<(String, bool, usize), i32> = BTreeMap::new();
    for i in view.sim.trade_items() {
        let inside = i.sub.is_some() && i.sub == here && i.character.is_none();
        if !inside || i.containers.is_empty() || !i.interactable {
            continue;
        }
        let Some(prefab) = at.content.prefabs.item(&i.prefab) else {
            continue;
        };
        let name = item_name(at, &sh.texts, "", &i.prefab);
        let empty = i.condition_percent <= 0.0;
        *goods.entry((name, empty, prefab)).or_default() += 1;
    }
    let mut tracked: Vec<_> = { data.resources.iter() }
        .filter(|r| r.items_shown)
        .filter(|r| {
            at.o.stock
                .as_ref()
                .is_some_and(|s| s.has(data, &r.identifier))
        })
        .collect();
    tracked.sort_by_key(|r| r.menu_order);
    let parts: Vec<Vec<&str>> = { tracked.iter() }
        .map(|r| at.o.parts_of(map, &r.identifier))
        .collect();
    let mut out: Vec<Shelf> = Vec::new();
    for r in &tracked {
        let icon = r.icon.as_ref();
        let icon = icon.and_then(|el| sh.icon(&format!("resource {}", r.identifier), el));
        out.push(Shelf {
            id: r.identifier.clone(),
            name: name_of(&sh.texts, r),
            icon,
            goods: Vec::new(),
        });
    }
    out.push(Shelf {
        id: String::new(),
        name: sh.texts.game("resourcecategory.other"),
        icon: None,
        goods: Vec::new(),
    });
    for ((name, empty, prefab), n) in goods {
        let id = &at.content.prefabs.items[prefab].identifier;
        let known = data.items.exact(id);
        let shelf = known.and_then(|item| {
            let takes = |all: &Vec<&str>| all.iter().any(|r| at.o.counts_for(map, item, r));
            parts.iter().position(takes)
        });
        let t = &sh.texts;
        let mut tooltip = if empty {
            let gone = t.game("displayname.emptyitem").replace("[itemname]", &name);
            format!("‖color:gui.red‖{gone}‖end‖")
        } else {
            name
        };
        if let Some(text) = t.game_opt(&format!("entitydescription.{id}")) {
            tooltip += &format!("\n{text}");
        }
        // What it counts for, each resource once.
        let mut worth: Vec<String> = Vec::new();
        for r in &data.resources {
            let ratio = at.o.items_per_unit(map, &r.identifier).filter(|x| *x > 0.0);
            let counts = known.is_some_and(|i| at.o.counts_for(map, i, &r.identifier));
            let (Some(ratio), true) = (ratio, counts) else {
                continue;
            };
            let shown = at.o.told_as(map, &r.identifier);
            let shown = shown.and_then(|id| data.resources.iter().find(|r| r.identifier == id));
            let called = name_of(t, shown.unwrap_or(r));
            let (color, amount) = if empty {
                ("red", "0".to_owned())
            } else {
                ("green", number(n as f32 / ratio))
            };
            let line = format!("‖color:gui.{color}‖{amount}‖end‖ ‖color:gui.orange‖{called}‖end‖");
            if !worth.contains(&line) {
                worth.push(line);
            }
        }
        if !worth.is_empty() {
            tooltip += &format!("\n\n{}", worth.join("\n"));
        }
        let count = t
            .game("campaignstore.quantity")
            .replace("[amount]", &n.to_string());
        let icon = picture(at, sh, prefab);
        let faint = |c: Color| if empty { c.scale(0.5) } else { c };
        let last = out.len() - 1;
        out[shelf.unwrap_or(last)].goods.push(Good {
            icon: icon.map(|(i, c)| (i, faint(c))),
            count,
            tooltip,
        });
    }
    out
}
