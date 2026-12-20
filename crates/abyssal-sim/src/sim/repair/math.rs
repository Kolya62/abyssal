// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Pure repair formulas: max condition, degree of success, fix duration,
//! the stress multiplier step and the client's quick-time slider.
//! Rules: `docs/specs/repair.md` §1.1, §2.4, §4.3, §7.4, §7.6.

use abyssal_content::prefabs::repairable::{MAX_PREFAB_HEALTH, RepairSkill, RepairableDef};

// Matches original behaviour: quick-time constants (repair.md §7.6, §14).
/// Slider start value and the period it decays over (s).
pub const QTE_DURATION: f32 = 0.5;
/// Cooldown after a press (s).
pub const QTE_COOLDOWN: f32 = 0.5;
/// Condition added per successful press, × degree of success.
pub const QTE_BOOST: f32 = 3.0;

/// The condition one repair tick adds (or sabotage removes): dt ÷ (F ÷ H),
/// in this f32 order (`repair.md` §7.4 step 6, §7.10).
pub fn repair_increment(dt: f32, fix_duration: f32, health: f32) -> f32 {
    dt / (fix_duration / health)
}

/// Max condition `M` (§1.1): prefab health (capped) × health multiplier ×
/// max repair condition multiplier. The campaign multiplier and the quality
/// factor are 1 until campaigns and `Quality` exist.
pub fn max_condition(health: f32, health_multiplier: f32, repair_multiplier: f32) -> f32 {
    health.min(MAX_PREFAB_HEALTH) * health_multiplier.max(0.0) * repair_multiplier.max(0.0)
}

/// Repair degree of success `d` (§2.4): 1 without required skills, 0
/// without a character, else (mean(level − required × multiplier) + 100)
/// ÷ 200. Not clamped.
pub fn degree_of_success(
    skills: &[RepairSkill],
    multiplier: f32,
    level: Option<&dyn Fn(&str) -> f32>,
) -> f32 {
    if skills.is_empty() {
        return 1.0;
    }
    let Some(level) = level else {
        return 0.0;
    };
    let sum: f32 = skills
        .iter()
        .map(|s| level(&s.identifier) - s.level * multiplier)
        .sum();
    let mean = sum / skills.len() as f32;
    (mean + 100.0) / 2.0 / 100.0
}

/// Unclamped linear interpolation.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Fix duration `F` (§7.4 step 4): lerp(low, high, s) ÷ (1 + talents +
/// the tool's added multiplier) ÷ (1 + the repaired item's `RepairSpeed`
/// quality). Without a repair item the divisor is 0 (the original's
/// quirk): +∞, NaN or −∞.
pub fn fix_duration(
    def: &RepairableDef,
    s: f32,
    talents: f32,
    tool_multiplier: Option<f32>,
    quality: f32,
) -> f32 {
    let f = lerp(def.fix_duration_low_skill, def.fix_duration_high_skill, s);
    let divisor = match tool_multiplier {
        Some(m) => 1.0 + talents + m,
        None => 0.0,
    };
    f / divisor / (1.0 + quality)
}

/// One stress multiplier step (§4.3) for one reporting component.
pub fn stress_step(def: &RepairableDef, multiplier: f32, stress: f32, dt: f32) -> f32 {
    if stress >= def.stress_threshold {
        (multiplier + dt * def.stress_increase_speed).min(def.max_stress_multiplier)
    } else {
        (multiplier - dt * def.stress_decrease_speed).max(1.0)
    }
}

/// The client's quick-time slider (§7.6). The simulation applies the
/// result of a press through [`crate::Simulation::repair_boost`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuickTime {
    /// Slider value `t` (s); the slider sits at `t ÷ 0.5` of the bar.
    pub t: f32,
    /// Cooldown after a press (s).
    pub cooldown: f32,
}

impl Default for QuickTime {
    fn default() -> Self {
        Self {
            t: QTE_DURATION,
            cooldown: 0.0,
        }
    }
}

impl QuickTime {
    /// One update while the local fixer repairs with the item selected.
    pub fn update(&mut self, dt: f32) {
        if self.cooldown > 0.0 {
            self.cooldown -= dt;
            if self.cooldown <= 0.0 {
                self.t = QTE_DURATION;
            }
            return;
        }
        self.t -= dt * (self.t / QTE_DURATION);
        if self.t < 0.0 {
            self.t = QTE_DURATION;
        }
    }

    /// Slider position 0…1 along the bar.
    pub fn position(&self) -> f32 {
        self.t / QTE_DURATION
    }

