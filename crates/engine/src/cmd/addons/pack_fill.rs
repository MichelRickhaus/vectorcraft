//! Fill Shape with Copies (`addon.packFill.*`), a built-in add-on: copies of the selected art
//! scattered inside the selected shape, from a seed, with optional even spacing, outlines kept
//! apart, and a size, turn and opacity of their own for each copy
//! ([`craft_pathops::addons::pack_fill`]). The result is a live fill
//! ([`vectorcraft_doc::pack_fill`]): one group of the hidden pieces, the shape, then the copies (in
//! a clip group cut by the shape, when asked), which keeps its settings so `addon.packFill.edit`
//! can make the copies again with other ones. Its dialog is the UI's.

#[cfg(test)]
mod tests;

use std::sync::Arc;

use craft_geom::{Affine, FillRule, Vec2};
use craft_pathops::addons::pack_fill::{PackOptions, Piece, Region, convex_outline, convex_overlap, pack};
use serde_json::{Value, json};
use vectorcraft_doc::pack_fill::{PIECES, PackFillSpec};
use vectorcraft_doc::{Document, Node, NodeId, NodeKind, SymbolBoxes};

use super::super::edit::{outermost, selected_roots};
use super::super::object::{as_clipping_path, choice, keep_pixel_aligned, scaling_options, transform_patterns};
use super::super::typecmd::refresh_bounds_of;
use super::super::{CommandSpec, bad, checked_ids_param, cmd, has_doc, has_selection, number_or, switch_or};
use crate::{Result, Session};

/// The command ids.
pub const MAKE: &str = "addon.packFill.make";
pub const EDIT: &str = "addon.packFill.edit";
pub const RELEASE: &str = "addon.packFill.release";
pub const EXPAND: &str = "addon.packFill.expand";

/// The settings, as `addon.packFill.make` takes them (the shape to fill aside).
macro_rules! settings {
    () => {
        "seed?: whole number ≥ 0 (0; the same seed and settings give the same fill), copies?: whole number 1..9999 (copies of each piece of art; default: each piece once), method?: \"centers\" (default: copies placed by their centres, so they may touch, overlap or reach past the edge) | \"outlines\" (each copy wholly inside the shape and clear of the others, by its outline's convex hull; those that find no room are left out), evenness?: whole number 1..10 (7; 1: as drawn at random, 10: gaps as even as they get), scale?: % 0.1..10000 (100; every copy), varySize?: 1..10 (1, off; each copy between 1/varySize and varySize times), varyRotation?: 0..180 degrees (0, off; each copy turned up to this far either way), rotationStep?: 0..360 degrees (0: any angle; turns rounded to multiples of it), opacity?: [min, max] % 0..100 | null (default: the art's own; each copy's opacity drawn from the range), clip?: false (the copies clipped by the shape), scaleStrokes?: the Scale Strokes & Effects preference, corners?: the Scale Corners preference, patterns?: the Transform Pattern Tiles preference (these two are not kept with the fill: a change uses the preference unless given)"
    };
}
/// The most copies in one fill.
pub const MAX_COPIES: f64 = 9999.0;
/// The most objects one fill's copies may hold together, as Step and Repeat allows.
const MAX_COPIED_OBJECTS: usize = 250_000;
/// The most edge tests drawing one fill's places may take (copies asked × tries × the shape's edges).
const MAX_FILL_WORK: usize = 4_000_000_000;

