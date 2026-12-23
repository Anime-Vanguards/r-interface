//! MaxVisibleGraphemes: which part of each laid-out line is drawn. Measured on
//! fixtures/text-probe-graphemes.luau (notes/text.md "MaxVisibleGraphemes"): Studio draws only the
//! glyphs of the first N graphemes of ContentText (tags do not count; "\n" and the space a line breaks at
//! do), the layout (line breaks, TextScaled size, TextBounds, pens) staying the full text's. A truncated
//! line that is reached (its first grapheme index <= N) draws its ellipsis right after its visible
//! prefix, even at N 0; a line past the cut draws nothing. Letters a ligature joins: `count_from_the_end`.

use super::TextEngine;
use super::layout::{Glyph, Line, TextLayout, is_space};
use super::utf8::codepoints;

/// How much of one line is drawn when MaxVisibleGraphemes hides part of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineReveal {
    /// Leading glyphs of `line.glyphs` drawn (spaces included).
    pub visible: usize,
    /// Pen x (glyph x units) where the hidden part starts: decorations end there and a drawn ellipsis
    /// starts there.
    pub cut: f64,
    /// Trailing glyphs of `line.glyphs` that are the truncation ellipsis.
    pub ellipsis: usize,
    /// Whether that ellipsis is drawn (moved to `cut`).
    pub ellipsis_drawn: bool,
    /// A ligature with some of its letters visible: its place in `line.glyphs`, how many are, and how many it joins.
    pub part: Option<(usize, u32, u32)>,
}

/// The visual cuts and, for plain text, the first hidden byte in source order. A line
/// reordered for display can still have visible letters after its first hidden glyph.
pub(in crate::engine) struct TextReveal {
    pub lines: Vec<Option<LineReveal>>,
    pub first_hidden: Option<u32>,
}

/// The rule of the emulator's utf8.graphemes (r-engine src/lua/prelude.luau): a code point
/// joins the previous cluster when it extends it (combining marks, variation selectors, skin tones, tags,
/// ZWJ), follows a ZWJ, is the LF of a CRLF, or completes a regional indicator pair.
fn extends(code: u32) -> bool {
    matches!(code, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F)
        || matches!(code, 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F | 0xE0100..=0xE01EF)
        || code == 0x200D
}

/// (1-based byte position, 0-based grapheme index) of every code point of `text`, by position.
pub fn grapheme_indices(text: &[u8]) -> Vec<(u32, u32)> {
    let points = codepoints(text);
    let mut out = Vec::with_capacity(points.len());
    let mut index: Option<u32> = None;
    let mut previous: Option<u32> = None;
    let mut joining = false;
    let mut flags = 0u32;
    for (code, position) in points {
        let mut join = previous.is_some() && (extends(code) || joining || (previous == Some(13) && code == 10));
        if (0x1F1E6..=0x1F1FF).contains(&code) {
            join = join || flags % 2 == 1;
            flags += 1;
        } else {
            flags = 0;
        }
        let current = match index {
            Some(current) if join => current,
            Some(current) => current + 1,
            None => 0,
        };
        index = Some(current);
        out.push((position, current));
        joining = code == 0x200D;
        previous = Some(code);
    }
    out
}

fn grapheme_at(indices: &[(u32, u32)], position: u32) -> u32 {
    match indices.binary_search_by_key(&position, |entry| entry.0) {
        Ok(found) => indices[found].1,
        Err(0) => 0,
        Err(after) => indices[after - 1].1,
    }
}

/// The graphemes a glyph stands for, `first` to `last`, and how many must be visible (more than `after`) for it to be drawn.
struct Span {
    run: u32,
    first: u32,
    last: u32,
    after: u32,
}

/// Studio draws as many of a line's glyphs as graphemes are visible less the letters that ligatures join: it counts the hidden
/// graphemes off the end of the glyphs. Each rich run and each line counts its own (a truncated line's ends at the ellipsis, a
/// wrapped one's before the space it broke at). A ligature that ends the line or the run counts letter by letter, and is drawn
/// up to the last visible one ([`LineReveal::part`]). Measured (Studio 0.751, recordings ui-text/text-visible-ligatures and
/// ui-text/text-visible-ligature-ends, SourceSans' "ff" and Roboto's "ffi"): "ffaffbffcffdffeff" draws nothing at 5, "ff" at 6,
/// five glyphs at 10, ten and half an "ff" at 16; "abff cdeg / hffi jklm" draws "a" at 2 and the second line's "h" at 12, not 11;
/// "abff\ncdeff\nhi" draws "a" at 1 and half of each line's "ff" at 3 and 9; "ab<b>cff</b>deff" half of the bold one at 4.
/// `kept`: how many of the spans the line keeps, the space it broke at left out. Returns the ligatures that end a run, by run
/// and first grapheme.
fn count_from_the_end(spans: &mut [Span], kept: usize) -> Vec<(u32, u32)> {
    let mut joined: Vec<(u32, u32, u32)> = spans.iter().filter(|span| span.last > span.first).map(|span| (span.run, span.first, span.last)).collect();
    if joined.is_empty() {
        return Vec::new();
    }
    // (a ligature of several glyphs counts once)
    joined.sort_unstable();
    joined.dedup();
    let end = |run: u32| spans[..kept].iter().filter(|span| span.run == run).map(|span| span.last).max();
    let (ends, inside): (Vec<_>, Vec<_>) = joined.into_iter().partition(|&(run, _, last)| end(run) == Some(last));
    for span in spans {
        for &(_, first, last) in inside.iter().filter(|entry| entry.0 == span.run) {
            // the letters joined before the glyph are in its own place already
            if first >= span.first {
                span.after += last - first;
            }
        }
    }
    ends.into_iter().map(|(run, first, _)| (run, first)).collect()
}

