//! Fill Shape with Copies: where copies of some art go inside a shape.
//!
//! Our own method, written for VectorCraft from a behaviour description (public documentation of a
//! "fill a shape with copies" feature; nothing else). Points are drawn at random inside the shape
//! from a seed, then nudged apart a few times so the gaps even out (more times for more even
//! spacing; the same seed keeps the same start, so evenness moves the copies rather than
//! reshuffling them). Each copy gets its own size, turn and opacity from streams of its own, so
//! turning one variation on or off leaves the others as they were. Kept apart by outline, a copy
//! must lie wholly inside the shape and clear of the copies placed before it (measured on the convex
//! hull of its outline, so concave art keeps a little more room than it needs); one that doesn't fit
//! where it was drawn tries other places, and is left out when none fits.

use craft_geom::{Point, Rect, Vec2};
use kurbo::{BezPath, PathEl};

/// The area to fill: one or more closed outlines, flattened, with their fill rule.
#[derive(Clone, Debug)]
pub struct Region {
    rings: Vec<Vec<Point>>,
    even_odd: bool,
    bounds: Rect,
}

impl Region {
    /// Whether art with the outline points `pts` lies wholly inside the region, by their convex
    /// hull, as the copies kept apart by outline are placed.
    pub fn holds(&self, pts: &[Point]) -> bool {
        inside(self, &convex_outline(pts))
    }

    /// The region `path` fills (each subpath taken as closed); `None` when it has no area.
    pub fn new(path: &BezPath, even_odd: bool) -> Option<Region> {
        let b = kurbo::Shape::bounding_box(path);
        if !(b.width() > 0.0 && b.height() > 0.0 && b.width().is_finite() && b.height().is_finite()) {
            return None;
        }
        let tol = (b.width().hypot(b.height()) * 1e-4).max(1e-6);
        let mut rings: Vec<Vec<Point>> = vec![];
        kurbo::flatten(path.iter(), tol, |el| match el {
            PathEl::MoveTo(p) => rings.push(vec![p]),
            PathEl::LineTo(p) => {
                if let Some(r) = rings.last_mut() {
                    r.push(p);
                }
            }
            _ => {}
        });
        rings.retain(|r| r.len() >= 3);
        (!rings.is_empty()).then_some(Region { rings, even_odd, bounds: b })
    }

    /// The straight edges of the region's flattened outline: what one containment test looks at.
    pub fn edge_count(&self) -> usize {
        self.rings.iter().map(Vec::len).sum()
    }

    /// The most tries at drawing points inside the region, per copy, so a caller can bound the
    /// work of a fill before asking for it.
    pub const TRIES: usize = TRIES;

    /// The region's bounding box.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Whether `p` is inside.
    pub fn contains(&self, p: Point) -> bool {
        let mut winding = 0i32;
        for r in &self.rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                if a.y <= p.y {
                    if b.y > p.y && cross(a, b, p) > 0.0 {
                        winding += 1;
                    }
                } else if b.y <= p.y && cross(a, b, p) < 0.0 {
                    winding -= 1;
                }
            }
        }
        if self.even_odd { winding % 2 != 0 } else { winding != 0 }
    }

    /// Whether a segment of the region's edge crosses segment `p`–`q`.
    fn edge_crosses(&self, p: Point, q: Point) -> bool {
        self.rings.iter().any(|r| (0..r.len()).any(|i| segments_cross(r[i], r[(i + 1) % r.len()], p, q)))
    }
}

fn cross(a: Point, b: Point, p: Point) -> f64 {
    (b - a).cross(p - a)
}

fn segments_cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    let (d1, d2) = (cross(c, d, a), cross(c, d, b));
    let (d3, d4) = (cross(a, b, c), cross(a, b, d));
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

/// One piece of art to copy: its outline's convex hull around its centre, at its own size.
#[derive(Clone, Debug)]
pub struct Piece {
    hull: Vec<Vec2>,
    radius: f64,
}

impl Piece {
    /// A piece whose outline has the points `outline`, measured from the piece's centre.
    pub fn new(outline: &[Vec2]) -> Piece {
        let hull = convex_hull(outline);
        let radius = hull.iter().map(|p| p.hypot()).fold(0.0, f64::max);
        Piece { hull, radius }
    }
}

