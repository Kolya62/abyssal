// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Console messages: kinds, colours, prefixes, timestamps.
//! Rules: docs/specs/debug-console.md §1, §6.1–§6.3.

use crate::color::Color;

/// Abyssal's own console texts: a Fluent message id and its arguments
/// (`console-*` keys in `i18n/<lang>/console.ftl`, `debug-console.md`
/// §11.1).
pub type Translate = dyn Fn(&str, &[(&str, &str)]) -> String;

/// The fallback translator: the key and its arguments, e.g.
/// `console-killed(name=Bob)` (tests compare keys and arguments).
pub fn key_text(key: &str, args: &[(&str, &str)]) -> String {
    if args.is_empty() {
        return key.to_owned();
    }
    let args: Vec<String> = args.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{key}({})", args.join(", "))
}

/// XNA named colours the console uses (`ui-style.md` §5.2).
pub mod colors {
    use crate::color::Color;
    /// White.
    pub const WHITE: Color = Color::WHITE;
    /// Red.
    pub const RED: Color = Color::rgba(255, 0, 0, 255);
    /// Yellow.
    pub const YELLOW: Color = Color::rgba(255, 255, 0, 255);
    /// Gray.
    pub const GRAY: Color = Color::rgba(128, 128, 128, 255);
    /// Cyan.
    pub const CYAN: Color = Color::rgba(0, 255, 255, 255);
    /// Orange.
    pub const ORANGE: Color = Color::rgba(255, 165, 0, 255);
    /// GreenYellow (the title line).
    pub const GREEN_YELLOW: Color = Color::rgba(173, 255, 47, 255);
    /// LimeGreen.
    pub const LIME_GREEN: Color = Color::rgba(50, 205, 50, 255);
    /// Green.
    pub const GREEN: Color = Color::rgba(0, 128, 0, 255);
    /// LightGray.
    pub const LIGHT_GRAY: Color = Color::rgba(211, 211, 211, 255);
    /// DarkRed (close button).
    pub const DARK_RED: Color = Color::rgba(139, 0, 0, 255);
    /// Magenta (plugin assembly prefix).
    pub const MAGENTA: Color = Color::rgba(255, 0, 255, 255);
    /// Purple (non-vanilla prefabs in lists).
    pub const PURPLE: Color = Color::rgba(128, 0, 128, 255);
}

/// A local date and time (no time zone arithmetic here; the caller reads
/// the clock).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stamp {
    /// Year.
    pub year: i32,
    /// Month 1–12.
    pub month: u8,
    /// Day 1–31.
    pub day: u8,
    /// Hour 0–23.
    pub hour: u8,
    /// Minute.
    pub minute: u8,
    /// Second.
    pub second: u8,
}

impl Stamp {
    /// The message timestamp: `MM/dd/yyyy HH:mm:ss` (invariant culture,
    /// §1).
    pub fn message_time(&self) -> String {
        format!(
            "{:02}/{:02}/{:04} {:02}:{:02}:{:02}",
            self.month, self.day, self.year, self.hour, self.minute, self.second
        )
    }

    /// Short date and short time with the file-name characters removed:
    /// `MMddyyyy_HHmm` (§7).
    pub fn file_part(&self) -> String {
        format!(
            "{:02}{:02}{:04}_{:02}{:02}",
            self.month, self.day, self.year, self.hour, self.minute
        )
    }
}

/// One log record (§1).
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// Text (may contain rich-text colour tags and newlines).
    pub text: String,
    /// Colour.
    pub color: Color,
    /// An echoed input line.
    pub command: bool,
    /// Error flag (caught by error catchers).
    pub error: bool,
    /// Creation time, `MM/dd/yyyy HH:mm:ss`.
    pub time: String,
}

/// How a message was reported (§6.1).
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// An echoed input line (white, command flag).
    Command,
    /// A plain message in a colour.
    Plain(Color),
    /// Verbose diagnostics (gray; dropped unless verbose logging is on).
    Verbose,
    /// `console-warning` around the text, yellow.
    Warning,
    /// A logged error: red, error flag, does not open the console.
    LoggedError,
    /// A thrown error: red, error flag, opens the console.
    ThrownError,
    /// A "safe" error: red, no error flag (release builds).
    SafeError,
    /// `console-sent-to-server` with the line, cyan.
    Relay,
}

