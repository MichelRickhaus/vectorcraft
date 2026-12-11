use craft_geom::{Point, Vec2};
use kurbo::{BezPath, Shape};

use super::{PackOptions, Piece, Region, hulls_overlap, inside, pack, placed_hull};

/// A 200 × 200 square with a 80 × 80 hole in the middle (drawn the other way round).
fn frame() -> Region {
    let mut p = BezPath::new();
    p.move_to((0.0, 0.0));
    p.line_to((200.0, 0.0));
    p.line_to((200.0, 200.0));
    p.line_to((0.0, 200.0));
    p.close_path();
    p.move_to((60.0, 60.0));
    p.line_to((60.0, 140.0));
    p.line_to((140.0, 140.0));
    p.line_to((140.0, 60.0));
    p.close_path();
    Region::new(&p, false).unwrap()
}

fn circle() -> Region {
    Region::new(&kurbo::Circle::new((0.0, 0.0), 100.0).to_path(0.01), false).unwrap()
}

/// A 10 × 4 bar, centred.
fn bar() -> Piece {
    Piece::new(&[Vec2::new(-5.0, -2.0), Vec2::new(5.0, -2.0), Vec2::new(5.0, 2.0), Vec2::new(-5.0, 2.0)])
}

fn opts(copies: usize) -> PackOptions {
    PackOptions { seed: 7, copies, evenness: 7, outlines: false, scale: 1.0, vary_size: 1.0, vary_rotation: 0.0, rotation_step: 0.0, opacity: None }
}

/// The smallest distance between two placed centres.
fn closest(pl: &[super::Placement]) -> f64 {
    let mut best = f64::INFINITY;
    for (i, a) in pl.iter().enumerate() {
        for b in &pl[i + 1..] {
            best = best.min(a.at.distance(b.at));
        }
    }
    best
}

#[test]
fn copies_land_inside_the_shape_and_never_in_its_hole() {
    let r = frame();
    let pl = pack(&r, &[bar()], &opts(300));
    assert_eq!(pl.len(), 300);
    assert!(pl.iter().all(|p| r.contains(p.at)), "inside");
    assert!(pl.iter().all(|p| !(p.at.x > 60.0 && p.at.x < 140.0 && p.at.y > 60.0 && p.at.y < 140.0)), "not in the hole");
}

#[test]
fn the_same_seed_gives_the_same_fill_and_another_seed_another() {
    let r = circle();
    let a = pack(&r, &[bar()], &opts(50));
    assert_eq!(a, pack(&r, &[bar()], &opts(50)));
    assert_ne!(a, pack(&r, &[bar()], &PackOptions { seed: 8, ..opts(50) }));
}

#[test]
fn more_evenness_spreads_the_copies_more_evenly() {
    let r = circle();
    let rough = pack(&r, &[bar()], &PackOptions { evenness: 1, ..opts(150) });
    let even = pack(&r, &[bar()], &PackOptions { evenness: 10, ..opts(150) });
    assert!(closest(&even) > 2.0 * closest(&rough), "closest pair: {} at 10, {} at 1", closest(&even), closest(&rough));
}

#[test]
fn kept_apart_by_outline_no_copies_overlap_or_cross_the_edge() {
    let r = circle();
    let o = PackOptions { outlines: true, vary_rotation: 180.0, scale: 2.0, ..opts(120) };
    let pl = pack(&r, &[bar()], &o);
    let hulls: Vec<Vec<Point>> = pl.iter().map(|p| placed_hull(&bar(), p)).collect();
    assert!(hulls.iter().all(|h| inside(&r, h)));
    for (i, a) in hulls.iter().enumerate() {
        assert!(hulls[i + 1..].iter().all(|b| !hulls_overlap(a, b)), "copy {i} overlaps another");
    }
    // Far more than fit: some are left out.
    let crowded = pack(&r, &[bar()], &PackOptions { scale: 6.0, ..o });
    assert!(!crowded.is_empty() && crowded.len() < 120, "{} placed", crowded.len());
}

