// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Points that bend the finished picture around them, like a black hole
//! (`docs/specs/home-harbor/10-singularity.md` §4), before the
//! post-process. Without any there is no pass and no image for it.

use super::Camera;
use crate::Texture;

pub(crate) const SHADER: &str = include_str!("../../shaders/pull.wgsl");

/// So many are drawn at most.
pub const MOST: usize = 10;
/// The radius in the data is in thousandths of the screen's width.
const RADIUS: f32 = 1000.0;

/// A point that draws the picture around it together (strength above 0) or
/// blows it up (below 0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pull {
    /// Where it is (world px).
    pub position: [f32; 2],
    /// How strong.
    pub strength: f32,
    /// How far it reaches, at zoom 1 (roughly px).
    pub radius: f32,
}

/// What the shader reads.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Uniform {
    count: [f32; 4],
    points: [[f32; 4]; MOST],
}

/// The points of a frame that can be seen; of too many the strongest and
/// largest. `None`: none.
pub(super) fn uniform(pulls: &[Pull], camera: &Camera, size: (u32, u32)) -> Option<Uniform> {
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let mut seen: Vec<(f32, [f32; 4])> = Vec::new();
    for p in pulls {
        let at = camera.world_to_screen(p.position, size);
        let radius = p.radius / RADIUS * camera.zoom;
        let uv = [at[0] / w, at[1] / h];
        let high = radius * w / h;
        let inside = |v: f32, r: f32| v + r >= 0.0 && v - r <= 1.0;
        let real = radius > 0.0 && p.strength != 0.0;
        if real && inside(uv[0], radius) && inside(uv[1], high) {
            let weight = p.strength.abs() * p.radius;
            seen.push((weight, [uv[0], uv[1], radius, p.strength]));
        }
    }
    if seen.is_empty() {
        return None;
    }
    while seen.len() > MOST {
        let least = (0..seen.len()).min_by(|a, b| seen[*a].0.total_cmp(&seen[*b].0));
        seen.remove(least?);
    }
    let mut out = Uniform {
        count: [seen.len() as f32, w / h, 0.0, 0.0],
        points: [[0.0; 4]; MOST],
    };
    for (to, (_, p)) in out.points.iter_mut().zip(seen) {
        *to = p;
    }
    Some(out)
}

/// The image the pass draws into.
#[derive(Debug)]
pub(super) struct Bent {
    pub(super) size: (u32, u32),
    pub(super) image: Texture,
    pub(super) group: wgpu::BindGroup,
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAMERA: Camera = Camera {
        position: [0.0, 0.0],
        zoom: 0.5,
        rotation: 0.0,
    };

    fn pull(x: f32, strength: f32) -> Pull {
        Pull {
            position: [x, 0.0],
            strength,
            radius: 200.0,
        }
    }

    #[test]
    fn only_what_can_be_seen_and_at_most_ten() {
        let of = |list: &[Pull]| uniform(list, &CAMERA, (1000, 500));
        assert!(of(&[]).is_none());
        assert!(of(&[pull(5000.0, -1.0), pull(0.0, 0.0)]).is_none());
        let one = of(&[pull(100.0, -0.5)]).expect("one");
        assert_eq!(one.count, [1.0, 2.0, 0.0, 0.0]);
        assert_eq!(one.points[0], [0.55, 0.5, 0.1, -0.5]);
        // The weakest of eleven is left out.
        let many: Vec<Pull> = (0..11).map(|i| pull(0.0, 1.0 + i as f32)).collect();
        let many = of(&many).expect("ten");
        assert_eq!(many.count[0], 10.0);
        assert_eq!(many.points[0][3], 2.0);
    }
}
