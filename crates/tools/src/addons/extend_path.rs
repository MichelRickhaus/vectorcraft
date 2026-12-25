//! Extend Path tool (Path Precision Tools): drag an end of an open path (selected or not) to carry
//! the path on the way it runs there, or back along itself to shorten it
//! (`addon.pathtools.extend`, previewed while dragging, one undo step). Near an end, short marks
//! across both ends of the path (in the annotation colour) and a dashed line show how it would go
//! on. The end carries on straight, as its last curve stretched, along an arc or along a spiral
//! that tightens; an arc or a spiral starts with the radius the end curves with, that radius
//! scaled, or a fixed one, and can bend the other way.
//!
//! While dragging, the end snaps to the places its extension crosses other paths (worked out when
//! the button goes down; a small circle marks a snap), the length can step in multiples of the
//! keyboard increment (or of 5 % of the path's length, in percentages), and with "every selected
//! path" on, the other selected open paths change with it (each at its end nearest the one
//! dragged), by the same length or, in percentages, by the same share of their own. Cmd skips
//! snapping and stepping; Shift steps the change by the keyboard increment. Keys during a drag:
//! A every selected path, C stepping, E the shape (also outside a drag), H the annotation colour,
//! I crossings, L the length readout, M absolute or percentages, R the radius, V the bend's side,
//! ↑ ↓ a spiral's winding, ← → the scaled or fixed radius, Q random variation of the other paths'
//! change (each by up to O/P the most variation, S new random amounts); Escape drops the drag.
//! Return opens the tool's options. A drag away from any end selects with a marquee (Shift adds or
//! takes away), so paths to extend together can be picked without changing tools. It always takes
//! what it touches, whatever the Marquee Selection preference the Selection tool follows.

use craft_geom::{PathData, Point, SubPath, Vec2};
use craft_pathops::addons::pathtools::{self as pt, Bend, ExtendMode, Radius, extend_length_to_bent, extend_open_bent};
use serde_json::{Value, json};
use vectorcraft_doc::{NodeId, NodeKind};

use crate::{Action, Cursor, Mods, Overlay, PointerEvent, PointerKind, Tool, ToolContext, ToolKey};

/// The tool's id.
pub const ID: &str = "extendPath";
/// The dialog [`Action::Dialog`] opens for the tool's options.
pub const OPTIONS_DIALOG: &str = "extendPathOptions";
/// The undo step's name.
const LABEL: &str = "Extend Path";
/// How far ahead (px) the hover preview shows an end going on.
const PREVIEW_PX: f64 = 60.0;
/// How far ahead (px) crossings are looked for.
const PROBE_PX: f64 = 4000.0;
/// How near (px) the dragged length snaps to a crossing.
const SNAP_PX: f64 = 8.0;
/// Half the length of an end mark (px).
const TICK_PX: f64 = 6.0;
const GREY: [u8; 3] = [0x80, 0x80, 0x80];
/// The annotation colours H steps through, each with its option value, the first the default.
pub const COLOURS: [(&str, [u8; 3]); 6] = [
    ("red", [0xff, 0x2a, 0x2a]),
    ("blue", [0x3d, 0x8b, 0xff]),
    ("magenta", [0xff, 0x3d, 0xfc]),
    ("green", [0x1f, 0xc2, 0x4a]),
    ("cyan", [0x00, 0xc8, 0xe0]),
    ("black", [0x00, 0x00, 0x00]),
];
/// How an arc or a spiral takes its radius, as the option names it.
pub const RADII: [&str; 3] = ["match", "scale", "fixed"];
/// The range of the scaled radius (%).
pub const SCALE_RANGE: (f64, f64) = (1.0, 10_000.0);
/// The range of the fixed radius (pt).
pub const FIXED_RANGE: (f64, f64) = (0.01, 1_000_000.0);
/// The range of a spiral's winding.
pub const WINDING_RANGE: (f64, f64) = pt::WINDING;
/// The range of the anchor count above which crossings wait for I.
pub const LIMIT_RANGE: (u64, u64) = (1, 100_000_000);
/// The most other ends a drag changes with the one dragged; past it only the dragged path changes.
const MAX_ALSO: usize = 10_000;
/// The status line when more paths are selected than a drag changes together.
const TOO_MANY: &str = "More than 10,000 other paths are selected: only the dragged path changes.";
/// The tool's yes-or-no options, each with its default.
pub const SWITCHES: [(&str, bool); 9] = [
    ("straightFixed", false),
    ("reverse", false),
    ("all", true),
    ("constrain", false),
    ("constrainTotal", true),
    ("percent", false),
    ("showLength", true),
    ("intersections", true),
    ("vary", false),
];
/// The range of the most random variation (%).
pub const VARIATION_RANGE: (f64, f64) = (0.0, 100.0);

/// An end of an open subpath.
#[derive(Clone, Debug, PartialEq)]
struct End {
    id: NodeId,
    subpath: usize,
    start: bool,
    p: Point,
    /// The subpath as it was.
    sp: SubPath,
}

/// A drag: the end, the length it asks for, where it snapped, the crossings it may snap to (each
/// its length along the extension and its place) and the other ends that change with it.
struct Drag {
    end: End,
    length: f64,
    snapped: Option<Point>,
    snaps: Vec<(f64, Point)>,
    also: Vec<(NodeId, usize, bool)>,
    /// The pointer and keys held at the last move, so an option changed during the drag works the
    /// length out again at once.
    at: Option<(Point, Mods)>,
}

pub struct ExtendPathTool {
    mode: ExtendMode,
    /// Index into [`RADII`].
    radius: usize,
    /// The scaled radius (%).
    scale: f64,
    /// The fixed radius (pt).
    fixed: f64,
    winding: f64,
    /// Index into [`COLOURS`].
    colour: usize,
    anchor_limit: u64,
    /// [`SWITCHES`], in its order.
    switches: [bool; 9],
    /// The most the other paths' change varies at random (%), with `vary` on.
    variation: f64,
    /// What the random amounts are drawn from; S draws new ones.
    seed: u64,
    /// A marquee dragged away from any end: (where it started, where it is, Shift held).
    marquee: Option<(Point, Point, bool)>,
    /// I pressed in this drag: crossings are worked out whatever the anchor count.
    forced: bool,
    hover: Option<End>,
    drag: Option<Drag>,
}

