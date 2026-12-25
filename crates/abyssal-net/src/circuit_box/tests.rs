// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Every operation of a circuit box, written and read back.

use super::*;
use crate::bitstream::{BitReader, BitWriter};
use crate::codec::{ReadCodec, WriteCodec};

fn wire() -> WantedWire {
    WantedWire {
        color: [1, 2, 3],
        start: WireEnd {
            name: "signal_in1".to_owned(),
            component: None,
        },
        end: WireEnd {
            name: "signal_in".to_owned(),
            component: Some(7),
        },
        prefab: 99,
    }
}

fn label() -> Label {
    Label {
        size: LabelSize {
            id: 4,
            position: [1.0, -2.0],
            size: [256.0, 128.0],
        },
        text: LabelText {
            id: 4,
            color: [9, 8, 7],
            header: "head".to_owned(),
            body: "text".to_owned(),
        },
    }
}

fn names() -> PinNames {
    PinNames {
        node: PinNode::Output,
        names: vec![("signal_out1".to_owned(), "lamp".to_owned())],
    }
}

fn moved() -> Moved {
    Moved {
        components: vec![1, 2],
        nodes: vec![PinNode::Input],
        labels: vec![3],
        amount: [16.0, -32.0],
    }
}

/// Behind the header of an item event the body does not begin with a byte of its own.
const BEFORE: u32 = 5;

#[test]
fn what_a_server_says_round_trips() {
    let made = MadeWire {
        wire: wire(),
        id: 2,
        item: Some(300),
    };
    let placed = PlacedComponent {
        item: 500,
        resource: 77,
        id: 1,
        position: [5.0, 6.0],
    };
    let everything = Everything {
        components: vec![placed.clone(), placed.clone()],
        wires: vec![made.clone(), MadeWire::default()],
        labels: vec![label()],
        names: vec![names()],
        input: [-512.0, 0.0],
        output: [512.0, 0.0],
    };
    let selection = Selection {
        components: vec![(1, Some(40)), (2, None)],
        wires: vec![(2, None)],
        nodes: vec![(PinNode::Input, None), (PinNode::Output, Some(40))],
        labels: Vec::new(),
    };
    let all = [
        BoxNews::ComponentPlaced(placed),
        BoxNews::Moved(moved()),
        BoxNews::WireMade(made),
        BoxNews::WiresRemoved(vec![1, 65535]),
        BoxNews::Selection(selection),
        BoxNews::ComponentsRemoved(vec![]),
        BoxNews::LabelEdited(label().text),
        BoxNews::LabelAdded(label()),
        BoxNews::LabelsRemoved(vec![4]),
        BoxNews::LabelResized(label().size),
        BoxNews::PinsRenamed(names()),
        BoxNews::Everything(Box::new(everything)),
    ];
    for news in all {
        let mut w = BitWriter::new();
        w.write_ranged_i32(1, 0, (1 << BEFORE) - 1);
        news.clone().code(&mut WriteCodec(&mut w)).expect("writes");
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        r.read_ranged_i32(0, (1 << BEFORE) - 1).expect("reads");
        let mut read = BoxNews::WiresRemoved(Vec::new());
        read.code(&mut ReadCodec(&mut r)).expect("reads");
        assert_eq!(read, news);
    }
}

#[test]
fn what_a_client_asks_round_trips() {
    let all = [
        BoxWish::PlaceComponent(12, [1.0, 2.0]),
        BoxWish::Move(moved()),
        BoxWish::MakeWire(wire()),
        BoxWish::RemoveWires(vec![2]),
        BoxWish::SelectNodes(SelectNodes {
            components: vec![1],
            nodes: vec![PinNode::Output],
            labels: vec![],
            overwrite: true,
            character: 40,
        }),
        BoxWish::SelectWires(SelectWires {
            wires: vec![],
            overwrite: true,
            character: 40,
        }),
        BoxWish::RemoveComponents(vec![3]),
        BoxWish::EditLabel(label().text),
        BoxWish::AddLabel(WantedLabel {
            header: "label".to_owned(),
            ..WantedLabel::default()
        }),
        BoxWish::RemoveLabels(vec![4]),
        BoxWish::ResizeLabel(label().size),
        BoxWish::RenamePins(names()),
    ];
    for wish in all {
        let mut w = BitWriter::new();
        wish.clone().code(&mut WriteCodec(&mut w)).expect("writes");
        let bytes = w.finish();
        let mut read = BoxWish::RemoveWires(Vec::new());
        let mut r = BitReader::new(&bytes);
        read.code(&mut ReadCodec(&mut r)).expect("reads");
        assert_eq!(read, wish);
    }
}

/// The layout by hand: the bit field (list length 1 in 16 bits, 7 to a byte, the last one
/// marked), then the fields that are no bits.
#[test]
fn removed_wires_have_the_original_layout() {
    let mut w = BitWriter::new();
    let mut news = BoxNews::WiresRemoved(vec![0x0203]);
    news.code(&mut WriteCodec(&mut w)).expect("writes");
    assert_eq!(w.finish(), [5, 1, 0, 0x80, 0x03, 0x02]);
}

#[test]
fn hostile_messages_fail() {
    for bytes in [&[1u8, 0x80][..], &[5, 0x7F, 0x7F, 0x83], &[200], &[]] {
        let mut r = BitReader::new(bytes);
        let mut read = BoxNews::WiresRemoved(Vec::new());
        assert!(read.code(&mut ReadCodec(&mut r)).is_err(), "{bytes:?}");
    }
}
