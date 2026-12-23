// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Unit tests with hand-written fixtures: the graph, the search of the
//! ai-pathfinding.md §12.1 worked example, steering, sorting and the
//! priority helpers.

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::body::{collider_size, look_ahead};
use super::manager::{order_priority, runtime_sort};
use super::objectives::distance_factor;
use super::objectives::tasks::reach;
use super::pathfinder::{
    Expansion, Graph, Node, RawWaypoint, Request, SearchEnv, SteeringPath, end_node, find_path,
    search, start_node,
};
use super::steering::Steering;
use crate::EntityId;

fn node(id: u16, pos: [f32; 2], hull: Option<Entity>, ladder: Option<Entity>) -> Node {
    Node {
        id: EntityId(id),
        sub: Some(0),
        pos,
        hull,
        ladder,
        stairs: None,
        gap: None,
        door: None,
        ruin: false,
        ..Node::default()
    }
}

fn raw(n: Node, links: &[u16]) -> RawWaypoint {
    RawWaypoint {
        node: n,
        links: links.iter().map(|&l| EntityId(l)).collect(),
    }
}

/// A flat test environment: positions in the node frame, every penalty 0,
/// everything visible.
struct Flat;

impl SearchEnv for Flat {
    fn temp_pos(&self, n: &Node) -> Vec2 {
        n.sim_pos()
    }
    fn other_sub(&self, _n: &Node) -> bool {
        false
    }
}

/// The Humpback nodes of ai-pathfinding.md §12.1 (positions from the
/// worked example; 791 and 798 placed where their G and H values put
/// them).
fn humpback() -> (Graph, Entity, Entity) {
    let mut w = World::new();
    let h564 = w.spawn_empty().id();
    let h566 = w.spawn_empty().id();
    let ladder = w.spawn_empty().id();
    let gap = w.spawn_empty().id();
    let mut n908 = node(908, [1450.0, -99.0], Some(h566), Some(ladder));
    n908.gap = Some(gap);
    let g = Graph::build(vec![
        raw(node(791, [1319.0, 33.0], Some(h564), None), &[792]),
        raw(
            node(792, [1403.0, 33.0], Some(h564), None),
            &[791, 793, 913],
        ),
        raw(
            node(793, [1503.0, 33.0], Some(h564), None),
            &[792, 794, 913],
        ),
        raw(node(794, [1619.0, 33.0], Some(h564), None), &[793, 795]),
        raw(node(795, [1719.0, 33.0], Some(h564), None), &[794, 796]),
        raw(node(796, [1819.0, 33.0], Some(h564), None), &[795, 797]),
        raw(node(797, [1919.0, 33.0], Some(h564), None), &[796, 798]),
        raw(node(798, [2012.0, 33.0], Some(h564), None), &[797]),
        raw(
            node(913, [1450.0, 33.0], Some(h564), Some(ladder)),
            &[792, 793, 908],
        ),
        raw(n908, &[904, 913]),
        raw(
            node(904, [1450.0, -223.0], Some(h566), Some(ladder)),
            &[799, 908],
        ),
        raw(node(799, [1515.0, -223.0], Some(h566), None), &[800, 904]),
        raw(node(800, [1615.0, -223.0], Some(h566), None), &[799, 801]),
        raw(node(801, [1715.0, -223.0], Some(h566), None), &[800, 802]),
    ]);
    (g, h564, h566)
}

fn request(hull: Entity) -> Request<'static> {
    Request {
        start: Vec2::new(17.84, 0.405),
        end: Vec2::new(17.05, -2.80),
        inside_submarine: true,
        penalize_outdoor: true,
        check_end_visibility: true,
        check_start_visibility: true,
        outside_penalty: 0.0,
        current: None,
        start_hull: Some(hull),
    }
}

fn ids(g: &Graph, nodes: &[usize]) -> Vec<u16> {
    nodes.iter().map(|&n| g.nodes[n].id.0).collect()
}