/// The add-on's commands.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            params: concat!(
                "{id?: a live fill to change instead (as addon.packFill.edit; whatever is selected), container?: id (the shape to fill: a closed path or compound path, one of the selected objects; default: the selected one with the largest bounding box), ",
                settings!(),
                "} fill the shape with copies of every other selected object (each a piece; a group is one piece; an object inside another selected one counts with that one only), drawn at random from the seed, nudged apart for even gaps, each with its own size, turn and opacity when asked. The result is a live fill in the shape's place, selected: one group of the pieces (hidden, its first child), the shape and the copies, which keeps the settings (addon.packFill.edit changes them). One undo step → {id, placed (copies made), asked (copies asked for)}"
            ),
            ..cmd!("addon.packFill.make", "Fill Shape with Copies", ["Object", "Plug-ins", "Arrange Tools"], None, "", can_make, make)
        },
        CommandSpec {
            params: concat!(
                "{id?: the live fill (unlocked and visible; default: the selected one), ",
                settings!(),
                "} make a live fill's copies again with these settings in place of the ones it has (those not given stay; `opacity: null` gives the art's own back), from its pieces and shape as they are now. One undo step → {id, placed, asked}"
            ),
            // Enabled with a document open: `id` may name a fill that isn't selected; the fill is checked as it runs.
            ..cmd!("addon.packFill.edit", "Change Fill with Copies", [], None, "", has_doc, edit)
        },
        cmd!(
            "addon.packFill.release",
            "Release Fill with Copies",
            ["Object", "Plug-ins", "Arrange Tools"],
            None,
            "{ids?: [id…] (the live fills, each unlocked and visible; default: each selected one)} the copies go; the shape and the pieces become ordinary objects again in the fill's place, selected. A fill among the pieces of another one given goes with that one and stays live. One undo step → {ids}",
            has_fill,
            release
        ),
        cmd!(
            "addon.packFill.expand",
            "Expand Fill with Copies",
            ["Object", "Plug-ins", "Arrange Tools"],
            None,
            "{ids?: [id…] (the live fills, each unlocked and visible; default: each selected one)} the fill becomes an ordinary group of the shape and the copies: its hidden pieces and its settings go. A fill among the pieces of another one given goes with that one, removed with its hidden pieces. One undo step → {ids}",
            has_fill,
            expand
        ),
    ]
}

/// The selected live fills that can be edited (unlocked and visible).
fn selected_fills(s: &Session) -> Vec<NodeId> {
    let Some(st) = s.active() else { return vec![] };
    let editable = st.doc.editable();
    st.selection.objects.iter().copied().filter(|id| editable(*id) && st.doc.node(*id).is_some_and(|n| n.pack_fill().is_some())).collect()
}

/// `id` is a live fill, or the error saying it isn't.
fn is_fill(s: &Session, id: NodeId, c: &str) -> Result<()> {
    if s.doc()?.doc.node(id).is_none_or(|n| n.pack_fill().is_none()) {
        return Err(bad(c, format!("object {} is not a fill made with Fill Shape with Copies", id.0)));
    }
    Ok(())
}

/// `id` is a live fill that can be edited, or the error saying why not.
fn editable_fill(s: &Session, id: NodeId, c: &str) -> Result<()> {
    is_fill(s, id, c)?;
    if !s.doc()?.doc.is_editable(id) {
        return Err(bad(c, format!("the fill {} is locked or hidden", id.0)));
    }
    Ok(())
}

/// Two or more objects are selected (a shape and art to fill it with), or one live fill (to change it).
fn can_make(s: &Session) -> std::result::Result<(), String> {
    has_selection(s)?;
    let st = s.active().ok_or("no document open")?;
    if st.selection.len() >= 2 || !selected_fills(s).is_empty() { Ok(()) } else { Err("select a shape and the art to fill it with".into()) }
}

/// A live fill is selected.
fn has_fill(s: &Session) -> std::result::Result<(), String> {
    if selected_fills(s).is_empty() { Err("select a fill made with Fill Shape with Copies".into()) } else { Ok(()) }
}

/// The outline of a closed path or compound path to fill, with its fill rule.
fn region_of(n: &Node) -> Option<Region> {
    let (path, rule) = match &n.kind {
        NodeKind::Path { path, rule, guide: false, .. } if path.subpaths.iter().all(|sp| sp.closed) => (path.to_bezpath(), *rule),
        NodeKind::Compound { children, rule } => {
            let mut bp = kurbo::BezPath::new();
            for c in children {
                if let Some(p) = c.path_data() {
                    p.subpaths.iter().for_each(|sp| sp.to_bezpath_into(&mut bp));
                }
            }
            (bp, *rule)
        }
        _ => return None,
    };
    Region::new(&path, rule == FillRule::EvenOdd)
}

