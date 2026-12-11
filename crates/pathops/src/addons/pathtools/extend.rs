//! Lengthen an open path at one end, carrying on the way it runs there, or shorten it back along
//! itself: [`extend_open`], and [`extend_length_to`] for the length that brings the end nearest a
//! point (what a drag asks for).

use std::f64::consts::{FRAC_PI_2, PI};

use craft_geom::{Anchor, AnchorKind, SubPath};
use kurbo::{CubicBez, ParamCurve, ParamCurveArclen, Point, Vec2};

use super::{ACCURACY, TINY, nearest_on};
use crate::fit::end_tangent;

/// How an end carries on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtendMode {
    /// In a straight line along the end's direction.
    Straight,
    /// By stretching the last segment's curve on past its end (no anchor added).
    Bezier,
    /// Along a circle leaving the end in its direction ([`Bend`] says which), at most half way round.
    Arc,
    /// Along a spiral leaving the end in its direction that tightens as it goes ([`Bend`]).
    Spiral,
}

impl ExtendMode {
    pub const ALL: [Self; 4] = [Self::Straight, Self::Bezier, Self::Arc, Self::Spiral];

    pub fn id(self) -> &'static str {
        match self {
            Self::Straight => "straight",
            Self::Bezier => "bezier",
            Self::Arc => "arc",
            Self::Spiral => "spiral",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == s)
    }
}

/// The radius an arc or a spiral starts with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Radius {
    /// The radius of the circle the end curves along (none where the end is straight).
    Match,
    /// That radius times a factor.
    Scale(f64),
    /// A radius of its own (pt), bending the way the end curves (left where it is straight).
    Fixed(f64),
}

/// How an arc or a spiral bends: its first radius, and which way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    pub radius: Radius,
    /// Where the end is straight (so matching or scaling its radius gives none), bend with this
    /// radius (pt) instead of carrying on straight.
    pub straight: Option<f64>,
    /// Bend the other way from how the end curves.
    pub reverse: bool,
    /// How fast a spiral tightens: its radius shrinks by this much for each unit it runs
    /// ([`WINDING`] is the range).
    pub winding: f64,
}

/// The range of [`Bend::winding`].
pub const WINDING: (f64, f64) = (0.001, 0.99);

impl Default for Bend {
    fn default() -> Self {
        Self { radius: Radius::Match, straight: None, reverse: false, winding: 0.4096 }
    }
}

/// The least length (pt) shortening leaves of a path.
const MIN_LEFT: f64 = 1e-3;
/// An end straighter than this radius (pt) carries on in a straight line in [`ExtendMode::Arc`].
const MAX_RADIUS: f64 = 1e6;
/// The farthest (in its parameter) [`ExtendMode::Bezier`] stretches a segment.
const MAX_STRETCH: f64 = 1024.0;

pub(super) fn finite(sp: &SubPath) -> bool {
    let ok = |p: Point| p.x.is_finite() && p.y.is_finite();
    sp.anchors.iter().all(|a| ok(a.p) && ok(a.h_in) && ok(a.h_out))
}

fn length(sp: &SubPath) -> f64 {
    (0..sp.segment_count()).map(|s| sp.segment(s).arclen(ACCURACY)).sum()
}

/// The last segment of an open subpath of two anchors or more.
fn last_segment(sp: &SubPath) -> Option<CubicBez> {
    let n = sp.segment_count();
    (n > 0).then(|| sp.segment(n - 1))
}

/// Open subpath `sp` (two anchors or more) lengthened by `length` pt at its first (`at_start`) or
/// last anchor the way `mode` says, or shortened along itself by a negative `length`. `None` when it
/// is closed, too short, not finite, or shortening would leave nothing of it.
pub fn extend_open(sp: &SubPath, at_start: bool, length: f64, mode: ExtendMode) -> Option<SubPath> {
    extend_open_bent(sp, at_start, length, mode, &Bend::default())
}