#[test]
fn graph_symmetrises_links_and_drops_orphans() {
    let g = Graph::build(vec![
        raw(node(1, [0.0, 0.0], None, None), &[2]),
        raw(node(2, [100.0, 0.0], None, None), &[]),
        raw(node(3, [200.0, 0.0], None, None), &[]),
        raw(node(1, [999.0, 0.0], None, None), &[3]),
    ]);
    // The duplicate id 1 is skipped; 3 has no links → orphan.
    assert_eq!(g.nodes.len(), 2);
    assert_eq!(g.nodes[0].connections, vec![1]);
    assert_eq!(g.nodes[1].connections, vec![0]);
}

#[test]
fn worked_example_start_and_end_nodes() {
    let (g, h564, _) = humpback();
    let req = request(h564);
    let start = start_node(&g, &Flat, &req).expect("start");
    assert_eq!(g.nodes[start].id.0, 796, "start = 796, behind the bot");
    let end = end_node(&g, &Flat, &req).expect("end");
    assert_eq!(g.nodes[end].id.0, 801);
}

#[test]
fn worked_example_search_table() {
    let (g, h564, _) = humpback();
    let req = request(h564);
    let start = g.index_of(EntityId(796)).expect("796");
    let end = g.index_of(EntityId(801)).expect("801");
    let mut trace: Vec<Expansion> = Vec::new();
    let path = search(&g, &Flat, &req, start, end, Some(&mut trace));
    let expanded: Vec<u16> = trace.iter().map(|e| g.nodes[e.node].id.0).collect();
    assert_eq!(
        expanded,
        vec![
            796, 795, 797, 794, 798, 793, 913, 908, 792, 904, 799, 800, 801
        ]
    );
    let expect_f = [
        0.0, 3.5603, 4.2734, 4.7341, 5.8510, 6.4839, 7.3746, 7.9358, 8.1958, 8.9, 8.9, 8.9, 8.9,
    ];
    for (e, f) in trace.iter().zip(expect_f) {
        assert!(
            (e.f - f).abs() < 0.01,
            "F of {} = {} ≠ {f}",
            g.nodes[e.node].id.0,
            e.f
        );
    }
    assert_eq!(
        ids(&g, &path.nodes),
        vec![796, 795, 794, 793, 913, 908, 904, 799, 800, 801]
    );
    assert!((path.cost - 65.69).abs() < 0.05, "cost {}", path.cost);
    assert!((path.total_length(&g) - 890.0).abs() < 2.0);
    let full = find_path(&g, &Flat, &req, None);
    assert_eq!(full.nodes, path.nodes);
}

/// An environment with one impassable node.
struct Blocked(EntityId);

impl SearchEnv for Blocked {
    fn temp_pos(&self, n: &Node) -> Vec2 {
        n.sim_pos()
    }
    fn other_sub(&self, _n: &Node) -> bool {
        false
    }
    fn node_penalty(&self, n: &Node) -> Option<f32> {
        (n.id != self.0).then_some(0.0)
    }
}

#[test]
fn impassable_door_makes_the_pump_unreachable() {
    let (g, h564, _) = humpback();
    let req = request(h564);
    let start = g.index_of(EntityId(796)).expect("796");
    let end = g.index_of(EntityId(801)).expect("801");
    let path = search(&g, &Blocked(EntityId(908)), &req, start, end, None);
    assert!(path.unreachable);
    assert!(path.nodes.is_empty());
    assert_eq!(path.total_length(&g), f32::INFINITY);
}