/// The convex hull of `pts`, anticlockwise in a y-up frame (Andrew's monotone chain).
fn convex_hull(pts: &[Vec2]) -> Vec<Vec2> {
    let mut p: Vec<Vec2> = pts.iter().copied().filter(|v| v.x.is_finite() && v.y.is_finite()).collect();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup_by(|a, b| (*a - *b).hypot() < 1e-12);
    if p.len() < 3 {
        return p;
    }
    let turn = |o: Vec2, a: Vec2, b: Vec2| (a - o).cross(b - o);
    let mut hull: Vec<Vec2> = Vec::with_capacity(p.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let iter: Box<dyn Iterator<Item = &Vec2>> = if pass == 0 { Box::new(p.iter()) } else { Box::new(p.iter().rev()) };
        for &v in iter {
            while hull.len() >= start + 2 && turn(hull[hull.len() - 2], hull[hull.len() - 1], v) <= 0.0 {
                hull.pop();
            }
            hull.push(v);
        }
        hull.pop();
    }
    hull
}

/// How the copies are placed.
#[derive(Clone, Debug, PartialEq)]
pub struct PackOptions {
    pub seed: u64,
    /// How many copies, in all (the pieces take turns).
    pub copies: usize,
    /// 1 (as drawn at random) to 10 (gaps as even as they get).
    pub evenness: u8,
    /// Keep copies apart and inside the edge by their outlines (else only centres are placed).
    pub outlines: bool,
    /// Every copy's size, as a factor of the art's.
    pub scale: f64,
    /// Each copy's own size between 1/`vary_size` and `vary_size` times (1: all the same).
    pub vary_size: f64,
    /// Each copy turned by up to this many degrees either way (0: none).
    pub vary_rotation: f64,
    /// Turns rounded to multiples of this many degrees (0: any).
    pub rotation_step: f64,
    /// Each copy's opacity drawn from this range (0–1), or the art's own.
    pub opacity: Option<(f64, f64)>,
}

/// Where one copy goes: which piece, its centre, size factor, turn (degrees) and opacity.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub piece: usize,
    pub at: Point,
    pub scale: f64,
    pub angle: f64,
    pub opacity: Option<f64>,
}

/// SplitMix64: one stream of numbers from a seed.
struct Stream(u64);

impl Stream {
    fn new(seed: u64, which: u64) -> Stream {
        Stream(seed ^ which.wrapping_mul(0xA076_1D64_78BD_642F))
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// A number in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// A point in `r`.
    fn point_in(&mut self, r: Rect) -> Point {
        Point::new(r.x0 + self.unit() * r.width(), r.y0 + self.unit() * r.height())
    }
}

/// The most tries at drawing points inside the region, per copy.
const TRIES: usize = 400;
/// Other places a copy that doesn't fit tries, kept apart by outline.
const RETRIES: usize = 60;

/// Where the copies of `pieces` go inside `region`. Fewer come back than asked for when, kept apart
/// by outline, some find no room (or the region is too thin to draw points in).
pub fn pack(region: &Region, pieces: &[Piece], opts: &PackOptions) -> Vec<Placement> {
    if pieces.is_empty() || opts.copies == 0 {
        return vec![];
    }
    let n = opts.copies;
    let b = region.bounds();
    // Starting points, and the area from how many draws landed inside.
    let mut draw = Stream::new(opts.seed, 0);
    let (mut pts, mut tries) = (Vec::with_capacity(n), 0usize);
    while pts.len() < n && tries < n * TRIES {
        tries += 1;
        let p = draw.point_in(b);
        if region.contains(p) {
            pts.push(p);
        }
    }
    if pts.is_empty() {
        return vec![];
    }
    let area = b.area() * pts.len() as f64 / tries as f64;
    relax(region, &mut pts, area, opts.evenness);
    // Which piece each copy is: in turn, then shuffled.
    let mut order: Vec<usize> = (0..pts.len()).map(|i| i % pieces.len()).collect();
    let mut shuffle = Stream::new(opts.seed, 1);
    for i in (1..order.len()).rev() {
        let j = (shuffle.next() % (i as u64 + 1)) as usize;
        order.swap(i, j);
    }
    let (mut sizes, mut turns, mut alphas) = (Stream::new(opts.seed, 2), Stream::new(opts.seed, 3), Stream::new(opts.seed, 4));
    let mut placements: Vec<Placement> = pts
        .iter()
        .zip(&order)
        .map(|(&at, &piece)| {
            let size = opts.vary_size.max(1.0).powf(2.0 * sizes.unit() - 1.0);
            let mut angle = (2.0 * turns.unit() - 1.0) * opts.vary_rotation;
            if opts.rotation_step > 0.0 {
                angle = (angle / opts.rotation_step).round() * opts.rotation_step;
            }
            let opacity = opts.opacity.map(|(lo, hi)| lo + alphas.unit() * (hi - lo));
            Placement { piece, at, scale: opts.scale * size, angle, opacity }
        })
        .collect();
    if opts.outlines {
        placements = keep_apart(region, pieces, placements, opts.seed);
    }
    placements
}

/// Nudge the points apart, more times for more `evenness`, keeping each inside the region.
fn relax(region: &Region, pts: &mut [Point], area: f64, evenness: u8) {
    let rounds = 4 * usize::from(evenness.clamp(1, 10) - 1);
    // The spacing of points laid out in even rows over the area.
    let gap = (2.0 * area / (3f64.sqrt() * pts.len() as f64)).sqrt();
    if rounds == 0 || gap.is_nan() || gap <= 0.0 {
        return;
    }
    for _ in 0..rounds {
        let grid = Grid::new(pts, gap);
        let moved: Vec<Point> = pts
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let mut push = Vec2::ZERO;
                grid.near(p, |j| {
                    if j == i {
                        return;
                    }
                    let d = p - pts[j];
                    let len = d.hypot();
                    if len < gap && len > 1e-12 {
                        push += d / len * (gap - len);
                    } else if len <= 1e-12 {
                        push += Vec2::new(gap * 0.01 * ((i % 7) as f64 - 3.0), gap * 0.01 * ((i % 5) as f64 - 2.0));
                    }
                });
                let q = p + push * 0.25;
                if region.contains(q) { q } else { p }
            })
            .collect();
        pts.copy_from_slice(&moved);
    }
}

