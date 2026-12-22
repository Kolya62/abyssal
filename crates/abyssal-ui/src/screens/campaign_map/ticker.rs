// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The news ticker below the map.
//!
//! Rules: `docs/specs/campaign-ui/01-campaign-map.md` §8.

// Matches original behaviour: `01-campaign-map.md` §8.
/// Pixels per second.
const SPEED: f32 = 75.0;

/// A news text running through.
#[derive(Debug, Clone, PartialEq)]
pub struct News {
    /// Rich text.
    pub text: String,
    /// The location it is about.
    pub location: Option<usize>,
    /// Position right of the ticker's right edge; `None` until placed.
    pub offset: Option<f32>,
    /// How often it ran through.
    pub times_shown: i32,
}

impl News {
    /// News that has not been shown yet.
    pub fn new(text: String, location: Option<usize>) -> Self {
        Self {
            text,
            location,
            offset: None,
            times_shown: 0,
        }
    }

    fn at(&self) -> f32 {
        self.offset.unwrap_or(0.0)
    }

    /// Well inside a ticker of this width (§8 "currently visible").
    pub fn visible(&self, width: f32, ticker: f32) -> bool {
        let margin = ticker / 5.0;
        self.offset.is_some() && self.at() < -margin && self.at() + width > margin - ticker
    }
}

/// Moves the news (§8 "Update"). `gap` is the space between items, `width`
/// measures an item and `random` gives one more random text (or none).
pub(super) fn update(
    news: &mut Vec<News>,
    dt: f32,
    ticker: f32,
    gap: f32,
    width: &mut dyn FnMut(&str) -> f32,
    random: &mut dyn FnMut() -> Option<String>,
) {
    if news.len() < 5
        && let Some(text) = random()
    {
        news.push(News::new(text, None));
    }
    let mut widths: Vec<f32> = news.iter().map(|n| width(&n.text)).collect();
    let end = |news: &[News], widths: &[f32]| {
        news.iter()
            .zip(widths)
            .filter(|(n, _)| n.offset.is_some())
            .map(|(n, w)| n.at() + w)
            .reduce(f32::max)
    };
    for i in 0..news.len() {
        if news[i].offset.is_none() {
            news[i].offset = Some(end(news, &widths).map_or(0.0, |e| e + gap));
        }
    }
    for i in (0..news.len()).rev() {
        news[i].offset = Some(news[i].at() - SPEED * dt);
        if news[i].at() >= -widths[i] - ticker {
            continue;
        }
        let behind = end(news, &widths).unwrap_or(0.0) + gap;
        news[i].offset = Some(behind.max(0.0));
        news[i].times_shown += 1;
        if news.len() > 5 || (news.len() > 3 && news[i].times_shown > 2) {
            news.remove(i);
            widths.remove(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICKER: f32 = 1678.0;

    fn step(news: &mut Vec<News>, dt: f32) {
        let mut width = |t: &str| t.len() as f32 * 100.0;
        update(news, dt, TICKER, 60.0, &mut width, &mut || None);
    }

    #[test]
    fn a_single_item_wraps_around() {
        // §13.5: 600 px wide, 1678 px of ticker.
        let mut n = vec![News::new("abcdef".into(), None)];
        step(&mut n, 0.0);
        assert_eq!(n[0].offset, Some(0.0));
        step(&mut n, 30.24);
        assert!((n[0].at() + 2268.0).abs() < 0.01);
        assert_eq!(n[0].times_shown, 0);
        step(&mut n, 0.14);
        assert_eq!((n[0].offset, n[0].times_shown), (Some(0.0), 1));
    }

    #[test]
    fn items_follow_each_other() {
        let mut n = vec![
            News::new("abc".into(), None),
            News::new("de".into(), Some(3)),
        ];
        step(&mut n, 0.0);
        assert_eq!(n[1].offset, Some(360.0));
        n.push(News::new("f".into(), None));
        step(&mut n, 1.0);
        let at: Vec<f32> = n.iter().map(News::at).collect();
        assert_eq!(at, [-75.0, 285.0, 545.0]);
    }

    #[test]
    fn old_items_leave_when_there_are_many() {
        let item = |times_shown| News {
            offset: Some(-3000.0),
            times_shown,
            ..News::new("a".into(), None)
        };
        let mut n = vec![item(0); 6];
        step(&mut n, 0.0);
        assert_eq!(n.len(), 5, "one over five");
        let mut n = vec![item(2), item(0), item(0), item(0)];
        step(&mut n, 0.0);
        assert_eq!(n.len(), 3);
        let mut n = vec![item(2), item(0), item(0)];
        step(&mut n, 0.0);
        assert_eq!(n.len(), 3, "three always stay");
    }

    #[test]
    fn random_news_fill_up_to_five() {
        let mut n = Vec::new();
        let mut width = |_: &str| 10.0;
        for _ in 0..8 {
            update(&mut n, 0.0, TICKER, 60.0, &mut width, &mut || {
                Some("x".into())
            });
        }
        assert_eq!(n.len(), 5);
        assert_eq!(n[4].offset, Some(280.0));
        update(&mut n, 0.0, TICKER, 60.0, &mut width, &mut || {
            panic!("full")
        });
    }

    #[test]
    fn visibility_needs_a_fifth_of_the_ticker() {
        let n = |offset| News {
            offset: Some(offset),
            ..News::new("a".into(), None)
        };
        assert!(!n(-300.0).visible(100.0, 1600.0));
        assert!(n(-330.0).visible(100.0, 1600.0));
        assert!(n(-1370.0).visible(100.0, 1600.0));
        assert!(!n(-1390.0).visible(100.0, 1600.0));
        assert!(!News::new("a".into(), None).visible(100.0, 1600.0));
    }
}
