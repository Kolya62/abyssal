// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Lua's patterns (`%a+`, `(.-)=(.*)`).

/// The most steps inside one another while looking for a match.
const DEEPEST: usize = 2_000;

/// The most steps for one match: some patterns try every way there is.
const PATIENCE: usize = 5_000_000;

/// What a pair of brackets has caught.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Caught {
    /// From a place, not closed yet.
    Open(usize),
    /// From a place up to another.
    Text(usize, usize),
    /// `()`: a place.
    Place(usize),
}

/// A match: where it is and what its brackets caught.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Match {
    pub from: usize,
    pub to: usize,
    pub caught: Vec<Caught>,
}

struct Matcher<'a> {
    text: &'a [char],
    pattern: &'a [char],
    caught: Vec<Caught>,
    depth: usize,
    patience: usize,
}

type Found = Result<Option<usize>, String>;

/// The first match at or after a place.
pub(crate) fn find(text: &[char], pattern: &[char], from: usize) -> Result<Option<Match>, String> {
    let (anchored, pattern) = match pattern.split_first() {
        Some(('^', rest)) => (true, rest),
        _ => (false, pattern),
    };
    let mut m = Matcher {
        text,
        pattern,
        caught: Vec::new(),
        depth: 0,
        patience: PATIENCE,
    };
    for start in from..=text.len() {
        m.caught.clear();
        if let Some(to) = m.matches(start, 0)? {
            return Ok(Some(Match {
                from: start,
                to,
                caught: m.caught,
            }));
        }
        if anchored {
            break;
        }
    }
    Ok(None)
}

fn is_class(c: char, class: char) -> bool {
    let is = match class.to_ascii_lowercase() {
        'a' => c.is_alphabetic(),
        'c' => c.is_control(),
        'd' => c.is_ascii_digit(),
        'g' => !c.is_control() && !c.is_whitespace(),
        'l' => c.is_lowercase(),
        'p' => c.is_ascii_punctuation(),
        's' => c.is_whitespace(),
        'u' => c.is_uppercase(),
        'w' => c.is_alphanumeric(),
        'x' => c.is_ascii_hexdigit(),
        _ => return class == c,
    };
    is != class.is_ascii_uppercase()
}