#[test]
fn start_cost_weights_vertical_distance() {
    // A node 1.66 m below without a ladder is pushed away (+10, × 10);
    // the same with a ladder only × 10.
    let mut w = World::new();
    let h = w.spawn_empty().id();
    let ladder = w.spawn_empty().id();
    let g = Graph::build(vec![
        raw(node(1, [0.0, -166.0], Some(h), None), &[2]),
        raw(node(2, [300.0, 0.0], Some(h), None), &[1]),
    ]);
    let req = Request {
        start: Vec2::new(0.0, 0.0),
        end: Vec2::new(3.0, 0.0),
        start_hull: None,
        ..request(h)
    };
    // Node 1: (1.66 + 10) × 10 = 116.6 > 100 → skipped; node 2: 3 m.
    let s = start_node(&g, &Flat, &req).expect("start");
    assert_eq!(g.nodes[s].id.0, 2);
    let g = Graph::build(vec![
        raw(node(1, [0.0, -166.0], Some(h), Some(ladder)), &[2]),
        raw(node(2, [300.0, 0.0], Some(h), None), &[1]),
    ]);
    // With a ladder: 16.6 m < node 2 + bias? 16.6 vs 3.0: node 2 wins.
    let s = start_node(&g, &Flat, &req).expect("start");
    assert_eq!(g.nodes[s].id.0, 2);
}

#[test]
fn steering_path_indices() {
    let (g, _, _) = humpback();
    let mut p = SteeringPath::new(&g, vec![0, 1, 2], 1.0);
    assert_eq!(p.current(), Some(0));
    assert_eq!(p.next(), Some(1));
    assert!(p.previous().is_none());
    assert!(!p.at_end());
    p.skip_to_next();
    p.skip_to_next();
    assert!(p.at_end());
    assert!(!p.finished());
    p.skip_to_next();
    assert!(p.finished());
    assert!(SteeringPath::new(&g, Vec::new(), 0.0).finished());
}

#[test]
fn accumulator_saturates_and_persists() {
    let mut s = Steering::new(0.0, 0.0);
    s.seek_simple(Vec2::ZERO, Vec2::new(10.0, 0.0), 1.0);
    assert_eq!(s.update(1.7449, false), Vec2::new(1.0, 0.0));
    // A second seek adds up and is clamped to the speed.
    s.seek_simple(Vec2::ZERO, Vec2::new(10.0, 0.0), 1.0);
    let v = s.update(1.7449, false);
    assert!((v.x - 1.7449).abs() < 1e-5);
    // Turning back takes several ticks (§12.1 following step 1).
    let mut xs = Vec::new();
    for _ in 0..4 {
        s.seek_simple(Vec2::ZERO, Vec2::new(-10.0, 0.0), 1.0);
        xs.push(s.update(1.7449, false).x);
    }
    let expect = [0.7449, -0.2551, -1.2551, -1.7449];
    for (x, e) in xs.iter().zip(expect) {
        assert!((x - e).abs() < 1e-4, "{x} ≠ {e}");
    }
    // Invert controls negates the stored accumulator every update.
    let a = s.update(1.7449, true);
    let b = s.update(1.7449, true);
    assert_eq!(a, -b);
    // Seek closer than √0.00001 does nothing.
    let mut t = Steering::new(0.0, 0.0);
    t.seek_simple(Vec2::ZERO, Vec2::new(0.001, 0.0), 1.0);
    assert_eq!(t.update(1.0, false), Vec2::ZERO);
}

#[test]
fn indoor_timers_count_fixed_steps() {
    let mut s = Steering::new(0.0, 1.0);
    for _ in 0..60 {
        s.indoor_timers(true);
    }
    assert!(s.path_timer.abs() < 1e-4);
    s.button_timer = 1.0;
    s.indoor_timers(false);
    assert!((s.button_timer - (1.0 - 1.0 / 60.0)).abs() < 1e-6);
    s.indoor_timers(true);
    assert_eq!(s.button_timer, 0.0);
}

