// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Signals and signal components on hand-written fixtures
//! (`docs/specs/signals.md` §17, §18; `docs/specs/signal-components.md`
//! §26, §27).

use abyssal_core::collections::HashMap;
use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::signals::SentSignal;
use abyssal_sim::sim::signals::logic::Logic;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

/// Test items. Connection order matters: saved links are matched by index.
const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="src"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <ConnectionPanel><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="osc"><Sprite texture="o.png" sourcerect="0,0,8,8"/><OscillatorComponent/>
    <ConnectionPanel><input name="set_frequency"/><input name="set_outputtype"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="delay"><Sprite texture="d.png" sourcerect="0,0,8,8"/><DelayComponent/>
    <ConnectionPanel><input name="signal_in"/><input name="set_delay"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="memory"><Sprite texture="m.png" sourcerect="0,0,8,8"/><MemoryComponent/>
    <ConnectionPanel><input name="signal_in"/><input name="lock_state"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="and"><Sprite texture="a.png" sourcerect="0,0,8,8"/><AndComponent/>
    <ConnectionPanel><input name="signal_in1"/><input name="signal_in2"/><input name="set_output"/>
      <input name="set_falseoutput"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="adder"><Sprite texture="a.png" sourcerect="0,0,8,8"/><AdderComponent/>
    <ConnectionPanel><input name="signal_in1"/><input name="signal_in2"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="not"><Sprite texture="n.png" sourcerect="0,0,8,8"/><NotComponent/>
    <ConnectionPanel><input name="signal_in"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="mux"><Sprite texture="x.png" sourcerect="0,0,8,8"/><MultiplexerComponent/>
    <ConnectionPanel><input name="signal_in0"/><input name="signal_in1"/><input name="signal_in2"/>
      <input name="set_input"/><input name="move_input"/><output name="signal_out"/>
      <output name="selected_input_out"/></ConnectionPanel></Item>
  <Item identifier="relay"><Sprite texture="r.png" sourcerect="0,0,8,8"/>
    <RelayComponent canbeoverloaded="false"/>
    <ConnectionPanel><input name="power_in"/><input name="signal_in1"/><input name="toggle"/>
      <input name="set_state"/><output name="power_out"/><output name="signal_out1"/>
      <output name="state_out"/></ConnectionPanel></Item>
  <Item identifier="jb" tags="junctionbox"><Sprite texture="j.png" sourcerect="0,0,8,8"/>
    <PowerTransfer/>
    <ConnectionPanel><output name="power"/><output name="signal_0"/></ConnectionPanel></Item>
  <Item identifier="lamp"><Sprite texture="l.png" sourcerect="0,0,8,8"/>
    <LightComponent IsOn="false"/>
    <ConnectionPanel><input name="toggle"/><input name="set_state"/><input name="set_color"/></ConnectionPanel></Item>
  <Item identifier="terminal"><Sprite texture="t.png" sourcerect="0,0,8,8"/><Terminal/>
    <ConnectionPanel><input name="signal_in"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="switch"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <Controller direction="None" IsToggle="true" State="true"/>
    <ConnectionPanel><output name="signal_out"/><output name="trigger_out"/></ConnectionPanel></Item>
  <Item identifier="wifi"><Sprite texture="w.png" sourcerect="0,0,8,8"/><WifiComponent/>
    <ConnectionPanel><input name="signal_in"/><output name="signal_out"/><input name="set_channel"/></ConnectionPanel></Item>
  <Item identifier="water"><Sprite texture="w.png" sourcerect="0,0,8,8"/><WaterDetector/>
    <ConnectionPanel><output name="signal_out"/><output name="water_%"/><output name="high_pressure"/></ConnectionPanel></Item>
  <Item identifier="oxygen"><Sprite texture="w.png" sourcerect="0,0,8,8"/><OxygenDetector/>
    <ConnectionPanel><output name="signal_out"/><output name="low_oxygen"/></ConnectionPanel></Item>
  <Item identifier="door"><Sprite texture="d.png" sourcerect="0,0,10,80"/>
    <Door><Sprite texture="d.png" sourcerect="0,0,20,100"/></Door>
    <ConnectionPanel><input name="toggle"/><input name="set_state"/><output name="state_out"/>
      <output name="condition_out"/></ConnectionPanel>
    <Repairable/></Item>
  <Item identifier="bterm"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <ButtonTerminal><TerminalButton style="a" signal="a"/><TerminalButton style="b" signal="b"/></ButtonTerminal>
    <ConnectionPanel><output name="signal_out1"/><output name="signal_out2"/><output name="state_out"/></ConnectionPanel></Item>
  <Item identifier="button"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <Controller direction="None"/>
    <ConnectionPanel><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="pbutton"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <Controller direction="None" RequirePower="true"/><Powered powerconsumption="10" minvoltage="0.5"/>
    <ConnectionPanel><input name="power_in"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="nbutton"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <Controller direction="None" RequirePower="true"/>
    <ConnectionPanel><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="panelless"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <Controller direction="None" IsToggle="true" State="true"/></Item>
  <Item identifier="fan"><Sprite texture="f.png" sourcerect="0,0,8,8"/><Powered powerconsumption="0"/>
    <ConnectionPanel><input name="toggle"/><input name="set_state"/></ConnectionPanel></Item>
  <Item identifier="helm"><Sprite texture="f.png" sourcerect="0,0,8,8"/><Steering powerconsumption="0"/>
    <ConnectionPanel><input name="velocity_in"/><input name="toggle"/></ConnectionPanel></Item>
  <Item identifier="engine"><Sprite texture="f.png" sourcerect="0,0,8,8"/><Engine powerconsumption="0"/>
    <ConnectionPanel><input name="set_force"/><input name="set_active"/></ConnectionPanel></Item>
  <Item identifier="wdet"><Sprite texture="w.png" sourcerect="0,0,8,8"/><WaterDetector/>
    <ConnectionPanel><output name="signal_out"/><input name="set_state"/></ConnectionPanel></Item>
  <Item identifier="rep"><Sprite texture="r.png" sourcerect="0,0,8,8"/><Powered powerconsumption="0"/>
    <ConnectionPanel><output name="condition_out"/></ConnectionPanel><Repairable/></Item>
