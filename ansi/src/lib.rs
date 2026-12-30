//! What a terminal shows of a text that was written to one, such as the log of a program: its lines as spans of text with their colors.
//!
//! ```
//! use jeopseon_ansi::{Color, line};
//!
//! let (spans, _) = line("10%\r\u{1b}[32;1mdone\u{1b}[0m.", Default::default());
//! let shown: Vec<_> = spans.iter().map(|span| (span.style.color, span.text)).collect();
//! assert_eq!(shown, [(Some(Color::Green), "done"), (None, ".")]);
//! ```
//!
//! # What it is
//!
//! A Rust implementation written here, with no dependency. It knows the colors and the weight of the text (SGR 0, 1, 22, 30 to 37, 39, 90 to
//! 97) and that a line is written over from its beginning after a carriage return. What else a terminal is told, to move or to erase, is
//! left out of the text and not done.

#![forbid(unsafe_code)]

/// One of the eight colors of a terminal, plain or bright.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[expect(missing_docs, reason = "each is what it is called")]
pub enum Color {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
}

/// How a span is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Style {
    /// Its color, when it is not the terminal's own.
    pub color: Option<Color>,
    /// Whether the color is the bright one of its two.
    pub bright: bool,
    /// Whether it is bold.
    pub bold: bool,
}

/// A piece of a line that is written in one style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Span<'a> {
    /// How it is written.
    pub style: Style,
    /// What it says. It is never empty.
    pub text: &'a str,
}

/// The spans that a terminal shows of `line`, which begins in the style `from`, and the style that the next line begins in.
#[must_use]
pub fn line(line: &str, from: Style) -> (Vec<Span<'_>>, Style) {
    let (mut spans, mut style) = (Vec::new(), from);
    // The colors go on over a carriage return, and the text before it is written over.
    let shown = line.trim_end_matches('\r');
    for part in shown.split('\r') {
        spans.clear();
        let mut rest = part;
        while let Some((before, after)) = rest.split_once('\u{1b}') {
            add(&mut spans, style, before);
            rest = told(after, &mut style);
        }
        add(&mut spans, style, rest);
    }
    (spans, style)
}

fn add<'a>(spans: &mut Vec<Span<'a>>, style: Style, text: &'a str) {
    if !text.is_empty() {
        spans.push(Span { style, text });
    }
}

/// Does what stands after an escape as far as `style` goes, and gives the text after that.
fn told<'a>(after: &'a str, style: &mut Style) -> &'a str {
    let Some(after) = after.strip_prefix('[') else {
        // A text of its own for the terminal, such as the address of a link, up to what ends it.
        if after.starts_with([']', 'P', 'X', '^', '_']) {
            let ends = ["\u{7}", "\u{1b}\\"].map(|end| after.find(end).map(|at| at + end.len()));
            let end = ends.into_iter().flatten().min();
            return end.map_or("", |end| &after[end..]);
        }
        // An escape of one letter, which may have marks before it.
        let mut letters = after
            .trim_start_matches(|mark: char| (' '..='/').contains(&mark))
            .chars();
        letters.next();
        return letters.as_str();
    };
    let Some(end) = after.find(|letter: char| ('@'..='~').contains(&letter)) else {
        return "";
    };
    let (codes, rest) = after.split_at(end);
    if rest.starts_with('m') {
        let mut codes = codes.split(';');
        while let Some(code) = codes.next() {
            // None is the first. One with more after a colon, as the kind of an underline, is none of these.
            let code = if code.is_empty() { "0" } else { code };
            let Ok(code) = code.parse::<u16>() else {
                continue;
            };
            match code {
                0 => *style = Style::default(),
                1 => style.bold = true,
                22 => style.bold = false,
                39 => (style.color, style.bright) = (None, false),
                code @ 30..=37 => (style.color, style.bright) = (color(code - 30), false),
                code @ 90..=97 => (style.color, style.bright) = (color(code - 90), true),
                // A color of 256 or of any: how many numbers follow says the first of them.
                38 | 48 => {
                    let more = match codes.next() {
                        Some("5") => 1,
                        Some("2") => 3,
                        _ => 0,
                    };
                    for _ in 0..more {
                        codes.next();
                    }
                }
                _ => {}
            }
        }
    }
    // The letter that ends it is one byte.
    &rest[1..]
}

const fn color(number: u16) -> Option<Color> {
    Some(match number {
        0 => Color::Black,
        1 => Color::Red,
        2 => Color::Green,
        3 => Color::Yellow,
        4 => Color::Blue,
        5 => Color::Magenta,
        6 => Color::Cyan,
        7 => Color::White,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> Vec<(Option<Color>, bool, &str)> {
        let (spans, _) = line(text, Style::default());
        let shown = spans.into_iter();
        shown
            .map(|span| (span.style.color, span.style.bold, span.text))
            .collect()
    }

    #[test]
    fn a_line_is_what_a_terminal_would_show() {
        let green = Some(Color::Green);
        assert_eq!(
            shown("a \u{1b}[32;1mok\u{1b}[0;m b"),
            [
                (None, false, "a "),
                (green, true, "ok"),
                (None, false, " b")
            ]
        );
        assert_eq!(
            shown("one\rtwo\r\u{1b}[0Kthree\r"),
            [(None, false, "three")]
        );
        assert_eq!(
            shown("\u{1b}[31mred\rover"),
            [(Some(Color::Red), false, "over")]
        );
        assert_eq!(shown(""), []);
    }

    #[test]
    fn the_style_goes_on_to_the_next_line() {
        let (_, style) = line("\u{1b}[96mbegins", Style::default());
        let (spans, _) = line("goes on\u{1b}[39m and ends", style);
        assert_eq!(
            (spans[0].style.color, spans[0].style.bright),
            (Some(Color::Cyan), true)
        );
        assert_eq!(spans[1].style, Style::default());
    }

    #[test]
    fn what_is_told_otherwise_is_left_out() {
        for text in [
            "\u{1b}[2Jx",
            "\u{1b}[12;40Hx",
            "\u{1b}7x",
            "\u{1b}[38;5;196mx",
            "\u{1b}[48;2;1;31;3mx",
            "\u{1b}(Bx",
            "\u{1b}[4:3mx",
            "\u{1b}[38:2::1:31:3mx",
            "\u{1b}]8;;https://example.com/\u{1b}\\x\u{1b}]8;;\u{7}",
            "\u{1b}]0;a title\u{7}x",
        ] {
            assert_eq!(shown(text), [(None, false, "x")], "{text:?}");
        }
        // One that comes to a color leaves it as it is.
        let red = shown("\u{1b}[31ma\u{1b}[4:3mb\u{1b}[mc");
        let colors: Vec<_> = red.iter().map(|(color, ..)| *color).collect();
        assert_eq!(colors, [Some(Color::Red), Some(Color::Red), None]);
        for text in [
            "\u{1b}",
            "\u{1b}[",
            "\u{1b}[31",
            "가\u{1b}[31",
            "\u{1b}]8;;x",
            "\u{1b}(",
        ] {
            let whole: String = shown(text).iter().map(|(.., text)| *text).collect();
            assert!(!whole.contains('\u{1b}'), "{text:?}");
        }
    }
}