impl Default for ExtendPathTool {
    fn default() -> Self {
        Self {
            mode: ExtendMode::Straight,
            radius: 0,
            scale: 50.0,
            fixed: 50.0 * 72.0 / 25.4,
            winding: Bend::default().winding,
            colour: 0,
            anchor_limit: 4000,
            switches: SWITCHES.map(|(_, on)| on),
            variation: 20.0,
            seed: 1,
            marquee: None,
            forced: false,
            hover: None,
            drag: None,
        }
    }
}

/// The end of an open path nearest `p` within the point tolerance, when the path is editable. In
/// isolation mode, only the paths in the isolated object count.
fn end_at(cx: &ToolContext, p: Point) -> Option<End> {
    let tol = cx.point_tol();
    let mut best: Option<(f64, NodeId, usize, bool, Point)> = None;
    cx.doc.walk(|n| {
        let NodeKind::Path { path, guide: false, .. } = &n.kind else { return };
        for (si, sp) in path.subpaths.iter().enumerate().filter(|(_, sp)| !sp.closed && sp.anchors.len() >= 2) {
            for (start, a) in [(true, sp.anchors.first()), (false, sp.anchors.last())] {
                let Some(a) = a else { continue };
                let d = a.p.distance(p);
                if d <= tol && best.is_none_or(|b| d < b.0) && crate::in_isolation(cx.doc, cx.isolation, n.id) {
                    best = Some((d, n.id, si, start, a.p));
                }
            }
        }
    });
    let (_, id, subpath, start, at) = best.filter(|b| cx.doc.is_editable(b.1))?;
    let sp = cx.doc.node(id)?.path_data()?.subpaths.get(subpath)?.clone();
    Some(End { id, subpath, start, p: at, sp })
}

/// The unit direction `sp` runs out of its first (`start`) or last anchor.
fn outward(sp: &SubPath, start: bool) -> Option<Vec2> {
    let n = sp.anchors.len();
    let (a, b) = if start { (sp.anchors.first()?, sp.anchors.get(1)?) } else { (sp.anchors.last()?, sp.anchors.get(n.checked_sub(2)?)?) };
    let toward = if start { a.h_out } else { a.h_in };
    let q = if toward.distance(a.p) > 1e-9 { toward } else { b.p };
    let v = a.p - q;
    let len = v.hypot();
    (len > 1e-12).then(|| v / len)
}

/// The length of `sp` (pt).
fn length_of(sp: &SubPath) -> f64 {
    (0..sp.segment_count()).map(|i| kurbo::ParamCurveArclen::arclen(&sp.segment(i), 1e-6)).sum()
}

impl ExtendPathTool {
    fn on(&self, key: &str) -> bool {
        SWITCHES.iter().position(|(k, _)| *k == key).is_some_and(|i| self.switches[i])
    }

    fn flip(&mut self, key: &str) {
        if let Some(i) = SWITCHES.iter().position(|(k, _)| *k == key) {
            self.switches[i] = !self.switches[i];
        }
    }

    fn bend(&self) -> Bend {
        let radius = match RADII[self.radius] {
            "scale" => Radius::Scale(self.scale / 100.0),
            "fixed" => Radius::Fixed(self.fixed),
            _ => Radius::Match,
        };
        Bend { radius, straight: self.on("straightFixed").then_some(self.fixed), reverse: self.on("reverse"), winding: self.winding }
    }

    fn colour(&self) -> [u8; 3] {
        COLOURS[self.colour].1
    }

