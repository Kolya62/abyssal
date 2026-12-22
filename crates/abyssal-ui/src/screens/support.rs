// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The main menu's "Support the author" block: USDT addresses with QR codes.
//! Rules: `docs/adr/0008-support-the-author-block.md`.

use qrcodegen::{QrCode, QrCodeEcc};

use crate::color::Color;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// A donation address and the network it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Address {
    /// Coin and network as shown (not translated).
    pub network: &'static str,
    /// The address.
    pub address: &'static str,
}

/// The author's USDT deposit addresses, in display order.
pub const ADDRESSES: [Address; 2] = [
    Address {
        network: "USDT · Ethereum (ERC20)",
        address: "0x90344d5ec1e91ebad797fc6c139ebf9fd56f948c",
    },
    Address {
        network: "USDT · TRON (TRC20)",
        address: "TKqySMarybT6jovvQN4CBmJKCBRCM3pzsA",
    },
];

/// Quiet zone around a QR code, in modules (the QR standard's minimum).
const QUIET_ZONE: usize = 4;

/// QR code cells of `text` including the quiet zone: (side, row-major
/// cells, `true` = dark). `None` if the text does not fit a QR code.
pub fn qr_cells(text: &str) -> Option<(usize, Vec<bool>)> {
    let qr = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let size = usize::try_from(qr.size()).ok()?;
    let side = size + 2 * QUIET_ZONE;
    let mut cells = vec![false; side * side];
    for y in 0..size {
        for x in 0..size {
            // `size` came from an i32, so the casts back cannot overflow.
            cells[(y + QUIET_ZONE) * side + x + QUIET_ZONE] = qr.get_module(x as i32, y as i32);
        }
    }
    Some((side, cells))
}

/// Splits an address into two lines of nearly equal length.
fn two_lines(address: &str) -> String {
    let chars: Vec<char> = address.chars().collect();
    let half = chars.len().div_ceil(2);
    let (a, b) = chars.split_at(half);
    format!(
        "{}\n{}",
        a.iter().collect::<String>(),
        b.iter().collect::<String>()
    )
}

