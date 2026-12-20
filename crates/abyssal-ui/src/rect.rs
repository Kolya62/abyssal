// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Integer rectangles, anchors, pivots and the rect-transform maths.
//! Rules: `docs/specs/gui-layout.md` §1, §2.2–2.3.

/// An integer rectangle: x, y, width, height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Rect {
    /// Left.
    pub x: i32,
    /// Top.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl Rect {
    /// A rectangle.
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// Right edge (exclusive).
    pub fn right(self) -> i32 {
        self.x + self.w
    }

    /// Bottom edge (exclusive).
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }

    /// Centre, with integer division.
    pub fn center(self) -> [i32; 2] {
        [self.x + self.w / 2, self.y + self.h / 2]
    }

    /// Inclusive on the left/top edge, exclusive on the right/bottom edge.
    pub fn contains(self, p: [f32; 2]) -> bool {
        p[0] >= self.x as f32
            && p[0] < self.right() as f32
            && p[1] >= self.y as f32
            && p[1] < self.bottom() as f32
    }

    /// The overlap (empty if none).
    pub fn intersect(self, other: Self) -> Self {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        if x1 <= x0 || y1 <= y0 {
            Self::new(x0, y0, 0, 0)
        } else {
            Self::new(x0, y0, x1 - x0, y1 - y0)
        }
    }

    /// True if width or height is not positive.
    pub fn is_empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    /// As floats for drawing.
    pub fn to_f32(self) -> [f32; 4] {
        [self.x as f32, self.y as f32, self.w as f32, self.h as f32]
    }
}

/// One of the nine anchor / pivot positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Anchor {
    /// Top left.
    #[default]
    TopLeft,
    /// Top centre.
    TopCenter,
    /// Top right.
    TopRight,
    /// Centre left.
    CenterLeft,
    /// Centre.
    Center,
    /// Centre right.
    CenterRight,
    /// Bottom left.
    BottomLeft,
    /// Bottom centre.
    BottomCenter,
    /// Bottom right.
    BottomRight,
}

impl Anchor {
    /// All values in the order of their numeric value.
    pub const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::CenterLeft,
        Self::Center,
        Self::CenterRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];

    /// Column (0 left, 1 centre, 2 right) and row (0 top, 1 centre, 2 bottom).
    pub fn cell(self) -> (u8, u8) {
        let i = self as u8;
        (i % 3, i / 3)
    }

    /// Parses the exact member name or its number (XML attributes are
    /// case-sensitive, `gui-layout.md` §11.4).
    pub fn parse_exact(value: &str) -> Option<Self> {
        let v = value.trim();
        if let Ok(n) = v.parse::<usize>() {
            return Self::ALL.get(n).copied();
        }
        Self::ALL.into_iter().find(|a| format!("{a:?}") == v)
    }

    /// The point of `parent` this anchor names (integer division for
    /// centres).
    pub fn point(self, parent: Rect) -> [i32; 2] {
        let (col, row) = self.cell();
        let x = match col {
            0 => parent.x,
            1 => parent.x + parent.w / 2,
            _ => parent.x + parent.w,
        };
        let y = match row {
            0 => parent.y,
            1 => parent.y + parent.h / 2,
            _ => parent.y + parent.h,
        };
        [x, y]
    }

    /// Offset of the top-left corner from the pivot point for an element of
    /// `size`: 0, −(w/2) or −w per axis.
    pub fn pivot_offset(self, size: [i32; 2]) -> [i32; 2] {
        let (col, row) = self.cell();
        let along = |cell: u8, len: i32| match cell {
            0 => 0,
            1 => -(len / 2),
            _ => -len,
        };
        [along(col, size[0]), along(row, size[1])]
    }

    /// Offsets point away from the anchor: x is negated in the right column,
    /// y in the bottom row.
    pub fn mirror(self, offset: [i32; 2]) -> [i32; 2] {
        let (col, row) = self.cell();
        [
            if col == 2 { -offset[0] } else { offset[0] },
            if row == 2 { -offset[1] } else { offset[1] },
        ]
    }
}

/// What a relative size is relative to (`gui-layout.md` §2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScaleBasis {
    /// Width of the parent for x, height for y.
    #[default]
    Normal,
    /// Both relative to the parent width.
    BothWidth,
    /// Both relative to the parent height.
    BothHeight,
    /// Both relative to the smaller side.
    Smallest,
    /// Both relative to the larger side.
    Largest,
}

impl ScaleBasis {
    /// Parses a name, ignoring case; unknown → `Normal`.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "bothwidth" => Self::BothWidth,
            "bothheight" => Self::BothHeight,
            "smallest" => Self::Smallest,
            "largest" => Self::Largest,
            _ => Self::Normal,
        }
    }

    /// The base size relative sizes multiply.
    pub fn base(self, parent: [i32; 2]) -> [i32; 2] {
        let [w, h] = parent;
        match self {
            Self::Normal => [w, h],
            Self::BothWidth => [w, w],
            Self::BothHeight => [h, h],
            Self::Smallest => [w.min(h); 2],
            Self::Largest => [w.max(h); 2],
        }
    }
}

