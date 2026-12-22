//! The order a line's glyphs are drawn in: the Unicode Bidirectional Algorithm (UAX #9), which Enum.TextDirection.Auto names
//! ("Automatically determines text direction from the first strong directional character using the Unicode Bidirectional
//! Algorithm"). On plain text mixing left-to-right and right-to-left letters, TextDirection orders the resolved runs (see `levels`).
//!
//! Text is laid out in the order it is written: the lines break there, and their widths, TextBounds and alignment do not depend on
//! its direction. [`order`] then puts each line's glyphs in the order they are drawn in, from left to right, with pens that follow
//! it. The crate unicode-bidi gives the levels; this module adds what UAX #9 leaves to the program that draws: the whitespace a line
//! ends with (L1), marks kept on their base (L3) and mirrored brackets (L4). Letters that join (Arabic) have the shapes their
//! neighbours give them already (opentype.rs `shape_harfbuzz`).

use r_engine::gui::text::TextDirection;
use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};

use super::fonts::FaceId;
use super::layout::{Glyph, Line, is_space};

/// The brackets drawn mirrored in right-to-left text (Unicode's BidiMirroring.txt, the ones of everyday text)
const MIRRORED: [(char, char); 6] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>'), ('«', '»'), ('‹', '›')];

fn mirrored(code: u32) -> Option<u32> {
    let code = char::from_u32(code)?;
    MIRRORED.iter().find_map(|&(open, close)| if code == open { Some(close) } else { (code == close).then_some(open) }).map(u32::from)
}

fn class(code: u32) -> BidiClass {
    char::from_u32(code).map_or(BidiClass::ON, bidi_class)
}

/// Whether a paragraph is drawn in another order than it is written in: it runs right to left, or something in it does
fn turns(glyphs: &[Glyph], direction: TextDirection) -> bool {
    use BidiClass::{AL, R, RLE, RLI, RLO};
    // (no character below Hebrew's block goes right to left)
    direction == TextDirection::RightToLeft || glyphs.iter().any(|glyph| glyph.code >= 0x590 && matches!(class(glyph.code), R | AL | RLE | RLI | RLO))
}

/// Only ordinary mixed plain text was measured. Keep explicit embeddings, overrides and isolates intact.
fn mixed_plain(glyphs: &[Glyph]) -> bool {
    use BidiClass::{AL, B, FSI, L, LRE, LRI, LRO, PDF, PDI, R, RLE, RLI, RLO, S};
    let (mut left, mut right) = (false, false);
    for glyph in glyphs {
        if glyph.run != 0 || matches!(glyph.code, 0x061C | 0x200E | 0x200F) {
            return false;
        }
        match class(glyph.code) {
            L => left = true,
            R | AL => right = true,
            B | S | LRE | RLE | LRO | RLO | PDF | LRI | RLI | FSI | PDI => return false,
            _ => {}
        }
    }
    left && right
}

/// The level of each glyph of a paragraph, and the paragraph's own
struct Levels {
    glyphs: Vec<Level>,
    own: Level,
    mixed: bool,
}

fn levels(glyphs: &[Glyph], direction: TextDirection, complete: bool) -> Levels {
    let mut text = String::with_capacity(glyphs.len());
    let mut starts = Vec::with_capacity(glyphs.len());
    for glyph in glyphs {
        starts.push(text.len());
        text.push(char::from_u32(glyph.code).unwrap_or(char::REPLACEMENT_CHARACTER));
    }
    let base = match direction {
        TextDirection::Auto => None,
        TextDirection::LeftToRight => Some(Level::ltr()),
        TextDirection::RightToLeft => Some(Level::rtl()),
    };
    // Studio 0.751, ui-text/text-direction: the runs of "Hello עולם 123" keep their spaces and internal
    // order in both directions. The three spans (65, 66, 40 device px) trade places as units. Resolve
    // neutrals with the text's own direction, then put every run at the outermost level of its parity.
    let mixed = complete && mixed_plain(glyphs);
    let info = BidiInfo::new(&text, if mixed { None } else { base });
    let own = base.or_else(|| info.paragraphs.first().map(|paragraph| paragraph.level)).unwrap_or(Level::ltr());
    let mut levels: Vec<_> = starts.into_iter().map(|start| info.levels[start]).collect();
    if mixed {
        let left = if own.is_rtl() { Level::new(2).unwrap() } else { Level::ltr() };
        for level in &mut levels {
            *level = if level.is_rtl() { Level::rtl() } else { left };
        }
    }
    Levels { glyphs: levels, own, mixed }
}

