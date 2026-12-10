use craft_geom::{Affine, PathData, Point, Shape, SubPath};

use super::{Outline, SameShape, fit_pieces, fit_shape, same_shape};

/// An "L": no symmetry, so turns, mirrors and direction all show.
fn ell() -> SubPath {
    let pts = [(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (20.0, 20.0), (20.0, 100.0), (0.0, 100.0)];
    SubPath::polyline(&pts.map(|(x, y)| Point::new(x, y)), true)
}

fn moved(sp: &SubPath, a: Affine) -> SubPath {
    PathData::single(sp.clone()).transformed(a).subpaths.remove(0)
}

fn reversed(sp: &SubPath) -> SubPath {
    let mut r = sp.clone();
    r.reverse();
    r
}

fn matches(a: &SubPath, b: &SubPath, opts: SameShape) -> bool {
    same_shape(&Outline::of(a).unwrap(), &Outline::of(b).unwrap(), &opts)
}

const STRICT: SameShape = SameShape { scaling: false, rotation: false, reversal: false, mirror: false, tolerance: 0.1 };

#[test]
fn a_copy_anywhere_is_the_same_shape_and_another_shape_is_not() {
    let l = ell();
    assert!(matches(&l, &moved(&l, Affine::translate((500.0, -300.0))), STRICT));
    let square = SubPath::polyline(&[Point::new(0.0, 0.0), Point::new(80.0, 0.0), Point::new(80.0, 80.0), Point::new(0.0, 80.0)], true);
    assert!(!matches(&l, &square, SameShape { scaling: true, rotation: true, reversal: true, mirror: true, ..STRICT }));
    // Same width and height, not the same outline.
    let wide = SubPath::polyline(&[Point::new(0.0, 0.0), Point::new(160.0, 0.0), Point::new(160.0, 80.0), Point::new(0.0, 80.0)], true);
    assert!(!matches(&square, &wide, SameShape { scaling: true, rotation: true, ..STRICT }), "scaling keeps proportions");
}

#[test]
fn each_allowance_lets_its_own_difference_through_and_no_other() {
    let l = ell();
    let bigger = moved(&l, Affine::scale(2.5));
    let turned = moved(&l, Affine::rotate(37f64.to_radians()));
    let back = reversed(&l);
    let flipped = moved(&l, Affine::FLIP_X);
    for (what, other, allow) in [
        ("bigger", &bigger, SameShape { scaling: true, ..STRICT }),
        ("turned", &turned, SameShape { rotation: true, ..STRICT }),
        ("drawn the other way", &back, SameShape { reversal: true, ..STRICT }),
        ("mirrored", &flipped, SameShape { mirror: true, ..STRICT }),
    ] {
        assert!(!matches(&l, other, STRICT), "{what} is not allowed by default");
        assert!(matches(&l, other, allow), "{what} matches when allowed");
    }
    // Mirrored across a slanted line: a mirror and a turn.
    let slanted = moved(&flipped, Affine::rotate(1.1));
    assert!(!matches(&l, &slanted, SameShape { mirror: true, ..STRICT }));
    assert!(matches(&l, &slanted, SameShape { mirror: true, rotation: true, ..STRICT }));
}

#[test]
fn the_anchors_dont_matter_only_the_outline() {
    // The L again, starting at another corner and with extra anchors along two edges.
    let pts = [(60.0, 20.0), (40.0, 20.0), (20.0, 20.0), (20.0, 100.0), (0.0, 100.0), (0.0, 50.0), (0.0, 0.0), (60.0, 0.0)];
    let redrawn = SubPath::polyline(&pts.map(|(x, y)| Point::new(x, y)), true);
    assert!(matches(&ell(), &redrawn, STRICT));
    assert!(matches(&ell(), &moved(&redrawn, Affine::rotate(2.0)), SameShape { rotation: true, ..STRICT }), "turned too");
}

#[test]
fn the_tolerance_is_how_far_an_outline_may_stray() {
    let l = ell();
    let pts = [(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (20.0, 20.0), (20.0, 100.0), (0.0, 100.05)];
    let nudged = SubPath::polyline(&pts.map(|(x, y)| Point::new(x, y)), true);
    assert!(matches(&l, &nudged, STRICT), "0.05 pt off, within 0.1");
    let pts = [(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (20.0, 20.0), (20.0, 100.0), (0.0, 100.5)];
    let off = SubPath::polyline(&pts.map(|(x, y)| Point::new(x, y)), true);
    assert!(!matches(&l, &off, STRICT), "0.5 pt off");
    assert!(matches(&l, &off, SameShape { tolerance: 0.6, ..STRICT }));
}

#[test]
fn open_and_closed_differ_and_curves_compare_by_their_outline() {
    let pts = [Point::new(0.0, 0.0), Point::new(50.0, 0.0), Point::new(50.0, 50.0)];
    let (open, closed) = (SubPath::polyline(&pts, false), SubPath::polyline(&pts, true));
    assert!(!matches(&open, &closed, SameShape { reversal: true, rotation: true, ..STRICT }));
    assert!(matches(&open, &reversed(&open), SameShape { reversal: true, ..STRICT }));
    // An ellipse as four curves, and the same ellipse turned half round and drawn from another point.
    let ellipse = |a: Affine| {
        let mut sp = PathData::from_bezpath(&(a * kurbo::Ellipse::new((0.0, 0.0), (80.0, 30.0), 0.0).to_path(1e-3))).subpaths.remove(0);
        // Drawn as an ellipse is: closed.
        sp.closed = true;
        sp
    };
    let e = ellipse(Affine::IDENTITY);
    assert!(matches(&e, &ellipse(Affine::rotate(std::f64::consts::PI)), STRICT), "the same outline");
    assert!(!matches(&e, &ellipse(Affine::rotate(0.5)), STRICT));
    assert!(matches(&e, &ellipse(Affine::rotate(0.5) * Affine::scale(3.0)), SameShape { rotation: true, scaling: true, ..STRICT }));
}

/// The fit found lays the sample over the copy: each of the sample's anchors lands on the copy's,
/// also for a copy turned, scaled and mirrored, so art placed on the sample can be placed alike.
#[test]
fn the_fit_lays_the_sample_over_the_copy() {
    let l = ell();
    let any = SameShape { scaling: true, rotation: true, reversal: true, mirror: true, tolerance: 0.1 };
    let laid = Affine::translate((300.0, 120.0)) * Affine::rotate(0.6) * Affine::scale_non_uniform(-1.5, 1.5);
    let copy = moved(&l, laid);
    let fit = fit_shape(&Outline::of(&l).unwrap(), &Outline::of(&copy).unwrap(), &any).expect("a match");
    for (a, b) in l.anchors.iter().zip(&copy.anchors) {
        assert!((fit * a.p).distance(b.p) < 0.1, "{:?} lands on {:?}", fit * a.p, b.p);
    }
}

/// A circle of radius `r` centred on (`x`, `y`), drawn with four arcs.
fn circle(x: f64, y: f64, r: f64) -> SubPath {
    let pd = PathData::from_bezpath(&craft_geom::kurbo::Circle::new((x, y), r).to_path(1e-3));
    pd.subpaths.into_iter().next().unwrap()
}

fn outlines(pieces: &[SubPath]) -> Vec<Outline> {
    pieces.iter().map(|sp| Outline::of(sp).unwrap()).collect()
}

/// A shape of several pieces matches a copy of it moved, turned and scaled as allowed, its pieces
/// in any order, and the fit lays the sample's pieces over the copy's; another arrangement of the
/// same pieces does not match, nor does a copy with a piece more or less.
#[test]
fn a_shape_of_several_pieces_matches_as_a_whole() {
    // An "L" with a ring beside it: the ring alone can't tell the turn.
    let sample = vec![ell(), circle(120.0, 50.0, 15.0), circle(120.0, 50.0, 5.0)];
    let turn = Affine::translate((400.0, 300.0)) * Affine::rotate(0.7) * Affine::scale(1.5);
    let mut copy: Vec<SubPath> = sample.iter().map(|sp| moved(sp, turn)).collect();
    copy.reverse();
    let any = SameShape { scaling: true, rotation: true, ..STRICT };
    let laid = fit_pieces(&outlines(&sample), &outlines(&copy), &any).expect("the turned, bigger copy");
    let p = laid * Point::new(60.0, 0.0);
    let q = turn * Point::new(60.0, 0.0);
    assert!(p.distance(q) < 0.05, "{p:?} vs {q:?}");
    assert!(fit_pieces(&outlines(&sample), &outlines(&copy), &STRICT).is_none(), "turned and scaled: not without the allowances");

    // The circles alone: their own outlines tell no turn, the line between them does.
    let rings = vec![circle(0.0, 0.0, 20.0), circle(60.0, 0.0, 10.0)];
    let turned: Vec<SubPath> = rings.iter().map(|sp| moved(sp, Affine::rotate(1.2))).collect();
    let laid = fit_pieces(&outlines(&rings), &outlines(&turned), &any).expect("two circles turned");
    assert!((laid * Point::new(60.0, 0.0)).distance(Affine::rotate(1.2) * Point::new(60.0, 0.0)) < 0.05);

    // The ring moved to the other side of the L: the same pieces, another shape.
    let other = vec![ell(), circle(-60.0, 50.0, 15.0), circle(-60.0, 50.0, 5.0)];
    assert!(fit_pieces(&outlines(&sample), &outlines(&other), &any).is_none());
    // A piece more or less.
    assert!(fit_pieces(&outlines(&sample), &outlines(&sample[..2]), &any).is_none());
    let mut more = sample.clone();
    more.push(circle(300.0, 0.0, 3.0));
    assert!(fit_pieces(&outlines(&sample), &outlines(&more), &any).is_none());
}

fn poly(pts: &[(f64, f64)], closed: bool) -> SubPath {
    SubPath::polyline(&pts.iter().map(|(x, y)| Point::new(*x, *y)).collect::<Vec<_>>(), closed)
}

/// Review: a big square starting at another point is the same shape, scale and all.
#[test]
fn another_start_point_keeps_the_size() {
    let a = poly(&[(0.0, 0.0), (1024.0, 0.0), (1024.0, 1024.0), (0.0, 1024.0)], true);
    let b = poly(&[(16.0, 0.0), (1024.0, 0.0), (1024.0, 1024.0), (0.0, 1024.0), (0.0, 0.0)], true);
    assert!(matches(&a, &b, SameShape { scaling: true, ..STRICT }));
}

/// Review: a narrow detour between the points checked at equal steps still counts.
#[test]
fn a_narrow_detour_is_not_the_same_shape() {
    let plain = poly(&[(0.0, 0.0), (1020.0, 0.0)], false);
    let detours = poly(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (1.0, 0.0), (1019.0, 0.0), (1019.0, -1.0), (1019.0, 0.0), (1020.0, 0.0)], false);
    assert!(!matches(&plain, &detours, STRICT));
}

/// Review: with reversal off, a piece drawn the other way doesn't match, even when the key piece
/// is drawn the same way; with reversal on it does.
#[test]
fn reversal_off_holds_for_every_piece() {
    let key = ell();
    let short = poly(&[(100.0, 0.0), (130.0, 0.0)], false);
    let sample = outlines(&[key.clone(), short.clone()]);
    let other = outlines(&[key, reversed(&short)]);
    assert!(fit_pieces(&sample, &other, &STRICT).is_none());
    assert!(fit_pieces(&sample, &other, &SameShape { reversal: true, ..STRICT }).is_some());
}

/// Review: the pieces pair up as a whole, not each with the first piece it fits.
#[test]
fn pieces_pair_up_as_a_whole() {
    let seg = |y: f64| poly(&[(200.0, y), (210.0, y)], false);
    let sample = outlines(&[ell(), seg(100.0), seg(100.12)]);
    let other = outlines(&[ell(), seg(100.05), seg(99.94)]);
    assert!(fit_pieces(&sample, &other, &STRICT).is_some());
}

/// Review: pieces that share one centre: a square with a line across its middle matches the square
/// with the line turned a quarter, rotation allowed.
#[test]
fn pieces_round_one_centre_take_the_turn_from_another_piece() {
    let square = poly(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)], true);
    let across = poly(&[(30.0, 50.0), (70.0, 50.0)], false);
    let down = poly(&[(50.0, 30.0), (50.0, 70.0)], false);
    let any = SameShape { rotation: true, reversal: true, ..STRICT };
    assert!(fit_pieces(&outlines(&[square.clone(), across]), &outlines(&[square, down]), &any).is_some());
}