impl Kind {
    /// Does this kind open the console (§3.4)?
    pub fn opens(&self) -> bool {
        matches!(self, Self::ThrownError)
    }

    /// The text, colour and flags of a message of this kind.
    pub fn build(&self, text: &str, time: String, tr: &Translate) -> Message {
        let (text, color, command, error) = match self {
            Self::Command => (text.to_owned(), colors::WHITE, true, false),
            Self::Plain(c) => (text.to_owned(), *c, false, false),
            Self::Verbose => (text.to_owned(), colors::GRAY, false, false),
            Self::Warning => (
                tr("console-warning", &[("text", text)]),
                colors::YELLOW,
                false,
                false,
            ),
            Self::LoggedError | Self::ThrownError => (text.to_owned(), colors::RED, false, true),
            Self::SafeError => (text.to_owned(), colors::RED, false, false),
            Self::Relay => (
                tr("console-sent-to-server", &[("line", text)]),
                colors::CYAN,
                false,
                false,
            ),
        };
        Message {
            text,
            color,
            command,
            error,
            time,
        }
    }
}

/// `[<package>] ` with the package's accent colour as a rich-text tag
/// (client form, §6.3).
pub fn package_prefix(name: &str, accent: Option<Color>) -> String {
    match accent {
        Some(c) => format!(
            "[‖color:{},{},{},{}‖{name}‖color:end‖] ",
            c.r, c.g, c.b, c.a
        ),
        None => format!("[{name}] "),
    }
}

/// `[<assembly>] ` in magenta (§6.3).
pub fn assembly_prefix(name: &str) -> String {
    let c = colors::MAGENTA;
    format!(
        "[‖color:{},{},{},{}‖{name}‖color:end‖] ",
        c.r, c.g, c.b, c.a
    )
}

/// The text of a thrown error with an exception (§6.2 step 2): ` {message}`,
/// a newline and the trace; with an inner cause a blank line,
/// `console-inner-exception` with its message, and its trace.
pub fn with_exception(
    text: &str,
    message: &str,
    trace: &str,
    inner: Option<(&str, &str)>,
    tr: &Translate,
) -> String {
    let mut out = format!("{text} {{{message}}}\n{trace}");
    if let Some((m, t)) = inner {
        let cause = tr("console-inner-exception", &[("text", m)]);
        out.push_str(&format!("\n\n{cause}\n{t}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_colours_and_flags() {
        let t = || String::from("t");
        let w = Kind::Warning.build("low", t(), &key_text);
        assert_eq!(
            (w.text.as_str(), w.color, w.error),
            ("console-warning(text=low)", colors::YELLOW, false)
        );
        let e = Kind::ThrownError.build("bad", t(), &key_text);
        assert!(e.error && Kind::ThrownError.opens());
        assert!(!Kind::LoggedError.opens() && Kind::LoggedError.build("x", t(), &key_text).error);
        assert!(!Kind::SafeError.build("x", t(), &key_text).error);
        let c = Kind::Command.build("heal", t(), &key_text);
        assert!(c.command && c.color == colors::WHITE);
        let r = Kind::Relay.build("kick a", t(), &key_text);
        assert_eq!(
            (r.text.as_str(), r.color),
            ("console-sent-to-server(line=kick a)", colors::CYAN)
        );
        assert_eq!(Kind::Verbose.build("v", t(), &key_text).color, colors::GRAY);
        assert_eq!(
            key_text("console-cheats-enabled", &[]),
            "console-cheats-enabled"
        );
    }

    #[test]
    fn prefixes_and_exceptions() {
        assert_eq!(package_prefix("MyMod", None), "[MyMod] ");
        assert_eq!(
            package_prefix("MyMod", Some(Color::rgba(1, 2, 3, 255))),
            "[‖color:1,2,3,255‖MyMod‖color:end‖] "
        );
        assert!(assembly_prefix("Plugin").contains("255,0,255,255"));
        assert_eq!(
            with_exception("Failed", "boom", "at A", Some(("inner", "at B")), &key_text),
            "Failed {boom}\nat A\n\nconsole-inner-exception(text=inner)\nat B"
        );
    }

    #[test]
    fn stamps() {
        let s = Stamp {
            year: 2026,
            month: 12,
            day: 20,
            hour: 15,
            minute: 30,
            second: 7,
        };
        assert_eq!(s.message_time(), "12/20/2026 15:30:07");
        assert_eq!(s.file_part(), "12202026_1530");
    }
}
