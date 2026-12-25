//! Shadows: their strength over a box, round its corners and past its reach, against Studio's pixels.
use super::super::coverage::corner_coverage;
use super::*;

const BLURS: [f64; 7] = [0.25, 0.8, 1.5, 4.0, 10.0, 24.0, 60.0];

#[test]
fn a_shadow_is_whole_inside_nothing_outside_and_weaker_further_out() {
    let half = [46.0, 31.5];
    for blur in BLURS.into_iter().chain([0.0]) {
        for radii in [[0.0; 4], [9.0; 4], [31.5, 0.0, 4.0, 18.0]] {
            let name = format!("blur {blur} radii {radii:?}");
            // Out along rays from the middle, to past the reach
            for k in 0..16 {
                let (sin, cos) = (k as f64 * std::f64::consts::TAU / 16.0 + 0.1).sin_cos();
                // (not from the middle itself: with unlike corners each quarter has its own strength there)
                let mut last = 1.0;
                for step in 1..400 {
                    let t = step as f64 * 0.5;
                    let share = shadow_share([cos * t, sin * t], half, radii, blur, 1.0);
                    assert!((0.0..=1.0).contains(&share), "{name}: {share}");
                    // (a strength comes from a table, exact to about 1e-12)
                    assert!(share <= last + 1e-9, "{name}: {share} at {t} along ray {k} after {last} nearer");
                    last = share;
                }
                assert_eq!(last, 0.0, "{name}: ray {k} ends outside");
            }
            // Past the reach on any side, also beside a corner
            let reach = shadow_reach(blur).max(0.5);
            for out in [0.0, 1e-6, 0.5, 40.0] {
                for along in [-60.0, -46.0, -20.0, 0.0, 33.0, 80.0] {
                    for p in [[half[0] + reach + out, along], [-half[0] - reach - out, along], [along, half[1] + reach + out], [along, -half[1] - reach - out]] {
                        assert_eq!(shadow_share(p, half, radii, blur, 1.0), 0.0, "{name} at {p:?}");
                    }
                }
            }
        }
    }
}

/// The cut is below what an 8-bit alpha shows: the last pixel before the reach has no alpha, nor the first one past it
#[test]
fn a_shadow_fades_out_before_its_reach() {
    for blur in BLURS {
        let half = [200.0, 150.0];
        let share = shadow_share([half[0] + shadow_reach(blur) - 1e-3, 0.0], half, [12.0; 4], blur, 1.0);
        assert_eq!(shadow_byte(share, 1.0), 0, "blur {blur}: {share}");
        // (and half the blur out it still shows, so the reach is not simply far too wide)
        let share = shadow_share([half[0] + blur / 2.0, 0.0], half, [12.0; 4], blur, 1.0);
        assert!(shadow_byte(share, 1.0) > 10, "blur {blur}: {share}");
    }
}

#[test]
fn a_shadow_is_the_same_on_all_four_sides() {
    for blur in BLURS.into_iter().chain([0.0]) {
        // (without blur a point on an edge belongs to one side only: these lie off them)
        let aside = if blur > 0.0 { 0.0 } else { 0.013 };
        for (size, radius) in [(40.0, 0.0), (40.0, 12.0), (17.5, 8.75)] {
            for out in [-9.0, -2.5, -0.25, 0.0, 0.5, 3.0, 11.0, 37.0] {
                for along in [0.0, size * 0.4, size * 0.5, size * 0.55] {
                    let (d, along) = (size / 2.0 + out + aside, along + aside);
                    let at = |p: [f64; 2]| shadow_share(p, [size / 2.0; 2], [radius; 4], blur, 1.0);
                    let sides = [at([d, along]), at([-d, along]), at([along, d]), at([along, -d]), at([-along, d]), at([d, -along])];
                    let name = format!("blur {blur} size {size} radius {radius}, {out} out, {along} along: {sides:?}");
                    // (left and right to the bit; the next side's corners are asked from their other end)
                    assert_eq!(sides[0], sides[1], "{name}");
                    assert_eq!(sides[2], sides[3], "{name}");
                    assert!(sides.iter().all(|s| (s - sides[0]).abs() < 1e-9), "{name}");
                }
            }
        }
        // A mirrored or turned shadow of mixed corners
        let (half, [tl, tr, br, bl]) = ([22.0, 15.0], [3.0, 0.0, 15.0, 8.0]);
        for k in 0..400 {
            let p = [(k % 20) as f64 * 3.1 - 30.0 + aside, (k / 20) as f64 * 2.7 - 26.0 + aside];
            let share = shadow_share(p, half, [tl, tr, br, bl], blur, 1.0);
            assert_eq!(share, shadow_share([-p[0], p[1]], half, [tr, tl, bl, br], blur, 1.0), "mirrored, blur {blur} at {p:?}");
            let turned = shadow_share([-p[1], p[0]], [half[1], half[0]], [bl, tl, tr, br], blur, 1.0);
            assert!((share - turned).abs() < 1e-9, "turned, blur {blur} at {p:?}: {turned} for {share}");
        }
    }
}

