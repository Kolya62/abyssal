// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use super::*;
use crate::session::tests::{handle, ids, session};

const HELD: Input = Input {
    at: [0.0; 2],
    held: true,
    pressed: false,
    clicked: false,
    secondary: false,
    on_gui: false,
    ctrl: false,
    shift: false,
    alt: false,
    space: false,
    typing: false,
    delete: false,
    copy: [false; 3],
    arrows: [0; 2],
    arrows_held: [0; 2],
    unit: 1.0,
    gui: 1.0,
};

/// Presses the button at the first point, goes to the last and lets go there.
fn drag(tool: &mut Tool, s: &mut Session, way: &[[f32; 2]], input: Input) {
    for (i, at) in way.iter().enumerate() {
        let pressed = i == 0;
        tool.update(
            s,
            &Input {
                at: *at,
                pressed,
                ..input
            },
            0.02,
        );
    }
    let up = Input {
        at: way[way.len() - 1],
        held: false,
        clicked: true,
        ..input
    };
    tool.update(s, &up, 0.02);
    // The state counts, not the moment: another frame changes nothing.
    tool.update(
        s,
        &Input {
            clicked: false,
            ..up
        },
        0.02,
    );
}

fn rect(s: &Session, id: u16) -> [i32; 4] {
    s.document().by_id(id).unwrap().rect().unwrap()
}

#[test]
fn clicks_and_rectangles_select() {
    let (mut s, mut tool) = (session(), Tool::default());
    drag(&mut tool, &mut s, &[[4.0, -4.0]], HELD);
    assert_eq!(ids(&s, s.selection.iter()), [3]);
    // With control the other one comes too, and the cable between them.
    let ctrl = Input { ctrl: true, ..HELD };
    drag(&mut tool, &mut s, &[[164.0, -4.0]], ctrl);
    assert_eq!(ids(&s, s.selection.iter()), [3, 4, 5]);
    drag(&mut tool, &mut s, &[[0.0, 100.0]], HELD);
    assert!(s.selection.is_empty());
    let way = [[-10.0, 20.0], [180.0, -30.0]];
    tool.update(&mut s, &Input { at: way[0], ..HELD }, 0.02);
    let over = Input { at: way[1], ..HELD };
    tool.update(&mut s, &over, 0.02);
    assert_eq!(ids(&s, tool.included().iter().copied()), [3, 4]);
    assert_eq!(tool.preview(&s, &over), Preview::Area(way[0], way[1]));
    tool.update(
        &mut s,
        &Input {
            held: false,
            ..over
        },
        0.02,
    );
    assert_eq!((s.selection.len(), tool.included().len()), (3, 0));
}

#[test]
fn the_selection_goes_with_the_mouse() {
    let (mut s, mut tool) = (session(), Tool::default());
    drag(&mut tool, &mut s, &[[4.0, -4.0]], HELD);
    // Less than a cell is a click.
    drag(&mut tool, &mut s, &[[4.0, -4.0], [12.0, -4.0]], HELD);
    assert_eq!((rect(&s, 3), s.history().steps().1), ([0, 0, 16, 16], 0));
    drag(&mut tool, &mut s, &[[4.0, -4.0], [40.0, -4.0]], HELD);
    assert_eq!(rect(&s, 3), [32, 0, 16, 16]);
    assert_eq!(ids(&s, s.selection.iter()), [3]);
    // Shift: not by cells. Control: a copy goes, and is selected.
    let shift = Input {
        shift: true,
        ..HELD
    };
    drag(&mut tool, &mut s, &[[40.0, -4.0], [43.0, -4.0]], shift);
    assert_eq!(rect(&s, 3), [35, 0, 16, 16]);
    let ctrl = Input { ctrl: true, ..HELD };
    drag(&mut tool, &mut s, &[[40.0, -4.0], [40.0, 30.0]], ctrl);
    assert_eq!(
        (rect(&s, 3), rect(&s, 10)),
        ([35, 0, 16, 16], [35, 32, 16, 16])
    );
    assert_eq!(ids(&s, s.selection.iter()), [10]);
}

