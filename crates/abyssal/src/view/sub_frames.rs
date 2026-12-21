// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where each submarine is drawn this frame (`world-rendering.md` §1.1:
//! a sub's entities are drawn at their local position plus the sub's own
//! position; `submarine-format.md` §7.1).
//!
//! The view draws in submarine 0's frame: simulation world positions
//! minus sub 0's drift since load (`camera.md` behaviour of sub 0 is
//! unchanged). Every other sub (a linked drone or shuttle that undocked)
//! is drawn at its own body position in that frame, so its static scene
//! part moves by the offset computed here (`WorldFrame::sub_offsets`).
//! Only a translation: submarine bodies have fixed rotation (`physics.md`
//! §3.3).

use abyssal_sim::Simulation;

/// How far submarine 0 has moved since it was loaded (world units): the
/// drawn frame is the simulation's world shifted back by this.
pub fn drift(now: Option<[f32; 2]>, loaded: &[[f32; 2]]) -> [f32; 2] {
    match (now, loaded.first()) {
        (Some(now), Some(at)) => [now[0] - at[0], now[1] - at[1]],
        _ => [0.0; 2],
    }
}

/// Each submarine's draw offset: its current world position in the drawn
/// frame minus where the scene placed it (its load position). `now[k]` is
/// sub `k`'s body position (`None` = no body: drawn where loaded, i.e.
/// moving with sub 0's frame).
pub fn offsets(now: &[Option<[f32; 2]>], loaded: &[[f32; 2]], drift: [f32; 2]) -> Vec<[f32; 2]> {
    loaded
        .iter()
        .enumerate()
        .map(|(k, at)| match now.get(k).copied().flatten() {
            Some(p) => [p[0] - drift[0] - at[0], p[1] - drift[1] - at[1]],
            None => [0.0; 2],
        })
        .collect()
}

/// The draw offsets of every loaded submarine after the last tick.
pub fn sub_offsets(sim: &Simulation, loaded: &[[f32; 2]], drift: [f32; 2]) -> Vec<[f32; 2]> {
    let now: Vec<Option<[f32; 2]>> = (0..loaded.len())
        .map(|k| sim.physics().submarine_world_position(k))
        .collect();
    offsets(&now, loaded, drift)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_zero_never_moves_in_its_own_frame() {
        let loaded = [[0.0, 0.0], [1428.0, -733.0]];
        let now = [Some([10.0, -5.0]), Some([1438.0, -738.0])];
        let d = drift(now[0], &loaded);
        assert_eq!(d, [10.0, -5.0]);
        // Docked: the drone moved with sub 0, so both offsets are zero.
        assert_eq!(offsets(&now, &loaded, d), vec![[0.0, 0.0], [0.0, 0.0]]);
    }

    #[test]
    fn an_undocked_sub_is_drawn_at_its_own_position() {
        let loaded = [[0.0, 0.0], [1428.0, -733.0]];
        // Sub 0 drifted 10 right; the drone sank 200 and moved 30 left.
        let now = [Some([10.0, 0.0]), Some([1398.0, -933.0])];
        let d = drift(now[0], &loaded);
        let o = offsets(&now, &loaded, d);
        assert_eq!(o[0], [0.0, 0.0]);
        assert_eq!(o[1], [-40.0, -200.0], "relative to sub 0's frame");
        // A drawn point of the drone's scene part plus its offset is its
        // simulation position minus the drift.
        let local = [5.0, 7.0];
        let scene = [loaded[1][0] + local[0], loaded[1][1] + local[1]];
        let sim = [now[1].map_or(0.0, |p| p[0]) + local[0], -933.0 + local[1]];
        assert_eq!(
            [scene[0] + o[1][0], scene[1] + o[1][1]],
            [sim[0] - d[0], sim[1] - d[1]]
        );
    }

    #[test]
    fn subs_without_a_body_stay_where_loaded() {
        let loaded = [[0.0, 0.0], [50.0, 50.0], [9.0, 9.0]];
        let now = [Some([3.0, 4.0]), None];
        let d = drift(now[0], &loaded);
        assert_eq!(offsets(&now, &loaded, d), vec![[0.0; 2]; 3]);
        assert_eq!(drift(None, &loaded), [0.0; 2]);
        assert!(offsets(&[], &[], [0.0; 2]).is_empty());
    }
}