/// Review: with reversal off, a closed piece enclosing no area either way (a bow tie) matches
/// itself, and not itself drawn the other way.
#[test]
fn a_bow_tie_tells_its_direction_without_an_area() {
    let tie = poly(&[(0.0, 0.0), (10.0, 10.0), (0.0, 10.0), (10.0, 0.0)], true);
    let key = ell();
    let sample = outlines(&[key.clone(), moved(&tie, Affine::translate((100.0, 0.0)))]);
    assert!(fit_pieces(&sample, &sample, &STRICT).is_some(), "itself");
    let back = outlines(&[key, moved(&reversed(&tie), Affine::translate((100.0, 0.0)))]);
    assert!(fit_pieces(&sample, &back, &STRICT).is_none(), "drawn the other way");
    assert!(fit_pieces(&sample, &back, &SameShape { reversal: true, ..STRICT }).is_some());
}

/// Review: the grid of segments answers as going through every segment does.
#[test]
fn the_segment_grid_answers_as_every_segment_does() {
    let line: Vec<craft_geom::Vec2> = (0..400)
        .map(|i| {
            let t = i as f64 * 0.05;
            craft_geom::Vec2::new(t.cos() * (50.0 + t), t.sin() * (50.0 + t))
        })
        .collect();
    let mut rng = 7u64;
    let mut next = || {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (rng >> 11) as f64 / (1u64 << 53) as f64
    };
    for tol in [0.01, 0.5, 3.0] {
        let near = super::Near::new(&line, tol);
        for _ in 0..2000 {
            let p = craft_geom::Vec2::new(next() * 160.0 - 80.0, next() * 160.0 - 80.0);
            let brute = line.windows(2).any(|w| super::segment_distance(p, w[0], w[1]) <= tol);
            assert_eq!(near.within(p, tol), brute, "{p:?} at {tol}");
        }
    }
}

/// Review: a detailed outline compared with itself stays quick (the grid, not every segment for
/// every corner).
#[test]
fn a_detailed_outline_matches_itself_quickly() {
    let pts: Vec<(f64, f64)> = (0..20_000)
        .map(|i| {
            let t = i as f64 / 20_000.0 * std::f64::consts::TAU;
            (t.cos() * (500.0 + 3.0 * (7.0 * t).sin()), t.sin() * 500.0)
        })
        .collect();
    let a = poly(&pts, true);
    let start = std::time::Instant::now();
    assert!(matches(&a, &a, STRICT));
    assert!(start.elapsed().as_secs_f64() < 5.0, "{:?}", start.elapsed());
}

/// Review: a polyline far out (cell keys at the end of the range) is filed without overflowing.
#[test]
fn a_far_off_point_files_without_overflow() {
    let far = craft_geom::Vec2::new(1e300, -1e300);
    let line = [far, far];
    let near = super::Near::new(&line, 0.0);
    assert!(near.within(far, 0.0));
}