/// The corners of `b` measured from `centre`.
fn corners(b: craft_geom::Rect, centre: craft_geom::Point, out: &mut Vec<Vec2>) {
    out.extend(
        [b.origin(), craft_geom::Point::new(b.x1, b.y0), craft_geom::Point::new(b.x1, b.y1), craft_geom::Point::new(b.x0, b.y1)].map(|p| p - centre),
    );
}

/// The points of `n`'s outline (its paths flattened, with the box of what a stroke or effect
/// paints past them; the corners of its painted box for other art), measured from `centre`.
fn outline_points(n: &Node, centre: craft_geom::Point, symbols: &SymbolBoxes, out: &mut Vec<Vec2>) {
    match &n.kind {
        NodeKind::Path { path, .. } => {
            let tol = 0.05;
            kurbo::flatten(path.to_bezpath().iter(), tol, |el| match el {
                kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => out.push(p - centre),
                _ => {}
            });
            // A stroke paints past the path: its painted box keeps copies apart and inside.
            if let (Some(v), Some(g)) = (n.visual_bounds_with(symbols), n.geometric_bounds_with(symbols))
                && v != g
            {
                corners(v, centre, out);
            }
        }
        _ => match n.children() {
            Some(_) if matches!(n.kind, NodeKind::Group { .. } | NodeKind::Compound { .. }) => {
                // A live fill's hidden pieces (and other hidden sources) draw nothing.
                for c in n.editing_children() {
                    outline_points(c, centre, symbols, out);
                }
            }
            _ => {
                if let Some(b) = n.visual_bounds_with(symbols) {
                    corners(b, centre, out);
                }
            }
        },
    }
}

/// The settings of a fill, read from a command's params.
struct Settings {
    opts: PackOptions,
    /// Copies of each piece.
    per_piece: usize,
    clip: bool,
    strokes: bool,
    /// The settings as given, each one, to keep on the fill.
    kept: serde_json::Map<String, Value>,
}

/// Reads the settings from `p` (command `c`); `base`: a fill's settings, for those `p` leaves out.
fn settings(s: &Session, p: &Value, base: Option<&Value>, c: &str) -> Result<Settings> {
    let mut merged = base.and_then(Value::as_object).cloned().unwrap_or_default();
    for (k, v) in p.as_object().into_iter().flatten() {
        if !matches!(k.as_str(), "id" | "container" | "corners" | "patterns") {
            merged.insert(k.clone(), v.clone());
        }
    }
    merged.retain(|_, v| !v.is_null());
    let p = &Value::Object(merged);
    let seed = number_or(p, "seed", 0.0, c)?;
    if !(0.0..=u64::MAX as f64).contains(&seed) || seed.fract() != 0.0 {
        return Err(bad(c, "`seed` must be a whole number, 0 or more"));
    }
    let per_piece = number_or(p, "copies", 1.0, c)?;
    if !(1.0..=MAX_COPIES).contains(&per_piece) || per_piece.fract() != 0.0 {
        return Err(bad(c, "`copies` must be a whole number from 1 to 9999"));
    }
    let outlines = choice(p, c, "method", &["centers", "outlines"])?.unwrap_or("centers") == "outlines";
    let evenness = number_or(p, "evenness", 7.0, c)?;
    if !(1.0..=10.0).contains(&evenness) || evenness.fract() != 0.0 {
        return Err(bad(c, "`evenness` must be a whole number from 1 to 10"));
    }
    let ranged = |key: &str, default: f64, lo: f64, hi: f64| -> Result<f64> {
        let v = number_or(p, key, default, c)?;
        if (lo..=hi).contains(&v) { Ok(v) } else { Err(bad(c, format!("`{key}` must be {lo} to {hi}"))) }
    };
    let scale = ranged("scale", 100.0, 0.1, 10000.0)? / 100.0;
    let vary_size = ranged("varySize", 1.0, 1.0, 10.0)?;
    let vary_rotation = ranged("varyRotation", 0.0, 0.0, 180.0)?;
    let rotation_step = ranged("rotationStep", 0.0, 0.0, 360.0)?;
    let opacity = match p.get("opacity") {
        Some(v) => {
            let range = v.as_array().filter(|a| a.len() == 2).and_then(|a| Some((a[0].as_f64()?, a[1].as_f64()?)));
            match range {
                Some((lo, hi)) if (0.0..=100.0).contains(&lo) && (0.0..=100.0).contains(&hi) => Some((lo.min(hi) / 100.0, lo.max(hi) / 100.0)),
                _ => return Err(bad(c, "`opacity` must be [min, max], each 0 to 100")),
            }
        }
        None => None,
    };
    let clip = switch_or(p, "clip", false, c)?;
    let strokes = switch_or(p, "scaleStrokes", s.prefs.scale_strokes, c)?;
    let opts =
        PackOptions { seed: seed as u64, copies: 0, evenness: evenness as u8, outlines, scale, vary_size, vary_rotation, rotation_step, opacity };
    let mut kept = p.as_object().cloned().unwrap_or_default();
    kept.insert("scaleStrokes".into(), json!(strokes));
    Ok(Settings { opts, per_piece: per_piece as usize, clip, strokes, kept })
}