impl TextEngine {
    /// Trailing glyphs of a truncated line that are the layout's ellipsis (TextEngine::ellipsis, appended by
    /// truncation).
    fn ellipsis_glyphs(&self, layout: &TextLayout, line: &Line) -> usize {
        if !line.truncated {
            return 0;
        }
        if layout.runs.is_some() {
            return line.glyphs.iter().rev().take_while(|glyph| glyph.is_ellipsis()).count();
        }
        let Some(face) = layout.face else { return 0 };
        let Some(ellipsis) = self.ellipsis_cache.get(&(face, layout.size.to_bits())) else { return 0 };
        let count = ellipsis.0.len();
        if count == 0 || line.glyphs.len() < count {
            return 0;
        }
        let tail = &line.glyphs[line.glyphs.len() - count..];
        let same = tail
            .iter()
            .zip(&ellipsis.0)
            .all(|(a, b)| a.run == 0 && a.glyph == b.glyph && a.face == b.face && a.cluster == b.cluster && a.code == b.code);
        if same { count } else { 0 }
    }

    /// Per line, what MaxVisibleGraphemes `max` leaves drawn (None: the line is drawn whole); None when
    /// nothing is hidden (`max` < 0, or every laid-out grapheme is visible). `source` is the text laid out
    /// (DisplayText; a rich layout indexes its runs' text, i.e. ContentText, instead).
    pub fn reveal(&self, layout: &TextLayout, source: &[u8], max: f64) -> Option<Vec<Option<LineReveal>>> {
        self.reveal_for_export(layout, source, max).map(|result| result.lines)
    }