/// Points bucketed in square cells, to find the near ones quickly.
struct Grid {
    cell: f64,
    cells: std::collections::HashMap<(i64, i64), Vec<usize>>,
}

impl Grid {
    fn new(pts: &[Point], cell: f64) -> Grid {
        let mut cells: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
        for (i, p) in pts.iter().enumerate() {
            cells.entry(Self::key(*p, cell)).or_default().push(i);
        }
        Grid { cell, cells }
    }
    fn key(p: Point, cell: f64) -> (i64, i64) {
        ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64)
    }
    /// Each point in the cells around `p`.
    fn near(&self, p: Point, mut f: impl FnMut(usize)) {
        let (cx, cy) = Self::key(p, self.cell);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for &j in self.cells.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                    f(j);
                }
            }
        }
    }
}

/// The convex hull of `pts`, for [`convex_overlap`].
pub fn convex_outline(pts: &[Point]) -> Vec<Point> {
    convex_hull(&pts.iter().map(|p| p.to_vec2()).collect::<Vec<_>>()).into_iter().map(|v| v.to_point()).collect()
}

/// Whether two convex outlines from [`convex_outline`] overlap; touching is no overlap.
pub fn convex_overlap(a: &[Point], b: &[Point]) -> bool {
    hulls_overlap(a, b)
}

/// The hull of `piece` placed as `pl` says.
fn placed_hull(piece: &Piece, pl: &Placement) -> Vec<Point> {
    let (sin, cos) = pl.angle.to_radians().sin_cos();
    piece.hull.iter().map(|v| pl.at + Vec2::new(cos * v.x - sin * v.y, sin * v.x + cos * v.y) * pl.scale).collect()
}