/// The copies of `pieces` filling `shape` with `set`, and how many were asked for.
struct Made {
    /// The copies, or the clip group of them cut by a copy of the shape.
    art: Vec<Arc<Node>>,
    copy_ids: Vec<NodeId>,
    asked: usize,
}

/// Places copies of `pieces` (as they are in the document) in `shape` with `set`; `sc`: what
/// scales with each copy besides its geometry.
fn fill(d: &mut Document, shape: &Node, pieces: &[Node], set: &Settings, sc: vectorcraft_doc::Scaling, c: &str) -> Result<Made> {
    let region = region_of(shape).ok_or_else(|| bad(c, "the shape to fill must be a closed path or compound path with some area"))?;
    // Each copy holds every object of its piece, the art of opacity masks included.
    let objects = pieces.iter().fold(0usize, |sum, n| sum.saturating_add(n.count_with_masks()));
    if objects.saturating_mul(set.per_piece) > MAX_COPIED_OBJECTS {
        return Err(bad(c, format!("the copies would hold more than {MAX_COPIED_OBJECTS} objects")));
    }
    // Each piece around the centre of its box (symbols measured as the document draws them).
    let mut shapes = Vec::with_capacity(pieces.len());
    let mut centres = Vec::with_capacity(pieces.len());
    {
        let symbols = d.symbol_boxes();
        for n in pieces {
            let centre = n.geometric_bounds_with(&symbols).map(|b| b.center()).ok_or_else(|| bad(c, "a piece of art has no size"))?;
            let mut pts = vec![];
            outline_points(n, centre, &symbols, &mut pts);
            shapes.push(Piece::new(&pts));
            centres.push(centre);
        }
    }
    let asked = set.per_piece * pieces.len();
    // Drawing the places tests each try against every edge of the shape: bounded before any work.
    if asked.saturating_mul(Region::TRIES).saturating_mul(region.edge_count()) > MAX_FILL_WORK {
        return Err(bad(c, "the shape is too detailed for that many copies: ask for fewer, or simplify the shape"));
    }
    let placements = pack(&region, &shapes, &PackOptions { copies: asked, ..set.opts.clone() });
    let mut copies: Vec<Arc<Node>> = Vec::with_capacity(placements.len());
    let mut snapped: Vec<bool> = Vec::with_capacity(placements.len());
    for pl in &placements {
        let (Some(n), Some(centre)) = (pieces.get(pl.piece), centres.get(pl.piece)) else { continue };
        let mut copy = d.reid(n);
        copy.visible = true;
        let xf = Affine::translate(pl.at.to_vec2())
            * Affine::rotate(pl.angle.to_radians())
            * Affine::scale(pl.scale)
            * Affine::translate(-centre.to_vec2());
        // Moved into place, then snapped to the pixel grid as every edit snaps aligned art; a copy
        // the snap moved is checked again below.
        copy.transform(xf, sc);
        // Its outline and its painted box: snapping can round a stroke without moving the outline.
        let placed_at = (copy.geometric_bounds(), copy.visual_bounds());
        keep_pixel_aligned(&mut copy, sc);
        snapped.push((copy.geometric_bounds(), copy.visual_bounds()) != placed_at);
        if let Some(o) = pl.opacity {
            copy.opacity = o as f32;
        }
        copies.push(Arc::new(copy));
    }
    // Kept apart by outline: a copy that snapping to the pixel grid moved out of the shape, or onto
    // a copy kept before it, is left out (the others keep the outline packing accepted).
    if set.opts.outlines && snapped.contains(&true) {
        let symbols = d.symbol_boxes();
        let hulls: Vec<Vec<craft_geom::Point>> = copies
            .iter()
            .map(|c| {
                let mut pts = vec![];
                outline_points(c, craft_geom::Point::ZERO, &symbols, &mut pts);
                convex_outline(&pts.iter().map(|v| v.to_point()).collect::<Vec<_>>())
            })
            .collect();
        let boxes: Vec<Option<craft_geom::Rect>> = hulls
            .iter()
            .map(|h| h.split_first().map(|(p, rest)| rest.iter().fold(craft_geom::Rect::from_points(*p, *p), |r, q| r.union_pt(*q))))
            .collect();
        // A grid as fine as the largest copy: each copy's box meets at most four cells, and a snapped
        // copy is checked only against the copies in the cells its box meets.
        let cell = boxes.iter().flatten().map(|b| b.width().max(b.height())).fold(0.0, f64::max).max(1e-9);
        let span = |b: craft_geom::Rect| {
            let k = |v: f64| (v / cell).floor() as i64;
            (k(b.x0)..=k(b.x1)).flat_map(move |x| (k(b.y0)..=k(b.y1)).map(move |y| (x, y)))
        };
        let mut grid: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
        for (j, b) in boxes.iter().enumerate() {
            for c in b.iter().flat_map(|b| span(*b)) {
                grid.entry(c).or_default().push(j);
            }
        }
        let mut keep = vec![true; copies.len()];
        for i in (0..copies.len()).filter(|&i| snapped[i]) {
            let near: std::collections::BTreeSet<usize> =
                boxes[i].iter().flat_map(|b| span(*b)).flat_map(|c| grid.get(&c).into_iter().flatten().copied()).collect();
            let clashes = |j: usize| {
                j != i
                    && keep[j]
                    && (j < i || !snapped[j])
                    && boxes[i].zip(boxes[j]).is_some_and(|(a, b)| a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1)
                    && convex_overlap(&hulls[i], &hulls[j])
            };
            keep[i] = region.holds(&hulls[i]) && !near.into_iter().any(clashes);
        }
        let mut k = keep.iter();
        copies.retain(|_| k.next() == Some(&true));
    }
    let copy_ids = copies.iter().map(|c| c.id).collect();
    let art = if set.clip {
        let mut cut = d.reid(shape);
        as_clipping_path(&mut cut)?;
        let gid = d.alloc_id();
        let mut children = vec![Arc::new(cut)];
        children.extend(copies);
        vec![Arc::new(Node::new(gid, NodeKind::Group { children, clip: true }))]
    } else {
        copies
    };
    Ok(Made { art, copy_ids, asked })
}