    /// The places the extension of `end` crosses paths, each its length along the extension.
    fn crossings(&self, cx: &ToolContext, end: &End) -> Vec<(f64, Point)> {
        let too_many = end.sp.anchors.len() as u64 > self.anchor_limit;
        if !self.on("intersections") || (too_many && !self.forced) {
            return vec![];
        }
        let Some(ext) = extend_open_bent(&end.sp, end.start, cx.tol(PROBE_PX), self.mode, &self.bend()) else { return vec![] };
        let Some(tail) = tail_of(&end.sp, &ext, end.start) else { return vec![] };
        let tail_path = PathData::single(tail.clone());
        // The paths as the drag found them, not as the preview has changed them.
        let doc = cx.interaction_doc.unwrap_or(cx.doc);
        let mut others: Vec<&PathData> = vec![];
        doc.walk(|n| {
            if let NodeKind::Path { path, guide: false, .. } = &n.kind
                && doc.is_visible(n.id)
            {
                others.push(path);
            }
        });
        let Some(places) = pt::crossings_on(&tail_path, &others) else { return vec![] };
        let lens: Vec<f64> = (0..tail.segment_count()).map(|i| kurbo::ParamCurveArclen::arclen(&tail.segment(i), 1e-3)).collect();
        // A stretched last curve (no anchor added) shows whole: the length runs from the old end,
        // so its old length comes off.
        let stretched = ext.anchors.len() <= end.sp.anchors.len();
        let last = if end.start { 0 } else { end.sp.segment_count().saturating_sub(1) };
        let old = if stretched { kurbo::ParamCurveArclen::arclen(&end.sp.segment(last), 1e-3) } else { 0.0 };
        let near = cx.tol(1.0);
        let mut out: Vec<(f64, Point)> = places
            .iter()
            .map(|&(_, seg, t)| {
                let c = tail.segment(seg);
                let along = lens[..seg].iter().sum::<f64>() + kurbo::ParamCurveArclen::arclen(&kurbo::ParamCurve::subsegment(&c, 0.0..t), 1e-3);
                (along - old, kurbo::ParamCurve::eval(&c, t))
            })
            // Where the extension leaves its own path is no crossing.
            .filter(|(along, _)| *along > near)
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    /// The other selected open paths' ends that change with `end`: each path's end nearest it. None
    /// when there are more than [`MAX_ALSO`]: changing only some of them would go unnoticed.
    fn also(&self, cx: &ToolContext, end: &End) -> Option<Vec<(NodeId, usize, bool)>> {
        if !self.on("all") {
            return Some(vec![]);
        }
        let mut out = vec![];
        for &id in &cx.selection.objects {
            if !cx.doc.is_editable(id) {
                continue;
            }
            let Some(NodeKind::Path { path, guide: false, .. }) = cx.doc.node(id).map(|n| &n.kind) else { continue };
            for (si, sp) in path.subpaths.iter().enumerate() {
                if sp.closed || sp.anchors.len() < 2 || (id == end.id && si == end.subpath) {
                    continue;
                }
                let (Some(a), Some(b)) = (sp.anchors.first(), sp.anchors.last()) else { continue };
                if out.len() == MAX_ALSO {
                    return None;
                }
                out.push((id, si, a.p.distance(end.p) <= b.p.distance(end.p)));
            }
        }
        Some(out)
    }

    /// The length a drag to `p` asks for: back over the end none; else snapped to a crossing and
    /// stepped as the options say, unless Cmd is held; with Shift in steps of the keyboard increment.
    fn length_at(&self, cx: &ToolContext, drag: &Drag, p: Point, mods: Mods) -> (f64, Option<Point>) {
        let end = &drag.end;
        if p.distance(end.p) <= cx.point_tol() {
            return (0.0, None);
        }
        let len = extend_length_to_bent(&end.sp, end.start, p, self.mode, &self.bend()).unwrap_or(0.0);
        let inc = cx.keyboard_increment;
        if mods.cmd {
            return (len, None);
        }
        if let Some(&(along, at)) =
            drag.snaps.iter().filter(|(a, _)| (a - len).abs() <= cx.tol(SNAP_PX)).min_by(|a, b| (a.0 - len).abs().total_cmp(&(b.0 - len).abs()))
        {
            return (along, Some(at));
        }
        if mods.shift && inc > 0.0 && inc.is_finite() {
            return ((len / inc).round() * inc, None);
        }
        if self.on("constrain") {
            let own = length_of(&end.sp);
            let step = if self.on("percent") { own * 0.05 } else { inc };
            if step > 0.0 && step.is_finite() {
                let stepped = if self.on("constrainTotal") { ((own + len) / step).round() * step - own } else { (len / step).round() * step };
                // Shortened at most to just over what Extend Path leaves (more is refused).
                return (pt::shortening_floor(stepped, own), None);
            }
        }
        (len, None)
    }

    fn radius_json(&self) -> Value {
        match RADII[self.radius] {
            "scale" => json!({ "scale": self.scale / 100.0 }),
            "fixed" => json!({ "fixed": self.fixed }),
            _ => json!("match"),
        }
    }

    fn params(&self, drag: &Drag) -> Value {
        let end = &drag.end;
        let mut p = json!({
            "id": end.id.0,
            "subpath": end.subpath,
            "end": if end.start { "start" } else { "end" },
            "length": drag.length,
            "mode": self.mode.id(),
        });
        if matches!(self.mode, ExtendMode::Arc | ExtendMode::Spiral) {
            p["radius"] = self.radius_json();
            p["reverse"] = json!(self.on("reverse"));
            if self.on("straightFixed") {
                p["straightRadius"] = json!(self.fixed);
            }
            if self.mode == ExtendMode::Spiral {
                p["winding"] = json!(self.winding);
            }
        }
        // The switch as it is now: `tool.setOption` may have turned it off during the drag.
        if self.on("all") && !drag.also.is_empty() {
            let vary = self.on("vary").then_some(self.variation / 100.0);
            p["also"] = drag
                .also
                .iter()
                .enumerate()
                .map(|(i, (id, si, start))| {
                    let mut e = json!({"id": id.0, "subpath": si, "end": if *start { "start" } else { "end" }});
                    if let Some(v) = vary {
                        e["factor"] = json!(1.0 + v * (2.0 * random(self.seed, i) - 1.0));
                    }
                    e
                })
                .collect();
            p["share"] = json!(self.on("percent"));
        }
        p
    }

    /// The marks across both ends of the path `end` is on.
    fn ticks(&self, cx: &ToolContext, end: &End) -> Vec<Overlay> {
        let half = cx.tol(TICK_PX);
        [true, false]
            .into_iter()
            .filter_map(|start| {
                let a = if start { end.sp.anchors.first() } else { end.sp.anchors.last() }?.p;
                let d = outward(&end.sp, start)?;
                let n = Vec2::new(-d.y, d.x) * half;
                Some(Overlay::Line { a: a - n, b: a + n, color: self.colour(), dashed: false })
            })
            .collect()
    }

    /// Work out the drag again after an option changed during it.
    fn redo(&mut self, cx: &ToolContext) {
        if let Some(mut d) = self.drag.take() {
            d.snaps = self.crossings(cx, &d.end);
            // The length and its snap follow the options now in force (stepping, crossings).
            if let Some((p, mods)) = d.at {
                (d.length, d.snapped) = self.length_at(cx, &d, p, mods);
            }
            self.drag = Some(d);
        }
    }
}

/// The part of `ext` (the extension of `sp` at its `start` or end) past the old end.
fn tail_of(sp: &SubPath, ext: &SubPath, start: bool) -> Option<SubPath> {
    let (k, n) = (sp.anchors.len(), ext.anchors.len());
    // From the old end on; a stretched last curve (no anchor added) shows whole.
    let from = if n > k { k - 1 } else { n.saturating_sub(2) };
    let tail = if start { ext.anchors.get_range(..n - from)? } else { ext.anchors.get_range(from..)? };
    let mut out = SubPath::new(tail, false);
    if start {
        out.reverse();
    }
    (out.anchors.len() >= 2).then_some(out)
}

/// A random number in 0..1 for the `i`th other end, from `seed` (SplitMix64: the same seed and
/// end give the same amount, so the preview and the result agree).
fn random(seed: u64, i: usize) -> f64 {
    let mut z = seed.wrapping_add((i as u64).wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

fn next<T: Copy + PartialEq>(all: &[T], now: T) -> T {
    let i = all.iter().position(|x| *x == now).unwrap_or(0);
    all[(i + 1) % all.len()]
}

impl Tool for ExtendPathTool {
    fn id(&self) -> &'static str {
        ID
    }

    fn busy(&self) -> bool {
        self.drag.is_some() || self.marquee.is_some()
    }

    fn pointer(&mut self, cx: &ToolContext, ev: &PointerEvent) -> Vec<Action> {
        match ev.kind {
            PointerKind::Move => {
                self.hover = end_at(cx, ev.pos);
                vec![]
            }
            PointerKind::Down => {
                let Some(end) = end_at(cx, ev.pos) else {
                    self.marquee = Some((ev.pos, ev.pos, ev.mods.shift));
                    return vec![];
                };
                self.hover = None;
                self.forced = false;
                let snaps = self.crossings(cx, &end);
                let also = self.also(cx, &end);
                let mut acts = vec![Action::Begin(LABEL.into())];
                if also.is_none() {
                    acts.push(Action::Status(TOO_MANY.into()));
                }
                self.drag = Some(Drag { end, length: 0.0, snapped: None, snaps, also: also.unwrap_or_default(), at: None });
                acts
            }
            PointerKind::Drag | PointerKind::Up if self.marquee.is_some() => {
                let Some((start, _, toggle)) = self.marquee.take() else { return vec![] };
                if ev.kind == PointerKind::Drag {
                    self.marquee = Some((start, ev.pos, toggle));
                    return vec![];
                }
                let r = craft_geom::Rect::from_points(start, ev.pos);
                // A click away from any end drops the selection, even on artwork: unlike the
                // Selection tool's, it does not select what it lands on.
                if r.width() < cx.tol(3.0) && r.height() < cx.tol(3.0) {
                    return if toggle { vec![] } else { vec![Action::Exec("select.none".into(), json!({}))] };
                }
                let ids = vectorcraft_doc::hit::marquee_in_view(cx.doc, r, cx.isolation, false, cx.outline, !cx.guides);
                vec![Action::Exec(if toggle { "select.toggle" } else { "select.set" }.into(), json!({ "ids": crate::json_ids(&ids) }))]
            }
            PointerKind::Drag | PointerKind::Up => {
                let Some(mut drag) = self.drag.take() else { return vec![] };
                let (length, snapped) = self.length_at(cx, &drag, ev.pos, ev.mods);
                drag.length = length;
                drag.snapped = snapped;
                drag.at = Some((ev.pos, ev.mods));
                let preview = Action::Preview("addon.pathtools.extend".into(), self.params(&drag));
                if ev.kind == PointerKind::Drag {
                    self.drag = Some(drag);
                    return vec![preview];
                }
                // Back where it started: nothing to keep.
                if length == 0.0 { vec![Action::Cancel] } else { vec![preview, Action::Commit] }
            }
            PointerKind::DoubleClick | PointerKind::TripleClick => vec![],
        }
    }

    fn key(&mut self, cx: &ToolContext, key: ToolKey, _mods: Mods) -> Vec<Action> {
        let dragging = self.drag.is_some();
        // A turned on over more paths than a drag changes together: said as on pointer down.
        let mut too_many = false;
        if key == ToolKey::Escape && self.marquee.take().is_some() {
            return vec![];
        }
        match key {
            ToolKey::Escape if dragging => {
                self.drag = None;
                return vec![Action::Cancel];
            }
            ToolKey::Enter if !dragging => return vec![Action::Dialog(OPTIONS_DIALOG.into(), json!({}))],
            ToolKey::Letter('e') => self.mode = next(&ExtendMode::ALL, self.mode),
            ToolKey::Letter('a') if dragging => {
                self.flip("all");
                let also = self.drag.as_ref().and_then(|d| self.also(cx, &d.end));
                too_many = also.is_none();
                if let Some(d) = self.drag.as_mut() {
                    d.also = also.unwrap_or_default();
                }
            }
            ToolKey::Letter('c') if dragging => self.flip("constrain"),
            ToolKey::Letter('h') if dragging => self.colour = (self.colour + 1) % COLOURS.len(),
            ToolKey::Letter('i') if dragging => {
                if self.forced || !self.on("intersections") {
                    self.flip("intersections");
                }
                self.forced = true;
            }
            ToolKey::Letter('l') if dragging => self.flip("showLength"),
            ToolKey::Letter('m') if dragging => self.flip("percent"),
            ToolKey::Letter('r') if dragging => self.radius = (self.radius + 1) % RADII.len(),
            ToolKey::Letter('v') if dragging => self.flip("reverse"),
            ToolKey::Letter('q') if dragging => self.flip("vary"),
            ToolKey::Letter('o' | 'p') if dragging => {
                let d = if key == ToolKey::Letter('p') { 5.0 } else { -5.0 };
                self.variation = (self.variation + d).clamp(VARIATION_RANGE.0, VARIATION_RANGE.1);
            }
            ToolKey::Letter('s') if dragging => self.seed = self.seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407),
            ToolKey::Up | ToolKey::Down if dragging => {
                let d = if key == ToolKey::Up { 0.05 } else { -0.05 };
                self.winding = (self.winding + d).clamp(pt::WINDING.0, pt::WINDING.1);
            }
            ToolKey::Left | ToolKey::Right if dragging => {
                let f = if key == ToolKey::Right { 1.1 } else { 1.0 / 1.1 };
                match RADII[self.radius] {
                    "scale" => self.scale = (self.scale * f).clamp(SCALE_RANGE.0, SCALE_RANGE.1),
                    _ => self.fixed = (self.fixed * f).clamp(FIXED_RANGE.0, FIXED_RANGE.1),
                }
            }
            _ => return vec![],
        }
        // A change of shape or bend moves the crossings, and the preview shows it at once, at the length
        // dragged so far.
        let mut acts = vec![];
        if dragging {
            self.redo(cx);
            // Once the pointer has moved, at any length (back to none shows the path as it was).
            if let Some(d) = self.drag.as_ref().filter(|d| d.at.is_some()) {
                acts.push(Action::Preview("addon.pathtools.extend".into(), self.params(d)));
            }
        }
        if too_many {
            acts.push(Action::Status(TOO_MANY.into()));
        }
        acts
    }

    fn claims_key(&self, _cx: &ToolContext, key: ToolKey) -> bool {
        let dragging = self.drag.is_some();
        match key {
            // Outside a drag a plain letter is the shortcuts' (E chooses its tool): the shape is the options'.
            ToolKey::Enter => !dragging,
            ToolKey::Escape => dragging || self.marquee.is_some(),
            ToolKey::Up | ToolKey::Down | ToolKey::Left | ToolKey::Right => dragging,
            // E cycles the shape with or without a drag (#10804).
            ToolKey::Letter('e') => true,
            ToolKey::Letter('a' | 'c' | 'h' | 'i' | 'l' | 'm' | 'o' | 'p' | 'q' | 'r' | 's' | 'v') => dragging,
            _ => false,
        }
    }

    fn hover_ended(&mut self, _cx: &ToolContext) {
        self.hover = None;
    }

    fn overlays(&self, cx: &ToolContext) -> Vec<Overlay> {
        if let Some((start, cur, _)) = self.marquee {
            // A plain marquee, as Direct Selection's: the Selection tool's carries a hint about E, which this tool
            // leaves to the shortcuts (E chooses the Free Transform tool).
            return vec![Overlay::Marquee(craft_geom::Rect::from_points(start, cur))];
        }
        if let Some(drag) = &self.drag {
            let end = &drag.end;
            let mut out = self.ticks(cx, end);
            if let Some(at) = drag.snapped {
                out.push(Overlay::CurvePoint { p: at, color: self.colour(), filled: false, size: 9.0 });
            }
            if self.on("showLength") {
                let own = length_of(&end.sp);
                let total = own + drag.length;
                // The shape first, so E shows what it chose even where every shape runs straight.
                let length = if self.on("percent") && own > 0.0 {
                    format!("Length: {:.1}%\nChange: {:+.1}%", total / own * 100.0, drag.length / own * 100.0)
                } else {
                    format!("Length: {}\nChange: {}", cx.len(total), cx.len(drag.length))
                };
                let text = format!("{}\n{length}", shape_name(self.mode));
                out.push(Overlay::Measure { p: end.p + Vec2::new(cx.tol(12.0), cx.tol(12.0)), text });
            }
            return out;
        }
        let Some(end) = &self.hover else { return vec![] };
        let mut out = self.ticks(cx, end);
        // How the end would go on.
        if let Some(ext) = extend_open_bent(&end.sp, end.start, cx.tol(PREVIEW_PX), self.mode, &self.bend())
            && let Some(tail) = tail_of(&end.sp, &ext, end.start)
        {
            let mut bp = craft_geom::BezPath::new();
            tail.to_bezpath_into(&mut bp);
            out.push(Overlay::Path { path: bp, color: GREY, width: 1.0, dashed: true });
        }
        out
    }

    fn cursor(&self, _cx: &ToolContext, _p: Point, _mods: Mods) -> Cursor {
        Cursor::ExtendPath
    }

    fn options(&self) -> Value {
        let mut o = json!({
            "mode": self.mode.id(),
            "radius": RADII[self.radius],
            "scale": self.scale,
            "fixedRadius": self.fixed,
            "winding": self.winding,
            "color": COLOURS[self.colour].0,
            "anchorLimit": self.anchor_limit,
            "variation": self.variation,
        });
        for (i, (k, _)) in SWITCHES.iter().enumerate() {
            o[*k] = json!(self.switches[i]);
        }
        o
    }

    fn set_option(&mut self, key: &str, v: &Value) {
        if self.check_option(key, v).is_err() {
            return;
        }
        match key {
            "mode" => {
                if let Some(m) = v.as_str().and_then(ExtendMode::parse) {
                    self.mode = m;
                }
            }
            "radius" => self.radius = RADII.iter().position(|r| Some(*r) == v.as_str()).unwrap_or(0),
            "scale" => self.scale = v.as_f64().unwrap_or(self.scale),
            "fixedRadius" => self.fixed = v.as_f64().unwrap_or(self.fixed),
            "winding" => self.winding = v.as_f64().unwrap_or(self.winding),
            "color" => self.colour = COLOURS.iter().position(|(c, _)| Some(*c) == v.as_str()).unwrap_or(0),
            "anchorLimit" => self.anchor_limit = v.as_f64().map_or(self.anchor_limit, |x| x.round() as u64),
            "variation" => self.variation = v.as_f64().unwrap_or(self.variation),
            _ => {
                if let (Some(i), Some(on)) = (SWITCHES.iter().position(|(k, _)| *k == key), v.as_bool()) {
                    self.switches[i] = on;
                }
            }
        }
    }

    fn check_option(&self, key: &str, v: &Value) -> Result<(), String> {
        use crate::option_check as c;
        match key {
            "mode" => {
                let ids: Vec<&str> = ExtendMode::ALL.iter().map(|m| m.id()).collect();
                c::one_of(key, v, &ids)
            }
            "radius" => c::one_of(key, v, &RADII),
            "scale" => c::number(key, v, SCALE_RANGE.0, SCALE_RANGE.1),
            "fixedRadius" => c::number(key, v, FIXED_RANGE.0, FIXED_RANGE.1),
            "winding" => c::number(key, v, pt::WINDING.0, pt::WINDING.1),
            "variation" => c::number(key, v, VARIATION_RANGE.0, VARIATION_RANGE.1),
            "color" => {
                let ids: Vec<&str> = COLOURS.iter().map(|(id, _)| *id).collect();
                c::one_of(key, v, &ids)
            }
            // A dialog's number comes back as 4000.0.
            "anchorLimit" if v.as_f64().is_some_and(|x| x.fract() == 0.0) => c::number(key, v, LIMIT_RANGE.0 as f64, LIMIT_RANGE.1 as f64),
            "anchorLimit" => Err(format!("`{key}` must be a whole number")),
            _ if SWITCHES.iter().any(|(k, _)| *k == key) => c::boolean(key, v),
            _ => Err(c::unknown(key)),
        }
    }
}

/// The shape's name, as the tool's options name it.
fn shape_name(mode: ExtendMode) -> &'static str {
    match mode {
        ExtendMode::Straight => "Straight",
        ExtendMode::Bezier => "Stretch Curve",
        ExtendMode::Arc => "Arc",
        ExtendMode::Spiral => "Spiral",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::*;
    use craft_geom::PathData;
    use vectorcraft_doc::{Appearance, Document, Node, Selection};

    /// A document with an open line from (100, 100) to (200, 100).
    fn doc_with_line() -> (Document, NodeId) {
        let mut d = Document::new(500.0, 500.0);
        let l = d.layers[0].id;
        let id = d.alloc_id();
        let sp = SubPath::polyline(&[Point::new(100.0, 100.0), Point::new(200.0, 100.0)], false);
        d.insert(Some(l), 0, Node::path(id, PathData::single(sp), Appearance::default_art())).unwrap();
        (d, id)
    }

    fn ev(kind: PointerKind, x: f64, y: f64) -> PointerEvent {
        PointerEvent::new(kind, x, y)
    }

    #[test]
    fn dragging_an_end_previews_the_extension_and_commits() {
        let (d, id) = doc_with_line();
        let (sel, p) = (Selection::default(), paint());
        let cx = cx(&d, &sel, &p);
        let mut t = ExtendPathTool::default();
        // Hovering the end shows it and how it would go on.
        assert!(t.pointer(&cx, &ev(PointerKind::Move, 201.0, 101.0)).is_empty());
        let ov = t.overlays(&cx);
        assert!(
            matches!(ov.as_slice(), [Overlay::Line { .. }, Overlay::Line { .. }, Overlay::Path { dashed: true, .. }]),
            "marks across both ends, then the way on: {ov:?}"
        );
        assert_eq!(t.pointer(&cx, &ev(PointerKind::Down, 201.0, 101.0)), vec![Action::Begin(LABEL.into())]);
        let drag = t.pointer(&cx, &ev(PointerKind::Drag, 240.0, 105.0));
        let Some(Action::Preview(cmd, params)) = drag.first() else { panic!("{drag:?}") };
        assert_eq!(cmd, "addon.pathtools.extend");
        assert_eq!((params["id"].clone(), params["end"].clone(), params["mode"].clone()), (json!(id.0), json!("end"), json!("straight")));
        assert!((params["length"].as_f64().unwrap() - 40.0).abs() < 1e-6);
        assert!(t.overlays(&cx).iter().any(|o| matches!(o, Overlay::Measure { text, .. } if text.contains("Length: 140"))));
        assert!(
            t.overlays(&cx).iter().any(|o| matches!(o, Overlay::Measure { text, .. } if text.starts_with("Straight\n"))),
            "the label names the shape"
        );
        let up = t.pointer(&cx, &ev(PointerKind::Up, 160.0, 100.0));
        assert!(matches!(up.as_slice(), [Action::Preview(_, p), Action::Commit] if (p["length"].as_f64().unwrap() + 40.0).abs() < 1e-6), "{up:?}");
        // The start end too, and Shift steps the length.
        t.pointer(&cx, &ev(PointerKind::Down, 100.0, 100.0));
        let mut shifted = ev(PointerKind::Drag, 87.4, 100.0);
        shifted.mods.shift = true;
        let drag = t.pointer(&cx, &shifted);
        let Some(Action::Preview(_, params)) = drag.first() else { panic!("{drag:?}") };
        assert_eq!((params["end"].clone(), params["length"].clone()), (json!("start"), json!(13.0)));
        // Back on the end: nothing to keep.
        assert_eq!(t.pointer(&cx, &ev(PointerKind::Up, 100.0, 100.0)), vec![Action::Cancel]);
    }

    #[test]
    fn away_from_ends_nothing_happens_and_e_cycles_the_mode_while_dragging() {
        let (d, _) = doc_with_line();
        let (sel, p) = (Selection::default(), paint());
        let cx = cx(&d, &sel, &p);
        let mut t = ExtendPathTool::default();
        assert!(t.pointer(&cx, &ev(PointerKind::Down, 150.0, 100.0)).is_empty(), "the middle of the path");
        // A click away from the ends drops the selection, as the Selection tool's does.
        let click = t.pointer(&cx, &ev(PointerKind::Up, 150.0, 100.0));
        assert!(matches!(click.as_slice(), [Action::Exec(c, _)] if c == "select.none"), "{click:?}");
        assert!(t.overlays(&cx).is_empty());
        // E is the tool's with or without a drag (#10804).
        assert!(t.claims_key(&cx, ToolKey::Letter('e')));
        t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        t.pointer(&cx, &ev(PointerKind::Drag, 210.0, 100.0));
        assert!(t.claims_key(&cx, ToolKey::Letter('e')));
        for want in ["bezier", "arc", "spiral", "straight"] {
            let shown = t.key(&cx, ToolKey::Letter('e'), Mods::default());
            assert_eq!(t.options()["mode"], json!(want));
            // The preview follows the new shape at once, not at the next move.
            assert!(matches!(shown.as_slice(), [Action::Preview(_, p)] if p["mode"] == json!(want)), "{shown:?}");
        }
        t.key(&cx, ToolKey::Escape, Mods::default());
        t.set_option("mode", &json!("arc"));
        t.set_option("mode", &json!("helix"));
        assert_eq!(t.options()["mode"], json!("arc"));
        assert_eq!(t.cursor(&cx, Point::ZERO, Mods::default()), Cursor::ExtendPath);
        // A closed path has no ends.
        let (d, _) = doc_with_rect();
        let cx = crate::testutil::cx(&d, &sel, &p);
        assert!(t.pointer(&cx, &ev(PointerKind::Down, 100.0, 100.0)).is_empty());
    }

    /// The line of `doc_with_line` and an upright crossing where it would go on, at x = 260.
    fn doc_with_line_and_upright() -> (Document, NodeId, NodeId) {
        let (mut d, id) = doc_with_line();
        let l = d.layers[0].id;
        let up = d.alloc_id();
        let sp = SubPath::polyline(&[Point::new(260.0, 50.0), Point::new(260.0, 150.0)], false);
        d.insert(Some(l), 1, Node::path(up, PathData::single(sp), Appearance::default_art())).unwrap();
        (d, id, up)
    }

    fn length_of_preview(a: &[Action]) -> f64 {
        let Some(Action::Preview(_, p)) = a.first() else { panic!("{a:?}") };
        p["length"].as_f64().unwrap()
    }

    #[test]
    fn a_drag_snaps_to_a_crossing_unless_cmd_is_held() {
        let (d, _, _) = doc_with_line_and_upright();
        let (sel, p) = (Selection::default(), paint());
        let cx = cx(&d, &sel, &p);
        let mut t = ExtendPathTool::default();
        t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        let near = t.pointer(&cx, &ev(PointerKind::Drag, 256.0, 100.0));
        assert!((length_of_preview(&near) - 60.0).abs() < 1e-3, "snapped onto the upright");
        assert!(t.overlays(&cx).iter().any(|o| matches!(o, Overlay::CurvePoint { .. })), "a circle marks the snap");
        let mut free = ev(PointerKind::Drag, 256.0, 100.0);
        free.mods.cmd = true;
        assert!((length_of_preview(&t.pointer(&cx, &free)) - 56.0).abs() < 1e-3, "Cmd: no snap");
        // Off, nothing to snap to.
        t.key(&cx, ToolKey::Escape, Mods::default());
        t.set_option("intersections", &json!(false));
        t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        assert!((length_of_preview(&t.pointer(&cx, &ev(PointerKind::Drag, 256.0, 100.0))) - 56.0).abs() < 1e-3);
    }

    #[test]
    fn the_other_selected_open_paths_change_with_the_one_dragged() {
        let (d, id, up) = doc_with_line_and_upright();
        let sel = Selection { objects: vec![id, up], ..Selection::default() };
        let p = paint();
        let cx = cx(&d, &sel, &p);
        let mut t = ExtendPathTool::default();
        t.set_option("intersections", &json!(false));
        t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        let drag = t.pointer(&cx, &ev(PointerKind::Drag, 230.0, 100.0));
        let Some(Action::Preview(_, params)) = drag.first() else { panic!("{drag:?}") };
        // The upright's nearer end to (200, 100) is its start, (260, 50)… and its end (260, 150) is
        // as near: either way one end of it, by the same length.
        assert_eq!(params["also"].as_array().map(Vec::len), Some(1), "{params}");
        assert_eq!(params["also"][0]["id"], json!(up.0));
        assert_eq!(params["share"], json!(false));
        // A toggles it for this and later drags.
        t.key(&cx, ToolKey::Letter('a'), Mods::default());
        let drag = t.pointer(&cx, &ev(PointerKind::Drag, 230.0, 100.0));
        let Some(Action::Preview(_, params)) = drag.first() else { panic!("{drag:?}") };
        assert!(params.get("also").is_none());
        assert_eq!(t.options()["all"], json!(false));
    }

    /// Review: `all` turned off through the option setter during a drag leaves the others alone too.
    #[test]
    fn all_turned_off_by_the_setter_during_a_drag_changes_only_the_dragged_path() {
        let (d, id, up) = doc_with_line_and_upright();
        let sel = Selection { objects: vec![id, up], ..Selection::default() };
        let p = paint();
        let cx = cx(&d, &sel, &p);
        let mut t = ExtendPathTool::default();
        t.set_option("intersections", &json!(false));
        t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        t.set_option("all", &json!(false));
        let up_ev = t.pointer(&cx, &ev(PointerKind::Up, 230.0, 100.0));
        let Some(Action::Preview(_, params)) = up_ev.first() else { panic!("{up_ev:?}") };
        assert!(params.get("also").is_none(), "{params}");
    }

    /// Past the limit, a drag changes only the dragged path and says why, rather than some of the others.
    #[test]
    fn too_many_other_paths_change_none_of_them_and_say_so() {
        let (mut d, id) = doc_with_line();
        let l = d.layers[0].id;
        let mut objects = vec![id];
        for i in 0..=MAX_ALSO {
            let o = d.alloc_id();
            let y = 200.0 + (i % 100) as f64;
            let sp = SubPath::polyline(&[Point::new(10.0, y), Point::new(20.0, y)], false);
            d.insert(Some(l), 0, Node::path(o, PathData::single(sp), Appearance::default_art())).unwrap();
            objects.push(o);
        }
        let sel = Selection { objects, ..Selection::default() };
        let p = paint();
        let cx = cx(&d, &sel, &p);
        let mut t = ExtendPathTool::default();
        t.set_option("intersections", &json!(false));
        let down = t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        assert_eq!(down, vec![Action::Begin(LABEL.into()), Action::Status(TOO_MANY.into())]);
        let drag = t.pointer(&cx, &ev(PointerKind::Drag, 230.0, 100.0));
        let Some(Action::Preview(_, params)) = drag.first() else { panic!("{drag:?}") };
        assert!(params.get("also").is_none(), "none of the others: {:?}", params.get("also").map(|a| a.as_array().map(Vec::len)));
        assert_eq!(params["id"], json!(id.0));
        // A off and on again during the drag says so again.
        t.key(&cx, ToolKey::Letter('a'), Mods::default());
        let on = t.key(&cx, ToolKey::Letter('a'), Mods::default());
        assert!(matches!(on.as_slice(), [Action::Preview(_, p), Action::Status(m)] if p.get("also").is_none() && m == TOO_MANY), "{on:?}");
    }

    /// With Q on, each other path's change varies at random within the most variation, the same in
    /// the preview and on release; S draws new amounts, and with 0 % they don't vary.
    #[test]
    fn random_variation_scales_each_other_paths_change() {
        let (d, id, up) = doc_with_line_and_upright();
        let sel = Selection { objects: vec![id, up], ..Selection::default() };
        let p = paint();
        let cx = cx(&d, &sel, &p);
        let mut t = ExtendPathTool::default();
        t.set_option("intersections", &json!(false));
        t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        let factor = |a: &[Action]| match a.first() {
            Some(Action::Preview(_, p)) => p["also"][0].get("factor").and_then(Value::as_f64),
            _ => panic!("{a:?}"),
        };
        assert_eq!(factor(&t.pointer(&cx, &ev(PointerKind::Drag, 230.0, 100.0))), None, "off by default");
        let first = factor(&t.key(&cx, ToolKey::Letter('q'), Mods::default())).unwrap();
        assert!((0.8..=1.2).contains(&first) && first != 1.0, "within the default 20 %: {first}");
        assert_eq!(factor(&t.pointer(&cx, &ev(PointerKind::Drag, 231.0, 100.0))), Some(first), "steady while dragging");
        let drawn = factor(&t.key(&cx, ToolKey::Letter('s'), Mods::default())).unwrap();
        assert_ne!(drawn, first, "S draws new amounts");
        for _ in 0..4 {
            t.key(&cx, ToolKey::Letter('o'), Mods::default());
        }
        assert_eq!(factor(&t.pointer(&cx, &ev(PointerKind::Drag, 232.0, 100.0))), Some(1.0), "0 %: no variation");
        assert_eq!(t.options()["variation"], json!(0.0));
    }

    /// A drag away from any end draws a marquee and selects what it touches; Shift adds.
    #[test]
    fn a_drag_away_from_the_ends_selects_with_a_marquee() {
        let (d, id, _) = doc_with_line_and_upright();
        let (sel, p) = (Selection::default(), paint());
        let cx = cx(&d, &sel, &p);
        let mut t = ExtendPathTool::default();
        t.pointer(&cx, &ev(PointerKind::Down, 50.0, 50.0));
        t.pointer(&cx, &ev(PointerKind::Drag, 150.0, 150.0));
        // A plain marquee: the Selection tool's would offer E, which here chooses another tool.
        assert!(t.busy() && matches!(t.overlays(&cx).as_slice(), [Overlay::Marquee(_)]));
        let done = t.pointer(&cx, &ev(PointerKind::Up, 150.0, 150.0));
        let [Action::Exec(c, params)] = done.as_slice() else { panic!("{done:?}") };
        assert_eq!((c.as_str(), params["ids"].clone()), ("select.set", json!([id.0])), "the line, not the upright");
        assert!(!t.busy());
        // Escape drops a marquee without selecting.
        t.pointer(&cx, &ev(PointerKind::Down, 50.0, 50.0));
        t.pointer(&cx, &ev(PointerKind::Drag, 300.0, 300.0));
        assert!(t.claims_key(&cx, ToolKey::Escape));
        t.key(&cx, ToolKey::Escape, Mods::default());
        assert!(!t.busy() && t.overlays(&cx).is_empty());
    }

    #[test]
    fn stepping_percentages_and_the_options() {
        let (d, _) = doc_with_line();
        let (sel, p) = (Selection::default(), paint());
        let cx = cx(&d, &sel, &p);
        let mut t = ExtendPathTool::default();
        t.set_option("constrain", &json!(true));
        t.set_option("percent", &json!(true));
        t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        // The line is 100 long: in percentages the length steps by 5.
        assert!((length_of_preview(&t.pointer(&cx, &ev(PointerKind::Drag, 223.0, 100.0))) - 25.0).abs() < 1e-6);
        assert!(t.overlays(&cx).iter().any(|o| matches!(o, Overlay::Measure { text, .. } if text.contains("125.0%"))));
        t.key(&cx, ToolKey::Letter('l'), Mods::default());
        assert!(!t.overlays(&cx).iter().any(|o| matches!(o, Overlay::Measure { .. })), "L hides the length");
        t.key(&cx, ToolKey::Escape, Mods::default());
        assert!(t.check_option("scale", &json!(0)).is_err() && t.check_option("radius", &json!("huge")).is_err());
        t.set_option("mode", &json!("spiral"));
        t.set_option("radius", &json!("fixed"));
        t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        let drag = t.pointer(&cx, &ev(PointerKind::Drag, 240.0, 100.0));
        let Some(Action::Preview(_, params)) = drag.first() else { panic!("{drag:?}") };
        assert!(params["radius"]["fixed"].is_number() && params["winding"].is_number(), "{params}");
        assert_eq!(t.key(&cx, ToolKey::Enter, Mods::default()), vec![], "Return during a drag does nothing");
        t.key(&cx, ToolKey::Escape, Mods::default());
        assert_eq!(t.key(&cx, ToolKey::Enter, Mods::default()), vec![Action::Dialog(OPTIONS_DIALOG.into(), json!({}))]);
        assert!(!t.claims_key(&cx, ToolKey::Letter('a')), "outside a drag A is the shortcuts'");
    }

    /// Review: in Stretch Curve mode (no anchor added) a crossing's length runs from the old end,
    /// so a drag near the upright snaps to it.
    #[test]
    fn a_stretched_curve_snaps_at_the_crossing_length() {
        let (d, _, _) = doc_with_line_and_upright();
        let (sel, p) = (Selection::default(), paint());
        let cx = cx(&d, &sel, &p);
        let mut t = ExtendPathTool::default();
        t.set_option("mode", &json!("bezier"));
        t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        let near = t.pointer(&cx, &ev(PointerKind::Drag, 257.0, 100.0));
        assert!((length_of_preview(&near) - 60.0).abs() < 1e-3, "snapped onto the upright: {near:?}");
    }

    /// Review: the crossings are read from the paths as the drag found them, not as a preview has
    /// changed them, so H (which works the drag out again) changes no snapping.
    #[test]
    fn crossings_come_from_the_paths_as_the_drag_began() {
        // The upright stops short of the line, and a preview has carried it across.
        let upright_to = |y: f64| {
            let (mut d, _) = doc_with_line();
            let l = d.layers[0].id;
            let up = d.alloc_id();
            let sp = SubPath::polyline(&[Point::new(260.0, 50.0), Point::new(260.0, y)], false);
            d.insert(Some(l), 1, Node::path(up, PathData::single(sp), Appearance::default_art())).unwrap();
            d
        };
        let (d, shown) = (upright_to(90.0), upright_to(130.0));
        let (sel, p) = (Selection::default(), paint());
        let mut t = ExtendPathTool::default();
        t.pointer(&cx(&d, &sel, &p), &ev(PointerKind::Down, 200.0, 100.0));
        let mut during = cx(&shown, &sel, &p);
        during.interaction_doc = Some(&d);
        t.key(&during, ToolKey::Letter('h'), Mods::default());
        let at = t.pointer(&during, &ev(PointerKind::Drag, 256.0, 100.0));
        assert!((length_of_preview(&at) - 56.0).abs() < 1e-3, "no crossing to snap to: {at:?}");
    }

    /// Review: stepped shortening stops just over what Extend Path leaves, so the preview is one
    /// the command takes.
    #[test]
    fn stepped_shortening_stays_within_what_the_command_takes() {
        let (d, _) = doc_with_line();
        let (sel, p) = (Selection::default(), paint());
        let cx = cx(&d, &sel, &p);
        let mut t = ExtendPathTool::default();
        t.set_option("intersections", &json!(false));
        t.set_option("constrain", &json!(true));
        t.set_option("percent", &json!(true));
        t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        let len = length_of_preview(&t.pointer(&cx, &ev(PointerKind::Drag, 102.0, 100.0)));
        let sp = SubPath::polyline(&[Point::new(100.0, 100.0), Point::new(200.0, 100.0)], false);
        assert!(pt::extend_open_bent(&sp, false, len, ExtendMode::Straight, &Bend::default()).is_some(), "{len}");
    }

    /// Review: an option changed during a drag (C, stepping) works the length out again at once.
    #[test]
    fn a_stepping_change_during_a_drag_shows_at_once() {
        let (d, _) = doc_with_line();
        let (sel, p) = (Selection::default(), paint());
        let cx = cx(&d, &sel, &p);
        let mut t = ExtendPathTool::default();
        t.set_option("intersections", &json!(false));
        t.set_option("percent", &json!(true));
        t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        assert!((length_of_preview(&t.pointer(&cx, &ev(PointerKind::Drag, 223.0, 100.0))) - 23.0).abs() < 1e-3);
        let stepped = t.key(&cx, ToolKey::Letter('c'), Mods::default());
        assert!((length_of_preview(&stepped) - 25.0).abs() < 1e-3, "{stepped:?}");
    }

    /// Review: when an option change brings the length back to none, the preview shows that at once.
    #[test]
    fn a_change_back_to_no_length_previews_at_once() {
        let (d, _) = doc_with_line();
        let (sel, p) = (Selection::default(), paint());
        // Zoomed in, so a 2 pt drag is past the end's own tolerance.
        let mut cx = cx(&d, &sel, &p);
        cx.zoom = 4.0;
        let mut t = ExtendPathTool::default();
        t.set_option("intersections", &json!(false));
        t.set_option("percent", &json!(true));
        t.pointer(&cx, &ev(PointerKind::Down, 200.0, 100.0));
        let first = t.pointer(&cx, &ev(PointerKind::Drag, 202.0, 100.0));
        assert!((length_of_preview(&first) - 2.0).abs() < 1e-9, "{first:?}");
        // Stepping by 5 % rounds 2 pt down to none.
        let shown = t.key(&cx, ToolKey::Letter('c'), Mods::default());
        assert!(length_of_preview(&shown).abs() < 1e-9, "{shown:?}");
    }
}