/// [`extend_open`], an arc or a spiral bending as `bend` says.
pub fn extend_open_bent(sp: &SubPath, at_start: bool, length: f64, mode: ExtendMode, bend: &Bend) -> Option<SubPath> {
    if sp.closed || sp.anchors.len() < 2 || !length.is_finite() || !finite(sp) {
        return None;
    }
    let mut s = sp.clone();
    if at_start {
        s.reverse();
    }
    let mut out = match mode {
        _ if length < 0.0 => trim_end(&s, -length)?,
        _ if length == 0.0 => s,
        ExtendMode::Straight => straight_end(s, length)?,
        ExtendMode::Bezier => bezier_end(s, length)?,
        ExtendMode::Arc => {
            let r = radius_of(&last_segment(&s)?, bend);
            arc_end(s, length, r)?
        }
        ExtendMode::Spiral => {
            let r = radius_of(&last_segment(&s)?, bend);
            spiral_end(s, length, r, bend.winding)?
        }
    };
    if at_start {
        out.reverse();
    }
    Some(out)
}

/// The length (pt) [`extend_open`] takes to bring the end of `sp` nearest `to`: positive along the
/// way `mode` carries the end on, negative back along the path (never all of it). `None` when there
/// is no such end.
pub fn extend_length_to(sp: &SubPath, at_start: bool, to: Point, mode: ExtendMode) -> Option<f64> {
    extend_length_to_bent(sp, at_start, to, mode, &Bend::default())
}

/// [`extend_length_to`], an arc or a spiral bending as `bend` says.
pub fn extend_length_to_bent(sp: &SubPath, at_start: bool, to: Point, mode: ExtendMode, bend: &Bend) -> Option<f64> {
    if !(to.x.is_finite() && to.y.is_finite()) {
        return None;
    }
    let mut s = sp.clone();
    if at_start {
        s.reverse();
    }
    let total = length(&s);
    let end = s.anchors.last()?.p;
    // Long enough to reach past the pointer; the original stays a prefix of the result. A spiral
    // can wind further than twice the distance before it passes the pointer: while the nearest
    // point is the probe's tip, a longer probe is tried (up to the longest extension allowed).
    let mut probe = (to.distance(end) * 2.0).max(1.0);
    loop {
        let ext = extend_open_bent(&s, false, probe, mode, bend)?;
        let (seg, t, _) = nearest_on(&ext, to)?;
        let before: f64 = (0..seg).map(|k| ext.segment(k).arclen(ACCURACY)).sum();
        let along = before + ext.segment(seg).subsegment(0.0..t).arclen(ACCURACY);
        let at_tip = along >= total + probe - 1e-6 * probe.max(1.0);
        if !at_tip || probe >= MAX_PROBE {
            // At most to just over what shortening leaves ([`trim_end`] refuses MIN_LEFT itself).
            return Some(shortening_floor(along - total, total));
        }
        probe = (probe * 2.0).min(MAX_PROBE);
    }
}

/// `change` with a shortening limited to just over what [`trim_end`] leaves (it refuses `MIN_LEFT`
/// itself) on a path `total` long; no change and lengthening stay as they are.
pub fn shortening_floor(change: f64, total: f64) -> f64 {
    if change < 0.0 { change.max((2.0 * MIN_LEFT - total).min(0.0)) } else { change }
}

/// The longest probe [`extend_length_to_bent`] tries.
const MAX_PROBE: f64 = 1_000_000.0;

/// `sp` with `cut` pt taken off its end.
fn trim_end(sp: &SubPath, cut: f64) -> Option<SubPath> {
    if cut >= length(sp) - MIN_LEFT {
        return None;
    }
    let mut s = sp.clone();
    let mut left = cut;
    while left > 0.0 {
        let c = last_segment(&s)?;
        let len = c.arclen(ACCURACY);
        let line = s.segment_is_line(s.segment_count() - 1);
        if left >= len {
            s.anchors.pop();
            left -= len;
            if let Some(a) = s.anchors.last_mut() {
                a.h_out = a.p;
                a.kind = AnchorKind::Corner;
            }
            continue;
        }
        let part = c.subsegment(0.0..c.inv_arclen(len - left, ACCURACY));
        let k = s.anchors.len();
        if let Some(a) = s.anchors.get_mut(k - 2).filter(|_| !line) {
            a.h_out = part.p1;
        }
        if let Some(a) = s.anchors.last_mut() {
            *a = if line { Anchor::corner(part.p3) } else { Anchor { p: part.p3, h_in: part.p2, h_out: part.p3, kind: AnchorKind::Corner } };
        }
        break;
    }
    (s.anchors.len() >= 2).then_some(s)
}