    pub(in crate::engine) fn reveal_for_export(&self, layout: &TextLayout, source: &[u8], max: f64) -> Option<TextReveal> {
        if !(max >= 0.0) {
            return None;
        }
        let rich_content;
        let (content, starts): (&[u8], Vec<u32>) = match &layout.runs {
            Some(runs) => {
                let mut content = Vec::new();
                let mut starts = Vec::with_capacity(runs.len());
                for run in runs.iter() {
                    starts.push(content.len() as u32);
                    content.extend_from_slice(&run.text);
                }
                rich_content = content;
                (&rich_content, starts)
            }
            None => (source, Vec::new()),
        };
        let indices = grapheme_indices(content);
        let max = max.floor();
        let mut out = Vec::with_capacity(layout.lines.len());
        let mut hidden = false;
        // The grapheme after the last one laid out so far: where a line without glyphs of its own starts
        let mut next = 0u32;
        let mut first_cut = u32::MAX;
        for line in &layout.lines {
            let ellipsis = self.ellipsis_glyphs(layout, line);
            let own = &line.glyphs[..line.glyphs.len() - ellipsis];
            let offset = |glyph: &Glyph| match glyph.run {
                0 => 0,
                run => starts.get(run as usize - 1).copied().unwrap_or(0),
            };
            let mut spans: Vec<Span> = own
                .iter()
                .map(|glyph| {
                    let first = grapheme_at(&indices, offset(glyph) + glyph.cluster);
                    let last = if glyph.joined == glyph.cluster { first } else { grapheme_at(&indices, offset(glyph) + glyph.joined) };
                    Span { run: glyph.run, first, last, after: first }
                })
                .collect();
            let broke_at = if line.paragraph_end { 0 } else { own.iter().rev().take_while(|glyph| is_space(glyph.code)).count() };
            let ends = count_from_the_end(&mut spans, own.len() - broke_at);
            let first = spans.first().map(|span| span.first);
            // Visual order can end in the middle of the source. An ellipsis on a
            // following empty line waits for the entire preceding line.
            next = spans.iter().fold(next, |next, span| next.max(span.last + 1));
            let mut cut = spans.iter().position(|span| span.after as f64 >= max);
            for (glyph, _) in own.iter().zip(&spans).filter(|(_, span)| span.after as f64 >= max) {
                first_cut = first_cut.min(glyph.cluster);
            }
            // A ligature that ends its run with some of its letters visible (one drawn as several glyphs is drawn whole)
            let part = ends.iter().find_map(|&end| {
                let mut glyphs = spans.iter().enumerate().filter(|(_, span)| (span.run, span.first) == end);
                let (index, span) = glyphs.next()?;
                let partly = glyphs.next().is_none() && (span.after as f64) < max && span.last as f64 >= max;
                partly.then(|| (index, max as u32 - span.after, span.last - span.first + 1))
            });
            if part.is_some() && cut.is_none() {
                cut = Some(own.len());
            }
            let reached = first.unwrap_or(next) as f64 <= max;
            let cut = match cut {
                None if ellipsis > 0 && !reached => Some(own.len()),
                cut => cut,
            };
            match cut {
                None => out.push(None),
                Some(index) => {
                    hidden = true;
                    let at = line.glyphs.get(index).map_or_else(|| line.glyphs.last().map_or(0.0, |glyph| glyph.x + glyph.advance), |glyph| glyph.x);
                    out.push(Some(LineReveal { visible: index, cut: at, ellipsis, ellipsis_drawn: ellipsis > 0 && reached, part }));
                }
            }
        }
        if !hidden {
            return None;
        }
        let first_hidden = if layout.runs.is_none() {
            let at = indices.partition_point(|&(_, grapheme)| (grapheme as f64) < max);
            // (a ligature hidden with its first letter visible: its glyph starts before the first hidden letter)
            indices.get(at).map(|&(byte, _)| byte.min(first_cut))
        } else {
            None
        };
        Some(TextReveal { lines: out, first_hidden })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphemes_follow_the_emulator_rule() {
        let indices = |text: &str| grapheme_indices(text.as_bytes()).into_iter().map(|entry| entry.1).collect::<Vec<_>>();
        assert_eq!(indices("ab"), vec![0, 1]);
        // e + combining acute is one grapheme; so is CRLF
        assert_eq!(indices("Cafe\u{301} x"), vec![0, 1, 2, 3, 3, 4, 5]);
        assert_eq!(indices("a\r\nb"), vec![0, 1, 1, 2]);
        // ZWJ sequences, skin tones and flag pairs
        assert_eq!(indices("\u{1F468}\u{200D}\u{1F469}!"), vec![0, 0, 0, 1]);
        assert_eq!(indices("\u{1F44D}\u{1F3FD}"), vec![0, 0]);
        assert_eq!(indices("\u{1F1F8}\u{1F1EA}\u{1F1EB}\u{1F1EE}"), vec![0, 0, 1, 1]);
        let positions = grapheme_indices("é!".as_bytes());
        assert_eq!(grapheme_at(&positions, 1), 0);
        assert_eq!(grapheme_at(&positions, 2), 0);
        assert_eq!(grapheme_at(&positions, 3), 1);
    }

    /// How many glyphs of a line of one run are drawn at each MaxVisibleGraphemes: `joined` are the letters each glyph stands for,
    /// `broke_at` how many spaces at its end the line broke at.
    fn drawn_at(joined: &[u32], broke_at: usize, visible: &[u32]) -> Vec<usize> {
        let mut next = 0;
        let mut spans: Vec<Span> = joined
            .iter()
            .map(|letters| {
                let first = next;
                next += letters;
                Span { run: 0, first, last: next - 1, after: first }
            })
            .collect();
        let kept = spans.len() - broke_at;
        count_from_the_end(&mut spans, kept);
        visible.iter().map(|&max| spans.iter().filter(|span| span.after < max).count()).collect()
    }

    /// Source: studio-automation ui-text/text-visible-ligatures and ui-text/text-visible-ligature-ends (Studio 0.751, SourceSans)
    #[test]
    fn hidden_graphemes_are_counted_off_the_end_of_the_glyphs() {
        // "ffaffbffcffdffeff": the ligature that ends the text is drawn from 16 on (at 16 half of it, `LineReveal::part`)
        assert_eq!(drawn_at(&[2, 1, 2, 1, 2, 1, 2, 1, 2, 1, 2], 0, &[5, 6, 10, 15, 16, 17]), [0, 1, 5, 10, 11, 11]);
        // the line "abff cdeg " of a longer text
        assert_eq!(drawn_at(&[1, 1, 2, 1, 1, 1, 1, 1, 1], 1, &[1, 2, 3]), [0, 1, 2]);
        // the line "abc dff gh jff " of a longer text: only the "ff" inside it takes one off, so its last shows from 13 on
        assert_eq!(drawn_at(&[1, 1, 1, 1, 1, 2, 1, 1, 1, 1, 1, 2, 1], 1, &[1, 2, 6, 7, 12, 13]), [0, 1, 5, 6, 11, 12]);
        // without a ligature, as many glyphs as graphemes
        assert_eq!(drawn_at(&[1, 1, 1], 0, &[0, 1, 2, 3]), [0, 1, 2, 3]);
    }
}