/// As Spread closes a hole its shadow stays whole, then fades away at once, whatever the blur: also where the hole is
/// smaller than a pixel and its corners larger than the blur
#[test]
fn a_closing_hole_leaves_no_jump() {
    for blur in [0.02, 0.1, 0.4, 1.25, 5.0, 25.0] {
        for round in [0.0, 0.5, 1.0] {
            let mut last = 1.0;
            for size in [100.0, 20.0, 2.0, 1.2, 1.0, 0.8, 0.5, 0.2, 0.05, 0.01, 1e-4, 0.0, -1.0] {
                let half = size / 2.0;
                let at = |p| hole_share(p, [half; 2], [half * round; 4], blur, 1.0);
                // Far from the hole all of the strength is left, and it only falls as the hole gets smaller
                let far = at([half.max(0.0) + 80.0, half.max(0.0) + 80.0]);
                let name = format!("blur {blur}, a hole of {size}, round {round}: {far} after {last}");
                assert!((0.0..=last + 1e-9).contains(&far), "{name}");
                if size > 6.0 * blur {
                    assert!(far > 0.999, "{name}");
                }
                if size <= 0.0 {
                    assert_eq!(far, 0.0, "{name}");
                }
                for p in [[10.5, 10.5], [0.5, 0.5], [0.0, 0.0], [-0.5, 3.0]] {
                    assert!((0.0..=far + 1e-9).contains(&at(p)), "{name}, {} at {p:?}", at(p));
                }
                last = far;
            }
            assert_eq!(hole_share([3.0, 1.0], [0.0, 5.0], [0.0; 4], 0.0, 1.0), 1.0);
        }
    }
}

/// Without blur a pixel is in the shadow or it is not, at round corners too
#[test]
fn a_shadow_without_blur_is_the_bare_shape() {
    let (w, h, radii) = (41u32, 26u32, [13.0, 0.0, 6.5, 2.0]);
    let half = [w as f64 / 2.0, h as f64 / 2.0];
    let frame = corner_coverage(w, h, radii);
    for (k, covered) in frame.iter().enumerate() {
        let p = [(k as u32 % w) as f64 + 0.5 - half[0], (k as u32 / w) as f64 + 0.5 - half[1]];
        let share = shadow_share(p, half, radii, 0.0, 1.0);
        assert!(share == 0.0 || share == 1.0, "{share} at {p:?}");
        // Its frame's own soft edge is about the same line (the corner's segments lie up to 0.05 px inside its arc here)
        assert!((share - covered).abs() < 0.65, "{share} at {p:?}, the frame {covered}");
        assert_eq!(hole_share(p, half, radii, 0.0, 1.0), 1.0 - share);
    }
    assert_eq!(shadow_reach(0.0), 0.0);
    // A centre on the left or top edge is in it, one on the right or bottom edge is not
    let at = |p| shadow_share(p, [67.5, 45.0], [0.0; 4], 0.0, 1.0);
    assert_eq!([[-67.5, 0.0], [67.5, 0.0], [0.0, -45.0], [0.0, 45.0]].map(at), [1.0, 0.0, 1.0, 0.0]);
}