/// `sp` with a straight segment `len` pt long added at its end, along its end's direction.
fn straight_end(mut s: SubPath, len: f64) -> Option<SubPath> {
    let dir = end_tangent(&last_segment(&s)?);
    let a = s.anchors.last_mut()?;
    a.h_out = a.p;
    let p = a.p + dir * len;
    s.anchors.push(Anchor::corner(p));
    Some(s)
}

/// `sp` with its last segment's curve stretched on by `len` pt (its end anchor moved, no anchor
/// added); a straight last segment just grows.
fn bezier_end(mut s: SubPath, len: f64) -> Option<SubPath> {
    let c = last_segment(&s)?;
    let k = s.anchors.len();
    if s.segment_is_line(k - 2) {
        let p = c.p3 + end_tangent(&c) * len;
        *s.anchors.last_mut()? = Anchor::corner(p);
        return Some(s);
    }
    let target = c.arclen(ACCURACY) + len;
    let reach = |t: f64| c.subsegment(0.0..t).arclen(ACCURACY);
    let mut hi = 2.0;
    while reach(hi) < target && hi < MAX_STRETCH {
        hi *= 2.0;
    }
    let mut lo = 1.0;
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if reach(mid) < target { lo = mid } else { hi = mid }
    }
    let ext = c.subsegment(0.0..hi);
    s.anchors.get_mut(k - 2)?.h_out = ext.p1;
    *s.anchors.last_mut()? = Anchor { p: ext.p3, h_in: ext.p2, h_out: ext.p3, kind: AnchorKind::Corner };
    Some(s)
}

/// The signed radius of the circle through three points (positive when the turn from `a` through
/// `b` to `c` is counter-clockwise in the x→y sense); `None` when they lie in a line.
fn signed_radius(a: Point, b: Point, c: Point) -> Option<f64> {
    let cross = (b - a).cross(c - b);
    let r = (b - a).hypot() * (c - b).hypot() * (c - a).hypot() / (2.0 * cross.abs());
    (cross.abs() > TINY && r.is_finite()).then(|| r.copysign(cross))
}