/// What scales with the copies of `pieces` besides their geometry, with `set` and `p`'s `corners`
/// and `patterns` (each, else its preference). Noted in the journal by the names `p` takes, so a
/// replay scales the copies alike whatever the preferences are then.
fn copy_scaling(s: &mut Session, set: &Settings, p: &Value, pieces: &[NodeId], c: &str) -> Result<vectorcraft_doc::Scaling> {
    s.note_journal("scaleStrokes", json!(set.strokes));
    let corners = switch_or(p, "corners", s.prefs.scale_corners, c)?;
    let patterns = switch_or(p, "patterns", s.prefs.transform_pattern_tiles, c)?;
    let q = json!({ "strokes": set.strokes, "corners": corners, "patterns": patterns });
    let mut sc = scaling_options(s, &q);
    s.note_journal("corners", json!(!sc.keep_corners));
    sc.patterns = transform_patterns(s, &q, pieces)?;
    Ok(sc)
}

fn make(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = MAKE;
    // A fill named: change it (the dialog names the one it opened on).
    if p.get("id").is_some_and(|v| !v.is_null()) {
        return edit(s, p);
    }
    // One live fill selected: change it.
    if let [fill] = selected_fills(s)[..]
        && selected_roots(s)?.len() == 1
    {
        let mut q = p.clone();
        q["id"] = json!(fill.0);
        return edit(s, &q);
    }
    let roots = selected_roots(s)?;
    let d = &s.doc()?.doc;
    let container = match p.get("container").filter(|v| !v.is_null()) {
        Some(v) => {
            let id = v.as_u64().map(NodeId).ok_or_else(|| bad(C, "`container` must be an object id"))?;
            if !roots.contains(&id) {
                return Err(bad(C, "the container must be one of the selected objects"));
            }
            id
        }
        // The fillable shape with the largest bounding box.
        None => roots
            .iter()
            .filter_map(|id| d.node(*id).filter(|n| region_of(n).is_some()).and_then(|n| n.geometric_bounds().map(|b| (b.area(), *id))))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
            .ok_or_else(|| bad(C, "select a closed path or compound path to fill, and the art to fill it with"))?,
    };
    d.node(container).and_then(region_of).ok_or_else(|| bad(C, "the shape to fill must be a closed path or compound path with some area"))?;
    let pieces: Vec<NodeId> = roots.iter().copied().filter(|id| *id != container).collect();
    if pieces.is_empty() {
        return Err(bad(C, "select the art to fill the shape with too"));
    }
    let set = settings(s, p, None, C)?;
    let sc = copy_scaling(s, &set, p, &pieces, C)?;
    let mut placed = 0;
    let mut asked = 0;
    let id = s.edit("Fill Shape with Copies", |d, sel| {
        let originals: Vec<Node> = pieces.iter().filter_map(|id| d.node(*id).cloned()).collect();
        let shape = d.node(container).cloned().ok_or(crate::EngineError::NoNode(container))?;
        let made = fill(d, &shape, &originals, &set, sc, C)?;
        (placed, asked) = (made.copy_ids.len(), made.asked);
        d.remove_many(&pieces)?;
        let mut hidden = Node::new(d.alloc_id(), NodeKind::Group { children: originals.into_iter().map(Arc::new).collect(), clip: false });
        hidden.name = Some(PIECES.into());
        hidden.visible = false;
        let gid = d.alloc_id();
        d.wrap(&[container], |mut children| {
            children.insert(0, Arc::new(hidden));
            children.extend(made.art);
            let mut g = Node::new(gid, NodeKind::Group { children, clip: false });
            g.extras_mut().pack_fill = Some(Box::new(PackFillSpec { params: Value::Object(set.kept) }));
            g
        })?;
        refresh_bounds_of(d, &made.copy_ids);
        sel.set([gid]);
        Ok(gid)
    })?;
    Ok(json!({ "id": id.0, "placed": placed, "asked": asked }))
}

