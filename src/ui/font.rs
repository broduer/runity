//! Built-in 3x5 bitmap pixel font (ASCII, uppercase glyphs) with text measuring and wrapping.

use crate::math::Vec2;

/// Number of glyph pixel columns / rows in the base font.
pub const GLYPH_WIDTH: usize = 3;
/// Number of glyph pixel rows in the base font.
pub const GLYPH_HEIGHT: usize = 5;
/// Horizontal gap between glyphs in base pixels.
pub const GLYPH_GAP: usize = 1;
/// Vertical gap between lines in base pixels.
pub const LINE_GAP: usize = 2;

/// Integer pixel scale for a requested font size (cap height in pixels).
pub fn font_scale(font_size: f32) -> usize {
    let s = if font_size.is_finite() {
        (font_size / GLYPH_HEIGHT as f32).round()
    } else {
        2.0
    };
    s.clamp(1.0, 64.0) as usize
}

/// Width of one glyph cell (without the inter-glyph gap), in pixels.
pub fn glyph_width(font_size: f32) -> f32 {
    (GLYPH_WIDTH * font_scale(font_size)) as f32
}

/// Height of one glyph, in pixels.
pub fn glyph_height(font_size: f32) -> f32 {
    (GLYPH_HEIGHT * font_scale(font_size)) as f32
}

/// Horizontal advance per character (glyph width + gap), in pixels.
pub fn char_advance(font_size: f32) -> f32 {
    ((GLYPH_WIDTH + GLYPH_GAP) * font_scale(font_size)) as f32
}

/// Height of one text line including the line gap, in pixels.
pub fn line_height(font_size: f32) -> f32 {
    ((GLYPH_HEIGHT + LINE_GAP) * font_scale(font_size)) as f32
}