impl Matcher<'_> {
    fn sign(&self, at: usize) -> Option<char> {
        self.pattern.get(at).copied()
    }

    /// Where the item that begins at a place ends.
    fn item_end(&self, at: usize) -> Result<usize, String> {
        match self.sign(at) {
            Some('%') if self.sign(at + 1).is_none() => {
                Err("malformed pattern (ends with '%')".to_owned())
            }
            Some('%') => Ok(at + 2),
            Some('[') => {
                let mut end = at + 1;
                if self.sign(end) == Some('^') {
                    end += 1;
                }
                // A bracket right at the beginning is one of the set.
                let first = end;
                loop {
                    match self.sign(end) {
                        None => return Err("malformed pattern (missing ']')".to_owned()),
                        Some(']') if end > first => return Ok(end + 1),
                        Some('%') => end += 2,
                        _ => end += 1,
                    }
                }
            }
            _ => Ok(at + 1),
        }
    }

    fn in_set(&self, c: char, at: usize, end: usize) -> bool {
        let mut i = at + 1;
        let negated = self.sign(i) == Some('^');
        if negated {
            i += 1;
        }
        let last = end - 1;
        while i < last {
            let sign = self.sign(i).unwrap_or(' ');
            if sign == '%' {
                if is_class(c, self.sign(i + 1).unwrap_or('%')) {
                    return !negated;
                }
                i += 2;
            } else if self.sign(i + 1) == Some('-') && i + 2 < last {
                if (sign..=self.sign(i + 2).unwrap_or(sign)).contains(&c) {
                    return !negated;
                }
                i += 3;
            } else {
                if sign == c {
                    return !negated;
                }
                i += 1;
            }
        }
        negated
    }

    /// Whether the character at a place fits the item.
    fn fits(&self, place: usize, at: usize, end: usize) -> bool {
        let Some(&c) = self.text.get(place) else {
            return false;
        };
        match self.sign(at) {
            Some('.') => true,
            Some('%') => is_class(c, self.sign(at + 1).unwrap_or('%')),
            Some('[') => self.in_set(c, at, end),
            sign => sign == Some(c),
        }
    }

    fn matches(&mut self, place: usize, at: usize) -> Found {
        if self.depth >= DEEPEST || self.patience == 0 {
            return Err("pattern too complex".to_owned());
        }
        self.patience -= 1;
        self.depth += 1;
        let found = self.matches_deeper(place, at);
        self.depth -= 1;
        found
    }

    fn matches_deeper(&mut self, mut place: usize, mut at: usize) -> Found {
        loop {
            match self.sign(at) {
                None => return Ok(Some(place)),
                Some('(') => {
                    let (caught, next) = if self.sign(at + 1) == Some(')') {
                        (Caught::Place(place), at + 2)
                    } else {
                        (Caught::Open(place), at + 1)
                    };
                    self.caught.push(caught);
                    let found = self.matches(place, next)?;
                    if found.is_none() {
                        self.caught.pop();
                    }
                    return Ok(found);
                }
                Some(')') => {
                    let open = { self.caught.iter() }.rposition(|c| matches!(c, Caught::Open(_)));
                    let Some((i, Caught::Open(from))) =
                        open.and_then(|i| Some((i, *self.caught.get(i)?)))
                    else {
                        return Err("invalid pattern capture".to_owned());
                    };
                    self.caught[i] = Caught::Text(from, place);
                    let found = self.matches(place, at + 1)?;
                    if found.is_none()
                        && let Some(caught) = self.caught.get_mut(i)
                    {
                        *caught = Caught::Open(from);
                    }
                    return Ok(found);
                }
                Some('$') if at + 1 == self.pattern.len() => {
                    return Ok((place == self.text.len()).then_some(place));
                }
                Some('%') if self.sign(at + 1) == Some('b') => {
                    let Some(end) = self.balanced(place, at + 2)? else {
                        return Ok(None);
                    };
                    place = end;
                    at += 4;
                    continue;
                }
                Some('%') if self.sign(at + 1) == Some('f') => {
                    at += 2;
                    if self.sign(at) != Some('[') {
                        return Err("missing '[' after '%f' in pattern".to_owned());
                    }
                    let end = self.item_end(at)?;
                    let around = |i: Option<usize>| {
                        i.and_then(|i| self.text.get(i)).copied().unwrap_or('\0')
                    };
                    let (before, after) = (around(place.checked_sub(1)), around(Some(place)));
                    if self.in_set(before, at, end) || !self.in_set(after, at, end) {
                        return Ok(None);
                    }
                    at = end;
                    continue;
                }
                Some('%') if self.sign(at + 1).is_some_and(|c| c.is_ascii_digit()) => {
                    let number = self.sign(at + 1).and_then(|c| c.to_digit(10)).unwrap_or(0);
                    let caught = (number as usize).checked_sub(1);
                    let Some(Caught::Text(from, to)) = caught.and_then(|i| self.caught.get(i))
                    else {
                        return Err(format!("invalid capture index %{number}"));
                    };
                    let same = self.text.get(*from..*to).unwrap_or(&[]);
                    if !self.text[place..].starts_with(same) {
                        return Ok(None);
                    }
                    place += same.len();
                    at += 2;
                    continue;
                }
                Some(_) => {}
            }
            let end = self.item_end(at)?;
            match self.sign(end) {
                Some('?') => {
                    if self.fits(place, at, end)
                        && let Some(found) = self.matches(place + 1, end + 1)?
                    {
                        return Ok(Some(found));
                    }
                    at = end + 1;
                }
                Some('-') => loop {
                    if let Some(found) = self.matches(place, end + 1)? {
                        return Ok(Some(found));
                    }
                    if !self.fits(place, at, end) {
                        return Ok(None);
                    }
                    place += 1;
                },
                Some(sign @ ('*' | '+')) => {
                    let mut count = 0;
                    while self.fits(place + count, at, end) {
                        count += 1;
                    }
                    let least = usize::from(sign == '+');
                    while count >= least {
                        if let Some(found) = self.matches(place + count, end + 1)? {
                            return Ok(Some(found));
                        }
                        if count == 0 {
                            break;
                        }
                        count -= 1;
                    }
                    return Ok(None);
                }
                _ => {
                    if !self.fits(place, at, end) {
                        return Ok(None);
                    }
                    place += 1;
                    at = end;
                }
            }
        }
    }

    /// `%b()`
    fn balanced(&self, place: usize, at: usize) -> Found {
        let (Some(open), Some(close)) = (self.sign(at), self.sign(at + 1)) else {
            return Err("missing arguments to '%b'".to_owned());
        };
        if self.text.get(place) != Some(&open) {
            return Ok(None);
        }
        let mut depth = 0usize;
        for (i, &c) in self.text.iter().enumerate().skip(place) {
            if c == close {
                depth -= 1;
                if depth == 0 {
                    return Ok(Some(i + 1));
                }
            } else if c == open {
                depth += 1;
            }
        }
        Ok(None)
    }
}