/// The live fill `p.id` names, or the one selected.
fn target(s: &Session, p: &Value, c: &str) -> Result<NodeId> {
    let id = match p.get("id").filter(|v| !v.is_null()) {
        Some(v) => v.as_u64().map(NodeId).ok_or_else(|| bad(c, "`id` must be an object id"))?,
        None => match selected_fills(s)[..] {
            [id] => id,
            [] => return Err(bad(c, "select a fill made with Fill Shape with Copies")),
            _ => return Err(bad(c, "select one fill made with Fill Shape with Copies")),
        },
    };
    editable_fill(s, id, c)?;
    Ok(id)
}

/// The live fills `p.ids` names, or the selected ones, each once; a fill inside another one listed
/// (among its pieces) goes with that one. Each must be a fill, and each that is left editable.
fn targets(s: &Session, p: &Value, c: &str) -> Result<Vec<NodeId>> {
    let ids = match p.get("ids").filter(|v| !v.is_null()) {
        Some(_) => checked_ids_param(s, p, "ids", c)?,
        None => selected_fills(s),
    };
    if ids.is_empty() {
        return Err(bad(c, "select a fill made with Fill Shape with Copies"));
    }
    let mut seen = std::collections::HashSet::new();
    let ids: Vec<NodeId> = ids.into_iter().filter(|id| seen.insert(*id)).collect();
    // Every id given is a fill, a nested one too; only those left are checked for locks.
    for id in &ids {
        is_fill(s, *id, c)?;
    }
    let ids = outermost(&s.doc()?.doc, ids);
    for id in &ids {
        editable_fill(s, *id, c)?;
    }
    Ok(ids)
}