#[test]
fn each_variation_leaves_the_others_as_they_were() {
    let r = circle();
    let plain = pack(&r, &[bar(), bar()], &PackOptions { vary_size: 2.0, ..opts(40) });
    let turned = pack(&r, &[bar(), bar()], &PackOptions { vary_size: 2.0, vary_rotation: 45.0, opacity: Some((0.2, 0.9)), ..opts(40) });
    for (a, b) in plain.iter().zip(&turned) {
        assert_eq!((a.at, a.scale, a.piece), (b.at, b.scale, b.piece));
    }
    assert!(plain.iter().all(|p| p.scale >= 0.5 - 1e-9 && p.scale <= 2.0 + 1e-9));
    assert!(turned.iter().all(|p| p.angle.abs() <= 45.0 && p.opacity.is_some_and(|o| (0.2..=0.9).contains(&o))));
    let stepped = pack(&r, &[bar()], &PackOptions { vary_rotation: 90.0, rotation_step: 45.0, ..opts(40) });
    assert!(stepped.iter().all(|p| (p.angle / 45.0 - (p.angle / 45.0).round()).abs() < 1e-9));
}

/// Review: a hull over a whole hole is not inside, though its corners are and no edge crosses the
/// outline; one away from the hole still is.
#[test]
fn a_hull_over_a_hole_is_not_inside() {
    let mut p = BezPath::new();
    p.move_to((0.0, 0.0));
    p.line_to((200.0, 0.0));
    p.line_to((200.0, 200.0));
    p.line_to((0.0, 200.0));
    p.close_path();
    p.move_to((40.0, 40.0));
    p.line_to((40.0, 60.0));
    p.line_to((60.0, 60.0));
    p.line_to((60.0, 40.0));
    p.close_path();
    let r = Region::new(&p, false).unwrap();
    let square = |cx: f64, cy: f64| [(-40.0, -40.0), (40.0, -40.0), (40.0, 40.0), (-40.0, 40.0)].map(|(x, y)| Point::new(cx + x, cy + y));
    assert!(!inside(&r, &square(73.324, 62.893)), "covers the hole");
    assert!(inside(&r, &square(150.0, 150.0)), "beside the hole");
}

/// Review: a nested contour that adds to the fill (same winding, non-zero rule) is no hole: a hull
/// around it is inside.
#[test]
fn a_hull_around_a_filled_nested_contour_is_inside() {
    let mut p = BezPath::new();
    for (lo, hi) in [(0.0, 200.0), (90.0, 110.0)] {
        p.move_to((lo, lo));
        p.line_to((hi, lo));
        p.line_to((hi, hi));
        p.line_to((lo, hi));
        p.close_path();
    }
    let r = Region::new(&p, false).unwrap();
    let (cx, cy) = (98.192, 85.502);
    let square = [(-80.0, -80.0), (80.0, -80.0), (80.0, 80.0), (-80.0, 80.0)].map(|(x, y)| Point::new(cx + x, cy + y));
    assert!(inside(&r, &square));
}

/// Review: a hole narrower than the step beside an edge is still told as a hole.
#[test]
fn a_very_narrow_hole_is_still_a_hole() {
    let mut p = BezPath::new();
    p.move_to((0.0, 0.0));
    p.line_to((200.0, 0.0));
    p.line_to((200.0, 200.0));
    p.line_to((0.0, 200.0));
    p.close_path();
    p.move_to((99.99999, 90.0));
    p.line_to((99.99999, 110.0));
    p.line_to((100.00001, 110.0));
    p.line_to((100.00001, 90.0));
    p.close_path();
    let r = Region::new(&p, false).unwrap();
    let square = [(80.0, 80.0), (120.0, 80.0), (120.0, 120.0), (80.0, 120.0)].map(|(x, y)| Point::new(x, y));
    assert!(!inside(&r, &square));
}