#[test]
fn collider_constants_match_the_examples() {
    // Human: r 0.15, h 0.55.
    let (size, extent) = collider_size(0.0, 0.55, 0.15);
    assert!((size[0] - 0.30).abs() < 1e-6 && (size[1] - 0.85).abs() < 1e-6);
    assert!((extent - 0.425).abs() < 1e-6);
    assert_eq!(look_ahead(extent), 3.0);
    // Crawler: r 0.325, h 0.78.
    let (size, extent) = collider_size(0.0, 0.78, 0.325);
    assert!((size[0] - 0.65).abs() < 1e-6 && (size[1] - 1.43).abs() < 1e-5);
    assert_eq!(look_ahead(extent), 3.0);
    assert!((look_ahead(2.0) - 4.0).abs() < 1e-6);
}

#[test]
fn runtime_sort_reproduces_tie_orders() {
    // Two: kept in order unless strictly ordered.
    let mut v = [(1.0, 'a'), (1.0, 'b')];
    runtime_sort(&mut v, |x| x.0);
    assert_eq!(v.map(|x| x.1), ['a', 'b']);
    // Three: compare-swap (0,1), (0,2), (1,2) reorders ties.
    let mut v = [(1.0, 'a'), (1.0, 'b'), (2.0, 'c')];
    runtime_sort(&mut v, |x| x.0);
    assert_eq!(v.map(|x| x.1), ['c', 'b', 'a']);
    // Four to sixteen: insertion sort, stable.
    let mut v = [(1.0, 'a'), (1.0, 'b'), (2.0, 'c'), (1.0, 'd')];
    runtime_sort(&mut v, |x| x.0);
    assert_eq!(v.map(|x| x.1), ['c', 'a', 'b', 'd']);
}

#[test]
fn order_priorities() {
    assert_eq!(order_priority(3), 69.0);
    assert_eq!(order_priority(2), 64.5);
    assert_eq!(order_priority(1), 60.0);
}

#[test]
fn distance_factor_dead_zone_and_clamps() {
    // |Δy| ≤ 100 counts 0.
    assert!(
        (distance_factor([0.0, 0.0], [5000.0, 100.0], 0.0, 3.0, 10000.0, 1.0) - 0.5).abs() < 1e-6
    );
    // |Δy| 101 × 3.
    let f = distance_factor([0.0, 0.0], [0.0, 101.0], 0.0, 3.0, 10000.0, 1.0);
    assert!((f - (1.0 - 303.0 / 10000.0)).abs() < 1e-6);
    // Beyond the maximum: the end value.
    assert!(
        (distance_factor([0.0, 0.0], [20000.0, 0.0], 0.1, 3.0, 5000.0, 1.0) - 0.1).abs() < 1e-6
    );
    // Worked example 20.1: engcab welder 0.967.
    let f = distance_factor([-1112.0, 32.0], [-783.5, 18.5], 0.0, 5.0, 10000.0, 1.0);
    assert!((f - 0.967).abs() < 0.001);
}

#[test]
fn welder_reach() {
    // ai-objectives.md §5.8: range 150, barrel 35, arm 0.533 m.
    assert!((reach(150.0, 35.0, 0.533) - 186.066).abs() < 0.01);
}

#[test]
fn wander_keeps_weight_bound() {
    let mut s = Steering::new(0.0, 0.0);
    s.wander(Vec2::ZERO, 1.0, 0.5);
    // Straight up circle at 2.5 + 0.3 → clamped to weight 1.
    assert!((s.acc.length() - 1.0).abs() < 1e-5);
    assert!(s.acc.y > 0.9);
}

#[test]
fn ai_movement_multiplies_then_clamps() {
    use super::controller::ai_movement;
    let walk = 1.7449;
    // A full step: 1.7449 × 1.7449 = 3.045, clamped to the walking speed.
    let v = ai_movement(Vec2::new(walk, 0.0), walk, false, true, [0.0, 1.0]);
    assert!((v.x - walk).abs() < 1e-4, "{v:?}");
    // A weak steering of 0.3 m/s moves at 0.3 × 1.7449 = 0.52 m/s.
    let v = ai_movement(Vec2::new(0.3, 0.0), walk, false, true, [0.0, 1.0]);
    assert!((v.x - 0.523_47).abs() < 1e-4, "{v:?}");
    // In water the vector is normalised first: full speed.
    let v = ai_movement(Vec2::new(0.0, 0.1), 2.0, true, true, [0.0, 1.0]);
    assert!((v.y - 2.0).abs() < 1e-5, "{v:?}");
    // The speed multiplier applies last.
    let v = ai_movement(Vec2::new(0.3, 0.0), walk, false, true, [0.0, 0.5]);
    assert!((v.x - 0.261_735).abs() < 1e-4, "{v:?}");
}

