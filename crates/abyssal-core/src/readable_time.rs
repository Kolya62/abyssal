// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Times in words, with the game's own texts for hours, minutes and seconds.

/// A time in hours, minutes and seconds; parts that are 0 are left out. `text` looks up a game
/// text.
pub fn readable_time(text: &dyn Fn(&str) -> String, seconds: f32) -> String {
    let part = |key: &str, var: &str, n: i32| text(key).replace(var, &n.to_string());
    let s = (seconds % 60.0) as i32;
    if seconds < 60.0 {
        return part("timeformatseconds", "[seconds]", s);
    }
    let h = (seconds / 3600.0) as i32;
    let m = ((seconds / 60.0) % 60.0) as i32;
    let parts = [
        (h, "timeformathours", "[hours]"),
        (m, "timeformatminutes", "[minutes]"),
        (s, "timeformatseconds", "[seconds]"),
    ];
    let parts: Vec<String> = parts
        .iter()
        .filter(|p| p.0 != 0)
        .map(|&(n, key, var)| part(key, var, n))
        .collect();
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_that_are_zero_are_left_out() {
        let text = |key: &str| match key {
            "timeformathours" => "[hours]h".to_owned(),
            "timeformatminutes" => "[minutes]m".to_owned(),
            _ => "[seconds]s".to_owned(),
        };
        let say = |s| readable_time(&text, s);
        assert_eq!(say(0.0), "0s");
        assert_eq!(say(59.9), "59s");
        assert_eq!(say(60.0), "1m");
        assert_eq!(say(3725.0), "1h 2m 5s");
        assert_eq!(say(7200.0), "2h");
    }
}
