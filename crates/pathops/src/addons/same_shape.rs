//! Same shape: whether two paths draw the same outline, wherever they are, within a tolerance.
//!
//! Only the outline counts, not the anchors that build it: a copy redrawn with other anchors, or a
//! closed path starting at another point, is the same shape. Open and closed paths are different
//! shapes, also an open path whose ends touch. Optionally the other path may be another size
//! (scaled the same both ways), turned by any angle, drawn the other way round, or mirrored.
//!
//! Our own method, written for VectorCraft (the behaviour comes from public documentation of a
//! "find art by geometry" feature; nothing else): each outline is flattened, spread into points at
//! equal steps along its length and centred on their mean. The sample is scaled to the other
//! path's size when scaling is allowed; every start point (closed paths), direction and mirror
//! allowed is tried, the best turn for each found in closed form (2-D Procrustes), and the best
//! fit refined between neighbouring start points. The paths match when every point of each
//! outline lies within the tolerance of the other outline, measured at the other path's size.

use craft_geom::{Affine, Point, SubPath, Vec2};
use kurbo::{BezPath, PathEl};

/// Points each outline is spread into to line the two up.
const N: usize = 128;
/// The first look at each start point uses one point in this many.
const COARSE: usize = 4;
/// Start points kept from the first look for a full one.
const KEEP: usize = 6;
/// Points of each outline checked against the other outline at the end.
const CHECK: usize = 256;

/// What may differ between two copies of the same shape, and how far apart their outlines may lie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SameShape {
    /// Another size (scaled the same both ways).
    pub scaling: bool,
    /// Turned by any angle.
    pub rotation: bool,
    /// Drawn the other way round.
    pub reversal: bool,
    /// Mirrored (across any line when rotation is allowed, else across a horizontal or vertical one).
    pub mirror: bool,
    /// How far (pt, at the other path's size) a point of one outline may lie from the other outline.
    pub tolerance: f64,
}

impl Default for SameShape {
    fn default() -> Self {
        Self { scaling: true, rotation: false, reversal: true, mirror: false, tolerance: 0.1 }
    }
}

/// A subpath's outline, measured once for many comparisons.
#[derive(Clone, Debug)]
pub struct Outline {
    closed: bool,
    /// The flattened outline (closed ones end where they start), in the document.
    line: Vec<Point>,
    /// Running length along `line` at each of its points.
    along: Vec<f64>,
    length: f64,
    /// The mean of the outline's points at equal steps along it.
    centre: Point,
    /// The root mean square distance of those points from `centre`: the outline's size.
    size: f64,
    /// Those points, centred.
    pts: Vec<Vec2>,
    /// Their distances from `centre`, smallest first.
    radii: Vec<f64>,
}