/// Puts the glyphs of each line in the order they are drawn in. `owners` names each line's paragraph; `glyph_of` gives a face's glyph
/// for a code point (a mirrored bracket's).
pub(super) fn order(lines: &mut [Line], owners: &[usize], paragraphs: &[Vec<Glyph>], direction: TextDirection, glyph_of: &mut dyn FnMut(FaceId, u32) -> Option<u32>) {
    let mut resolved: Option<(usize, bool, Levels)> = None;
    for (line, &owner) in lines.iter_mut().zip(owners) {
        let Some(paragraph) = paragraphs.get(owner) else { continue };
        if line.glyphs.is_empty() || !turns(paragraph, direction) {
            continue;
        }
        // Keep the original ellipsis order local to the line that was truncated. A dropped or
        // shortened line below this one must not move any earlier letters.
        if resolved.as_ref().is_none_or(|(held, truncated, ..)| *held != owner || *truncated != line.truncated) {
            resolved = Some((owner, line.truncated, levels(paragraph, direction, !line.truncated)));
        }
        let Some((_, _, levels)) = &resolved else { continue };
        order_line(line, paragraph, levels, glyph_of);
    }
}

fn order_line(line: &mut Line, paragraph: &[Glyph], levels: &Levels, glyph_of: &mut dyn FnMut(FaceId, u32) -> Option<u32>) {
    let own = levels.own;
    // (the whitespace a wrapped line ends with hangs past its end: it draws nothing and is not in the line's width)
    let hanging = if line.paragraph_end || line.truncated { 0 } else { line.glyphs.iter().rev().take_while(|glyph| is_space(glyph.code)).count() };
    let count = line.glyphs.len() - hanging;
    let glyphs = &line.glyphs[..count];
    // The level of each glyph: its place in the paragraph is found by its pen (a truncation's ellipsis has none, and takes the paragraph's)
    let mut place = 0;
    let mut own_levels: Vec<Level> = glyphs
        .iter()
        .map(|glyph| {
            if glyph.is_ellipsis() {
                return own;
            }
            let found = (place..paragraph.len()).find(|&at| paragraph[at].pen == glyph.pen && paragraph[at].code == glyph.code);
            place = found.map_or(place, |at| at + 1);
            found.map_or(own, |at| levels.glyphs[at])
        })
        .collect();
    // L1: tabs, and the whitespace before one or at the line's end, are at the paragraph's level
    let mut ends = true;
    for (glyph, level) in glyphs.iter().zip(&mut own_levels).rev() {
        let tab = class(glyph.code) == BidiClass::S;
        if tab || ends && is_space(glyph.code) {
            *level = own;
        }
        ends = tab || ends && is_space(glyph.code);
    }
    // L3: a mark stays with the glyph it is on, and an ellipsis is one piece
    let mut pieces: Vec<std::ops::Range<usize>> = Vec::with_capacity(count);
    for (at, glyph) in glyphs.iter().enumerate() {
        match pieces.last_mut() {
            Some(piece) if class(glyph.code) == BidiClass::NSM && !glyphs[at - 1].is_ellipsis() || glyph.is_ellipsis() && glyphs[at - 1].is_ellipsis() => piece.end = at + 1,
            _ => pieces.push(at..at + 1),
        }
    }
    let piece_levels: Vec<Level> = pieces.iter().map(|piece| own_levels[piece.start]).collect();
    let mut drawn = Vec::with_capacity(line.glyphs.len());
    let (mut x, mut pen) = (0.0, 0.0);
    let mut previous = None;
    for at in BidiInfo::reorder_visual(&piece_levels) {
        let level = piece_levels[at];
        // Studio 0.751, ui-text/text-direction: "abc" in "مرحبا 2025 abc" keeps its glyphs at
        // 0, 14 and 29 px within the run in either order. Start each run at its whole-pixel x,
        // keeping the exact advances within it and the original rounded advances for layout.
        if levels.mixed && previous != Some(level) {
            pen = x;
        }
        previous = Some(level);
        let piece = &glyphs[pieces[at].clone()];
        let (first, last) = (piece[0], piece[piece.len() - 1]);
        let ellipsis = first.is_ellipsis();
        // (an ellipsis keeps pens below zero, which tell it from text; before the text they end at zero, where the text's start)
        let shift = if !ellipsis {
            pen - first.pen
        } else if drawn.is_empty() {
            -last.end
        } else {
            0.0
        };
        for glyph in piece {
            let mut copy = *glyph;
            copy.x = x;
            copy.pen += shift;
            copy.end += shift;
            // L4
            if level.is_rtl()
                && let Some(code) = mirrored(glyph.code)
                && let Some(other) = glyph_of(glyph.face, code)
            {
                copy.glyph = other;
                copy.code = code;
            }
            x += glyph.advance;
            drawn.push(copy);
        }
        if !ellipsis {
            pen += last.end - first.pen;
        }
    }
    for glyph in &line.glyphs[count..] {
        let mut copy = *glyph;
        (copy.x, copy.pen, copy.end) = (x, pen, pen + glyph.end - glyph.pen);
        pen = copy.end;
        drawn.push(copy);
    }
    line.glyphs = drawn;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A paragraph of 10 px glyphs (marks 0 px wide).
    fn paragraph(text: &str) -> Vec<Glyph> {
        let mut pen = 0.0;
        text.char_indices()
            .map(|(at, c)| {
                let advance = if bidi_class(c) == BidiClass::NSM { 0.0 } else { 10.0 };
                let glyph = Glyph { glyph: c as u32, face: 0, x: pen, x_offset: 0.0, advance, cluster: at as u32 + 1, code: c as u32, size: 10.0, run: 0, pen, end: pen + advance, offset: 0.0, rise: 0.0 };
                pen += advance;
                glyph
            })
            .collect()
    }

    /// The paragraph drawn on one line, with mirrored glyphs for brackets.
    fn drawn(text: &str, direction: TextDirection) -> String {
        let glyphs = paragraph(text);
        let width = glyphs.last().map_or(0.0, |glyph| glyph.end);
        let mut line = [Line { glyphs: glyphs.clone(), width, first: 1, last: glyphs.len(), paragraph_end: true, split: false, truncated: false, top: 0.0, height: 10.0, default_size: 10.0 }];
        order(&mut line, &[0], &[glyphs], direction, &mut |_, code| Some(code));
        let mut at = 0.0;
        for glyph in &line[0].glyphs {
            assert_eq!((glyph.x, glyph.pen), (at, at), "{text:?}: the glyphs follow each other");
            at += glyph.advance;
        }
        assert_eq!((at, line[0].width), (width, width), "{text:?} keeps its width");
        line[0].glyphs.iter().filter_map(|glyph| char::from_u32(glyph.glyph)).collect()
    }

    /// Auto: the first strong character decides (P2, P3), digits are not strong; a forced direction does not read the text
    #[test]
    fn the_base_direction_is_the_first_strong_characters_or_the_forced_one() {
        use TextDirection::{Auto, LeftToRight, RightToLeft};
        assert_eq!(drawn("abc!", Auto), "abc!");
        assert_eq!(drawn("אבג!", Auto), "!גבא");
        assert_eq!(drawn("1 abc אב!", Auto), "1 abc בא!");
        assert_eq!(drawn("אב abc!", Auto), "!abc בא");
        assert_eq!(drawn("אבג!", LeftToRight), "גבא!");
        assert_eq!(drawn("abc!", RightToLeft), "!abc");
    }

    // Studio 0.751, ui-text/text-direction. The expected strings list glyphs from the left edge.
    #[test]
    fn mixed_runs_keep_their_spaces_numbers_and_brackets() {
        use TextDirection::{Auto, LeftToRight, RightToLeft};
        for direction in [Auto, LeftToRight] {
            assert_eq!(drawn("Hello עולם 123", direction), "Hello  םלוע123");
        }
        assert_eq!(drawn("Hello עולם 123", RightToLeft), "123 םלועHello ");
        assert_eq!(drawn("שלום world!", LeftToRight), " םולשworld!");
        assert_eq!(drawn("مرحبا 2025 abc", LeftToRight), " ابحرم2025 abc");
        assert_eq!(drawn("(שלום) [x]", LeftToRight), "] (םולש)x[");
        for direction in [Auto, RightToLeft] {
            assert_eq!(drawn("שלום world!", direction), "!world םולש");
            assert_eq!(drawn("مرحبا 2025 abc", direction), "abc 2025 ابحرم");
            assert_eq!(drawn("(שלום) [x]", direction), "[x] (םולש)");
        }
    }

    #[test]
    fn mixed_runs_start_at_their_whole_pixel_and_keep_exact_steps_inside() {
        use TextDirection::{LeftToRight, RightToLeft};
        let mut glyphs = paragraph("abאב12");
        for (glyph, advance) in glyphs.iter_mut().zip([10.25, 10.125, 10.25, 10.25, 10.25, 12.125]) {
            glyph.advance = advance;
        }
        crate::engine::text::layout::round_pen(std::slice::from_mut(&mut glyphs));
        // The middle run is 20.5 px wide. Its two logical boundaries round to 20 and 41.
        for (direction, order_indices, middle) in [
            (LeftToRight, [0, 1, 3, 2, 4, 5], 20.0),
            (RightToLeft, [4, 5, 3, 2, 0, 1], 22.0),
        ] {
            let mut lines = [Line {
                glyphs: glyphs.clone(), width: 63.0, first: 1, last: 6, paragraph_end: true,
                split: false, truncated: false, top: 0.0, height: 10.0, default_size: 10.0,
            }];
            order(&mut lines, &[0], std::slice::from_ref(&glyphs), direction, &mut |_, code| Some(code));
            let line = &lines[0];
            let mut x = 0.0;
            for (glyph, index) in line.glyphs.iter().zip(order_indices) {
                let original = glyphs[index];
                assert_eq!((glyph.cluster, glyph.x, glyph.advance), (original.cluster, x, original.advance));
                assert_eq!(glyph.end - glyph.pen, original.end - original.pen);
                x += original.advance;
            }
            assert_eq!((x, line.width), (63.0, 63.0));
            let pens: Vec<_> = line.glyphs.iter().map(|glyph| glyph.pen).collect();
            assert_eq!(pens, [0.0, 10.25, middle, middle + 10.25, middle + 21.0, middle + 31.25]);
        }
    }

    #[test]
    fn a_change_of_level_alone_does_not_restart_the_pen() {
        for (text, run, truncated) in [("א12", 0, false), ("אab", 1, false), ("אab", 0, true)] {
            let mut glyphs = paragraph(text);
            for glyph in &mut glyphs {
                glyph.run = run;
                glyph.advance = 10.25;
            }
            crate::engine::text::layout::round_pen(std::slice::from_mut(&mut glyphs));
            let mut lines = [Line {
                glyphs: glyphs.clone(), width: 31.0, first: 1, last: 3, paragraph_end: true,
                split: false, truncated, top: 0.0, height: 10.0, default_size: 10.0,
            }];
            order(&mut lines, &[0], &[glyphs], TextDirection::Auto, &mut |_, code| Some(code));
            let last = lines[0].glyphs[2];
            assert_eq!((last.code, last.x, last.pen), ('א' as u32, 21.0, 20.5));
        }
    }

    #[test]
    fn a_hidden_neutral_does_not_hide_the_logical_prefix() {
        use crate::engine::text::{FontPaths, TextEngine, TextLayout};
        let absent = "no-fonts-for-direction-test".to_string();
        let engine = TextEngine::new(FontPaths { root: absent.clone(), cache: absent.clone(), content_root: Some(absent), fonts: None });
        for (text, max, first_hidden) in [("א a", 1.0, 3), ("א!a", 1.0, 3), ("שלום world!", 4.0, 9)] {
            let glyphs = paragraph(text);
            let width = glyphs.last().unwrap().end;
            let mut lines = vec![Line {
                glyphs: glyphs.clone(), width, first: 1, last: glyphs.len(), paragraph_end: true,
                split: false, truncated: false, top: 0.0, height: 10.0, default_size: 10.0,
            }];
            order(&mut lines, &[0], &[glyphs], TextDirection::LeftToRight, &mut |_, code| Some(code));
            let layout = TextLayout {
                lines, fits: true, natural_width: width, fit_width: width, broken: false, width, height: 10.0,
                line_height: 10.0, size: 10.0, face: None, runs: None, rich: false, dropped: 0,
            };
            let cut = engine.reveal_for_export(&layout, text.as_bytes(), max).unwrap();
            assert_eq!(cut.lines[0].unwrap().visible, 0);
            assert_eq!(cut.first_hidden, Some(first_hidden));
            assert_eq!(engine.reveal_for_export(&layout, text.as_bytes(), 0.0).unwrap().first_hidden, Some(1));
            assert!(engine.reveal(&layout, text.as_bytes(), 100.0).is_none());
        }
    }

    #[test]
    fn a_following_ellipsis_waits_for_the_logical_end_of_the_line() {
        use crate::engine::text::{FontPaths, TextEngine, TextLayout};
        let absent = "no-fonts-for-direction-test".to_string();
        let mut engine = TextEngine::new(FontPaths { root: absent.clone(), cache: absent.clone(), content_root: Some(absent), fonts: None });
        let glyphs = paragraph("אaב!");
        let dots = paragraph("…");
        engine.ellipsis_cache.insert((0, 10.0_f64.to_bits()), (dots.clone(), 10.0).into());
        let line = |glyphs: Vec<Glyph>, truncated| Line {
            width: glyphs.last().unwrap().end, first: 1, last: glyphs.len(), glyphs, paragraph_end: true,
            split: false, truncated, top: if truncated { 10.0 } else { 0.0 }, height: 10.0, default_size: 10.0,
        };
        let mut lines = vec![line(glyphs.clone(), false), line(dots, true)];
        order(&mut lines[..1], &[0], &[glyphs], TextDirection::LeftToRight, &mut |_, code| Some(code));
        assert_eq!(lines[0].glyphs.last().unwrap().code, 'ב' as u32);
        let layout = TextLayout {
            lines, fits: false, natural_width: 40.0, fit_width: 40.0, broken: true, width: 40.0, height: 20.0,
            line_height: 10.0, size: 10.0, face: Some(0), runs: None, rich: false, dropped: 1,
        };
        let text = "אaב!\n\nx".as_bytes();
        let cut = engine.reveal(&layout, text, 3.0).unwrap();
        assert!(!cut[1].unwrap().ellipsis_drawn);
        assert!(engine.reveal(&layout, text, 4.0).is_none());
    }

    #[test]
    fn dropping_or_truncating_the_second_paragraph_does_not_change_the_first() {
        let paragraphs = [paragraph("א!a"), paragraph("second")];
        let line = |glyphs: &[Glyph], truncated| Line {
            glyphs: glyphs.to_vec(), width: 30.0, first: 1, last: glyphs.len(), paragraph_end: true,
            split: false, truncated, top: 0.0, height: 10.0, default_size: 10.0,
        };
        let mut lines = [line(&paragraphs[0], false), line(&paragraphs[1][..3], true)];
        for rows in [1, 2] {
            lines[0] = line(&paragraphs[0], false);
            order(&mut lines[..rows], &[0, 1], &paragraphs, TextDirection::LeftToRight, &mut |_, code| Some(code));
            let codes: String = lines[0].glyphs.iter().map(|glyph| char::from_u32(glyph.code).unwrap()).collect();
            assert_eq!(codes, "!אa");
        }
    }

    #[test]
    fn wrapped_mixed_runs_change_order_on_their_own_line() {
        let first = "One two שלום עולם three ";
        let paragraph = paragraph(&format!("{first}four five"));
        let split = first.chars().count();
        let line = |start: usize, end: usize| Line {
            glyphs: paragraph[start..end].to_vec(),
            width: 10.0 * (end - start - usize::from(end == split)) as f64,
            first: start + 1,
            last: end,
            paragraph_end: end == paragraph.len(),
            split: false,
            truncated: false,
            top: 0.0,
            height: 10.0,
            default_size: 10.0,
        };
        let mut lines = [line(0, split), line(split, paragraph.len())];
        order(&mut lines, &[0, 0], &[paragraph], TextDirection::RightToLeft, &mut |_, code| Some(code));
        let text = |line: &Line| line.glyphs.iter().filter_map(|glyph| char::from_u32(glyph.glyph)).collect::<String>();
        // One space follows "two" and the other hangs at the wrap.
        assert_eq!(text(&lines[0]), " threeםלוע םולשOne two  ");
        assert_eq!(text(&lines[1]), "four five");
    }

    #[test]
    fn only_mixed_plain_paragraphs_flatten_levels() {
        use TextDirection::{LeftToRight, RightToLeft};
        let raw = paragraph("א a");
        assert!(mixed_plain(&raw));
        assert_eq!(levels(&raw, LeftToRight, false).glyphs, [Level::rtl(), Level::ltr(), Level::ltr()]);
        assert_eq!(drawn("א a", LeftToRight), " אa");
        for runs in [[1, 1, 1], [1, 1, 2], [0, 0, 1]] {
            let mut styled = raw.clone();
            for (glyph, run) in styled.iter_mut().zip(runs) {
                glyph.run = run;
            }
            assert!(!mixed_plain(&styled));
            assert_eq!(levels(&styled, LeftToRight, true).glyphs, [Level::rtl(), Level::ltr(), Level::ltr()]);
        }
        for control in [
            '\t', '\u{61c}', '\u{200e}', '\u{200f}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}',
            '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
        ] {
            assert!(!mixed_plain(&paragraph(&format!("א a{control}"))), "{control:?}");
        }
        assert!(!mixed_plain(&paragraph("א 123")));
        assert!(!mixed_plain(&paragraph("א ١٢٣")));
        assert_eq!(drawn("123-456 7.5%", RightToLeft), "7.5% 123-456");
        assert_eq!(drawn("א\u{5B8} a", LeftToRight), " א\u{5B8}a");
    }

    /// Numbers in right-to-left text read left to right (W2, I1, I2), brackets are mirrored (L4), marks stay on their letter (L3)
    #[test]
    fn numbers_brackets_and_marks_in_right_to_left_text() {
        use TextDirection::{Auto, RightToLeft};
        assert_eq!(drawn("אב 123 גד", Auto), "דג 123 בא");
        assert_eq!(drawn("א(ב)ג", Auto), "ג(ב)א");
        assert_eq!(drawn("(abc)", RightToLeft), "(abc)");
        assert_eq!(drawn("א\u{5B8}ב", Auto), "בא\u{5B8}");
    }
}