    /// A press of the repair button while repairing; `fill` = condition ÷
    /// default max (the bar's fill). Returns the success flag to send.
    pub fn press(&mut self, fill: f32) -> bool {
        let success = self.cooldown <= 0.0 && self.position() <= fill;
        if !success && self.cooldown > 0.0 {
            self.t = QTE_DURATION;
        }
        self.cooldown = QTE_COOLDOWN;
        success
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pump_def() -> RepairableDef {
        RepairableDef {
            component: 1,
            deterioration_speed: 0.125,
            min_deterioration_delay: 60.0,
            max_deterioration_delay: 270.0,
            min_deterioration_condition: 0.0,
            min_sabotage_condition: 0.0,
            sabotage_deterioration_duration: 60.0,
            repair_threshold: 80.0,
            max_stress_multiplier: 6.0,
            stress_threshold: 0.9,
            stress_increase_speed: 0.05,
            stress_decrease_speed: 0.1,
            fix_duration_low_skill: 25.0,
            fix_duration_high_skill: 5.0,
            skill_requirement_multiplier: 1.0,
            skills: vec![RepairSkill {
                identifier: "mechanical".into(),
                level: 55.0,
            }],
            has_status_effects: true,
            emitters: Vec::new(),
            header: None,
            description: String::new(),
        }
    }

    /// Ticks from `start` to full at 60 ticks/s with the f32 rules.
    fn ticks_to_full(f: f32, start: f32) -> u32 {
        let dt = (1.0f64 / 60.0) as f32;
        let mut c = start;
        let mut n = 0;
        loop {
            c = (c + repair_increment(dt, f, 100.0)).min(100.0);
            n += 1;
            let full = crate::sim::components::nearly_equal(c, 100.0, 1e-4);
            if full {
                return n;
            }
        }
    }

    #[test]
    fn repair_increment_f32_order() {
        let dt = (1.0f64 / 60.0) as f32;
        // F 10.5, H 100: dt ÷ (F ÷ H) = 0.15873018; the other order,
        // dt × H ÷ F, gives 0.15873016.
        assert_eq!(repair_increment(dt, 10.5, 100.0), 0.158_730_18);
        assert_ne!(repair_increment(dt, 10.5, 100.0), dt * 100.0 / 10.5);
    }

    #[test]
    fn worked_example_15_3() {
        let def = pump_def();
        let cases = [
            (0.0, 0.225, 20.5, 738),
            (50.0, 0.475, 15.5, 558),
            (100.0, 0.725, 10.5, 378),
        ];
        for (skill, d_want, f_want, ticks) in cases {
            let level = move |_: &str| skill;
            let d = degree_of_success(&def.skills, 1.0, Some(&level));
            assert!((d - d_want).abs() < 1e-6, "{skill}: d {d}");
            let f = fix_duration(&def, d, 0.0, Some(0.0), 0.0);
            assert!((f - f_want).abs() < 1e-4, "{skill}: F {f}");
            assert_eq!(ticks_to_full(f, 40.0), ticks, "skill {skill}");
        }
        // Hardened wrench (0.4) at skill 50: F = 11.07 s, 399 ticks.
        let level = |_: &str| 50.0;
        let d = degree_of_success(&def.skills, 1.0, Some(&level));
        let f = fix_duration(&def, d, 0.0, Some(0.4), 0.0);
        assert!((f - 11.071_428).abs() < 1e-3);
        assert_eq!(ticks_to_full(f, 40.0), 399);
    }

    #[test]
    fn degree_of_success_edges() {
        let def = pump_def();
        assert_eq!(degree_of_success(&[], 1.0, None), 1.0);
        assert_eq!(degree_of_success(&def.skills, 1.0, None), 0.0);
        let high = |_: &str| 200.0;
        let d = degree_of_success(&def.skills, 1.0, Some(&high));
        assert!((d - 1.225).abs() < 1e-6, "unclamped: {d}");
        // Skill ≥ 205 against 55 with 25/5: F ≤ 0 (instant repair).
        let l = |_: &str| 205.0;
        let d = degree_of_success(&def.skills, 1.0, Some(&l));
        assert!(fix_duration(&def, d, 0.0, Some(0.0), 0.0) <= 0.0);
        // The multiplier scales requirements (−10 % upgrade).
        let zero = |_: &str| 0.0;
        let d = degree_of_success(&def.skills, 0.9, Some(&zero));
        assert!((d - (100.0 - 49.5) / 200.0).abs() < 1e-6);
    }

    #[test]
    fn no_tool_divisor_quirk() {
        let def = pump_def();
        assert_eq!(fix_duration(&def, 0.5, 0.0, None, 0.0), f32::INFINITY);
        let mut zero = pump_def();
        zero.fix_duration_low_skill = 0.0;
        zero.fix_duration_high_skill = 0.0;
        assert!(fix_duration(&zero, 0.5, 0.0, None, 0.0).is_nan());
        let mut neg = pump_def();
        neg.fix_duration_low_skill = -1.0;
        neg.fix_duration_high_skill = -1.0;
        assert_eq!(fix_duration(&neg, 0.5, 0.0, None, 0.0), f32::NEG_INFINITY);
    }

    #[test]
    fn stress_rises_caps_and_falls() {
        let def = pump_def();
        let mut m = 1.0;
        for _ in 0..6000 {
            m = stress_step(&def, m, 1.0, 1.0 / 60.0);
        }
        assert_eq!(m, 6.0);
        m = stress_step(&def, m, 0.5, 1.0);
        assert!((m - 5.9).abs() < 1e-6);
        for _ in 0..100 {
            m = stress_step(&def, m, 0.0, 1.0);
        }
        assert_eq!(m, 1.0);
    }

    #[test]
    fn quick_time_slider() {
        let mut q = QuickTime::default();
        assert_eq!(q.position(), 1.0);
        for _ in 0..30 {
            q.update(1.0 / 60.0);
        }
        // ≈ 0.5 e^(−2 · 0.5) after half a second.
        assert!((q.t - 0.5 * (-1.0f32).exp()).abs() < 0.01, "{}", q.t);
        // The fill is 0.3: the slider (0.37) is still right of it.
        assert!(!q.press(0.3));
        assert_eq!(q.cooldown, QTE_COOLDOWN);
        // A failed press during the cooldown resets the slider.
        assert!(!q.press(1.0));
        assert_eq!(q.t, QTE_DURATION);
        let mut n = 0;
        while q.cooldown > 0.0 {
            q.update(1.0 / 60.0);
            n += 1;
        }
        assert!((30..=31).contains(&n), "{n}");
        assert_eq!(q.t, QTE_DURATION, "cooldown ended: slider reset");
        assert!(q.press(1.0), "slider at the end, bar full");
    }
}