#[test]
fn loop_target_intervals() {
    use super::objectives::loops::target_interval;
    // Modifier 1: 1.0–1.33 s; 0.5: 1.6–2.67 s (§10.4). Modifier 0.1: the
    // clamp at 0.1 caps the interval at 10 s (8–10 s; the spec's example
    // says 8–13.3 s, which the formula cannot give).
    assert!((target_interval(1.0, 1.25, 1.0) - 1.0).abs() < 1e-6);
    assert!((target_interval(1.0, 0.75, 1.0) - 1.333_333).abs() < 1e-5);
    assert!((target_interval(0.5, 1.25, 1.0) - 1.6).abs() < 1e-5);
    assert!((target_interval(0.1, 1.25, 1.0) - 8.0).abs() < 1e-4);
    assert!((target_interval(0.1, 0.75, 1.0) - 10.0).abs() < 1e-4);
    // Fight intruders refreshes 5 × as often.
    assert!((target_interval(1.0, 1.0, 0.2) - 0.2).abs() < 1e-6);
}

#[test]
fn idle_low_rule_never_holds_a_due_timer() {
    use super::objectives::idle::Idle;
    use abyssal_content::jobs::IdleBehavior;
    let mut i = Idle::at_rest(IdleBehavior::Active);
    // A due timer (≤ the margin) is left alone: the search can start.
    i.apply_low();
    assert_eq!((i.timer, i.margin), (0.0, 0.0));
    // A running timer builds the floor without being shortened.
    i.timer = 5.0;
    i.apply_low();
    assert_eq!((i.timer, i.margin), (5.0, 0.5));
}

#[test]
fn attack_thresholds() {
    use super::reactions::thresholds;
    assert_eq!(thresholds(false, false), (5.0, 20.0));
    assert_eq!(thresholds(true, false), (10.0, 40.0));
    assert_eq!(thresholds(true, true), (5.0, 20.0));
}