impl Outline {
    /// The outline of `sp`; `None` for one with no length.
    pub fn of(sp: &SubPath) -> Option<Outline> {
        let mut bp = BezPath::new();
        SubPath::to_bezpath_into(sp, &mut bp);
        let b = kurbo::Shape::bounding_box(&bp);
        let tol = (b.width().hypot(b.height()) * 1e-5).max(1e-9);
        let mut line: Vec<Point> = vec![];
        kurbo::flatten(bp.iter(), tol, |el| match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => line.push(Point::new(p.x, p.y)),
            PathEl::ClosePath => {
                if let Some(&first) = line.first() {
                    line.push(first);
                }
            }
            _ => {}
        });
        if sp.closed
            && line.first() != line.last()
            && let Some(&first) = line.first()
        {
            line.push(first);
        }
        line.dedup_by(|a, b| a.distance(*b) < 1e-12);
        let mut along = Vec::with_capacity(line.len());
        let mut run = 0.0;
        for (i, p) in line.iter().enumerate() {
            if i > 0 {
                run += line[i - 1].distance(*p);
            }
            along.push(run);
        }
        if line.len() < 2 || run <= 1e-9 || !run.is_finite() {
            return None;
        }
        let mut o = Outline { closed: sp.closed, line, along, length: run, centre: Point::ZERO, size: 0.0, pts: vec![], radii: vec![] };
        let pts = o.spread(N, 0.0);
        let n = pts.len() as f64;
        let c = pts.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / n;
        o.centre = c.to_point();
        o.pts = pts.iter().map(|p| *p - o.centre).collect();
        o.radii = o.pts.iter().map(|p| p.hypot()).collect();
        o.radii.sort_by(f64::total_cmp);
        o.size = (o.pts.iter().map(|p| p.hypot2()).sum::<f64>() / n).sqrt();
        Some(o)
    }

    /// Whether the outline is closed.
    pub fn closed(&self) -> bool {
        self.closed
    }

    /// The point `s` along the outline (wrapping round a closed one).
    fn at(&self, s: f64) -> Point {
        let s = if self.closed { s.rem_euclid(self.length) } else { s.clamp(0.0, self.length) };
        let i = self.along.partition_point(|a| *a <= s).clamp(1, self.line.len() - 1);
        let (a, b) = (self.line[i - 1], self.line[i]);
        let seg = self.along[i] - self.along[i - 1];
        let t = if seg > 0.0 { (s - self.along[i - 1]) / seg } else { 0.0 };
        a.lerp(b, t)
    }

    /// `n` points at equal steps along the outline, the first `offset` (a fraction of a step) along
    /// a closed one; an open one's run from end to end.
    fn spread(&self, n: usize, offset: f64) -> Vec<Point> {
        if self.closed {
            let step = self.length / n as f64;
            (0..n).map(|i| self.at((i as f64 + offset) * step)).collect()
        } else {
            let step = self.length / (n - 1) as f64;
            (0..n).map(|i| self.at(i as f64 * step)).collect()
        }
    }
}

/// How the sample's points are laid over the other outline's: start point, direction and mirror.
#[derive(Clone, Copy, Debug)]
struct Pairing {
    shift: usize,
    reverse: bool,
    /// 0: none, 1: across a vertical line (x turns round), 2: across a horizontal line.
    mirror: u8,
}

/// The sample's centred point `p` mirrored as `m` says.
fn mirrored(p: Vec2, m: u8) -> Vec2 {
    match m {
        1 => Vec2::new(-p.x, p.y),
        2 => Vec2::new(p.x, -p.y),
        _ => p,
    }
}

/// The best turn (radians) laying the centred points `a` over `b` pair by pair, and the sum of
/// squared distances left.
fn fit(a: &[Vec2], b: &[Vec2], rotation: bool) -> (f64, f64) {
    let (mut dot, mut cross, mut sq) = (0.0, 0.0, 0.0);
    for (p, q) in a.iter().zip(b) {
        dot += p.x * q.x + p.y * q.y;
        cross += p.x * q.y - p.y * q.x;
        sq += p.hypot2() + q.hypot2();
    }
    // Turning by `angle` leaves Σ|a|² + Σ|b|² − 2(dot·cos + cross·sin); the best turn makes the
    // last term 2·√(dot² + cross²).
    if rotation { (cross.atan2(dot), (sq - 2.0 * dot.hypot(cross)).max(0.0)) } else { (0.0, (sq - 2.0 * dot).max(0.0)) }
}

/// The distance from `p` to the segment `a`–`b`.
fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let ab = b - a;
    let len2 = ab.hypot2();
    let t = if len2 > 0.0 { ((p - a).dot(ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t - p).hypot()
}

/// A polyline's segments by grid cell, to tell whether a point lies within `tol` of it while
/// looking at the segments near the point only. Cells are at least twice `tol` wide, and each
/// segment is filed in the cells along it and their neighbours, so the point's own cell holds
/// every segment within `tol` of it.
struct Near<'a> {
    line: &'a [Vec2],
    cell: f64,
    cells: std::collections::HashMap<(i64, i64), Vec<usize>>,
}

