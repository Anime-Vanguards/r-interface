//! Shadows: their strength over a box, round its corners and past its reach, against a plain sum of the filter.
use super::super::coverage::corner_coverage;
use super::super::edges::rounded_box_distance;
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
                // (with unlike corners the strongest point is a little off the middle: a ray may climb to it, once)
                let (mut last, mut climbing) = if radii[0] == radii[1] { (1.0, false) } else { (0.0, true) };
                for step in 0..400 {
                    let t = step as f64 * 0.5;
                    let share = shadow_share([cos * t, sin * t], half, radii, blur);
                    assert!((0.0..=1.0).contains(&share), "{name}: {share}");
                    // (the corners are integrated to a few hundred-millionths)
                    climbing &= share >= last && t < half[1];
                    assert!(climbing || share <= last + 1e-6, "{name}: {share} at {t} along ray {k} after {last} nearer");
                    last = share;
                }
                assert_eq!(last, 0.0, "{name}: ray {k} ends outside");
            }
            // Past the reach on any side, also beside a corner
            let reach = shadow_reach(blur).max(0.5);
            for out in [0.0, 1e-6, 0.5, 40.0] {
                for along in [-60.0, -46.0, -20.0, 0.0, 33.0, 80.0] {
                    for p in [[half[0] + reach + out, along], [-half[0] - reach - out, along], [along, half[1] + reach + out], [along, -half[1] - reach - out]] {
                        assert_eq!(shadow_share(p, half, radii, blur), 0.0, "{name} at {p:?}");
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
        let share = shadow_share([half[0] + shadow_reach(blur) - 1e-3, 0.0], half, [12.0; 4], blur);
        assert_eq!(shadow_byte(share, 1.0), 0, "blur {blur}: {share}");
        // (and half the blur out it still shows, so the reach is not simply far too wide)
        let share = shadow_share([half[0] + blur / 2.0, 0.0], half, [12.0; 4], blur);
        assert!(shadow_byte(share, 1.0) > 10, "blur {blur}: {share}");
    }
}

#[test]
fn a_shadow_is_the_same_on_all_four_sides() {
    for blur in BLURS.into_iter().chain([0.0]) {
        for (size, radius) in [(40.0, 0.0), (40.0, 12.0), (17.5, 8.75)] {
            for out in [-9.0, -2.5, -0.25, 0.0, 0.5, 3.0, 11.0, 37.0] {
                for along in [0.0, size * 0.4, size * 0.5, size * 0.55] {
                    let d = size / 2.0 + out;
                    let at = |p: [f64; 2]| shadow_share(p, [size / 2.0; 2], [radius; 4], blur);
                    let sides = [at([d, along]), at([-d, along]), at([along, d]), at([along, -d]), at([-along, d]), at([d, -along])];
                    let name = format!("blur {blur} size {size} radius {radius}, {out} out, {along} along: {sides:?}");
                    // (left and right to the bit; a side and the next are summed along other axes)
                    assert_eq!(sides[0], sides[1], "{name}");
                    assert_eq!(sides[2], sides[3], "{name}");
                    assert!(sides.iter().all(|s| (s - sides[0]).abs() < 1e-6), "{name}");
                }
            }
        }
        // A mirrored or turned shadow of mixed corners
        let (half, [tl, tr, br, bl]) = ([22.0, 15.0], [3.0, 0.0, 15.0, 8.0]);
        for k in 0..400 {
            let p = [(k % 20) as f64 * 3.1 - 30.0, (k / 20) as f64 * 2.7 - 26.0];
            let share = shadow_share(p, half, [tl, tr, br, bl], blur);
            assert_eq!(share, shadow_share([-p[0], p[1]], half, [tr, tl, bl, br], blur), "mirrored, blur {blur} at {p:?}");
            let turned = shadow_share([-p[1], p[0]], [half[1], half[0]], [bl, tl, tr, br], blur);
            assert!((share - turned).abs() < 1e-6, "turned, blur {blur} at {p:?}: {turned} for {share}");
        }
    }
}

#[test]
fn a_shadow_without_blur_is_the_bare_shape() {
    let (w, h, radii) = (41u32, 26u32, [13.0, 0.0, 6.5, 2.0]);
    let half = [w as f64 / 2.0, h as f64 / 2.0];
    // The same pixels as a frame of that shape
    let frame = corner_coverage(w, h, radii);
    for (k, covered) in frame.iter().enumerate() {
        let p = [(k as u32 % w) as f64 + 0.5 - half[0], (k as u32 / w) as f64 + 0.5 - half[1]];
        assert_eq!(shadow_share(p, half, radii, 0.0), *covered, "at {p:?}");
    }
    assert!(frame.iter().any(|v| *v > 0.0 && *v < 1.0));
    assert_eq!(shadow_reach(0.0), 0.0);
    // A little blur is a little away from it
    for k in 0..600 {
        let p = [(k % 30) as f64 * 1.7 - 25.0, (k / 30) as f64 * 1.9 - 18.0];
        let (bare, soft) = (shadow_share(p, half, radii, 0.0), shadow_share(p, half, radii, 0.02));
        assert!((bare - soft).abs() < 0.08, "{soft} at {p:?}, {bare} without blur");
    }
}

#[test]
fn a_shadow_far_larger_than_its_blur_is_whole_in_the_middle() {
    for blur in BLURS.into_iter().chain([0.0]) {
        let reach = shadow_reach(blur);
        for radius in [0.0, 5.0, 20.0] {
            let half = [reach + radius + 41.0, reach + radius + 2.0];
            for p in [[0.0, 0.0], [30.0, 0.0], [-40.0, 1.0], [12.5, -1.0]] {
                let share = shadow_share(p, half, [radius; 4], blur);
                assert_eq!(share, 1.0, "blur {blur} radius {radius} at {p:?}");
                assert_eq!(shadow_byte(share, 1.0), 255);
            }
        }
        // And one far smaller than its blur is weak everywhere
        if blur >= 10.0 {
            let share = shadow_share([0.0, 0.0], [1.0, 1.0], [0.0; 4], blur);
            assert!(share > 0.0 && share < 0.1, "blur {blur}: {share}");
        }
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

#[test]
fn a_shadow_is_its_shape_under_the_filter() {
    let (half, radii) = ([14.0, 9.0], [9.0, 0.0, 3.0, 6.0]);
    for blur in [2.0, 6.0, 15.0] {
        // (cells of a sixteenth or a thirty-second of a pixel, so the box's straight sides lie between cells)
        let filter = weights(blur, if blur > 10.0 { 1.0 / 16.0 } else { 1.0 / 32.0 });
        let whole: f64 = filter.iter().map(|w| w.1).sum();
        assert!((whole - 1.0).abs() < 0.01, "{whole}");
        for p in [[0.0, 0.0], [-13.0, -8.0], [-10.0, -9.5], [13.5, -8.5], [13.0, 8.0], [-12.0, 7.5], [-15.0, -2.0], [3.0, 10.5], [17.0, 11.0]] {
            let mut sum = 0.0;
            for (dy, wy) in &filter {
                for (dx, wx) in &filter {
                    if rounded_box_distance([p[0] + dx, p[1] + dy], half, radii) < 0.0 {
                        sum += wx * wy;
                    }
                }
            }
            let (share, sum) = (shadow_share(p, half, radii, blur), sum / whole / whole);
            assert!((share - sum).abs() < 0.25 / 255.0, "blur {blur} at {p:?}: {share}, {sum} added up");
        }
    }
}

/// cargo test --release shadow_speed -- --ignored --nocapture
#[test]
#[ignore = "a measurement"]
fn shadow_speed() {
    for (half, radius, blur) in [([150.0, 100.0], 12.0, 10.0), ([150.0, 100.0], 0.0, 10.0), ([450.0, 300.0], 36.0, 60.0)] {
        let reach = shadow_reach(blur);
        let size = [0, 1].map(|axis: usize| 2 * (half[axis] + reach).ceil() as usize);
        let started = std::time::Instant::now();
        let mut sum = 0.0;
        for k in 0..size[0] * size[1] {
            let p = [(k % size[0]) as f64 + 0.5 - size[0] as f64 / 2.0, (k / size[0]) as f64 + 0.5 - size[1] as f64 / 2.0];
            sum += shadow_share(p, half, [radius; 4], blur);
        }
        println!("{}x{} px, radius {radius}, blur {blur}: {:?} ({sum:.0} px^2)", size[0], size[1], started.elapsed());
    }
}

#[test]
fn a_glow_is_the_shadow_of_a_straight_edge() {
    for blur in BLURS.into_iter().chain([0.0]) {
        let reach = glow_reach(blur);
        let mut last = 1.0;
        for k in -400..=400 {
            let d = k as f64 / 400.0 * (reach + 2.0);
            let share = glow_share(d, blur);
            assert!((0.0..=1.0).contains(&share) && share <= last + 1e-12, "blur {blur}: {share} at {d} after {last}");
            if d >= reach.max(0.5) {
                assert_eq!(share, 0.0, "blur {blur} at {d}");
            }
            if d <= -reach.max(0.5) {
                assert_eq!(share, 1.0, "blur {blur} at {d}");
            }
            // As beside a side of a box much larger than the blur
            let side = shadow_share([500.0 + d, 0.0], [500.0, 500.0], [0.0; 4], blur);
            assert!((share - side).abs() < 1e-12, "blur {blur} at {d}: {share}, {side} beside a box");
            last = share;
        }
        assert!((glow_share(0.0, blur) - 0.5).abs() < 1e-12, "blur {blur}: half on the outline");
    }
    assert_eq!(glow_share(f64::NAN, 4.0), 0.0);
}