#[test]
fn combat_mode_table() {
    use super::objectives::combat::Mode;
    use super::reactions::{ModeFacts, mode_for};
    let base = ModeFacts {
        has_ai: true,
        connected: true,
        minor: 10.0,
        major: 40.0,
        ..ModeFacts::default()
    };
    // Hostile attacker inside the sub: defensive, offensive for intruder
    // fighters; outside: defensive against outside attackers, else retreat.
    assert_eq!(mode_for(base), Some(Mode::Defensive));
    let f = ModeFacts {
        fights_intruders: true,
        ..base
    };
    assert_eq!(mode_for(f), Some(Mode::Offensive));
    let f = ModeFacts {
        c_outside: true,
        attacker_outside: true,
        ..base
    };
    assert_eq!(mode_for(f), Some(Mode::Defensive));
    let f = ModeFacts {
        c_outside: true,
        ..base
    };
    assert_eq!(mode_for(f), Some(Mode::Retreat));
    let f = ModeFacts {
        connected: false,
        ..base
    };
    assert_eq!(mode_for(f), Some(Mode::Retreat));
    // Friendly: the own player never gets a fight; the victim retreats
    // above minor only.
    let own = ModeFacts {
        friendly: true,
        attacker_own_player: true,
        is_victim: true,
        ..base
    };
    assert_eq!(
        mode_for(ModeFacts {
            damage: 12.0,
            ..own
        }),
        Some(Mode::Retreat)
    );
    assert_eq!(mode_for(ModeFacts { damage: 9.0, ..own }), None);
    assert_eq!(
        mode_for(ModeFacts {
            damage: 99.0,
            is_victim: false,
            ..own
        }),
        None
    );
    // Friendly fire during a fight: none.
    let fr = ModeFacts {
        friendly: true,
        ..base
    };
    assert_eq!(
        mode_for(ModeFacts {
            enemy_around: true,
            damage: 99.0,
            ..fr
        }),
        None
    );
    // Rule 8: major → security offensive, victim defensive, witness retreat;
    // minor → security arrest, others retreat.
    assert_eq!(
        mode_for(ModeFacts {
            damage: 41.0,
            security: true,
            ..fr
        }),
        Some(Mode::Offensive)
    );
    assert_eq!(
        mode_for(ModeFacts {
            damage: 41.0,
            is_victim: true,
            ..fr
        }),
        Some(Mode::Defensive)
    );
    assert_eq!(
        mode_for(ModeFacts { damage: 41.0, ..fr }),
        Some(Mode::Retreat)
    );
    assert_eq!(
        mode_for(ModeFacts { damage: 11.0, ..fr }),
        Some(Mode::Retreat)
    );
    assert_eq!(mode_for(ModeFacts { damage: 10.0, ..fr }), None);
    assert_eq!(
        mode_for(ModeFacts {
            damage: 11.0,
            security: true,
            ..fr
        }),
        Some(Mode::Arrest)
    );
    assert_eq!(
        mode_for(ModeFacts {
            has_ai: false,
            ..base
        }),
        None
    );
}

/// §6.5.1 steps 7–8: a friendly NPC attacker; the marks; a criminal's
/// damage is raised to the minor threshold only (strict comparison); an
/// attacker already targeted counts double and loses hold-fire.
#[test]
fn combat_mode_marks() {
    use super::objectives::combat::Mode;
    use super::reactions::{Decision, ModeFacts, decide};
    let fr = ModeFacts {
        has_ai: true,
        friendly: true,
        connected: true,
        minor: 5.0,
        major: 20.0,
        ..ModeFacts::default()
    };
    let npc = ModeFacts {
        attacker_friendly_npc: true,
        damage: 1.0,
        ..fr
    };
    assert_eq!(
        decide(ModeFacts {
            security: true,
            ..npc
        })
        .mode,
        Some(Mode::Offensive)
    );
    assert_eq!(decide(npc).mode, Some(Mode::Retreat));
    // A criminal hitting for 3: raised to 5, not above it → nothing.
    assert_eq!(
        decide(ModeFacts {
            attacker_criminal: true,
            damage: 3.0,
            security: true,
            ..fr
        }),
        Decision::default()
    );
    // 21 > major: criminal and offensive marks.
    let d = decide(ModeFacts { damage: 21.0, ..fr });
    assert!(d.criminal && d.offensive);
    // 6 > minor: acting offensively only.
    let d = decide(ModeFacts { damage: 6.0, ..fr });
    assert!(!d.criminal && d.offensive);
    // Already targeting: 11 × 2 = 22 > major → security offensive, no hold
    // fire.
    let d = decide(ModeFacts {
        already_targeting: true,
        damage: 11.0,
        security: true,
        ..fr
    });
    assert_eq!(d.mode, Some(Mode::Offensive));
    assert!(d.no_hold_fire && d.criminal);
    // Friendly fire during a fight marks "fighting an enemy".
    assert!(
        decide(ModeFacts {
            enemy_around: true,
            damage: 50.0,
            ..fr
        })
        .fighting_enemy
    );
}

