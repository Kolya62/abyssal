// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The per-tick solve.
//! Rules: `docs/specs/power.md` §4.

use super::math::{nmax, xmax, xmin};
use super::{ConnId, PowerNet, Range3, View};

/// Grid voltage from power and load (§4.6).
pub fn grid_voltage(power: f32, load: f32) -> f32 {
    // Matches original behaviour: load floor 1e-10, cap 1000, negative → 0.
    let v = xmin(power / xmax(load, 1e-10), 1000.0);
    if v.is_sign_negative() { 0.0 } else { v }
}

impl PowerNet {
    /// One solve with time step `dt` (§4.1).
    pub fn solve(&mut self, dt: f32) {
        self.maintain();
        let live = self.grids.live();
        for &g in &live {
            if let Some(grid) = self.grids.get_mut(g) {
                grid.sources.clear();
                grid.power = 0.0;
                grid.load = 0.0;
            }
        }
        for d in 0..self.devices.len() {
            self.classify(d, dt);
        }
        for &g in &live {
            self.resolve_grid(g);
        }
    }

    /// Classification of one powered component (§4.3).
    fn classify(&mut self, d: usize, dt: f32) {
        let Self {
            items,
            conns,
            grids,
            devices,
            ..
        } = self;
        let dev = &mut devices[d];
        // Decay first (§4.2).
        let v = dev.voltage(&View {
            conns,
            grids,
            items,
        });
        dev.set_voltage(nmax(0.0, v - dt));

        if let Some(pin) = dev.power_in
            && !dev.power_outs.contains(&pin)
        {
            let view = View {
                conns,
                grids,
                items,
            };
            let mut c = dev.consumption(pin, &view);
            let grid = view.grid_idx(pin);
            if c >= 0.0 {
                if dev.powered_by_tinkering {
                    c = 0.0;
                }
                dev.curr_consumption = c;
                if let Some(grid) = grid.and_then(|g| grids.get_mut(g)) {
                    grid.load += c;
                }
            } else if let Some(g) = grid {
                // Deleted grids are never resolved: their sources are not
                // kept (no observable effect).
                if let Some(grid) = grids.get_mut(g).filter(|grid| grid.is_live()) {
                    grid.add_source(conns[pin.0 as usize].priority, pin);
                }
            } else {
                let range = dev.range(pin, 0.0, &view);
                let out = dev.output(pin, 0.0, range, 0.0, &view);
                dev.curr_consumption = -out;
                dev.resolved(pin, &view);
            }
        }

        for k in 0..dev.power_outs.len() {
            let o = dev.power_outs[k];
            let view = View {
                conns,
                grids,
                items,
            };
            let c = dev.consumption(o, &view);
            dev.store_out_consumption(c);
            let grid = view.grid_idx(o);
            if c >= 0.0 {
                if let Some(grid) = grid.and_then(|g| grids.get_mut(g)) {
                    grid.load += c;
                }
            } else if let Some(g) = grid {
                if let Some(grid) = grids.get_mut(g).filter(|grid| grid.is_live()) {
                    grid.add_source(conns[o.0 as usize].priority, o);
                }
            } else {
                // Solo resolution (§4.4).
                let range = dev.range(o, 0.0, &view);
                let out = dev.output(o, 0.0, range, 0.0, &view);
                dev.store_out_consumption(-out);
                dev.resolved(o, &view);
            }
        }
    }

    /// Source groups, voltage and resolution of one grid (§4.5–4.7).
    fn resolve_grid(&mut self, g: super::GridIdx) {
        let Some(grid) = self.grids.get_mut(g) else {
            return;
        };
        let groups = std::mem::take(&mut grid.sources);
        let load = grid.load;
        for (_, sources) in &groups {
            let power_before = self.grids.get(g).map_or(0.0, |grid| grid.power);
            let mut range: Range3 = [0.0; 3];
            for &c in sources {
                for d in self.item_devices_of(c) {
                    let Self {
                        items,
                        conns,
                        grids,
                        devices,
                        ..
                    } = self;
                    let r = devices[d].range(
                        c,
                        load,
                        &View {
                            conns,
                            grids,
                            items,
                        },
                    );
                    range[0] += r[0];
                    range[1] += r[1];
                    range[2] += r[2];
                }
            }
            let mut added = 0.0f32;
            for &c in sources {
                for d in self.item_devices_of(c) {
                    let Self {
                        items,
                        conns,
                        grids,
                        devices,
                        ..
                    } = self;
                    added += devices[d].output(
                        c,
                        power_before,
                        range,
                        load,
                        &View {
                            conns,
                            grids,
                            items,
                        },
                    );
                }
            }
            if let Some(grid) = self.grids.get_mut(g) {
                grid.power += added;
            }
        }
        let members = match self.grids.get_mut(g) {
            Some(grid) => {
                grid.sources = groups;
                grid.voltage = grid_voltage(grid.power, grid.load);
                grid.connections.clone()
            }
            None => return,
        };
        for c in members {
            for d in self.item_devices_of(c) {
                let Self {
                    items,
                    conns,
                    grids,
                    devices,
                    ..
                } = self;
                devices[d].resolved(
                    c,
                    &View {
                        conns,
                        grids,
                        items,
                    },
                );
            }
        }
    }

    /// Powered components of the item owning `c`, in component order.
    fn item_devices_of(&self, c: ConnId) -> Vec<usize> {
        self.conns
            .get(c.0 as usize)
            .and_then(|conn| self.items.get(conn.item))
            .map(|item| item.devices.clone())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::grid_voltage;

    #[test]
    fn voltage_edge_cases() {
        assert_eq!(grid_voltage(0.0, 0.0), 0.0);
        assert_eq!(grid_voltage(100.0, 0.0), 1000.0);
        assert_eq!(grid_voltage(f32::NAN, 10.0), 1000.0);
        assert_eq!(grid_voltage(-5.0, 10.0), 0.0);
        assert_eq!(grid_voltage(100.0, f32::NAN), 1000.0);
        assert_eq!(grid_voltage(100.0, 80.0), 1.25);
        assert!(grid_voltage(-0.0, 10.0).is_sign_positive());
    }
}