</Items>"#;

fn items_doc() -> &'static Document {
    Box::leak(Box::new(Document::parse(ITEMS).expect("items")))
}

fn prefabs(doc: &'static Document) -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

/// Connection names per identifier, in panel order.
fn connection_names(doc: &Document) -> HashMap<String, Vec<String>> {
    doc.root
        .children
        .iter()
        .filter_map(|item| {
            let id = item.attr("identifier")?.to_owned();
            let names = item
                .child("connectionpanel")
                .map(|p| {
                    p.children
                        .iter()
                        .filter_map(|c| c.attr("name").map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            Some((id, names))
        })
        .collect()
}

/// A fixture: hull 1, items with ids from 2, wires after them.
struct Fixture {
    items: Vec<(u16, &'static str, String, String)>,
    links: HashMap<(u16, usize), Vec<(u16, u8)>>,
    wires: u16,
    extra: String,
}

impl Fixture {
    fn new() -> Self {
        Self {
            items: Vec::new(),
            links: HashMap::default(),
            wires: 0,
            extra: String::new(),
        }
    }

    /// Adds an item with saved component XML and a rect; returns its id.
    fn item_at(&mut self, identifier: &'static str, saved: &str, rect: &str) -> u16 {
        let id = self.items.len() as u16 + 2;
        self.items
            .push((id, identifier, saved.to_owned(), rect.to_owned()));
        id
    }

    fn item(&mut self, identifier: &'static str, saved: &str) -> u16 {
        self.item_at(identifier, saved, "0,0,8,8")
    }

    /// A wire from `a`'s connection to `b`'s connection.
    fn wire(&mut self, a: (u16, &str), b: (u16, &str)) {
        self.wires += 1;
        let w = self.wires;
        for (end, (id, name)) in [a, b].into_iter().enumerate() {
            let identifier = self.items[usize::from(id) - 2].1;
            let names = &connection_names(items_doc_cached())[identifier];
            let k = names
                .iter()
                .position(|n| n == name)
                .unwrap_or_else(|| panic!("{identifier} has no {name}"));
            self.links.entry((id, k)).or_default().push((w, end as u8));
        }
    }

    fn build(self) -> Simulation {
        let doc = items_doc_cached();
        let names = connection_names(doc);
        let first_wire = self.items.len() as u16 + 2;
        let mut body = String::from(r#"<Hull ID="1" rect="-500,500,1000,1000"/>"#);
        body.push_str(&self.extra);
        for (id, identifier, saved, rect) in &self.items {
            let mut panel = String::from("<ConnectionPanel>");
            for k in 0..names[*identifier].len() {
                panel.push_str("<input name=\"x\">");
                for &(w, end) in self.links.get(&(*id, k)).map_or(&[][..], Vec::as_slice) {
                    let wid = first_wire + w - 1;
                    panel.push_str(&format!(r#"<link w="{wid}" i="{end}"/>"#));
                }
                panel.push_str("</input>");
            }
            panel.push_str("</ConnectionPanel>");
            body.push_str(&format!(
                r#"<Item ID="{id}" name="" identifier="{identifier}" rect="{rect}">{saved}{panel}</Item>"#
            ));
        }
        for w in 0..self.wires {
            let wid = first_wire + w;
            body.push_str(&format!(
                r#"<Item ID="{wid}" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#
            ));
        }
        let xml =
            format!(r#"<Submarine name="Signals" gameversion="1.15.40.0">{body}</Submarine>"#);
        let prefabs = prefabs(doc);
        let sub = Document::parse(&xml).expect("sub");
        let mut world = World::new();
        world
            .load_submarine(&sub.root, &prefabs, [0.0; 2])
            .expect("loads");
        assert!(
            world.submarines[0].issues.is_empty(),
            "{:?}",
            world.submarines[0].issues
        );
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        assert!(sim.power().issues.is_empty(), "{:?}", sim.power().issues);
        sim.set_signal_log(true);
        sim
    }
}

fn items_doc_cached() -> &'static Document {
    static DOC: std::sync::OnceLock<&'static Document> = std::sync::OnceLock::new();
    DOC.get_or_init(items_doc)
}

/// Walks from item `id`'s connection, as (tick, value).
fn sent(log: &[SentSignal], id: u16, connection: &str) -> Vec<(u64, String)> {
    log.iter()
        .filter(|s| s.item == EntityId(id) && s.connection == connection)
        .map(|s| (s.tick, s.value.clone()))
        .collect()
}

fn run(sim: &mut Simulation, ticks: usize) -> Vec<SentSignal> {
    for _ in 0..ticks {
        sim.tick();
    }
    sim.take_signal_log()
}

fn terminal_lines(sim: &Simulation, id: u16) -> Vec<String> {
    let parts = sim.signal_components(EntityId(id)).expect("terminal");
    match &parts.0[0].kind {
        Logic::Terminal(t) => t.history.iter().map(|l| l.text.clone()).collect(),
        other => panic!("not a terminal: {other:?}"),
    }
}

fn lamp_on(sim: &Simulation, id: u16) -> bool {
    sim.light(EntityId(id), 0).expect("lamp").0
}

/// signal-components.md §26.1.
#[test]
fn oscillator_worked_examples() {
    let ticks = |saved: &str, n| {
        let mut f = Fixture::new();
        let o = f.item("osc", saved);
        let mut sim = f.build();
        let log = run(&mut sim, n);
        sent(&log, o, "signal_out")
    };
    let pulse = ticks(
        r#"<OscillatorComponent OutputType="Pulse" Frequency="1"/>"#,
        250,
    );
    let at: Vec<u64> = pulse.iter().map(|(t, _)| *t + 1).collect();
    assert_eq!(at, vec![61, 121, 181, 241], "1 Hz pulse ticks");
    let pulse = ticks(r#"<OscillatorComponent Frequency="25"/>"#, 10);
    let at: Vec<u64> = pulse.iter().map(|(t, _)| *t + 1).collect();
    assert_eq!(at, vec![3, 5, 8, 10], "25 Hz pattern");
    let fast = ticks(r#"<OscillatorComponent Frequency="240"/>"#, 3);
    assert_eq!(fast.len(), 12, "four pulses per tick at 240 Hz");
    let saw = ticks(r#"<OscillatorComponent OutputType="Sawtooth"/>"#, 4);
    let values: Vec<&str> = saw.iter().map(|(_, v)| v.as_str()).collect();
    assert_eq!(
        values,
        ["0.016666668", "0.033333335", "0.050000004", "0.06666667"]
    );
    let sine = ticks(r#"<OscillatorComponent OutputType="Sine"/>"#, 2);
    let v: Vec<f64> = sine
        .iter()
        .map(|(_, v)| v.parse().expect("number"))
        .collect();
    assert!((v[0] - 0.104_528_473_575_547_97).abs() < 1e-7, "{v:?}");
    assert!((v[1] - 0.207_911_711_094_119_85).abs() < 1e-7, "{v:?}");
    let tri = ticks(r#"<OscillatorComponent OutputType="Triangle"/>"#, 4);
    let v: Vec<f32> = tri
        .iter()
        .map(|(_, v)| v.parse().expect("number"))
        .collect();
    for (got, want) in v
        .iter()
        .zip([0.066_666_6, 0.133_333_2, 0.200_000_05, 0.266_666_65])
    {
        assert!((got - want).abs() < 1e-6, "{v:?}");
    }
}

/// §13: wave type changes by signal, case-sensitive; `"7"` silences it.
#[test]
fn oscillator_type_inputs() {
    let mut f = Fixture::new();
    let s = f.item("src", "");
    let o = f.item("osc", r#"<OscillatorComponent OutputType="Square"/>"#);
    f.wire((s, "signal_out"), (o, "set_outputtype"));
    let mut sim = f.build();
    sim.send_signal(EntityId(s), "signal_out", "sine");
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, o, "signal_out")[0].1, "0", "lower case ignored");
    sim.send_signal(EntityId(s), "signal_out", "7");
    let log = run(&mut sim, 3);
    assert!(sent(&log, o, "signal_out").is_empty());
}

fn delay_chain(x_first: bool) -> u64 {
    let mut f = Fixture::new();
    let b = f.item("src", "");
    let (x, y) = if x_first {
        let x = f.item("delay", "");
        (x, f.item("delay", ""))
    } else {
        let y = f.item("delay", "");
        (f.item("delay", ""), y)
    };
    let lamp = f.item("lamp", "");
    f.wire((b, "signal_out"), (x, "signal_in"));
    f.wire((x, "signal_out"), (y, "signal_in"));
    f.wire((y, "signal_out"), (lamp, "toggle"));
    let mut sim = f.build();
    // B's single signal reaches X in tick 0 before X's update.
    sim.send_signal(EntityId(b), "signal_out", "1");
    let log = run(&mut sim, 130);
    let out = sent(&log, y, "signal_out");
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(lamp_on(&sim, lamp));
    out[0].0
}

/// signal-components.md §26.2: 118 ticks for two 1 s delays, 119 when the
/// second delay updates first.
#[test]
fn delay_chain_ticks() {
    assert_eq!(delay_chain(true), 118);
    assert_eq!(delay_chain(false), 119);
}

/// §12: a constant input becomes one growing entry; the output is the same
/// stream shifted by D.
#[test]
fn delay_merges_constant_input() {
    let mut f = Fixture::new();
    let s = f.item("switch", "");
    let d = f.item("delay", r#"<DelayComponent Delay="0.1"/>"#);
    f.wire((s, "signal_out"), (d, "signal_in"));
    let mut sim = f.build();
    let log = run(&mut sim, 20);
    let out = sent(&log, d, "signal_out");
    // The switch updates before the delay: emitted D − 1 = 5 updates later.
    assert_eq!(out.first().map(|o| o.0), Some(5), "{out:?}");
    assert_eq!(out.len(), 15);
    let parts = sim.signal_components(EntityId(d)).expect("delay");
    let Logic::Delay(delay) = &parts.0[0].kind else {
        panic!("delay");
    };
    assert_eq!(delay.queued(), 1, "one merged entry");
}

/// signal-components.md §26.3.
#[test]
fn memory_latch() {
    let mut f = Fixture::new();
    let s = f.item("switch", "");
    let t = f.item("terminal", "");
    let m = f.item("memory", "");
    let lamp = f.item("lamp", "");
    f.wire((s, "signal_out"), (m, "lock_state"));
    f.wire((t, "signal_out"), (m, "signal_in"));
    f.wire((m, "signal_out"), (lamp, "set_state"));
    let mut sim = f.build();
    run(&mut sim, 1);
    assert!(lamp_on(&sim, lamp), "an empty value counts as on");
    assert!(sim.enter_terminal_text(EntityId(t), "0"));
    run(&mut sim, 1);
    assert!(!lamp_on(&sim, lamp));
    // Switch off: "0" every tick → not writeable.
    assert!(sim.press_controller(EntityId(s)));
    run(&mut sim, 1);
    sim.enter_terminal_text(EntityId(t), "1");
    let log = run(&mut sim, 2);
    assert!(!lamp_on(&sim, lamp));
    assert!(sent(&log, m, "signal_out").iter().all(|(_, v)| v == "0"));
}

/// signal-components.md §26.4.
#[test]
fn and_gate_with_time_frame() {
    let mut f = Fixture::new();
    let a = f.item("src", "");
    let b = f.item("src", "");
    let g = f.item("and", r#"<AndComponent TimeFrame="0.5"/>"#);
    f.wire((a, "signal_out"), (g, "signal_in1"));
    f.wire((b, "signal_out"), (g, "signal_in2"));
    let mut sim = f.build();
    sim.send_signal(EntityId(a), "signal_out", "1");
    let mut log = run(&mut sim, 20);
    sim.send_signal(EntityId(b), "signal_out", "1");
    log.extend(run(&mut sim, 15));
    let out = sent(&log, g, "signal_out");
    let ones: Vec<u64> = out.iter().filter(|(_, v)| v == "1").map(|o| o.0).collect();
    assert_eq!(ones, (20..30).collect::<Vec<_>>());
    assert_eq!(out[0], (0, "0".to_owned()));
}

/// §2: `"0"` does not refresh an input; an empty value does.
#[test]
fn gate_ignores_zero() {
    let mut f = Fixture::new();
    let a = f.item("src", "");
    let b = f.item("src", "");
    let g = f.item("and", "");
    f.wire((a, "signal_out"), (g, "signal_in1"));
    f.wire((b, "signal_out"), (g, "signal_in2"));
    let mut sim = f.build();
    sim.send_signal(EntityId(a), "signal_out", "0");
    sim.send_signal(EntityId(b), "signal_out", "");
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, g, "signal_out")[0].1, "0");
    sim.send_signal(EntityId(a), "signal_out", "x");
    sim.send_signal(EntityId(b), "signal_out", "");
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, g, "signal_out")[0].1, "1");
}

/// §4 example, NOT forwarding, multiplexer selection.
#[test]
fn arithmetic_not_and_mux() {
    let mut f = Fixture::new();
    let a = f.item("src", "");
    let b = f.item("src", "");
    let add = f.item("adder", "");
    let not = f.item("not", "");
    let mux = f.item("mux", "");
    let t = f.item("terminal", "");
    f.wire((a, "signal_out"), (add, "signal_in1"));
    f.wire((b, "signal_out"), (add, "signal_in2"));
    f.wire((a, "signal_out"), (not, "signal_in"));
    f.wire((a, "signal_out"), (mux, "signal_in1"));
    f.wire((b, "signal_out"), (mux, "signal_in0"));
    f.wire((mux, "signal_out"), (t, "signal_in"));
    let mut sim = f.build();
    sim.send_signal(EntityId(a), "signal_out", "0.1");
    sim.send_signal(EntityId(b), "signal_out", "0.2");
    let log = run(&mut sim, 2);
    assert_eq!(sent(&log, add, "signal_out"), vec![(0, "0.3".to_owned())]);
    assert_eq!(
        sent(&log, not, "signal_out").len(),
        1,
        "no output when idle"
    );
    assert_eq!(sent(&log, not, "signal_out")[0].1, "0");
    assert_eq!(terminal_lines(&sim, t), vec!["0.2".to_owned()]);
    assert!(sim.deliver_signal(EntityId(mux), "set_input", "1"));
    sim.send_signal(EntityId(a), "signal_out", "picked");
    assert_eq!(
        terminal_lines(&sim, t).last().map(String::as_str),
        Some("picked")
    );
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, mux, "selected_input_out")[0].1, "1");
    // Skip-empty move: input 2 has no wire, so a move of +1 wraps to 0.
    sim.deliver_signal(EntityId(mux), "move_input", "1");
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, mux, "selected_input_out")[0].1, "0");
}

/// signals.md §17.2: an endless relay loop advances 10 sends per tick
/// through the deferred stage.
#[test]
fn endless_loop_is_deferred() {
    let mut f = Fixture::new();
    let b = f.item("src", "");
    let r1 = f.item("relay", r#"<RelayComponent IsOn="true"/>"#);
    let r2 = f.item("relay", r#"<RelayComponent IsOn="true"/>"#);
    f.wire((b, "signal_out"), (r1, "signal_in1"));
    f.wire((r1, "signal_out1"), (r2, "signal_in1"));
    f.wire((r2, "signal_out1"), (r1, "signal_in1"));
    let mut sim = f.build();
    sim.send_signal(EntityId(b), "signal_out", "1");
    let first = sim.take_signal_log();
    assert_eq!(first.len(), 10, "B plus nine relay sends; the 11th waits");
    assert_eq!(first.last().map(|s| s.step), Some(10));
    assert_eq!(sim.signal_stats().deferred, 1);
    let log = run(&mut sim, 1);
    let looping = |log: &[SentSignal]| {
        log.iter()
            .filter(|s| s.connection == "signal_out1")
            .map(|s| (s.deferred, s.step))
            .collect::<Vec<_>>()
    };
    assert!(
        looping(&log).is_empty(),
        "the coroutine only yields this tick"
    );
    for _ in 0..3 {
        let log = run(&mut sim, 1);
        let walks = looping(&log);
        assert_eq!(walks.len(), 11, "{walks:?}");
        assert_eq!(walks[0], (true, 0));
        assert_eq!(walks[10], (false, 10));
    }
    assert_eq!(sim.signal_stats().dropped, 0);
}

/// signals.md §17.3: parallel wires deliver twice only when something was
/// appended in between.
#[test]
fn parallel_wires() {
    let build = |wired: bool| {
        let mut f = Fixture::new();
        let b = f.item("src", "");
        let r = f.item("relay", r#"<RelayComponent IsOn="true"/>"#);
        let lamp = f.item("lamp", "");
        f.wire((b, "signal_out"), (r, "signal_in1"));
        f.wire((b, "signal_out"), (r, "signal_in1"));
        if wired {
            f.wire((r, "signal_out1"), (lamp, "toggle"));
        }
        let mut sim = f.build();
        sim.send_signal(EntityId(b), "signal_out", "1");
        let log = sim.take_signal_log();
        (sent(&log, r, "signal_out1").len(), lamp_on(&sim, lamp))
    };
    assert_eq!(build(true), (2, false), "toggled twice");
    assert_eq!(build(false), (1, false), "second wire skipped");
}

/// signals.md §17.4: a junction-box network is crossed in one hop.
#[test]
fn junction_box_pass_through() {
    let mut f = Fixture::new();
    let b = f.item("src", "");
    let jb1 = f.item("jb", "");
    let jb2 = f.item("jb", "");
    let l = f.item("lamp", "");
    let m = f.item("lamp", "");
    f.wire((b, "signal_out"), (jb1, "signal_0"));
    f.wire((jb1, "signal_0"), (jb2, "signal_0"));
    f.wire((jb2, "signal_0"), (l, "toggle"));
    f.wire((jb1, "signal_0"), (m, "toggle"));
    let mut sim = f.build();
    sim.send_signal(EntityId(b), "signal_out", "1");
    assert!(lamp_on(&sim, l));
    assert!(lamp_on(&sim, m));
    let log = sim.take_signal_log();
    assert_eq!(log.len(), 1, "one send: {log:?}");
    // A broken box passes nothing.
    sim.set_item_condition(EntityId(jb1), 0.0);
    sim.send_signal(EntityId(b), "signal_out", "1");
    assert!(lamp_on(&sim, l));
}

/// doors.md §5.2: toggle input, `state_out` every tick, then the
/// repairable's `condition_out`.
#[test]
fn door_signals() {
    let mut f = Fixture::new();
    f.extra = r#"<Gap ID="99" rect="-10,112,24,208" horizontal="false"/>"#.into();
    let door = f.item_at("door", r#"<Door IsOpen="False"/>"#, "-10,112,24,208");
    let mut sim = f.build();
    let log = run(&mut sim, 1);
    let door_log: Vec<(&str, &str)> = log
        .iter()
        .filter(|s| s.item == EntityId(door))
        .map(|s| (s.connection.as_str(), s.value.as_str()))
        .collect();
    assert_eq!(door_log, [("state_out", "0"), ("condition_out", "100")]);
    assert!(sim.deliver_signal(EntityId(door), "toggle", "1"));
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, door, "state_out")[0].1, "1");
    // A circuit (no sender) passes the cooldown check: toggles again.
    sim.deliver_signal(EntityId(door), "toggle", "1");
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, door, "state_out")[0].1, "0");
    sim.deliver_signal(EntityId(door), "set_state", "false");
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, door, "state_out")[0].1, "1", "\"false\" is true");
    sim.set_item_condition(EntityId(door), 0.0);
    let log = run(&mut sim, 1);
    assert!(sent(&log, door, "state_out").is_empty());
    assert_eq!(sent(&log, door, "condition_out")[0].1, "0");
}

/// Power signals (relay `state_out`) are delivered for real.
#[test]
fn power_signals_reach_receivers() {
    let mut f = Fixture::new();
    let r = f.item("relay", r#"<RelayComponent IsOn="true"/>"#);
    let t = f.item("terminal", "");
    f.wire((r, "state_out"), (t, "signal_in"));
    let mut sim = f.build();
    run(&mut sim, 2);
    assert_eq!(
        terminal_lines(&sim, t),
        vec!["1".to_owned(), "1".to_owned()]
    );
    sim.deliver_signal(EntityId(r), "toggle", "1");
    run(&mut sim, 1);
    assert_eq!(
        terminal_lines(&sim, t).last().map(String::as_str),
        Some("0")
    );
}

/// signals.md §11: same channel receives, another channel does not.
#[test]
fn wifi_channels() {
    let mut f = Fixture::new();
    let s = f.item("src", "");
    let a = f.item("wifi", "");
    let b = f.item("wifi", "");
    let c = f.item("wifi", r#"<WifiComponent Channel="1"/>"#);
    let tb = f.item("terminal", "");
    let tc = f.item("terminal", "");
    f.wire((s, "signal_out"), (a, "signal_in"));
    f.wire((b, "signal_out"), (tb, "signal_in"));
    f.wire((c, "signal_out"), (tc, "signal_in"));
    let mut sim = f.build();
    sim.send_signal(EntityId(s), "signal_out", "hello");
    assert_eq!(terminal_lines(&sim, tb), vec!["hello".to_owned()]);
    assert!(terminal_lines(&sim, tc).is_empty());
    let log = sim.take_signal_log();
    let step = log.iter().find(|e| e.item == EntityId(b)).map(|e| e.step);
    assert_eq!(step, Some(3), "one wifi hop costs two steps");
}

/// §22, §23: water and oxygen detectors read their hull.
#[test]
fn water_and_oxygen_detectors() {
    let mut f = Fixture::new();
    let w = f.item_at("water", "", "-4,-480,8,8");
    let o = f.item_at("oxygen", "", "0,0,8,8");
    // Hull 1 is 1000 × 1000 from y = 500 down to −500; a quarter full.
    f.extra.clear();
    let mut sim = f.build();
    let hull = sim
        .world()
        .resource::<abyssal_sim::sim::EntityOrder>()
        .hulls[0];
    {
        let world = sim.world_mut();
        let mut h = world
            .get_mut::<abyssal_sim::sim::HullState>(hull)
            .expect("hull");
        h.set_water(250_000.0);
    }
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, w, "signal_out")[0].1, "1");
    let pct: i32 = sent(&log, w, "water_%")[0].1.parse().expect("int");
    assert!((24..=26).contains(&pct), "{pct}");
    assert_eq!(sent(&log, w, "high_pressure")[0].1, "0");
    assert_eq!(sent(&log, o, "signal_out")[0].1, "100");
    assert_eq!(sent(&log, o, "low_oxygen")[0].1, "0");
}

/// §25.2: `Signals` is split on `;`, entries untrimmed, empty entries
/// filled from the button definitions.
#[test]
fn button_terminal_signals() {
    let mut f = Fixture::new();
    let t = f.item("bterm", r#"<ButtonTerminal Signals=" x, y;"/>"#);
    let u = f.item("bterm", r#"<ButtonTerminal Signals=""/>"#);
    let mut sim = f.build();
    assert!(sim.press_terminal_button(EntityId(t), 0));
    assert!(sim.press_terminal_button(EntityId(t), 1));
    assert!(sim.press_terminal_button(EntityId(u), 1));
    let log = sim.take_signal_log();
    assert_eq!(sent(&log, t, "signal_out1")[0].1, " x, y");
    assert_eq!(sent(&log, t, "signal_out2")[0].1, "b");
    assert_eq!(sent(&log, u, "signal_out2")[0].1, "b");
}

/// §25.4: `RequirePower` blocks presses without power or without a
/// powered component; a panel (even unwired) is what "has connections"
/// means.
#[test]
fn controller_power_and_panel() {
    let mut f = Fixture::new();
    let plain = f.item("button", "");
    let powered = f.item("pbutton", "");
    let none = f.item("nbutton", "");
    let panelless = f.item("panelless", "");
    let switch = f.item("switch", "");
    let mut sim = f.build();
    for id in [plain, powered, none] {
        sim.press_controller(EntityId(id));
    }
    let log = sim.take_signal_log();
    assert_eq!(sent(&log, plain, "signal_out").len(), 1);
    assert!(sent(&log, powered, "signal_out").is_empty(), "no voltage");
    assert!(sent(&log, none, "signal_out").is_empty(), "no powered part");
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, switch, "signal_out")[0].1, "1");
    assert!(log.iter().all(|s| s.item != EntityId(panelless)));
}

/// signals.md §7.1: plain powered components, steering (except its own
/// inputs) and engines (default first) take the generic inputs; sensors
/// keep them on their own active flag.
#[test]
fn generic_inputs() {
    let mut f = Fixture::new();
    let fan = f.item("fan", "");
    let helm = f.item("helm", "");
    let engine = f.item("engine", "");
    let w = f.item("wdet", "");
    let mut sim = f.build();
    let active = |sim: &Simulation, id: u16| {
        sim.power()
            .first_device(EntityId(id))
            .expect("device")
            .is_active()
    };
    sim.deliver_signal(EntityId(fan), "set_state", "1");
    assert!(active(&sim, fan));
    sim.deliver_signal(EntityId(fan), "toggle", "1");
    assert!(!active(&sim, fan));
    sim.deliver_signal(EntityId(fan), "toggle", "0");
    assert!(!active(&sim, fan), "\"0\" does not toggle");
    sim.deliver_signal(EntityId(fan), "set_state", "false");
    assert!(active(&sim, fan), "\"false\" is true");
    let helm_was = active(&sim, helm);
    sim.deliver_signal(EntityId(helm), "velocity_in", "1,1");
    assert_eq!(active(&sim, helm), helm_was, "steering's own input");
    sim.deliver_signal(EntityId(helm), "toggle", "1");
    assert_eq!(active(&sim, helm), !helm_was);
    sim.deliver_signal(EntityId(engine), "set_active", "1");
    assert!(active(&sim, engine));
    sim.deliver_signal(EntityId(engine), "set_active", "0");
    assert!(!active(&sim, engine));
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, w, "signal_out").len(), 1);
    sim.deliver_signal(EntityId(w), "set_state", "0");
    let log = run(&mut sim, 2);
    assert!(sent(&log, w, "signal_out").is_empty(), "inactive sensor");
}

/// §25.5: the percentage of the max condition without the repair
/// multiplier, sent also while broken.
#[test]
fn repairable_condition_out() {
    let mut f = Fixture::new();
    let plain = f.item("rep", "");
    let boosted = f.item_at("rep", "", r#"0,0,8,8" MaxRepairConditionMultiplier="2"#);
    let mut sim = f.build();
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, plain, "condition_out")[0].1, "100");
    assert_eq!(sent(&log, boosted, "condition_out")[0].1, "200");
    sim.set_item_condition(EntityId(boosted), 150.5);
    sim.set_item_condition(EntityId(plain), 33.9);
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, boosted, "condition_out")[0].1, "150");
    assert_eq!(sent(&log, plain, "condition_out")[0].1, "33");
    sim.set_item_condition(EntityId(plain), 0.0);
    let log = run(&mut sim, 1);
    assert_eq!(sent(&log, plain, "condition_out")[0].1, "0");
}

