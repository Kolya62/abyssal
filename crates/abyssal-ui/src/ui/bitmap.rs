// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Square one-bit bitmaps (QR codes): dark cells on a light square, drawn
//! with a whole number of pixels per cell so edges stay sharp.
//! Abyssal's own component (`docs/adr/0008-support-the-author-block.md`).

use super::*;

/// A square grid of cells; `true` cells are dark.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Bitmap {
    side: usize,
    cells: Vec<bool>,
    dark: Color,
    light: Color,
}

impl Bitmap {
    /// Pixels per cell that fit into `extent` pixels (at least 1). Sizes
    /// given in pixels can come back from the layout a pixel or two short
    /// (relative round trip), so up to 2 px of overflow are allowed.
    fn cell_px(&self, extent: i32) -> i32 {
        ((extent + 2) / self.side.max(1) as i32).max(1)
    }
}

impl Ui {
    /// A bitmap of `side` × `side` cells, row by row; `true` cells are dark.
    /// The bitmap is centred in the node with an integer cell size.
    pub fn bitmap(
        &mut self,
        parent: Option<NodeId>,
        layout: Layout,
        side: usize,
        cells: Vec<bool>,
    ) -> NodeId {
        let mut cells = cells;
        cells.resize(side * side, false);
        let id = self.add(
            parent,
            layout,
            Kind::Bitmap(Box::new(Bitmap {
                side,
                cells,
                dark: Color::BLACK,
                light: Color::WHITE,
            })),
        );
        if let Some(n) = self.node_mut(id) {
            n.focusable = false;
        }
        id
    }

    pub(super) fn draw_bitmap(bitmap: &Bitmap, rect: Rect, list: &mut UiDrawList) {
        if bitmap.side == 0 {
            return;
        }
        let px = bitmap.cell_px(rect.w.min(rect.h));
        let size = px * bitmap.side as i32;
        let x0 = rect.x + (rect.w - size) / 2;
        let y0 = rect.y + (rect.h - size) / 2;
        list.rect(
            [x0 as f32, y0 as f32, size as f32, size as f32],
            bitmap.light.to_f32(),
        );
        let dark = bitmap.dark.to_f32();
        // One quad per horizontal run of dark cells.
        for (row, cells) in bitmap.cells.chunks(bitmap.side).enumerate() {
            let mut col = 0;
            while col < cells.len() {
                if !cells[col] {
                    col += 1;
                    continue;
                }
                let start = col;
                while col < cells.len() && cells[col] {
                    col += 1;
                }
                list.rect(
                    [
                        (x0 + start as i32 * px) as f32,
                        (y0 + row as i32 * px) as f32,
                        ((col - start) as i32 * px) as f32,
                        px as f32,
                    ],
                    dark,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_size_is_whole_pixels() {
        let b = Bitmap {
            side: 37,
            cells: vec![false; 37 * 37],
            dark: Color::BLACK,
            light: Color::WHITE,
        };
        assert_eq!(b.cell_px(148), 4);
        assert_eq!(b.cell_px(147), 4);
        assert_eq!(b.cell_px(110), 3);
        assert_eq!(b.cell_px(150), 4);
        assert_eq!(b.cell_px(10), 1);
    }
}
