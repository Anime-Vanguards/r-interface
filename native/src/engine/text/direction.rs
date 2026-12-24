//! The order a line's glyphs are drawn in: the Unicode Bidirectional Algorithm (UAX #9), which Enum.TextDirection.Auto names
//! ("Automatically determines text direction from the first strong directional character using the Unicode Bidirectional
//! Algorithm"). TextDirection does not resolve the characters, it orders the resolved runs (see `places`).
//!
//! Text is laid out in the order it is written: the lines break there, and their widths and TextBounds do not depend on its
//! direction. [`order`] then puts each line's glyphs in the order they are drawn in, from left to right, with pens that follow
//! it. The crate unicode-bidi gives the levels; this module adds what UAX #9 leaves to the program that draws: marks kept on their
//! base (L3) and mirrored brackets (L4), and in text with explicit controls the whitespace a line ends with (L1). Letters that join
//! (Arabic) have the shapes their neighbours give them already (opentype.rs `shape_harfbuzz`).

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

/// Whether something in a paragraph runs right to left
fn turns(glyphs: &[Glyph]) -> bool {
    use BidiClass::{AL, R, RLE, RLI, RLO};
    // (no character below Hebrew's block goes right to left)
    glyphs.iter().any(|glyph| glyph.code >= 0x590 && matches!(class(glyph.code), R | AL | RLE | RLI | RLO))
}

/// Whether a text's own direction is right to left: the one TextDirection gives, or for Auto its first letter's. The whole text has
/// one: the second line of "ab שלום\nאבג cd" is ordered left to right in Auto (Studio 0.751, ui-text/text-direction-runs).
pub(super) fn right_to_left(paragraphs: &[Vec<Glyph>], direction: TextDirection) -> bool {
    match direction {
        TextDirection::LeftToRight => false,
        TextDirection::RightToLeft => true,
        TextDirection::Auto => paragraphs
            .iter()
            .flatten()
            .find_map(|glyph| match class(glyph.code) {
                BidiClass::L => Some(false),
                BidiClass::R | BidiClass::AL => Some(true),
                _ => None,
            })
            .unwrap_or(false),
    }
}

/// Embeddings, overrides and isolates (and characters that end a paragraph) were not measured: text with one goes by UAX #9.
fn explicit(glyphs: &[Glyph]) -> bool {
    use BidiClass::{B, FSI, LRE, LRI, LRO, PDF, PDI, RLE, RLI, RLO};
    glyphs.iter().any(|glyph| matches!(glyph.code, 0x061C | 0x200E | 0x200F) || matches!(class(glyph.code), B | LRE | RLE | LRO | RLO | PDF | LRI | RLI | FSI | PDI))
}

/// Where a glyph of a paragraph is drawn
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    /// The tag run it is in (rich text; 0 in plain text)
    part: u32,
    level: Level,
    /// Ordered with its whole run, not as UAX #9 has it
    whole: bool,
}

fn own_level(paragraphs: &[Vec<Glyph>], direction: TextDirection) -> Level {
    if right_to_left(paragraphs, direction) { Level::rtl() } else { Level::ltr() }
}