/// signals.md §11.4 step 4: a receiver whose `signal_in` is already on
/// the source's trail is skipped completely, so a wifi loop delivers once.
#[test]
fn wifi_loop_skips_receiver() {
    let mut f = Fixture::new();
    let s = f.item("src", "");
    let a = f.item("wifi", "");
    let b = f.item("wifi", "");
    let c = f.item("wifi", "");
    let tb = f.item("terminal", "");
    f.wire((s, "signal_out"), (a, "signal_in"));
    f.wire((b, "signal_out"), (tb, "signal_in"));
    f.wire((c, "signal_out"), (a, "signal_in"));
    let mut sim = f.build();
    sim.send_signal(EntityId(s), "signal_out", "hello");
    assert_eq!(terminal_lines(&sim, tb), vec!["hello".to_owned()]);
    assert_eq!(sim.signal_stats().deferred, 0);
}

/// signals.md §9.2: a broken junction box in the chain cuts what lies
/// behind it; boxes before it still pass the signal.
#[test]
fn broken_junction_box_cuts_chain() {
    let mut f = Fixture::new();
    let b = f.item("src", "");
    let jb1 = f.item("jb", "");
    let jb2 = f.item("jb", "");
    let l = f.item("lamp", "");
    let m = f.item("lamp", "");
    f.wire((b, "signal_out"), (jb1, "signal_0"));
    f.wire((jb1, "signal_0"), (jb2, "signal_0"));
    f.wire((jb2, "signal_0"), (l, "toggle"));
    f.wire((jb1, "signal_0"), (m, "toggle"));
    let mut sim = f.build();
    sim.set_item_condition(EntityId(jb2), 0.0);
    sim.send_signal(EntityId(b), "signal_out", "1");
    assert!(!lamp_on(&sim, l));
    assert!(lamp_on(&sim, m));
}