/// §6.5.1 steps 5–7: event combat behaviours and instigators.
#[test]
fn event_combat_modes() {
    use super::conduct::EventCombat;
    use super::objectives::combat::Mode;
    use super::reactions::{Decision, ModeFacts, decide};
    let fr = ModeFacts {
        has_ai: true,
        friendly: true,
        connected: true,
        damage: 50.0,
        minor: 5.0,
        major: 20.0,
        ..ModeFacts::default()
    };
    let guard = ModeFacts {
        security: true,
        ..fr
    };
    let event = EventCombat {
        instigator: true,
        guard_reaction: Some(Mode::Arrest),
        witness_reaction: None,
    };
    let mode = |mode| Decision {
        mode,
        ..Decision::default()
    };
    // 5. A witness with a behaviour follows it, security does not.
    let with = |f: ModeFacts| ModeFacts {
        witness_event: Some(event),
        ..f
    };
    assert_eq!(decide(with(fr)), mode(None));
    assert_eq!(decide(with(guard)).mode, Some(Mode::Offensive));
    // 6. An instigator around: guards stay out of it, others follow the
    // instigator's witness reaction, and it is no offence.
    let near = |f: ModeFacts, reaction| ModeFacts {
        instigator: Some(EventCombat {
            witness_reaction: reaction,
            ..event
        }),
        ..f
    };
    let d = decide(near(guard, Some(Mode::Retreat)));
    assert!(d.mode.is_none() && d.fighting_enemy && !d.criminal);
    let d = decide(near(fr, Some(Mode::Retreat)));
    assert!(d.mode == Some(Mode::Retreat) && d.fighting_enemy);
    // 7. A friendly NPC attacks: its event says how others react.
    let by_npc = |f: ModeFacts| ModeFacts {
        attacker_friendly_npc: true,
        attacker_event: Some(event),
        ..f
    };
    assert_eq!(decide(by_npc(guard)), mode(Some(Mode::Arrest)));
    assert_eq!(decide(by_npc(fr)), mode(None));
}

#[test]
fn heal_memory() {
    use super::reactions::AttackMemory;
    let mut w = World::new();
    let medic = w.spawn_empty().id();
    let mut m = AttackMemory::default();
    m.healed(medic, 12.0);
    assert_eq!(m.heal_of(Some(medic)), 12.0);
    m.healed(medic, 200.0);
    assert_eq!(m.heal_of(Some(medic)), 100.0);
    m.decay_heal(Some(medic));
    assert_eq!(m.heal_of(Some(medic)), 95.0);
    let mut m = AttackMemory::default();
    m.healed(medic, 4.0);
    m.decay_heal(Some(medic));
    assert_eq!(m.heal_of(Some(medic)), 0.0);
    assert!(m.heal.is_empty());
}

/// `ai-pathfinding.md` §7.2 step 11 (audit N22): off the stairs at the end
/// that leads toward the next ones.
#[test]
fn stairs_are_left_at_the_right_end() {
    use super::graph::{Stairs, StairsIndex};
    let mut world = World::new();
    let (low, high) = (EntityId(1), EntityId(2));
    let at = |right, y| Stairs { right, y };
    world.insert_resource(StairsIndex(
        [(low, at(true, 0.0)), (high, at(false, 200.0))]
            .into_iter()
            .collect(),
    ));
    // Up the right-hand stairs to the right; down the left-hand ones, which
    // rise to the left, to the right as well.
    assert_eq!(super::nav::leave_stairs(&world, low, high), Some(1.0));
    assert_eq!(super::nav::leave_stairs(&world, high, low), Some(1.0));
    assert_eq!(super::nav::leave_stairs(&world, low, EntityId(9)), None);
}

/// Penalties, filters and narrow gaps drawn from the ids, for
/// [`the_heap_finds_what_a_full_look_finds`].
struct Rough;

impl SearchEnv for Rough {
    fn temp_pos(&self, n: &Node) -> Vec2 {
        n.sim_pos()
    }
    fn node_filter(&self, n: &Node) -> bool {
        n.id.0 % 13 != 5
    }
    fn gap_fits(&self, n: &Node) -> bool {
        n.id.0 % 17 != 3
    }
    fn node_penalty(&self, n: &Node) -> Option<f32> {
        match n.id.0 % 7 {
            0 => None,
            k => Some(f32::from(k % 3)),
        }
    }
    fn other_sub(&self, _n: &Node) -> bool {
        false
    }
}