impl<'a> Near<'a> {
    fn new(line: &'a [Vec2], tol: f64) -> Near<'a> {
        let n = line.len().saturating_sub(1).max(1);
        let total: f64 = line.windows(2).map(|w| (w[1] - w[0]).hypot()).sum();
        let cell = (total / n as f64).max(2.0 * tol).max(1e-9);
        let key = |p: Vec2| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
        let mut cells: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
        for (i, w) in line.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            // Points at most half a cell apart along the segment.
            let steps = ((b - a).hypot() / (0.5 * cell)).ceil().clamp(1.0, 1e7) as usize;
            let mut last = None;
            for k in 0..=steps {
                let c = key(a + (b - a) * (k as f64 / steps as f64));
                if last == Some(c) {
                    continue;
                }
                last = Some(c);
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        // Saturating: a far-off point gives a cell key at the end of the range.
                        cells.entry((c.0.saturating_add(dx), c.1.saturating_add(dy))).or_default().push(i);
                    }
                }
            }
        }
        for v in cells.values_mut() {
            v.sort_unstable();
            v.dedup();
        }
        Near { line, cell, cells }
    }

    /// Whether `p` lies within `tol` (at most half a cell) of the polyline.
    fn within(&self, p: Vec2, tol: f64) -> bool {
        let c = ((p.x / self.cell).floor() as i64, (p.y / self.cell).floor() as i64);
        self.cells.get(&c).is_some_and(|v| v.iter().any(|&i| segment_distance(p, self.line[i], self.line[i + 1]) <= tol))
    }
}

/// Whether every point of `pts` lies within `tol` of the polyline `line`.
fn all_within(pts: impl IntoIterator<Item = Vec2>, line: &[Vec2], tol: f64) -> bool {
    let near = Near::new(line, tol);
    pts.into_iter().all(|p| near.within(p, tol))
}

/// Whether `other` draws the same outline as `sample`, as `opts` allows.
pub fn same_shape(sample: &Outline, other: &Outline, opts: &SameShape) -> bool {
    fit_shape(sample, other, opts).is_some()
}