/// The place of each glyph of a paragraph in a text whose own direction is `own`. Measured (Studio 0.751, ui-text/text-direction,
/// -mixed and -runs):
///
/// - The characters are resolved by the paragraph's own first letter, and the runs that gives keep their spaces and their inner order
///   in every TextDirection; it only says which end the first run is at. "ab (cd) ef!" is one run, drawn as written in all three,
///   "שלום." one with its stop on the left. A text without a letter has the text's own direction: "12-34 5.6%" is drawn
///   "5.6% 12-34" in RightToLeft.
/// - A tab is a space like another, not a separator: "ab\tcd" is one run.
/// - Each tag run of rich text is a text of its own, and they follow each other from left to right in every direction:
///   "שלום <b>123</b>" has the Hebrew on the left, its space before it.
fn places(glyphs: &[Glyph], own: Level) -> Vec<Place> {
    let mut places = Vec::with_capacity(glyphs.len());
    let mut text = String::new();
    let mut starts = Vec::new();
    for part in glyphs.chunk_by(|a, b| a.run == b.run) {
        let whole = !explicit(part);
        text.clear();
        starts.clear();
        for glyph in part {
            starts.push(text.len());
            let code = char::from_u32(glyph.code).unwrap_or(char::REPLACEMENT_CHARACTER);
            text.push(if whole && bidi_class(code) == BidiClass::S { ' ' } else { code });
        }
        let letters = part.iter().any(|glyph| matches!(class(glyph.code), BidiClass::L | BidiClass::R | BidiClass::AL));
        let info = BidiInfo::new(&text, if whole && letters { None } else { Some(own) });
        // Every whole run is at the outermost level of its direction, so they trade places as units
        let left = if own.is_rtl() { Level::new(2).unwrap() } else { Level::ltr() };
        places.extend(starts.iter().map(|&start| {
            let level = match info.levels[start] {
                level if !whole => level,
                level if level.is_rtl() => Level::rtl(),
                _ => left,
            };
            Place { part: part[0].run, level, whole }
        }));
    }
    places
}

/// Puts the glyphs of each line in the order they are drawn in. `owners` names each line's paragraph; `glyph_of` gives a face's glyph
/// for a code point (a mirrored bracket's).
pub(super) fn order(lines: &mut [Line], owners: &[usize], paragraphs: &[Vec<Glyph>], direction: TextDirection, glyph_of: &mut dyn FnMut(FaceId, u32) -> Option<u32>) {
    let own = own_level(paragraphs, direction);
    let mut resolved: Option<(usize, Vec<Place>)> = None;
    for (line, &owner) in lines.iter_mut().zip(owners) {
        let Some(paragraph) = paragraphs.get(owner) else { continue };
        if line.glyphs.is_empty() || !(own.is_rtl() || turns(paragraph)) {
            continue;
        }
        if resolved.as_ref().is_none_or(|(held, _)| *held != owner) {
            resolved = Some((owner, places(paragraph, own)));
        }
        let Some((_, places)) = &resolved else { continue };
        order_line(line, paragraph, places, own, glyph_of);
    }
}

/// The spaces of `paragraph` from `at` on
fn spaces(paragraph: &[Glyph], at: usize) -> &[Glyph] {
    let rest = &paragraph[at..];
    &rest[..rest.iter().take_while(|glyph| is_space(glyph.code)).count()]
}

/// The spaces a truncated line of plain text keeps before its ellipsis: those its last run ends with, when the next run is the first
/// that does not fit. Measured (Studio 0.751, ui-text/text-direction-runs, AtEnd in 177 px): "ab שלום cd אבג ef gh" is cut to
/// "ab שלום cd …", 177 px, and "ab (cd) ef! ghijklmnop", one run, to "ab (cd) ef!…".
pub(super) fn run_end_spaces<'a>(line: &Line, paragraphs: &'a [Vec<Glyph>], owner: usize, direction: TextDirection) -> &'a [Glyph] {
    let own = own_level(paragraphs, direction);
    let paragraph = &paragraphs[owner];
    if !(own.is_rtl() || turns(paragraph)) || !line.glyphs.last().is_some_and(Glyph::is_ellipsis) {
        return &[];
    }
    let last = line.glyphs.iter().rev().find(|glyph| !glyph.is_ellipsis());
    let Some(at) = last.and_then(|last| paragraph.iter().position(|glyph| glyph.pen == last.pen && glyph.code == last.code)) else { return &[] };
    let spaces = spaces(paragraph, at + 1);
    let next = at + 1 + spaces.len();
    if spaces.is_empty() || next == paragraph.len() {
        return &[];
    }
    let places = places(paragraph, own);
    if places[next - 1] == places[next] || places[at] != places[next - 1] { &[] } else { spaces }
}