/// A live fill's pieces and shape.
fn parts(n: &Node) -> (Vec<Node>, Node) {
    let kids = n.children().cloned().unwrap_or_default();
    let pieces = kids.first().and_then(|g| g.children()).map(|c| c.iter().map(|n| (**n).clone()).collect()).unwrap_or_default();
    let shape = kids.get(1).map(|n| (**n).clone()).unwrap_or_else(|| Node::group(NodeId(0), vec![]));
    (pieces, shape)
}

fn edit(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = EDIT;
    let id = target(s, p, C)?;
    let n = s.doc()?.doc.node(id).cloned().ok_or(crate::EngineError::NoNode(id))?;
    let base = n.pack_fill().map(|f| f.params.clone());
    let set = settings(s, p, base.as_ref(), C)?;
    let (pieces, shape) = parts(&n);
    region_of(&shape).ok_or_else(|| bad(C, "the fill's shape is no longer a closed path or compound path"))?;
    if pieces.is_empty() {
        return Err(bad(C, "the fill has no pieces left to copy"));
    }
    let piece_ids: Vec<NodeId> = pieces.iter().map(|n| n.id).collect();
    let sc = copy_scaling(s, &set, p, &piece_ids, C)?;
    let mut placed = 0;
    let mut asked = 0;
    s.edit("Change Fill with Copies", |d, sel| {
        let made = fill(d, &shape, &pieces, &set, sc, C)?;
        (placed, asked) = (made.copy_ids.len(), made.asked);
        let g = d.node_mut(id).ok_or(crate::EngineError::NoNode(id))?;
        if let Some(children) = g.children_mut() {
            children.truncate(2);
            children.extend(made.art);
        }
        g.extras_mut().pack_fill = Some(Box::new(PackFillSpec { params: Value::Object(set.kept) }));
        refresh_bounds_of(d, &made.copy_ids);
        sel.set([id]);
        Ok(())
    })?;
    Ok(json!({ "id": id.0, "placed": placed, "asked": asked }))
}

fn release(s: &mut Session, p: &Value) -> Result<Value> {
    let ids = targets(s, p, RELEASE)?;
    let fills: Vec<Node> = ids.iter().filter_map(|id| s.doc().ok()?.doc.node(*id).cloned()).collect();
    let out = s.edit("Release Fill with Copies", |d, sel| {
        let mut items = vec![];
        let mut out = vec![];
        for n in &fills {
            let (pieces, shape) = parts(n);
            let mut nodes = vec![shape];
            nodes.extend(pieces);
            out.extend(nodes.iter().map(|n| n.id));
            items.push((n.id, nodes));
        }
        d.insert_beside(items, true)?;
        sel.set(out.iter().copied());
        Ok(out)
    })?;
    Ok(json!({ "ids": out.iter().map(|id| id.0).collect::<Vec<_>>() }))
}

fn expand(s: &mut Session, p: &Value) -> Result<Value> {
    let ids = targets(s, p, EXPAND)?;
    s.edit("Expand Fill with Copies", |d, sel| {
        for id in &ids {
            let g = d.node_mut(*id).ok_or(crate::EngineError::NoNode(*id))?;
            if let Some(children) = g.children_mut()
                && !children.is_empty()
            {
                children.remove(0);
            }
            g.extras_mut().pack_fill = None;
        }
        sel.set(ids.iter().copied());
        Ok(())
    })?;
    Ok(json!({ "ids": ids.iter().map(|id| id.0).collect::<Vec<_>>() }))
}