/// When `other` draws the same outline as `sample`, as `opts` allows: the move, turn, size and
/// mirror that lay the sample over it (the identity for the sample itself, or a copy in place).
pub fn fit_shape(sample: &Outline, other: &Outline, opts: &SameShape) -> Option<Affine> {
    // A tolerance that is negative or not a number matches nothing.
    if sample.closed != other.closed || opts.tolerance.is_nan() || opts.tolerance < 0.0 {
        return None;
    }
    // The lengths' ratio: unlike the spread of points at equal steps, it doesn't change with the
    // point an outline starts at.
    let scale = if opts.scaling { other.length / sample.length } else { 1.0 };
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    // Lengths that differ by much more than the tolerance allows can't be the same outline.
    let (la, lb) = (sample.length * scale, other.length);
    if (la - lb).abs() > 0.1 * la.max(lb) + 20.0 * opts.tolerance {
        return None;
    }
    // However the points are paired, turned or mirrored, each pair lies at least as far apart as
    // their distances from the centres differ, and pairing those distances in order differs least:
    // a cheap floor under the closest fit, enough to pass over most other shapes at once.
    let floor: f64 = sample.radii.iter().zip(&other.radii).map(|(r, s)| (r * scale - s).powi(2)).sum();
    if (floor / N as f64).sqrt() > 4.0 * opts.tolerance + 0.02 * other.size {
        return None;
    }
    let centred = |o: &Outline, pts: Vec<Point>| pts.into_iter().map(|p| p - o.centre).collect::<Vec<Vec2>>();
    let a: Vec<Vec2> = sample.pts.iter().map(|p| *p * scale).collect();
    let b: &[Vec2] = &other.pts;
    let shifts = if sample.closed { N } else { 1 };
    let mirrors: &[u8] = if opts.mirror { &[0, 1, 2] } else { &[0] };
    let reversals: &[bool] = if opts.reversal { &[false, true] } else { &[false] };
    let index = |pr: Pairing, j: usize, n: usize| match (sample.closed, pr.reverse) {
        (true, false) => (pr.shift + j) % n,
        (true, true) => (pr.shift + n - j % n) % n,
        (false, false) => j,
        (false, true) => n - 1 - j,
    };
    let laid = |pr: Pairing, pts: &[Vec2]| -> Vec<Vec2> { (0..pts.len()).map(|j| mirrored(pts[index(pr, j, pts.len())], pr.mirror)).collect() };
    // Every start point is first tried on one point in COARSE, and the few that fit best then on
    // all of them.
    let n = a.len();
    let coarse_b: Vec<Vec2> = b.iter().step_by(COARSE).copied().collect();
    let mut best: Option<(f64, Pairing)> = None;
    let mut buf = Vec::with_capacity(n);
    let mut tried: Vec<(f64, usize)> = Vec::with_capacity(shifts);
    for &mirror in mirrors {
        for &reverse in reversals {
            tried.clear();
            for shift in 0..shifts {
                let pr = Pairing { shift, reverse, mirror };
                buf.clear();
                buf.extend((0..n).step_by(COARSE).map(|j| mirrored(a[index(pr, j, n)], mirror)));
                tried.push((fit(&buf, &coarse_b, opts.rotation).1, shift));
            }
            tried.sort_by(|x, y| x.0.total_cmp(&y.0));
            for &(_, shift) in tried.iter().take(KEEP) {
                let pr = Pairing { shift, reverse, mirror };
                buf.clear();
                buf.extend((0..n).map(|j| mirrored(a[index(pr, j, n)], mirror)));
                let (_, cost) = fit(&buf, b, opts.rotation);
                if best.is_none_or(|(c, _)| cost < c) {
                    best = Some((cost, pr));
                }
            }
        }
    }
    let (cost, pr) = best?;
    // Far off on average: no need for the finer look (the floor above is never more than this).
    let rms = (cost / N as f64).sqrt();
    // Before the start point is refined, paired points may lie up to half a step apart.
    if rms > 4.0 * opts.tolerance + 0.02 * other.size + 0.5 * other.length / N as f64 {
        return None;
    }
    // The start point between two steps: refine where the other outline's points begin, so the
    // turn found isn't skewed by half a step.
    let mut angle = fit(&laid(pr, &a), b, opts.rotation).0;
    if sample.closed {
        let cost_at = |o: f64| fit(&laid(pr, &a), &centred(other, other.spread(N, o)), opts.rotation);
        let (mut lo, mut hi) = (-1.0, 1.0);
        for _ in 0..30 {
            let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
            if cost_at(m1).1 < cost_at(m2).1 {
                hi = m2;
            } else {
                lo = m1;
            }
        }
        angle = cost_at((lo + hi) / 2.0).0;
    }
    // The final check, at the other path's size: points along each outline, every one within the
    // tolerance of the other outline itself (its corners kept, not cut by a polyline of points).
    let (sin, cos) = angle.sin_cos();
    let place = |p: Vec2| {
        let p = mirrored(p * scale, pr.mirror);
        Vec2::new(cos * p.x - sin * p.y, sin * p.x + cos * p.y)
    };
    let sample_line: Vec<Vec2> = sample.line.iter().map(|p| place(*p - sample.centre)).collect();
    let other_line: Vec<Vec2> = other.line.iter().map(|p| *p - other.centre).collect();
    let sample_pts: Vec<Vec2> = centred(sample, sample.spread(CHECK, 0.0)).into_iter().map(place).collect();
    let other_pts: Vec<Vec2> = centred(other, other.spread(CHECK, 0.0));
    let tol = opts.tolerance * (1.0 + 1e-9) + 1e-9;
    // Points at equal steps, and every corner of each flattened outline: a narrow detour between
    // two steps still shows at its corners.
    let fits = all_within(sample_pts.iter().chain(&sample_line).copied(), &other_line, tol)
        && all_within(other_pts.iter().chain(&other_line).copied(), &sample_line, tol);
    let mirror = match pr.mirror {
        1 => Affine::scale_non_uniform(-1.0, 1.0),
        2 => Affine::scale_non_uniform(1.0, -1.0),
        _ => Affine::IDENTITY,
    };
    let laid = Affine::translate(other.centre.to_vec2())
        * Affine::new([cos, sin, -sin, cos, 0.0, 0.0])
        * mirror
        * Affine::scale(scale)
        * Affine::translate(-sample.centre.to_vec2());
    fits.then_some(laid)
}

/// The most pieces a shape of several pieces may have to be compared.
pub const MAX_PIECES: usize = 64;

/// Whether `sample`, laid by `laid` (a move, turn, size and mirror), lies over `other`: every point
/// along each outline within `tolerance` of the other outline.
pub fn lies_over(sample: &Outline, other: &Outline, laid: Affine, tolerance: f64) -> bool {
    lies_over_as(sample, other, laid, tolerance, true)
}