/// `v` turned by `a` radians (x toward y).
fn rot(v: Vec2, a: f64) -> Vec2 {
    let (s, c) = a.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

/// The signed radius the end of `c` curves with (positive turning x toward y), however large;
/// `None` where it is straight.
fn end_radius(c: &CubicBez) -> Option<f64> {
    signed_radius(c.eval(0.96), c.eval(0.98), c.p3)
}

/// The signed radius an arc or a spiral leaving the end of `c` starts with, as `bend` says;
/// `None` to carry on straight.
fn radius_of(c: &CubicBez, bend: &Bend) -> Option<f64> {
    // The end's own radius keeps its sign however large; the limit applies to the radius chosen.
    let own = end_radius(c);
    let r = match (bend.radius, own) {
        (Radius::Match, Some(r)) if r.abs() <= MAX_RADIUS => r,
        (Radius::Scale(f), Some(r)) => r * f,
        (Radius::Fixed(x), _) => x.copysign(own.unwrap_or(1.0)),
        (_, _) => bend.straight?,
    };
    let r = if bend.reverse { -r } else { r };
    (r.is_finite() && r.abs() > TINY && r.abs() <= MAX_RADIUS).then_some(r)
}

/// `sp` carried on by an arc `len` pt long (at most half a circle) of the circle of signed radius
/// `r` that leaves its end in its direction; straight without one.
fn arc_end(mut s: SubPath, len: f64, r: Option<f64>) -> Option<SubPath> {
    let c = last_segment(&s)?;
    let dir = end_tangent(&c);
    let Some(r) = r else { return straight_end(s, len) };
    let radius = r.abs();
    let turn = (len / radius).min(PI).copysign(r);
    let normal: Vec2 = Vec2::new(-dir.y, dir.x) * r.signum();
    let p = c.p3;
    let centre = p + normal * radius;
    let pieces = (turn.abs() / FRAC_PI_2).ceil().max(1.0) as usize;
    let step = turn / pieces as f64;
    let h = 4.0 / 3.0 * (step.abs() / 4.0).tan() * radius;
    let at = |phi: f64| (centre + rot(p - centre, phi), rot(dir, phi));
    let first = at(0.0);
    let end = s.anchors.last_mut()?;
    end.h_out = first.0 + first.1 * h;
    if end.has_in() {
        end.kind = AnchorKind::Smooth;
    }
    for j in 1..=pieces {
        let (q, t) = at(step * j as f64);
        let h_out = if j < pieces { q + t * h } else { q };
        let kind = if j < pieces { AnchorKind::Smooth } else { AnchorKind::Corner };
        s.anchors.push(Anchor { p: q, h_in: q - t * h, h_out, kind });
    }
    Some(s)
}

/// A spiral tightens until its radius is this share of the radius it starts with.
const TIGHTEST: f64 = 0.02;

/// `sp` carried on by a spiral `len` pt long (at most until it has tightened to [`TIGHTEST`]) that
/// leaves its end in its direction with signed radius `r`, the radius shrinking by `winding` for
/// each unit it runs; straight without a radius.
fn spiral_end(mut s: SubPath, len: f64, r: Option<f64>, winding: f64) -> Option<SubPath> {
    let c = last_segment(&s)?;
    let dir = end_tangent(&c);
    let Some(r) = r else { return straight_end(s, len) };
    let w = winding.clamp(WINDING.0, WINDING.1);
    let (r0, side) = (r.abs(), r.signum());
    // The radius runs down as r0 − w·s, so the turn after s is −ln(1 − w·s/r0)/w.
    let len = len.min(r0 * (1.0 - TIGHTEST) / w);
    if len <= 0.0 {
        return Some(s);
    }
    let turn_at = |d: f64| -(1.0 - w * d / r0).ln() / w;
    let along_at = |turn: f64| r0 / w * (1.0 - (-w * turn).exp());
    let total = turn_at(len);
    let pieces = (total / (PI / 4.0)).ceil().max(1.0) as usize;
    let tangent = |d: f64| rot(dir, side * turn_at(d));
    // Positions by Simpson's rule along each piece.
    let mut at = c.p3;
    let mut from = 0.0;
    let end = s.anchors.last_mut()?;
    let first_h = {
        let to = along_at(total / pieces as f64);
        let dt = turn_at(to);
        if dt > TINY { 4.0 / 3.0 * (dt / 4.0).tan() * (to / dt) } else { to / 3.0 }
    };
    end.h_out = at + dir * first_h;
    if end.has_in() {
        end.kind = AnchorKind::Smooth;
    }
    for j in 1..=pieces {
        let to = along_at(total * j as f64 / pieces as f64).min(len);
        let steps = 32;
        let h = (to - from) / steps as f64;
        let mut sum = Vec2::ZERO;
        for k in 0..=steps {
            let wgt = if k == 0 || k == steps {
                1.0
            } else if k % 2 == 1 {
                4.0
            } else {
                2.0
            };
            sum += tangent(from + h * k as f64) * wgt;
        }
        let q = at + sum * (h / 3.0);
        let (t_from, t_to) = (tangent(from), tangent(to));
        let dt = turn_at(to) - turn_at(from);
        let hl = if dt > TINY { 4.0 / 3.0 * (dt / 4.0).tan() * ((to - from) / dt) } else { (to - from) / 3.0 };
        if j > 1 {
            let prev = s.anchors.last_mut()?;
            prev.h_out = prev.p + t_from * hl;
        }
        let kind = if j < pieces { AnchorKind::Smooth } else { AnchorKind::Corner };
        s.anchors.push(Anchor { p: q, h_in: q - t_to * hl, h_out: q, kind });
        at = q;
        from = to;
    }
    Some(s)
}