/// The search as the rule says it: every round looks through all nodes for
/// the open one with the lowest F, of equal ones the last. Returns the nodes
/// it expands and how it reached each node.
fn full_look(
    graph: &Graph,
    env: &dyn SearchEnv,
    outside: f32,
    start: usize,
    end: usize,
) -> (Vec<Expansion>, Vec<Option<usize>>) {
    let n = graph.nodes.len();
    let at = |i: usize| env.temp_pos(&graph.nodes[i]);
    let (mut open, mut closed) = (vec![false; n], vec![false; n]);
    let (mut g, mut f) = (vec![f32::INFINITY; n], vec![0.0f32; n]);
    let mut parent = vec![None; n];
    let mut trace = Vec::new();
    (open[start], g[start]) = (true, 0.0);
    loop {
        let usable = |i: &usize| {
            let node = &graph.nodes[*i];
            open[*i] && env.node_filter(node) && env.gap_fits(node)
        };
        let best = (0..n)
            .filter(usable)
            .reduce(|c, i| if f[i] <= f[c] { i } else { c });
        let Some(c) = best else { break };
        trace.push(Expansion {
            node: c,
            g: g[c],
            f: f[c],
        });
        if c == end {
            break;
        }
        (open[c], closed[c]) = (false, true);
        let a = &graph.nodes[c];
        for &next in &a.connections {
            let Some(penalty) = env.step_penalty(a, &graph.nodes[next]) else {
                continue;
            };
            let mut cost = g[c] + (at(c) - at(next)).length() + penalty;
            if a.outdoor() {
                cost += outside;
            }
            if !closed[next] && cost < g[next] {
                g[next] = cost;
                f[next] = cost + (at(next) - at(end)).length();
                parent[next] = Some(c);
                open[next] = true;
            }
        }
    }
    (trace, parent)
}

#[test]
fn the_heap_finds_what_a_full_look_finds() {
    let mut state = 11u32;
    let mut random = |below: u32| {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (state >> 16) % below
    };
    let hull = World::new().spawn_empty().id();
    let mut found = 0;
    for _ in 0..300 {
        let n = 2 + random(60) as u16;
        // Few places, so that many costs are equal.
        let nodes = (1..=n)
            .map(|id| {
                let pos = [random(6) as f32 * 100.0, random(6) as f32 * 100.0];
                let links: Vec<u16> = (0..random(4))
                    .map(|_| 1 + random(n.into()) as u16)
                    .collect();
                raw(node(id, pos, (random(4) > 0).then_some(hull), None), &links)
            })
            .collect();
        let graph = Graph::build(nodes);
        // Nodes nothing leads to are left out.
        let n = graph.nodes.len().max(1) as u32;
        let (start, end) = (random(n) as usize, random(n) as usize);
        if start == end {
            continue;
        }
        let req = Request {
            start: Vec2::ZERO,
            end: Vec2::ZERO,
            inside_submarine: true,
            penalize_outdoor: false,
            check_end_visibility: false,
            check_start_visibility: false,
            outside_penalty: 1.0,
            current: None,
            start_hull: None,
        };
        let mut trace = Vec::new();
        let path = search(&graph, &Rough, &req, start, end, Some(&mut trace));
        let (expected, parent) = full_look(&graph, &Rough, 1.0, start, end);
        assert_eq!(trace, expected);
        assert_eq!(path.unreachable, parent[end].is_none());
        if !path.unreachable {
            found += 1;
            for pair in path.nodes.windows(2) {
                assert_eq!(parent[pair[1]], Some(pair[0]));
            }
        }
    }
    assert!(found > 50, "{found} paths");
}