/// Returns the 5 rows of a 3-bit-wide glyph (bit 2 = left pixel, bit 0 = right pixel) for an
/// ASCII character. Lowercase letters use the uppercase glyph. Unknown characters render as `?`.
pub fn glyph_rows(c: char) -> [u8; 5] {
    let c = c.to_ascii_uppercase();
    match c {
        ' ' => [0, 0, 0, 0, 0],
        '!' => [0b010, 0b010, 0b010, 0b000, 0b010],
        '"' => [0b101, 0b101, 0b000, 0b000, 0b000],
        '#' => [0b101, 0b111, 0b101, 0b111, 0b101],
        '$' => [0b011, 0b110, 0b010, 0b011, 0b110],
        '%' => [0b101, 0b001, 0b010, 0b100, 0b101],
        '&' => [0b010, 0b101, 0b010, 0b101, 0b011],
        '\'' => [0b010, 0b010, 0b000, 0b000, 0b000],
        '(' => [0b001, 0b010, 0b010, 0b010, 0b001],
        ')' => [0b100, 0b010, 0b010, 0b010, 0b100],
        '*' => [0b000, 0b101, 0b010, 0b101, 0b000],
        '+' => [0b000, 0b010, 0b111, 0b010, 0b000],
        ',' => [0b000, 0b000, 0b000, 0b010, 0b100],
        '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        '.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        '/' => [0b001, 0b001, 0b010, 0b100, 0b100],
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b001, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        ':' => [0b000, 0b010, 0b000, 0b010, 0b000],
        ';' => [0b000, 0b010, 0b000, 0b010, 0b100],
        '<' => [0b001, 0b010, 0b100, 0b010, 0b001],
        '=' => [0b000, 0b111, 0b000, 0b111, 0b000],
        '>' => [0b100, 0b010, 0b001, 0b010, 0b100],
        '?' => [0b111, 0b001, 0b011, 0b000, 0b010],
        '@' => [0b010, 0b101, 0b111, 0b100, 0b011],
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        'N' => [0b110, 0b101, 0b101, 0b101, 0b101],
        'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'Q' => [0b010, 0b101, 0b101, 0b111, 0b011],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        'W' => [0b101, 0b101, 0b111, 0b111, 0b101],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        '[' => [0b011, 0b010, 0b010, 0b010, 0b011],
        '\\' => [0b100, 0b100, 0b010, 0b001, 0b001],
        ']' => [0b110, 0b010, 0b010, 0b010, 0b110],
        '^' => [0b010, 0b101, 0b000, 0b000, 0b000],
        '_' => [0b000, 0b000, 0b000, 0b000, 0b111],
        '`' => [0b100, 0b010, 0b000, 0b000, 0b000],
        '{' => [0b001, 0b010, 0b110, 0b010, 0b001],
        '|' => [0b010, 0b010, 0b010, 0b010, 0b010],
        '}' => [0b100, 0b010, 0b011, 0b010, 0b100],
        '~' => [0b011, 0b110, 0b000, 0b000, 0b000],
        _ => [0b111, 0b001, 0b011, 0b000, 0b010],
    }
}

/// True when the pixel `(col, row)` inside a glyph is set, where row 0 is the top row.
pub fn glyph_pixel(c: char, col: usize, row: usize) -> bool {
    if col >= GLYPH_WIDTH || row >= GLYPH_HEIGHT {
        return false;
    }
    (glyph_rows(c)[row] >> (GLYPH_WIDTH - 1 - col)) & 1 != 0
}

/// Width of a single line (without wrapping), in pixels.
pub fn line_width(line: &str, font_size: f32) -> f32 {
    let count = line.chars().count();
    if count == 0 {
        return 0.0;
    }
    let scale = font_scale(font_size) as f32;
    ((count * (GLYPH_WIDTH + GLYPH_GAP) - GLYPH_GAP) as f32) * scale
}

/// Wraps `text` into lines for the given pixel width. Explicit newlines are kept. A word
/// longer than the width is broken at character boundaries. Empty text yields one empty line.
pub fn wrap_lines(text: &str, font_size: f32, max_width: f32, wrap: bool) -> Vec<String> {
    let advance = char_advance(font_size).max(1.0);
    let max_chars = if max_width.is_finite() && max_width > 0.0 {
        ((max_width / advance).floor() as isize).max(1) as usize
    } else {
        usize::MAX
    };
    let mut lines = Vec::new();
    for raw_line in text.split('\n') {
        let raw_line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if !wrap || max_chars == usize::MAX || raw_line.chars().count() <= max_chars {
            lines.push(raw_line.to_string());
            continue;
        }
        let mut current = String::new();
        let mut current_chars = 0usize;
        for word in raw_line.split(' ') {
            let wlen = word.chars().count();
            if wlen == 0 {
                // Preserve repeated spaces where they fit.
                if current_chars + 1 <= max_chars {
                    if !current.is_empty() {
                        current.push(' ');
                        current_chars += 1;
                    }
                }
                continue;
            }
            let needed = if current.is_empty() { wlen } else { wlen + 1 };
            if current_chars + needed <= max_chars {
                if !current.is_empty() {
                    current.push(' ');
                    current_chars += 1;
                }
                current.push_str(word);
                current_chars += wlen;
            } else if !current.is_empty() && wlen <= max_chars {
                lines.push(std::mem::take(&mut current));
                current.push_str(word);
                current_chars = wlen;
            } else {
                // Long word: break across lines, character by character.
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                    current_chars = 0;
                }
                for ch in word.chars() {
                    if current_chars >= max_chars {
                        lines.push(std::mem::take(&mut current));
                        current_chars = 0;
                    }
                    current.push(ch);
                    current_chars += 1;
                }
            }
        }
        if !current.is_empty() || lines.is_empty() || raw_line.is_empty() {
            lines.push(current);
        } else if raw_line.ends_with(' ') && !lines.is_empty() {
            // Trailing space that fit is already represented by the break; nothing else needed.
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Measures unwrapped text (explicit newlines respected), in pixels.
pub fn measure_text(text: &str, font_size: f32) -> Vec2 {
    let lines = wrap_lines(text, font_size, 0.0, false);
    measure_lines(&lines, font_size)
}

/// Measures wrapped text within `max_width`, in pixels.
pub fn measure_wrapped(text: &str, font_size: f32, max_width: f32) -> Vec2 {
    let lines = wrap_lines(text, font_size, max_width, true);
    measure_lines(&lines, font_size)
}

fn measure_lines(lines: &[String], font_size: f32) -> Vec2 {
    let width = lines
        .iter()
        .map(|l| line_width(l, font_size))
        .fold(0.0_f32, f32::max);
    let lh = line_height(font_size);
    let height = if lines.is_empty() {
        0.0
    } else {
        lh * lines.len() as f32
    };
    Vec2::new(width, height.max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_measures_and_wraps() {
        assert_eq!(glyph_rows(' '), [0; 5]);
        assert_eq!(glyph_rows('a'), glyph_rows('A'));
        assert!(glyph_pixel('A', 1, 2));
        assert!(!glyph_pixel('A', 1, 1));
        let one = measure_text("A", 10.0);
        assert_eq!(one.x, 6.0);
        assert_eq!(one.y, 14.0);
        let two_lines = measure_text("AB\nC", 10.0);
        assert_eq!(two_lines.x, line_width("AB", 10.0));
        assert_eq!(two_lines.y, 28.0);
        let wrapped = wrap_lines("HELLO WORLD", 10.0, 30.0, true);
        assert!(wrapped.len() >= 2, "long text should wrap: {wrapped:?}");
        assert!(wrapped.iter().all(|l| line_width(l, 10.0) <= 30.0 + 1e-4));
        let broken = wrap_lines("ABCDEFGHIJ", 10.0, 18.0, true);
        assert!(broken.len() >= 3);
        assert_eq!(wrap_lines("", 10.0, 100.0, true), vec![String::new()]);
        assert!(measure_text("A", f32::NAN).x.is_finite());
    }
}