fn order_line(line: &mut Line, paragraph: &[Glyph], places: &[Place], own: Level, glyph_of: &mut dyn FnMut(FaceId, u32) -> Option<u32>) {
    // (the whitespace a wrapped line ends with hangs past its end: it draws nothing and is not in the line's width)
    let hanging = if line.paragraph_end || line.truncated { 0 } else { line.glyphs.iter().rev().take_while(|glyph| is_space(glyph.code)).count() };
    let count = line.glyphs.len() - hanging;
    let glyphs = &line.glyphs[..count];
    // The place of each glyph: which of the paragraph's it is, its pen tells. An ellipsis is in the run the text was cut in: the one
    // of the last glyph before the word that did not fit
    let mut next = 0;
    let mut own_places: Vec<Place> = glyphs
        .iter()
        .map(|glyph| {
            let without = Place { part: glyph.run, level: own, whole: true };
            if glyph.is_ellipsis() {
                let cut = next + spaces(paragraph, next).len();
                return cut.checked_sub(1).map(|at| places[at]).filter(|place| place.whole).unwrap_or(without);
            }
            let found = (next..paragraph.len()).find(|&at| paragraph[at].pen == glyph.pen && paragraph[at].code == glyph.code);
            next = found.map_or(next, |at| at + 1);
            found.map_or(without, |at| places[at])
        })
        .collect();
    // L1 (in text with explicit controls): tabs, and the whitespace before one or at the line's end, are at the level of the text's
    // own direction
    let mut ends = true;
    for (glyph, place) in glyphs.iter().zip(&mut own_places).rev() {
        ends = class(glyph.code) == BidiClass::S || ends && is_space(glyph.code);
        if ends && !place.whole {
            place.level = own;
        }
    }
    // L3: a mark stays with the glyph it is on, and an ellipsis is one piece
    let mut pieces: Vec<std::ops::Range<usize>> = Vec::with_capacity(count);
    for (at, glyph) in glyphs.iter().enumerate() {
        match pieces.last_mut() {
            Some(piece) if class(glyph.code) == BidiClass::NSM && !glyphs[at - 1].is_ellipsis() || glyph.is_ellipsis() && glyphs[at - 1].is_ellipsis() => piece.end = at + 1,
            _ => pieces.push(at..at + 1),
        }
    }
    // An ellipsis is drawn on the right of its run, also of one that goes right to left (ui-text/text-direction-runs: "שלום אבג…" has
    // it there in all three directions)
    if let Some(piece) = pieces.pop_if(|piece| glyphs[piece.start].is_ellipsis()) {
        let place = own_places[piece.start];
        let run = if place.level.is_rtl() { pieces.iter().rev().take_while(|piece| own_places[piece.start] == place).count() } else { 0 };
        pieces.insert(pieces.len() - run, piece);
    }
    let mut visual = Vec::with_capacity(pieces.len());
    for part in pieces.chunk_by(|a, b| own_places[a.start].part == own_places[b.start].part) {
        let levels: Vec<Level> = part.iter().map(|piece| own_places[piece.start].level).collect();
        visual.extend(BidiInfo::reorder_visual(&levels).into_iter().map(|at| part[at].clone()));
    }
    let mut drawn = Vec::with_capacity(line.glyphs.len());
    let (mut x, mut pen) = (0.0, 0.0);
    let mut previous = None;
    for piece in visual {
        let place = own_places[piece.start];
        // Studio 0.751, ui-text/text-direction: "abc" in "مرحبا 2025 abc" keeps its glyphs at
        // 0, 14 and 29 px within the run in either order. Start each run at its whole-pixel x,
        // keeping the exact advances within it and the original rounded advances for layout.
        // (ui-text/text-direction-mixed: the Hebrew after "123" in "שלום אבג 123" too)
        let before = pen;
        if place.whole && previous != Some(place) {
            pen = x;
        }
        previous = Some(place);
        let piece = &glyphs[piece];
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
        // (its pen goes on from the text before it, so one that starts a run is moved to that run's whole pixel: "שלום 123…", left to
        // right)
        let offset = if ellipsis && !drawn.is_empty() { pen - before } else { 0.0 };
        for glyph in piece {
            let mut copy = *glyph;
            copy.x = x;
            copy.pen += shift;
            copy.end += shift;
            copy.offset += offset;
            // L4
            if place.level.is_rtl()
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
                let glyph = Glyph { glyph: c as u32, face: 0, x: pen, x_offset: 0.0, advance, cluster: at as u32 + 1, joined: at as u32 + 1, code: c as u32, size: 10.0, run: 0, pen, end: pen + advance, offset: 0.0, rise: 0.0 };
                pen += advance;
                glyph
            })
            .collect()
    }

    /// The paragraph drawn on one line, with mirrored glyphs for brackets.
    fn drawn(text: &str, direction: TextDirection) -> String {
        let glyphs = paragraph(text);
        let width = glyphs.last().map_or(0.0, |glyph| glyph.end);
        let mut line = [Line { glyphs: glyphs.clone(), width, first: 1, last: glyphs.len(), paragraph_end: true, split: false, truncated: false, top: 0.0, height: 10.0, default_size: 10.0, ascent: None }];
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
        use TextDirection::Auto;
        assert_eq!(drawn("abc!", Auto), "abc!");
        assert_eq!(drawn("אבג!", Auto), "!גבא");
        assert_eq!(drawn("1 abc אב!", Auto), "1 abc בא!");
        assert_eq!(drawn("אב abc!", Auto), "!abc בא");
    }

    // Studio 0.751, ui-text/text-direction-mixed (Studio's whole-run order, not UAX #9's, which reads "גבא!" and "!abc")
    #[test]
    fn a_forced_direction_orders_the_runs_of_the_texts_own_direction() {
        use TextDirection::{Auto, LeftToRight, RightToLeft};
        for direction in [Auto, LeftToRight, RightToLeft] {
            assert_eq!(drawn("ab (cd) ef!", direction), "ab (cd) ef!");
            assert_eq!(drawn("אבג.", direction), ".גבא");
        }
        for direction in [Auto, LeftToRight] {
            assert_eq!(drawn("12-34 5.6%", direction), "12-34 5.6%");
        }
        assert_eq!(drawn("12-34 5.6%", RightToLeft), "5.6% 12-34");
        for direction in [Auto, RightToLeft] {
            assert_eq!(drawn("אב 12", direction), "12 בא");
            assert_eq!(drawn("12 אב", direction), "בא 12");
            assert_eq!(drawn("אב 12 גד", direction), "דג 12 בא");
        }
        assert_eq!(drawn("אב 12", LeftToRight), " בא12");
        assert_eq!(drawn("12 אב", LeftToRight), "12בא ");
        assert_eq!(drawn("אב 12 גד", LeftToRight), " בא12דג ");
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
                split: false, truncated: false, top: 0.0, height: 10.0, default_size: 10.0, ascent: None,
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

    /// A paragraph with tag runs: "ab |cd" is two (`|` starts the next one).
    fn tagged(text: &str) -> Vec<Glyph> {
        let mut glyphs = paragraph(&text.replace('|', ""));
        let runs = text.split('|').enumerate().flat_map(|(run, part)| part.chars().map(move |_| run as u32 + 1));
        for (glyph, run) in glyphs.iter_mut().zip(runs) {
            glyph.run = run;
        }
        glyphs
    }

    /// A line of the paragraph's first `kept` glyphs, and an ellipsis when that is not all of them
    fn cut(glyphs: &[Glyph], kept: usize) -> Line {
        let mut shown = glyphs[..kept].to_vec();
        let truncated = kept < glyphs.len();
        if truncated {
            shown.push(Glyph { pen: -10.0, end: 0.0, ..paragraph("…")[0] });
        }
        Line { glyphs: shown, width: 0.0, first: 1, last: kept, paragraph_end: !truncated, split: false, truncated, top: 0.0, height: 10.0, default_size: 10.0, ascent: None }
    }

    fn drawn_cut(glyphs: Vec<Glyph>, kept: usize, direction: TextDirection) -> String {
        let mut line = [cut(&glyphs, kept)];
        order(&mut line, &[0], &[glyphs], direction, &mut |_, code| Some(code));
        line[0].glyphs.iter().filter_map(|glyph| char::from_u32(glyph.glyph)).collect()
    }

    // Studio 0.751, ui-text/text-direction-runs. The expected strings list glyphs from the left edge.
    #[test]
    fn each_tag_run_is_ordered_by_itself_and_they_go_left_to_right() {
        use TextDirection::{Auto, LeftToRight, RightToLeft};
        let rich = |text: &str, direction| {
            let glyphs = tagged(text);
            let count = glyphs.len();
            drawn_cut(glyphs, count, direction)
        };
        for direction in [Auto, LeftToRight, RightToLeft] {
            assert_eq!(rich("ab |אב| cd", direction), "ab בא cd");
            assert_eq!(rich("אב |123| גד", direction), " בא123דג ");
            assert_eq!(rich("ab| (cd) ef!", direction), "ab (cd) ef!");
            assert_eq!(rich("אב|.", direction), "בא.");
        }
        assert_eq!(rich("12-34| 5.6%", RightToLeft), "12-345.6% ");
        assert_eq!(rich("ab |c|d אב", RightToLeft), "ab cבאd ");
        assert_eq!(rich("ab |c|d אב", Auto), "ab cd בא");
    }

    #[test]
    fn a_tab_is_a_space_like_another() {
        use TextDirection::{Auto, LeftToRight, RightToLeft};
        for direction in [Auto, LeftToRight, RightToLeft] {
            assert_eq!(drawn("ab\tcd", direction), "ab\tcd");
            assert_eq!(drawn("א\tב", direction), "ב\tא");
        }
        assert_eq!(drawn("ab\tאב", RightToLeft), "באab\t");
    }

    #[test]
    fn an_ellipsis_is_on_the_right_of_the_run_the_text_was_cut_in() {
        use TextDirection::{Auto, LeftToRight, RightToLeft};
        for direction in [Auto, LeftToRight, RightToLeft] {
            assert_eq!(drawn_cut(paragraph("ab cd efgh"), 5, direction), "ab cd…");
            assert_eq!(drawn_cut(paragraph("אב גד הו"), 5, direction), "דג בא…");
        }
        // The word that did not fit is in the run after the digits
        assert_eq!(drawn_cut(paragraph("אב 12 גד"), 5, RightToLeft), "…12 בא");
        assert_eq!(drawn_cut(paragraph("אב 12 גד"), 5, LeftToRight), " בא12…");
        // The run " cd " is whole
        assert_eq!(drawn_cut(paragraph("ab אב cd גד"), 9, RightToLeft), " cd …באab ");
        assert_eq!(drawn_cut(paragraph("ab אב cd גד"), 9, Auto), "ab בא cd …");
    }

    #[test]
    fn a_truncated_line_keeps_the_spaces_a_whole_run_ends_with() {
        let spaces = |text: &str, kept: usize| {
            let glyphs = paragraph(text);
            run_end_spaces(&cut(&glyphs, kept), &[glyphs], 0, TextDirection::Auto).len()
        };
        assert_eq!(spaces("ab אב cd גד", 8), 1);
        // One run, a run cut after its first space, and a cut inside a word
        assert_eq!(spaces("ab cd efgh", 5), 0);
        assert_eq!(spaces("אב 12 גד", 5), 0);
        assert_eq!(spaces("ab אב cd גד", 7), 0);
    }

    #[test]
    fn autos_direction_is_the_whole_texts() {
        let paragraphs = [paragraph("ab"), paragraph("אב cd")];
        let mut lines = [cut(&paragraphs[0], 2), cut(&paragraphs[1], 5)];
        order(&mut lines, &[0, 1], &paragraphs, TextDirection::Auto, &mut |_, code| Some(code));
        assert_eq!(lines[1].glyphs.iter().filter_map(|glyph| char::from_u32(glyph.glyph)).collect::<String>(), " באcd");
    }

    #[test]
    fn a_hidden_neutral_does_not_hide_the_logical_prefix() {
        use crate::engine::text::{FontPaths, TextEngine, TextLayout};
        let absent = "no-fonts-for-direction-test".to_string();
        let engine = TextEngine::new(FontPaths { cache: absent.clone(), content_root: Some(absent), fonts: None });
        for (text, max, first_hidden) in [("א a", 1.0, 3), ("א!a", 1.0, 3), ("שלום world!", 4.0, 9)] {
            let glyphs = paragraph(text);
            let width = glyphs.last().unwrap().end;
            let mut lines = vec![Line {
                glyphs: glyphs.clone(), width, first: 1, last: glyphs.len(), paragraph_end: true,
                split: false, truncated: false, top: 0.0, height: 10.0, default_size: 10.0, ascent: None,
            }];
            order(&mut lines, &[0], &[glyphs], TextDirection::LeftToRight, &mut |_, code| Some(code));
            let layout = TextLayout {
                lines, fits: true, fit_width: width, broken: false, width, height: 10.0,
                line_height: 10.0, size: 10.0, face: None, runs: None, rich: false, right_to_left: false, dropped: 0,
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
        let mut engine = TextEngine::new(FontPaths { cache: absent.clone(), content_root: Some(absent), fonts: None });
        let glyphs = paragraph("אaב!");
        let dots = paragraph("…");
        engine.ellipsis_cache.insert((0, 10.0_f64.to_bits()), (dots.clone(), 10.0).into());
        let line = |glyphs: Vec<Glyph>, truncated| Line {
            width: glyphs.last().unwrap().end, first: 1, last: glyphs.len(), glyphs, paragraph_end: true,
            split: false, truncated, top: if truncated { 10.0 } else { 0.0 }, height: 10.0, default_size: 10.0, ascent: None,
        };
        let mut lines = vec![line(glyphs.clone(), false), line(dots, true)];
        order(&mut lines[..1], &[0], &[glyphs], TextDirection::LeftToRight, &mut |_, code| Some(code));
        assert_eq!(lines[0].glyphs.last().unwrap().code, 'ב' as u32);
        let layout = TextLayout {
            lines, fits: false, fit_width: 40.0, broken: true, width: 40.0, height: 20.0,
            line_height: 10.0, size: 10.0, face: Some(0), runs: None, rich: false, right_to_left: false, dropped: 1,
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
            split: false, truncated, top: 0.0, height: 10.0, default_size: 10.0, ascent: None,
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
            default_size: 10.0, ascent: None,
        };
        let mut lines = [line(0, split), line(split, paragraph.len())];
        order(&mut lines, &[0, 0], &[paragraph], TextDirection::RightToLeft, &mut |_, code| Some(code));
        let text = |line: &Line| line.glyphs.iter().filter_map(|glyph| char::from_u32(glyph.glyph)).collect::<String>();
        // One space follows "two" and the other hangs at the wrap.
        assert_eq!(text(&lines[0]), " threeםלוע םולשOne two  ");
        assert_eq!(text(&lines[1]), "four five");
    }

    #[test]
    fn explicit_controls_are_left_to_uax_9() {
        use TextDirection::{LeftToRight, RightToLeft};
        for control in [
            '\u{61c}', '\u{200e}', '\u{200f}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}',
            '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
        ] {
            assert!(explicit(&paragraph(&format!("א a{control}"))), "{control:?}");
        }
        assert!(!explicit(&paragraph("א 123\t")));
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