#[test]
fn a_shadow_far_larger_than_its_blur_is_whole_in_the_middle() {
    for blur in BLURS.into_iter().chain([0.0]) {
        let reach = shadow_reach(blur);
        for radius in [0.0, 5.0, 20.0] {
            let half = [reach + radius + 41.0, reach + radius + 2.0];
            for p in [[0.0, 0.0], [30.0, 0.0], [-40.0, 1.0], [12.5, -1.0]] {
                let share = shadow_share(p, half, [radius; 4], blur, 1.0);
                assert_eq!(share, 1.0, "blur {blur} radius {radius} at {p:?}");
                assert_eq!(shadow_byte(share, 1.0), 255);
            }
        }
        // And one far smaller than its blur is weak everywhere
        if blur >= 10.0 {
            let share = shadow_share([0.0, 0.0], [1.0, 1.0], [0.0; 4], blur, 1.0);
            assert!(share > 0.0 && share < 0.1, "blur {blur}: {share}");
        }
    }
}

/// Studio's pixels (data/studio/shadow-shapes.json): white shadows of boxes without their frames on a grey (20, or the
/// shape's `ground`), in device pixels about each box's centre: large, small and thin boxes, unlike corners, corners of
/// 8 and of 32 segments, inner shadows, also ones whose hole Spread has closed, no blur. And boxes a hair less and a hair
/// more deep than twice the shadow's reach, between which Studio's shadow jumps, at a device scale of 2 as well
#[test]
fn a_shadow_has_studios_strength() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/studio/shadow-shapes.json");
    let recorded: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let number = |v: &serde_json::Value| v.as_f64().unwrap();
    for shape in recorded["shapes"].as_array().unwrap() {
        let half = [0, 1].map(|i| number(&shape["size"][i]) / 2.0);
        let radii = [0, 1, 2, 3].map(|i| number(&shape["radii"][i]));
        let blur = number(&shape["blur"]);
        let scale = number(shape.get("scale").unwrap_or(&recorded["scale"]));
        let ground = shape["ground"].as_f64().unwrap_or(20.0);
        let (mut off, pixels) = (0.0, shape["pixels"].as_array().unwrap());
        for pixel in pixels {
            let [x, y, level] = [0, 1, 2].map(|i| number(&pixel[i]));
            let share = if shape["inset"] == true { hole_share([x, y], half, radii, blur, scale) } else { shadow_share([x, y], half, radii, blur, scale) };
            let drawn = ground + (255.0 - ground) / 255.0 * f64::from(shadow_byte(share, 1.0));
            assert!((drawn - level).abs() <= 3.0, "{half:?} {radii:?} blur {blur} at {x}, {y}: {drawn:.1}, Studio {level}");
            off += (drawn - level).abs();
        }
        assert!(off / (pixels.len() as f64) < 1.4, "{half:?} {radii:?} blur {blur}: {:.2} levels off on average", off / pixels.len() as f64);
    }
}

/// The filter's weights along one axis on a fine grid, added up from their definition: a Gaussian of half the blur cut at
/// three times that, under a pixel wide box
fn weights(blur: f64, step: f64) -> Vec<(f64, f64)> {
    let sigma = blur / 2.0;
    let fine = 6000;
    let gaussian: Vec<(f64, f64)> =
        (0..fine).map(|k| ((k as f64 + 0.5) / fine as f64 * 6.0 - 3.0, 0.0)).map(|(u, _)| (u * sigma, (-u * u / 2.0).exp())).collect();
    let total: f64 = gaussian.iter().map(|g| g.1).sum();
    let reach = 3.0 * sigma + 0.5;
    let count = (2.0 * reach / step).ceil() as i64;
    (0..count)
        .map(|k| {
            let t = -reach + (k as f64 + 0.5) * 2.0 * reach / count as f64;
            // The box spread over the grid's own step
            let w: f64 = gaussian.iter().filter(|(g, _)| (t - g).abs() < 0.5).map(|g| g.1).sum();
            (t, w / total * 2.0 * reach / count as f64)
        })
        .collect()
}

