//! The glyph raster regression: i/j glyphs of the in-process rasterizer (crate::glyphs) against frozen Studio crops.
//! Needs the installed Studio fonts.

use std::io::Read;
use std::path::PathBuf;

use r_interface::engine::text::{FontPaths, FontRegistry};
use r_interface::glyphs::{AtlasEntry, Rasterizer};
use serde_json::Value;

fn repo() -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let root = std::fs::canonicalize(&root).unwrap_or(root).display().to_string();
    root.trim_start_matches(r"\\?\").replace('\\', "/")
}

/// PIL's `Image.alpha_composite` alpha channel for a white-on-transparent source over `destination`
fn composite_alpha(destination: u8, source: u8) -> u8 {
    let blend = u32::from(destination) * (255 - u32::from(source));
    let alpha = u32::from(source) * 255 + blend + 0x80;
    (((alpha >> 8) + alpha) >> 8) as u8
}

/// tools/glyphs/test_rasterize.py: the production rasterization of i/j glyphs against frozen Studio
/// pixels (data/studio/dotted-glyphs.json), within its tolerance.
fn dotted_glyphs(root: &str, fonts: &str) {
    let data: Value = serde_json::from_slice(&std::fs::read(format!("{root}/data/studio/dotted-glyphs.json")).unwrap()).unwrap();
    let tolerance = data["tolerance"].as_u64().unwrap() as u8;
    let cases = data["cases"].as_array().unwrap();
    let mut requests = Vec::new();
    for case in cases {
        for glyph in case["glyphs"].as_array().unwrap() {
            requests.push(AtlasEntry {
                font_file: format!("{fonts}/{}", case["font"].as_str().unwrap()),
                ppem: glyph[1].as_f64().unwrap(),
                glyph: glyph[0].as_u64().unwrap() as u32,
                stroke_px: 0.0,
                font_index: 0,
                style: None,
            });
        }
    }
    let atlas = Rasterizer::new().unwrap().build_atlas(&requests).unwrap();
    let mut placed = atlas.glyphs.iter();
    let mut failures = Vec::new();
    for case in cases {
        let crop = case["crop"].as_array().unwrap();
        let (width, height) = (crop[2].as_u64().unwrap() as i64, crop[3].as_u64().unwrap() as i64);
        let mut actual = vec![0u8; (width * height) as usize];
        for glyph in case["glyphs"].as_array().unwrap() {
            let entry = placed.next().unwrap();
            let (x, baseline) = (glyph[2].as_i64().unwrap(), glyph[3].as_i64().unwrap());
            for row in 0..i64::from(entry.h) {
                for column in 0..i64::from(entry.w) {
                    let (tx, ty) = (x + i64::from(entry.left) + column, baseline - i64::from(entry.top) + row);
                    if tx < 0 || ty < 0 || tx >= width || ty >= height {
                        continue;
                    }
                    let source = atlas.coverage[(i64::from(entry.y) + row) as usize * atlas.width as usize + (i64::from(entry.x) + column) as usize];
                    let target = &mut actual[(ty * width + tx) as usize];
                    *target = composite_alpha(*target, source);
                }
            }
        }
        let encoded = case["alphaZlibBase64"].as_str().unwrap();
        let mut expected = Vec::new();
        flate2::read::ZlibDecoder::new(&base64(encoded)[..]).read_to_end(&mut expected).unwrap();
        assert_eq!(expected.len(), actual.len());
        let bad = actual.iter().zip(&expected).filter(|(a, b)| a.abs_diff(**b) > tolerance).count();
        if bad > 0 {
            let worst = actual.iter().zip(&expected).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            failures.push(format!("{}: {bad} pixels exceed {tolerance}, max {worst}", case["name"].as_str().unwrap()));
        }
    }
    assert!(failures.is_empty(), "Studio dotted-glyph regression:\n{}", failures.join("\n"));
    println!("rasterize: {} frozen Studio i/j crops passed (FreeType {})", cases.len(), atlas.freetype);
}

fn base64(text: &str) -> Vec<u8> {
    let value = |byte: u8| match byte {
        b'A'..=b'Z' => byte - b'A',
        b'a'..=b'z' => byte - b'a' + 26,
        b'0'..=b'9' => byte - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => panic!("invalid base64"),
    };
    let bytes: Vec<u8> = text.bytes().filter(|byte| *byte != b'=' && !byte.is_ascii_whitespace()).map(value).collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut buffer = 0u32;
        for (position, sextet) in chunk.iter().enumerate() {
            buffer |= u32::from(*sextet) << (18 - 6 * position);
        }
        for position in 0..chunk.len().saturating_sub(1) {
            out.push((buffer >> (16 - 8 * position)) as u8);
        }
    }
    out
}

#[test]
fn dotted_glyphs_match_their_frozen_crops() {
    let root = repo();
    let registry = FontRegistry::new(FontPaths::for_repo(&root));
    let content = registry.content_root().expect("this test requires the installed Roblox Studio fonts").to_string();
    dotted_glyphs(&root, &format!("{content}/fonts"));
}