/// The block's nodes.
#[derive(Debug)]
pub struct SupportBlock {
    root: NodeId,
    /// Address buttons and the address each copies.
    buttons: Vec<(NodeId, &'static str)>,
}

impl SupportBlock {
    /// Builds the block into the menu's root frame.
    pub fn build(ui: &mut Ui, parent: NodeId, texts: &dyn MenuTexts) -> Self {
        let (sw, sh) = ui.screen();
        let (sw, sh) = (sw as i32, sh as i32);
        // Whole pixels per QR module, so phones can scan it (ADR 0008).
        let module = ((sh as f32 * 0.0037).round() as i32).max(2);
        let codes: Vec<_> = ADDRESSES.iter().map(|a| (a, qr_cells(a.address))).collect();
        let qr_side = codes
            .iter()
            .filter_map(|(_, c)| c.as_ref().map(|(side, _)| *side as i32))
            .max()
            .unwrap_or(0)
            * module;
        let pad = (sh as f32 * 0.008).round() as i32;
        let heading_h = (sh as f32 * 0.035).round() as i32;
        let warning_h = (sh as f32 * 0.045).round() as i32;
        let width = (sw as f32 * 0.26).round() as i32;
        let inner_w = width - 2 * pad;
        let rows = ADDRESSES.len() as i32;
        let height = 2 * pad + heading_h + rows * (qr_side + pad) + warning_h;

        let root = ui.frame(
            Some(parent),
            Layout::abs(width, height)
                .anchor(Anchor::TopRight)
                .rel_offset(0.004, 0.015),
            StyleRef::Named("InnerFrame"),
        );
        let column = ui.group(
            Some(root),
            Layout::abs(inner_w, height - 2 * pad).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(column, pad, 0.0, false);

        let heading = ui.text(
            Some(column),
            Layout::abs(inner_w, heading_h),
            &texts.own("support-title", &[]),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(heading, Some("SubHeadingFont"), false, None);

        let text_w = inner_w - qr_side - pad;
        let tip = texts.own("support-copy", &[]);
        let bright = ui
            .resources()
            .styles
            .color("TextColorBright")
            .unwrap_or(Color::WHITE);
        let mut buttons = Vec::new();
        for (address, code) in codes {
            let row = ui.group(
                Some(column),
                Layout::abs(inner_w, qr_side),
                true,
                Anchor::CenterLeft,
            );
            ui.set_group(row, pad, 0.0, false);
            match code {
                Some((side, cells)) => {
                    ui.bitmap(Some(row), Layout::abs(qr_side, qr_side), side, cells);
                }
                None => {
                    tracing::error!("address {} does not fit a QR code", address.address);
                    let gap = ui.frame(Some(row), Layout::abs(qr_side, qr_side), StyleRef::None);
                    ui.set_focusable(gap, false);
                }
            }
            // Network line and address as one block, centred on the QR
            // code vertically.
            let network_h = qr_side / 4;
            let address_h = qr_side * 2 / 5;
            let cell = ui.frame(Some(row), Layout::abs(text_w, qr_side), StyleRef::None);
            ui.set_focusable(cell, false);
            let info = ui.group(
                Some(cell),
                Layout::abs(text_w, network_h + address_h).anchor(Anchor::CenterLeft),
                false,
                Anchor::TopLeft,
            );
            let network = ui.text(
                Some(info),
                Layout::abs(text_w, network_h),
                address.network,
                Alignment::BOTTOM_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(network, Some("Font"), false, None);
            // Line up with the address label, which has no padding.
            ui.set_text_padding(network, [0.0; 4]);
            let button = ui.button(
                Some(info),
                Layout::abs(text_w, address_h),
                &two_lines(address.address),
                Alignment::CENTER_LEFT,
                StyleRef::None,
            );
            ui.set_text_options(button, Some("MonospacedFont"), false, None);
            ui.set_text_color(button, bright);
            ui.set_tooltip(button, Some(tip.clone()));
            buttons.push((button, address.address));
        }

        let warning = ui.text(
            Some(column),
            Layout::abs(inner_w, warning_h),
            &texts.own("support-warning", &[]),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(warning, Some("SmallFont"), true, None);
        // Brighter than `TextColorDim`: losing a transfer is worse than a
        // busy corner.
        ui.set_text_color(warning, Color::WHITE.mul_alpha(0.7));

        Self { root, buttons }
    }

    /// Shows or hides the block.
    pub fn set_visible(&self, ui: &mut Ui, visible: bool) {
        ui.set_visible(self.root, visible);
    }

    /// Copies an address when its button is clicked.
    pub fn update(&self, ui: &mut Ui, events: &[UiEvent]) {
        for event in events {
            let UiEvent::Clicked(id) = event else {
                continue;
            };
            if let Some((button, address)) = self.buttons.iter().find(|(b, _)| b == id) {
                ui.copy_to_clipboard(address);
                let green = ui.resources().styles.color("Green");
                ui.flash(*button, green);
                tracing::info!("copied support address {address}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Base58 alphabet used by TRON addresses.
    const BASE58: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

    fn base58_decode(text: &str) -> Option<Vec<u8>> {
        // Big-endian base-256 digits of the number.
        let mut bytes: Vec<u8> = Vec::new();
        for c in text.bytes() {
            let mut carry = BASE58.iter().position(|&a| a == c)? as u32;
            for b in bytes.iter_mut().rev() {
                carry += u32::from(*b) * 58;
                *b = (carry & 0xff) as u8;
                carry >>= 8;
            }
            while carry > 0 {
                bytes.insert(0, (carry & 0xff) as u8);
                carry >>= 8;
            }
        }
        Some(bytes)
    }

    #[test]
    fn tron_address_is_valid() {
        let tron = ADDRESSES
            .iter()
            .find(|a| a.network.contains("TRC20"))
            .expect("TRON address");
        let bytes = base58_decode(tron.address).expect("base58");
        assert_eq!(bytes.len(), 25);
        assert_eq!(bytes[0], 0x41, "TRON mainnet prefix");
        // base58check: the last 4 bytes start the double SHA-256 of the rest.
        let check = sha256(&sha256(&bytes[..21]));
        assert_eq!(&check[..4], &bytes[21..], "checksum");
    }

    /// SHA-256 (FIPS 180-4), only for the checksum test.
    fn sha256(data: &[u8]) -> [u8; 32] {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut h: [u32; 8] = [
            0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
            0x5be0cd19,
        ];
        let mut msg = data.to_vec();
        msg.push(0x80);
        while msg.len() % 64 != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
        for block in msg.chunks(64) {
            let mut w = [0u32; 64];
            for (i, word) in block.chunks(4).enumerate() {
                w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16]
                    .wrapping_add(s0)
                    .wrapping_add(w[i - 7])
                    .wrapping_add(s1);
            }
            let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
            for i in 0..64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ (!e & g);
                let t1 = hh
                    .wrapping_add(s1)
                    .wrapping_add(ch)
                    .wrapping_add(K[i])
                    .wrapping_add(w[i]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let t2 = s0.wrapping_add(maj);
                hh = g;
                g = f;
                f = e;
                e = d.wrapping_add(t1);
                d = c;
                c = b;
                b = a;
                a = t1.wrapping_add(t2);
            }
            for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
                *x = x.wrapping_add(y);
            }
        }
        let mut out = [0u8; 32];
        for (chunk, word) in out.chunks_mut(4).zip(h) {
            chunk.copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    #[test]
    fn sha256_known_answer() {
        let d = sha256(b"abc");
        assert_eq!(d[..4], [0xba, 0x78, 0x16, 0xbf]);
        assert_eq!(d[28..], [0xf2, 0x00, 0x15, 0xad]);
    }

    #[test]
    fn ethereum_address_is_well_formed() {
        let eth = ADDRESSES
            .iter()
            .find(|a| a.network.contains("ERC20"))
            .expect("Ethereum address");
        let hex = eth.address.strip_prefix("0x").expect("0x prefix");
        assert_eq!(hex.len(), 40);
        assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn qr_codes_fit_version_3() {
        for a in ADDRESSES {
            let (side, cells) = qr_cells(a.address).expect("fits");
            // Version 3 is 29 modules, plus the quiet zone on both sides.
            assert_eq!(side, 29 + 2 * QUIET_ZONE, "{}", a.address);
            assert_eq!(cells.len(), side * side);
            // The quiet zone is light.
            assert!(cells[..side * QUIET_ZONE].iter().all(|c| !c));
        }
    }

    #[test]
    fn addresses_split_in_two_lines() {
        assert_eq!(two_lines("abcde"), "abc\nde");
    }
}