#[test]
fn keys_delete_copy_and_nudge() {
    let (mut s, mut tool) = (session(), Tool::default());
    drag(&mut tool, &mut s, &[[4.0, -4.0]], HELD);
    let idle = Input {
        held: false,
        on_gui: true,
        ..HELD
    };
    let press = Input {
        arrows: [1, 0],
        arrows_held: [1, 0],
        ..idle
    };
    tool.update(&mut s, &press, 0.02);
    let hold = Input {
        arrows_held: [1, 0],
        ..idle
    };
    for _ in 0..30 {
        tool.update(&mut s, &hold, 0.02);
    }
    assert!(tool.nudged()[0] > 1 && rect(&s, 3)[0] == 0);
    let far = tool.nudged()[0];
    tool.update(&mut s, &idle, 0.02);
    assert_eq!((rect(&s, 3)[0], s.history().steps().1), (far, 1));
    // Who types a name does not delete a lamp.
    let delete = Input {
        delete: true,
        typing: true,
        ..idle
    };
    tool.update(&mut s, &delete, 0.02);
    assert!(s.document().by_id(3).is_some());
    let mut key = Input { ctrl: true, ..idle };
    key.copy[1] = true;
    tool.update(&mut s, &key, 0.02);
    assert!(s.document().by_id(3).is_none() && s.can_paste());
    key.copy = [false, false, true];
    tool.update(&mut s, &key, 0.02);
    assert_eq!(s.document().entities().len(), 9);
}

#[test]
fn things_are_placed() {
    let (mut s, mut tool) = (session(), Tool::default());
    let wall = s.prefabs().structure("wall").unwrap();
    tool.place(Some(Placing::Structure(wall)));
    drag(&mut tool, &mut s, &[[1.0, -201.0], [100.0, -260.0]], HELD);
    // Only its width follows the mouse; then nothing is placed any more.
    assert_eq!(rect(&s, 10), [0, -192, 96, 16]);
    assert!(tool.placing().is_none());
    // A room drawn to the left and up; Shift keeps the tool.
    tool.place(Some(Placing::Hull));
    let shift = Input {
        shift: true,
        ..HELD
    };
    drag(
        &mut tool,
        &mut s,
        &[[640.0, -640.0], [560.0, -576.0]],
        shift,
    );
    assert_eq!(rect(&s, 11), [560, -576, 80, 64]);
    assert_eq!(tool.placing(), Some(Placing::Hull));
    // Lamps come one after another until the other button is pressed.
    let lamp = s.prefabs().item("lamp").unwrap();
    tool.place(Some(Placing::Item(lamp)));
    for x in [320.0, 352.0] {
        drag(&mut tool, &mut s, &[[x + 1.0, -1.0]], HELD);
    }
    assert_eq!(
        (rect(&s, 12), rect(&s, 13)),
        ([320, 0, 16, 16], [352, 0, 16, 16])
    );
    tool.update(
        &mut s,
        &Input {
            secondary: true,
            held: false,
            ..HELD
        },
        0.02,
    );
    assert!(tool.placing().is_none());
    // Not under the interface.
    tool.place(Some(Placing::Gap));
    drag(
        &mut tool,
        &mut s,
        &[[0.0, 0.0]],
        Input {
            on_gui: true,
            ..HELD
        },
    );
    assert_eq!(s.document().entities().len(), 13);
    drag(&mut tool, &mut s, &[[700.0, -700.0], [720.0, -790.0]], HELD);
    let gap = s.document().by_id(14).unwrap();
    assert_eq!(gap.element.attr("horizontal"), Some("true"));
    tool.place(Some(Placing::SpawnPoint));
    drag(&mut tool, &mut s, &[[33.0, -33.0]], HELD);
    let point = &s.document().by_id(15).unwrap().element;
    assert_eq!(
        (point.attr("x"), point.attr("y")),
        (Some("32"), Some("-32"))
    );
    assert_eq!(s.history().steps().1, 6);
}

#[test]
fn handles_make_walls_longer() {
    let (mut s, mut tool) = (session(), Tool::default());
    s.choose(&[handle(&s, 2)], false);
    let shape = s.shapes().get(handle(&s, 2)).unwrap();
    // Only its width can be changed: a handle at each end.
    let all: Vec<_> = handles(shape).into_iter().map(|(_, p)| p).collect();
    assert_eq!(all, [[-320.0, 168.0], [320.0, 168.0]]);
    drag(&mut tool, &mut s, &[[318.0, 168.0], [370.0, 100.0]], HELD);
    assert_eq!(rect(&s, 2), [-320, 176, 688, 16]);
    drag(&mut tool, &mut s, &[[-320.0, 168.0], [900.0, 168.0]], HELD);
    assert_eq!(rect(&s, 2), [352, 176, 16, 16]);
    assert!(s.undo() && s.undo());
    assert_eq!(rect(&s, 2), [-320, 176, 640, 16]);
    assert_eq!(ids(&s, s.selection.iter()), [2]);
}