/// Clamps to [min, max] applying max first, so min wins when min > max.
pub fn clamp_size(size: [i32; 2], min: [i32; 2], max: [i32; 2]) -> [i32; 2] {
    [
        size[0].min(max[0]).max(min[0]),
        size[1].min(max[1]).max(min[1]),
    ]
}

/// trunc(v × f) for an integer size.
pub fn scale_i(v: i32, f: f32) -> i32 {
    (v as f32 * f) as i32
}

/// Size from a relative size: trunc(base × relative) per axis, clamped.
pub fn size_from_relative(
    parent: [i32; 2],
    relative: [f32; 2],
    basis: ScaleBasis,
    min: [i32; 2],
    max: [i32; 2],
) -> [i32; 2] {
    let base = basis.base(parent);
    clamp_size(
        [scale_i(base[0], relative[0]), scale_i(base[1], relative[1])],
        min,
        max,
    )
}

/// Offsets that place an element in its parent.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Offsets {
    /// Absolute offset in pixels (mirrored away from the anchor).
    pub absolute: [i32; 2],
    /// Relative offset as a fraction of the parent rectangle (mirrored).
    pub relative: [f32; 2],
    /// Screen-space offset in pixels (never mirrored).
    pub screen: [i32; 2],
}

/// The element's rectangle (`gui-layout.md` §2.3).
pub fn place(
    parent: Rect,
    anchor: Anchor,
    pivot: Anchor,
    size: [i32; 2],
    offsets: Offsets,
) -> Rect {
    let point = anchor.point(parent);
    let pivot = pivot.pivot_offset(size);
    let absolute = anchor.mirror(offsets.absolute);
    let relative = anchor.mirror([
        scale_i(parent.w, offsets.relative[0]),
        scale_i(parent.h, offsets.relative[1]),
    ]);
    Rect::new(
        point[0] + pivot[0] + absolute[0] + relative[0] + offsets.screen[0],
        point[1] + pivot[1] + absolute[1] + relative[1] + offsets.screen[1],
        size[0],
        size[1],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_pivots_and_mirroring() {
        let parent = Rect::new(10, 20, 301, 201);
        assert_eq!(Anchor::Center.point(parent), [160, 120]);
        assert_eq!(Anchor::BottomRight.point(parent), [311, 221]);
        assert_eq!(Anchor::Center.pivot_offset([11, 7]), [-5, -3]);
        // 20 px left of and above the bottom-right corner.
        let r = place(
            parent,
            Anchor::BottomRight,
            Anchor::BottomRight,
            [50, 30],
            Offsets {
                absolute: [20, 20],
                ..Offsets::default()
            },
        );
        assert_eq!((r.right(), r.bottom()), (291, 201));
        // Centre column is not mirrored.
        let r = place(
            parent,
            Anchor::TopCenter,
            Anchor::TopCenter,
            [10, 10],
            Offsets {
                absolute: [5, 5],
                relative: [0.1, 0.1],
                ..Offsets::default()
            },
        );
        assert_eq!((r.x, r.y), (160 - 5 + 5 + 30, 20 + 5 + 20));
    }

    #[test]
    fn sizes_and_bases() {
        let parent = [300, 100];
        let max = [i32::MAX; 2];
        assert_eq!(
            size_from_relative(parent, [0.5, 0.5], ScaleBasis::Normal, [0, 0], max),
            [150, 50]
        );
        assert_eq!(
            size_from_relative(parent, [0.5, 0.5], ScaleBasis::BothHeight, [0, 0], max),
            [50, 50]
        );
        assert_eq!(
            size_from_relative(parent, [1.0, 1.0], ScaleBasis::Largest, [0, 0], max),
            [300, 300]
        );
        // min wins over max.
        assert_eq!(clamp_size([10, 10], [20, 0], [15, 5]), [20, 5]);
        assert_eq!(scale_i(7, 0.33), 2);
    }

    #[test]
    fn parsing_is_exact() {
        assert_eq!(Anchor::parse_exact("TopRight"), Some(Anchor::TopRight));
        assert_eq!(Anchor::parse_exact("topright"), None);
        assert_eq!(Anchor::parse_exact("4"), Some(Anchor::Center));
        assert_eq!(ScaleBasis::parse("BOTHheight"), ScaleBasis::BothHeight);
    }

    #[test]
    fn contains_and_intersect() {
        let r = Rect::new(0, 0, 10, 10);
        assert!(r.contains([0.0, 0.0]));
        assert!(!r.contains([10.0, 5.0]));
        assert!(r.intersect(Rect::new(20, 20, 5, 5)).is_empty());
        assert_eq!(r.intersect(Rect::new(5, 5, 10, 10)), Rect::new(5, 5, 5, 5));
    }
}