/// Whether the convex polygons `a` and `b` overlap (separating axis test).
fn hulls_overlap(a: &[Point], b: &[Point]) -> bool {
    if a.len() < 2 || b.len() < 2 {
        return false;
    }
    for poly in [a, b] {
        for i in 0..poly.len() {
            let edge = poly[(i + 1) % poly.len()] - poly[i];
            let axis = Vec2::new(-edge.y, edge.x);
            let span =
                |p: &[Point]| p.iter().map(|q| q.to_vec2().dot(axis)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
            let ((a0, a1), (b0, b1)) = (span(a), span(b));
            if a1 <= b0 || b1 <= a0 {
                return false;
            }
        }
    }
    true
}

/// Whether the placed hull `h` lies wholly inside the region: its corners inside, no edge crossing
/// the region's outline, and no ring of the outline (a hole) within it. With no crossing, a ring is
/// wholly in or out of the hull, so one of its points tells.
fn inside(region: &Region, h: &[Point]) -> bool {
    h.iter().all(|p| region.contains(*p))
        && (0..h.len()).all(|i| !region.edge_crosses(h[i], h[(i + 1) % h.len()]))
        && !region.rings.iter().any(|r| r.first().is_some_and(|p| in_convex(h, *p)) && borders_a_hole(region, r))
}

/// Whether the ring `r` of the region's outline has unfilled area beside it: a point just to one
/// side of its first edge outside the region (by its fill rule). A ring with filled area on both
/// sides (a nested contour that adds to the fill) is no hole.
fn borders_a_hole(region: &Region, r: &[Point]) -> bool {
    let (a, b) = (r[0], r[1 % r.len()]);
    let edge = b - a;
    let len = edge.hypot();
    if len <= 0.0 {
        return true;
    }
    // A step much smaller than the ring itself, so it lands beside the edge, not across the ring.
    let (lo, hi) = r.iter().fold((Point::new(f64::INFINITY, f64::INFINITY), Point::new(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
        (Point::new(lo.x.min(p.x), lo.y.min(p.y)), Point::new(hi.x.max(p.x), hi.y.max(p.y)))
    });
    let narrowest = (hi.x - lo.x).min(hi.y - lo.y).min(len);
    let size = region.bounds.width().hypot(region.bounds.height());
    let step = (narrowest * 1e-3).min(size * 1e-6).max(1e-12);
    let nudge = Vec2::new(-edge.y, edge.x) * (step / len);
    let mid = a.midpoint(b);
    !region.contains(mid + nudge) || !region.contains(mid - nudge)
}

/// Whether `p` lies strictly inside the convex polygon `h` (either winding).
fn in_convex(h: &[Point], p: Point) -> bool {
    if h.len() < 3 {
        return false;
    }
    let (mut pos, mut neg) = (false, false);
    for i in 0..h.len() {
        let (a, b) = (h[i], h[(i + 1) % h.len()]);
        let cross = (b - a).cross(p - a);
        pos |= cross > 0.0;
        neg |= cross < 0.0;
        if cross == 0.0 || (pos && neg) {
            return false;
        }
    }
    true
}

/// The copies that fit, kept apart by outline: each where it was drawn if it fits there, else at
/// the first of some other places that fits, else left out.
fn keep_apart(region: &Region, pieces: &[Piece], placements: Vec<Placement>, seed: u64) -> Vec<Placement> {
    let reach = pieces.iter().map(|p| p.radius).fold(0.0, f64::max) * placements.iter().map(|p| p.scale).fold(0.0, f64::max);
    let cell = (2.0 * reach).max(1e-6);
    let mut kept: Vec<(Placement, Vec<Point>)> = vec![];
    let mut cells: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
    let mut elsewhere = Stream::new(seed, 5);
    let b = region.bounds();
    for pl in placements {
        let piece = &pieces[pl.piece];
        let fits = |pl: &Placement, kept: &[(Placement, Vec<Point>)], cells: &std::collections::HashMap<(i64, i64), Vec<usize>>| {
            let h = placed_hull(piece, pl);
            if !inside(region, &h) {
                return None;
            }
            let (cx, cy) = Grid::key(pl.at, cell);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for &j in cells.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                        if hulls_overlap(&h, &kept[j].1) {
                            return None;
                        }
                    }
                }
            }
            Some(h)
        };
        let mut found = fits(&pl, &kept, &cells).map(|h| (pl.clone(), h));
        for _ in 0..RETRIES {
            if found.is_some() {
                break;
            }
            let at = elsewhere.point_in(b);
            if region.contains(at) {
                let moved = Placement { at, ..pl.clone() };
                found = fits(&moved, &kept, &cells).map(|h| (moved, h));
            }
        }
        if let Some((pl, h)) = found {
            cells.entry(Grid::key(pl.at, cell)).or_default().push(kept.len());
            kept.push((pl, h));
        }
    }
    kept.into_iter().map(|(pl, _)| pl).collect()
}

#[cfg(test)]
mod tests;