/// Twice the signed area a closed polyline encloses.
fn area2(line: &[Vec2]) -> f64 {
    line.windows(2).map(|w| w[0].x * w[1].y - w[1].x * w[0].y).sum()
}

/// Whether closed `sample`, laid by `laid`, runs along closed `other` the same way: points at
/// equal steps along it meet the other's points mostly in increasing order round the outline.
fn runs_along(sample: &Outline, other: &Outline, laid: Affine) -> bool {
    const M: usize = 16;
    let theirs = other.spread(N, 0.0);
    let index: Vec<usize> = sample
        .spread(M, 0.0)
        .into_iter()
        .map(|p| {
            let q = laid * p;
            (0..N).min_by(|&i, &j| theirs[i].distance(q).total_cmp(&theirs[j].distance(q))).unwrap_or(0)
        })
        .collect();
    let (mut ahead, mut back) = (0, 0);
    for k in 0..M {
        let d = (index[(k + 1) % M] + N - index[k]) % N;
        if d == 0 {
            continue;
        }
        if d < N / 2 {
            ahead += 1;
        } else {
            back += 1;
        }
    }
    ahead > back
}

/// [`lies_over`], and with `reversal` false also drawn the same way: an open outline starting at
/// the other's start, a closed one turning the same way round.
fn lies_over_as(sample: &Outline, other: &Outline, laid: Affine, tolerance: f64, reversal: bool) -> bool {
    if sample.closed != other.closed || tolerance.is_nan() || tolerance < 0.0 {
        return false;
    }
    // Cheap looks first: the lengths and the centres of the points at equal steps, which a move,
    // turn, size and mirror carry along exactly.
    let scale = laid.determinant().abs().sqrt();
    let (la, lb) = (sample.length * scale, other.length);
    if (la - lb).abs() > 0.1 * la.max(lb) + 20.0 * tolerance {
        return false;
    }
    if (laid * sample.centre).distance(other.centre) > 4.0 * tolerance + 0.02 * other.size {
        return false;
    }
    let tol = tolerance * (1.0 + 1e-9) + 1e-9;
    let sample_line: Vec<Vec2> = sample.line.iter().map(|p| (laid * *p).to_vec2()).collect();
    let other_line: Vec<Vec2> = other.line.iter().map(|p| p.to_vec2()).collect();
    if !reversal {
        let same_way = if sample.closed {
            let (a, b) = (area2(&sample_line), area2(&other_line));
            let small = 1e-6 * other.size.powi(2).max(1e-12);
            // An outline enclosing no area either way (a bow tie) tells its direction by the order
            // its points run along the other.
            if a.abs() > small && b.abs() > small { a * b > 0.0 } else { runs_along(sample, other, laid) }
        } else {
            let (Some(a), Some(b), Some(z)) = (sample_line.first(), other_line.first(), other_line.last()) else { return false };
            (*a - *b).hypot() <= (*a - *z).hypot()
        };
        if !same_way {
            return false;
        }
    }
    let sample_pts: Vec<Vec2> = sample.spread(CHECK, 0.0).into_iter().map(|p| (laid * p).to_vec2()).collect();
    let other_pts: Vec<Vec2> = other.spread(CHECK, 0.0).into_iter().map(|p| p.to_vec2()).collect();
    all_within(sample_pts.iter().chain(&sample_line).copied(), &other_line, tol)
        && all_within(other_pts.iter().chain(&other_line).copied(), &sample_line, tol)
}