/// An underline's glow is its rect under that filter
#[test]
fn a_lines_glow_is_its_rect_under_the_filter() {
    let half = [14.0, 1.5];
    for blur in [2.0, 6.0, 15.0] {
        // (cells of a sixteenth or a thirty-second of a pixel, so the rect's sides lie between cells)
        let filter = weights(blur, if blur > 10.0 { 1.0 / 16.0 } else { 1.0 / 32.0 });
        let whole: f64 = filter.iter().map(|w| w.1).sum();
        for p in [[0.0, 0.0], [-13.0, -1.0], [13.5, 0.5], [-15.0, 2.0], [3.0, 4.5], [17.0, -3.0], [-14.0, 1.5]] {
            let along = |axis: usize| filter.iter().filter(|(d, _)| (p[axis] + d).abs() < half[axis]).map(|w| w.1).sum::<f64>() / whole;
            let (share, sum) = (line_glow_share(p, half, blur), along(0) * along(1));
            assert!((share - sum).abs() < 0.25 / 255.0, "blur {blur} at {p:?}: {share}, {sum} added up");
        }
        assert_eq!(line_glow_share([half[0] + line_glow_reach(blur), 0.0], half, blur), 0.0);
    }
}

/// Studio's pixels left of the straight stem of a letter (data/studio/text-glow.json), white on black: the glow at a distance
/// from the outline at device scales of 1, 1.25, 2 and 3, for text sizes and blurs whose glow the glyph's field holds and
/// for ones it cuts
#[test]
fn a_glow_has_studios_strength() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/studio/text-glow.json");
    let recorded: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let number = |v: &serde_json::Value| v.as_f64().unwrap();
    let mut off = std::collections::BTreeMap::new();
    for stem in recorded["stems"].as_array().unwrap() {
        let [scale, size, blur] = ["scale", "textSize", "blur"].map(|key| number(&stem[key]));
        let glow = Glow::new(blur, scale, size);
        let (squares, count) = off.entry((scale * 100.0) as u32).or_insert((0.0, 0.0));
        for pixel in stem["pixels"].as_array().unwrap() {
            let [distance, level] = [0, 1].map(|i| number(&pixel[i]));
            let drawn = 255.0 * glow.share(distance);
            assert!((drawn - level).abs() < 7.5, "scale {scale}, size {size}, blur {blur}, {distance} from the outline: {drawn:.1}, Studio {level}");
            (*squares, *count) = (*squares + (drawn - level).powi(2), *count + 1.0);
        }
    }
    let off: Vec<(u32, f64)> = off.into_iter().map(|(scale, (squares, count))| (scale, (squares / count).sqrt())).collect();
    assert_eq!(off.iter().map(|o| o.0).collect::<Vec<_>>(), [100, 125, 200, 300]);
    // (1.1 to 1.7 levels, root mean square)
    assert!(off.iter().all(|o| o.1 < 2.0), "levels off by scale: {off:?}");
}

/// Half the glow's strength lies on the outline, all of it as far inside as nothing is outside, and in between it only falls
#[test]
fn a_glow_fades_evenly_out_to_its_reach() {
    for blur in BLURS.into_iter().filter(|blur| *blur > 0.0) {
        for (scale, size) in [(1.0, 9.0), (1.25, 55.9), (2.0, 56.0), (3.0, 5000.0)] {
            let glow = Glow::new(blur, scale, size);
            let full = glow.share(-glow.reach);
            assert!(glow.reach > 0.0 && full > 0.0 && full <= 1.0, "blur {blur}, {size} px: {full} out to {}", glow.reach);
            let mut last = full;
            for k in -400..=400 {
                let d = k as f64 / 300.0 * glow.reach;
                let share = glow.share(d);
                assert!((0.0..=last + 1e-12).contains(&share), "blur {blur}, {size} px: {share} at {d} after {last}");
                assert!((share + glow.share(-d) - full).abs() < 1e-12, "blur {blur}, {size} px at {d}: {share}");
                last = share;
            }
            assert_eq!((glow.share(glow.reach), glow.share(f64::NAN)), (0.0, 0.0));
        }
    }
    // Without blur the bare outline, at a size that is none nothing
    let hard = Glow::new(0.0, 1.0, 20.0);
    assert_eq!((hard.reach, hard.share(-1.0), hard.share(1.0)), (0.0, 1.0, 0.0));
    for size in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
        let none = Glow::new(4.0, 1.0, size);
        assert_eq!((none.reach, none.share(-9.0)), (0.0, 0.0), "size {size}");
    }
}