/// Whether every piece of `sample`, laid by `laid`, lies over a piece of `other` of its own: a
/// pairing of all the pieces, found as a maximum matching (each piece may lie over several).
fn pieces_lie_over(sample: &[Outline], other: &[Outline], laid: Affine, opts: &SameShape) -> bool {
    let n = sample.len();
    let fits: Vec<Vec<usize>> =
        sample.iter().map(|s| (0..other.len()).filter(|&m| lies_over_as(s, &other[m], laid, opts.tolerance, opts.reversal)).collect()).collect();
    if fits.iter().any(Vec::is_empty) {
        return false;
    }
    // Kuhn's augmenting paths: `owner[m]` is the sample piece paired with other piece `m`.
    fn pair(i: usize, fits: &[Vec<usize>], seen: &mut [bool], owner: &mut [Option<usize>]) -> bool {
        for &m in &fits[i] {
            if !seen[m] {
                seen[m] = true;
                if owner[m].is_none_or(|j| pair(j, fits, seen, owner)) {
                    owner[m] = Some(i);
                    return true;
                }
            }
        }
        false
    }
    let mut owner = vec![None; other.len()];
    (0..n).all(|i| pair(i, &fits, &mut vec![false; other.len()], &mut owner))
}

/// When `other` draws the same shape as `sample`, both of several pieces (the subpaths of a path,
/// or the members of a compound path), as `opts` allows: the one move, turn, size and mirror that
/// lay every piece of the sample over a piece of the other of its own. They must have as many
/// pieces, at most [`MAX_PIECES`], as many of them closed. The sample's longest piece is fitted to
/// each piece of the other; when its own outline can't tell the turn (a circle), the line from it
/// to the centre of another piece does.
pub fn fit_pieces(sample: &[Outline], other: &[Outline], opts: &SameShape) -> Option<Affine> {
    match (sample, other) {
        ([a], [b]) => return fit_shape(a, b, opts),
        _ if sample.len() != other.len() || sample.is_empty() || sample.len() > MAX_PIECES => return None,
        _ => {}
    }
    let closed = |v: &[Outline]| v.iter().filter(|o| o.closed).count();
    if closed(sample) != closed(other) {
        return None;
    }
    let key = (0..sample.len()).max_by(|&i, &j| sample[i].length.total_cmp(&sample[j].length))?;
    // The piece whose centre lies farthest from the key's: the turn's second point.
    let second = (0..sample.len())
        .filter(|&i| i != key)
        .max_by(|&i, &j| sample[i].centre.distance(sample[key].centre).total_cmp(&sample[j].centre.distance(sample[key].centre)))
        .filter(|&i| sample[i].centre.distance(sample[key].centre) > 1e-6 * sample[key].size.max(1e-9));
    // The longest piece but the key, for shapes whose pieces share one centre.
    let alt = (0..sample.len()).filter(|&i| i != key).max_by(|&i, &j| sample[i].length.total_cmp(&sample[j].length));
    let mirrors: &[Affine] = if opts.mirror { &[Affine::IDENTITY, Affine::FLIP_X, Affine::FLIP_Y] } else { &[Affine::IDENTITY] };
    for (j, cand) in other.iter().enumerate() {
        if let Some(laid) = fit_shape(&sample[key], cand, opts)
            && pieces_lie_over(sample, other, laid, opts)
        {
            return Some(laid);
        }
        let Some(s2) = second else {
            // Every piece centred on the key's: another piece's own fit tells the turn the key can't.
            if let Some(alt) = alt {
                for o2 in other.iter().filter(|o| o.closed == sample[alt].closed) {
                    if let Some(laid) = fit_shape(&sample[alt], o2, opts)
                        && pieces_lie_over(sample, other, laid, opts)
                    {
                        return Some(laid);
                    }
                }
            }
            continue;
        };
        if sample[key].closed != cand.closed {
            continue;
        }
        let (p1, p2, q1) = (sample[key].centre, sample[s2].centre, cand.centre);
        for (m, o2) in other.iter().enumerate() {
            if m == j || o2.closed != sample[s2].closed {
                continue;
            }
            for &mirror in mirrors {
                let u = mirror * (p2 - p1).to_point();
                let u = u.to_vec2();
                let v = o2.centre - q1;
                let scale = if opts.scaling { v.hypot() / u.hypot() } else { 1.0 };
                let angle = if opts.rotation { v.atan2() - u.atan2() } else { 0.0 };
                if !scale.is_finite() || scale <= 0.0 {
                    continue;
                }
                let laid = Affine::translate(q1.to_vec2()) * Affine::rotate(angle) * Affine::scale(scale) * mirror * Affine::translate(-p1.to_vec2());
                if pieces_lie_over(sample, other, laid, opts) {
                    return Some(laid);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests;
