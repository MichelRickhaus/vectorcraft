//! Selection Tools (`addon.select.*`), a built-in add-on: Select by Artboards selects the objects
//! overlapping, fully inside or fully outside one or more chosen artboards (#5525), and Select by
//! Link Status selects the images and placed documents whose file is linked, embedded, missing or
//! modified (#5526), saying which ones it had to leave out and why. Select Matching Shapes selects
//! the paths that draw the same outline as a sample path, optionally at another size, angle or
//! direction or mirrored, within a tolerance ([`craft_pathops::addons::same_shape`]); Replace Matching Shapes puts
//! a copy of other art on each of those paths, laid over it as the sample is. Edit Points Only narrows the
//! selection to the anchor points selected in it, dropping selected segments and objects without
//! anchor points. Its submenu (Object › Plug-ins › Selection Tools), the Links panel's menu items
//! and the dialogs are the UI's.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use craft_geom::{Affine, PathData, Point, Rect};
use serde_json::{Value, json};
use vectorcraft_doc::{AnchorRef, LockedArtboards, Node, NodeId, NodeKind};

use super::super::edit::selected_roots;
use super::super::links::{Status, statuses};
use super::super::object::{scaling, transform_node, transform_patterns};
use super::super::panelcmds::{artboard_at, listed_artboards};
use super::super::select::{is_selectable, on_artboard, same_paint, selectable};
use super::super::typecmd::refresh_bounds_of;
use super::super::wand::{fill_of, stroke_of};
use super::super::{CommandSpec, always, bad, checked_ids_param, cmd, has_doc, number_or, switch_or, text_param};
use crate::{DocState, Result, Session};

/// How Select by Artboards relates an object to the chosen artboards (`relation`).
pub const RELATIONS: [&str; 3] = ["overlap", "inside", "outside"];

/// The link statuses Select by Link Status takes (`status`): a file found unchanged, pixels kept
/// in the document, a file not found, a file changed since it was read.
pub const LINK_STATUSES: [&str; 4] = ["linked", "embedded", "missing", "modified"];

/// Where Select Matching Shapes looks (`within`).
pub const SHAPE_SCOPES: [&str; 4] = ["document", "artboard", "layer", "selection"];
/// What Replace Matching Shapes puts on each path found (`pick`): the whole replacement, or one
/// member of a replacement group: top first, bottom first, at random, or at random with each member
/// used once.
pub const PICKS: [&str; 5] = ["whole", "inOrder", "reversed", "random", "randomOnce"];
/// Where Replace Matching Shapes puts copies (`placeAt`): laid over each path found as the art lies
/// over the sample, or centred on each anchor, the first or last anchor, or each handle's end.
pub const PLACES: [&str; 5] = ["shape", "anchors", "firstAnchor", "lastAnchor", "handles"];
/// The largest tolerance Select Matching Shapes takes (pt).
pub const SHAPE_TOLERANCE_MAX: f64 = 100.0;

/// The add-on's commands: Select by Artboards, Select by Link Status, Select and Replace Matching
/// Shapes, and Edit Points Only.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "addon.select.byArtboards",
            "Select by Artboards",
            ["Object", "Plug-ins", "Selection Tools"],
            None,
            "{artboards: [index…] (0-based whole numbers, at least one), relation?: \"overlap\" (default: on at least one of them, as select.allOnArtboard takes it: the bounds overlap the artboard or the centre is on it) | \"inside\" (the bounds lie wholly within one of them, edges included) | \"outside\" (on none of them)} select those objects among the ones Select All takes (in isolation mode, the isolated container's); hidden and locked objects, objects on hidden, locked or template layers and art held by a locked artboard are left out. Bounds are geometric, a symbol instance's measured by its art → {count}",
            has_doc,
            by_artboards
        ),
        cmd!(
            "addon.select.byLinkStatus",
            "Select by Link Status",
            ["Object", "Plug-ins", "Selection Tools"],
            None,
            "{status: \"linked\" (its file found unchanged) | \"embedded\" | \"missing\" | \"modified\" (its file changed since it was read) | [several of them] (at least one), ids?: [object ids] (pick only among these; default: every image and placed document in the layers), add?: false (add to the selection instead of replacing it), zoom?: false (then zoom to the selection: the desktop app runs addon.arrange.zoomSelection when something was selected; elsewhere the result's zoom flag asks the caller to)} select the image objects and placed documents whose link has that status, as links.list reports it. Those that are hidden or locked, inside a hidden or locked object or layer, on a template layer, on a locked artboard while nothing is isolated, or outside the isolated group or layer are left out and listed with the reason. Only the selection changes, not the document → {count (how many it selected), selected: [ids] (in stacking order, bottom first), skipped: [{id, reason: hidden|locked|template|isolation}], zoom?: true}",
            has_doc,
            by_link_status
        ),
        cmd!(
            "addon.select.byShape",
            "Select Matching Shapes",
            ["Object", "Plug-ins", "Selection Tools"],
            None,
            "{sample?: id (a path or a compound path; default: the one selected), within?: \"document\" (default) | \"artboard\" (the active one: paths on it, as select.allOnArtboard takes it) | \"layer\" (the current layer, or `layer`) | \"selection\" (the selected objects and what is inside them), layer?: layer id (the layer `within: \"layer\"` means; default: the current one; other scopes do not look at it), artboard?: index (0-based: the artboard `within: \"artboard\"` means; default: the active one; other scopes do not look at it), scaling?: true (another size, scaled the same both ways), rotation?: false (turned by any angle, clockwise or counter-clockwise), reversal?: true (drawn the other way round), mirror?: false (mirrored: across any line with rotation, else across a horizontal or vertical one), tolerance?: pt 0..100 (0.1; how far each outline may lie from the other, at the found path's size), sameFill?: false (only paths with the sample's fill colour, compared as select.same.fillColor), sameStroke?: false (only paths with the sample's stroke colour and weight), mode?: \"set\" (default) | \"add\" | \"remove\" (from the selection)} select the paths that draw the same outline as the sample, wherever they are: only the outline counts, not its anchors or start point, and open and closed paths differ (also an open path whose ends touch). A path of several pieces (subpaths) or a compound path (its members' pieces together, at most 64) matches one with as many pieces, open and closed alike, when one move, turn, size and mirror, as allowed, lays every piece of the sample over a piece of its own; a compound path is found as a whole, not its members one by one. Paths inside groups are found; guides are not, and hidden and locked ones are left out, as Select All leaves them out. Only the selection changes → {count (the paths that match, the sample among them when it is within the search scope), selected (how many objects are selected after), sample (its id), skipped (paths and compound paths not compared: more than 64 pieces, or a piece without length)}",
            has_doc,
            by_shape
        ),
        cmd!(
            "addon.select.replaceByShape",
            "Replace Matching Shapes",
            ["Object", "Plug-ins", "Selection Tools"],
            None,
            "{replacement?: id (the art to put in place; default: of the two objects selected, the upper), sample?: id (a path or a compound path; default: of the two objects selected, the lower), within?, layer?, artboard?, scaling?, rotation? (either way, clockwise or counter-clockwise), reversal?, mirror?, tolerance?, sameFill?, sameStroke?: as addon.select.byShape takes them, keep?: false (true: the paths found stay, under their copies), pick?: \"whole\" (default: the replacement as it is) | \"inOrder\" | \"reversed\" | \"random\" | \"randomOnce\" (the replacement must be a group that is not a clipping group; each path found gets one of its members, moved so its centre is where the group's centre was: the members in turn from the top one, in turn from the bottom one, a random one each time, or a random one used only once, so that the paths past the last member are left as they are), seed?: whole number (0; with random and randomOnce, another seed picks other members), pickFrom?: whole number (0; the first copy takes the pick that position would take, so a run on one match at a time goes on where the last stopped, the result's pickNext; one member at a time, a pickFrom too close to 18446744073709551615 to count a position for every copy and the next is an error), keepPaint?: false (true: a copy that is a path takes the fills, strokes and effects of the path it goes on; only its outline is the art's), keepTransparency?: false (true: each copy takes the opacity, blending mode, isolation and knockout of the path it goes on), scale?: percent 1..10000 (100; each copy scaled by that much more, about the art's centre), angle?: degrees -360..360 (0; each copy turned by that much more, counter-clockwise as the art lies over the sample, about its centre), placeAt?: \"shape\" (default: each copy laid over its path as the art lies over the sample) | \"anchors\" (a copy on each anchor) | \"firstAnchor\" | \"lastAnchor\" | \"handles\" (a copy on the end of each handle drawn out of its anchor; a path without one gets none and stays; on a point the art's centre is on it at its own size, turned so that its horizontal runs the way the path runs there: along the curve at a smooth anchor, across the line halving the corner at a corner, along the handle at a handle's end), only?: [object ids] (replace only the paths found among these; the others stay as they are; with none of them found it is an error), findOnly?: false (true: change nothing and select the paths that would get copies; ids lists them), scaleStrokes?: the Scale Strokes & Effects preference, corners?: the Scale Corners preference, patterns?: the Transform Pattern Tiles preference} put a copy of the replacement on each other path or compound path that draws the sample's shape, as addon.select.byShape finds them, laid over it as the sample is laid over that path (moved, and turned, scaled or mirrored as the match allows), in that path's place in the stacking order, as one undo step. The sample and the replacement stay as they are, as do paths inside the replacement, objects that hold the sample or the replacement, and clipping paths (art in a clipping path's place would clip, not show); copies on points go on every piece, the first anchor being the first piece's and the last the last piece's; findOnly selects the paths the same plan puts copies on. The copies are selected. With no other path of that shape it is an error → {count, ids, sample, skipped, pickNext (the pick position after the last copy; pickFrom when no copy took a member: with pick whole, or with randomOnce past the last member)}",
            has_doc,
            replace_by_shape
        ),
        cmd!(
            "addon.select.step",
            "Step Through Objects",
            ["Object", "Plug-ins", "Selection Tools"],
            None,
            "{ids: [object ids] (the objects to step through, in this order; ids of objects deleted since, hidden or locked, and paths made into guides while guides are locked, are left out), direction?: \"next\" (default) | \"previous\"} select one of them on its own: with the selection one of them, the one after it (after the last, the first again), or before it; else the first (the last for previous). Only the selection changes. With none of them left it is an error → {id, index (1-based, among those left), count (how many are left), bounds: [x0, y0, x1, y1] (the object's geometric bounds, to bring it into view; null for an object without them, such as an empty group)}",
            has_doc,
            step
        ),
        cmd!(
            "addon.select.randomPart",
            "Select a Random Part",
            ["Object", "Plug-ins", "Selection Tools"],
            None,
            "{percent?: 1..100 (50; how much of the selection to keep), seed?: whole number (0; another seed keeps another part)} keep a random part of the selected objects and deselect the rest: that percentage of them, rounded to the nearest whole number of objects and at least one, chosen at random but the same each time for the same seed and the same objects selected in the same order. Anchor points and segments selected on the objects kept stay selected. Only the selection changes. With nothing selected it is an error → {kept (how many objects stay selected), of (how many were selected)}",
            has_doc,
            random_part
        ),
        cmd!(
            "addon.select.find",
            "Find Objects",
            ["Object", "Plug-ins", "Selection Tools"],
            None,
            "{within?: \"document\" (default) | \"artboard\" | \"layer\" | \"selection\" (as addon.select.byShape takes it), layer?: layer id, artboard?: index (as addon.select.byShape takes them), kind?: \"any\" (default: every kind but groups) | \"path\" | \"compoundPath\" | \"group\" | \"text\" | \"image\" | \"symbol\" | \"blend\" | \"envelope\" | \"mesh\" | \"placed\", closed?: bool (true: paths and compound paths whose every piece is closed; false: those with an open piece), anchors?: [min, max] (anchor points of a path or compound path; either may be null for no limit), length?: [min, max] (pt, a path's or compound path's length), width?: [min, max] (pt, geometric bounds), height?: [min, max], opacity?: [min, max] (percent), blend?: blend mode name (Normal, Multiply…), name?: text (the object's name contains it, ignoring case), effects?: bool (with or without live effects), clipped?: bool (inside a clipping group or not), mode?: \"set\" (default) | \"add\" | \"remove\"} select the objects that meet every criterion given, among those Select All takes and the objects inside groups and layers; a compound path counts as one object, not its members. A criterion an object has no value for (the anchors of text) leaves it out. With kind any, groups are not found themselves, only what is inside them; with kind group, a group inside another one found is left out. Only the selection changes → {count (the objects found), selected (how many are selected after)}",
            has_doc,
            find
        ),
        cmd!(
            query "addon.select.shapeSearches",
            "Saved Shape Searches",
            [],
            None,
            "{} the shape searches saved by name and the settings Select and Replace Matching Shapes' dialogs last ran with → {searches: [{name, kind: \"select\" | \"replace\", settings}] (in the order saved), last: {select?: settings, replace?: settings}}",
            always,
            shape_searches
        ),
        cmd!(
            query "addon.select.saveShapeSearch",
            "Save Shape Search",
            [],
            None,
            "{kind: \"select\" | \"replace\" (Select or Replace Matching Shapes), settings: {…} (addon.select.byShape's params but sample: within, scaling, rotation, reversal, mirror, tolerance, sameFill, sameStroke, mode; for replace addon.select.replaceByShape's but sample, replacement and only: those but mode, and keep, pick, seed, keepPaint, keepTransparency, scale, angle, placeAt, findOnly; each optional and checked as those commands check it), name?: text (1 to 64 characters after trimming; saves the search under that name, replacing one of that name; at most 20 are kept; without it the settings become the kind's last settings)} save shape search settings in the preferences, kept across launches and by Reset Preferences → {name?, kind, count (searches saved)}",
            always,
            save_shape_search
        ),
        cmd!(
            query "addon.select.deleteShapeSearch",
            "Delete Shape Search",
            [],
            None,
            "{name} delete the shape search saved under that name; with none of that name it is an error → {deleted: name, count (searches left)}",
            always,
            delete_shape_search
        ),
        cmd!(
            "addon.select.editPointsOnly",
            "Edit Points Only",
            ["Object", "Plug-ins", "Selection Tools"],
            None,
            "{segmentEnds?: false (true: the points at the ends of each selected segment stay selected, as anchor points; any non-boolean value, including null, is an error)} narrow the selection to paths and their selected anchor points: a path with selected anchor points keeps them; a path with selected segments drops the segments and keeps its other selected anchor points, and the points at the segments' ends leave the selection unless segmentEnds is true; a path selected whole stays selected whole and still receives object transforms, including stroke and effect scaling when enabled; a group or compound path selected whole gives way to the paths inside it, each selected whole unless it has an explicit anchor pick, leaving out hidden and locked ones, a Shaper Group's original shapes and, while guides are locked, paths made into guides; explicit anchor picks take precedence regardless of selection order; type, images, symbols, meshes and other objects without anchor points, and ruler guides, leave the selection. With nothing selected, or no anchor point left to keep, it is an error that leaves the selection as it was. The command does not add an undo step. In the desktop dialog, a successful preview or OK clears only that dialog's preview error if it is still the current status message → {changed (false when the selection already held only anchor points), count (the paths left selected), points (the anchor points selected on them)}",
            has_doc,
            edit_points_only
        ),
    ]
}

/// The kinds `addon.select.find` takes.
pub const FIND_KINDS: [&str; 11] = ["any", "path", "compoundPath", "group", "text", "image", "symbol", "blend", "envelope", "mesh", "placed"];

/// The kind of object `n` is, as `addon.select.find` names it; `None` for layers and kinds it doesn't name.
fn kind_of(n: &Node) -> Option<&'static str> {
    Some(match &n.kind {
        NodeKind::Path { guide: false, .. } => "path",
        NodeKind::Compound { .. } => "compoundPath",
        NodeKind::Group { .. } => "group",
        NodeKind::Text { .. } => "text",
        NodeKind::Image { .. } => "image",
        NodeKind::SymbolInstance { .. } => "symbol",
        NodeKind::Blend { .. } => "blend",
        NodeKind::Envelope { .. } => "envelope",
        NodeKind::Mesh { .. } => "mesh",
        NodeKind::PlacedDocument { .. } => "placed",
        _ => return None,
    })
}

/// The pieces of a path or a compound path; `None` for other objects and guides.
fn subpaths(n: &Node) -> Option<Vec<&craft_geom::SubPath>> {
    match &n.kind {
        NodeKind::Path { path, guide: false, .. } => Some(path.subpaths.iter().collect()),
        NodeKind::Compound { children, .. } => Some(children.iter().filter_map(|c| c.path_data()).flat_map(|pd| &pd.subpaths).collect()),
        _ => None,
    }
}

/// `layer`: the layer or sublayer `within: "layer"` means; `None` (absent or null) for the current
/// one. A dialog passes the layer that was current when it opened, so its previews and OK agree.
fn layer_param(s: &Session, p: &Value, cmd: &str) -> Result<Option<NodeId>> {
    let Some(v) = p.get("layer").filter(|v| !v.is_null()) else { return Ok(None) };
    let id = v.as_u64().map(NodeId).ok_or_else(|| bad(cmd, "`layer` must be a layer id"))?;
    if !s.doc()?.doc.node(id).is_some_and(Node::is_layer) {
        return Err(bad(cmd, format!("no layer {}", id.0)));
    }
    Ok(Some(id))
}

/// The bounds of the artboard `within: "artboard"` means: `artboard` (an index, refused when there
/// is no such artboard), else the active one. Replace This Match passes the artboard the matches
/// were found on, so its journal entry replays on that artboard whichever is active by then.
fn board_param(s: &Session, p: &Value, cmd: &str) -> Result<Option<Rect>> {
    let st = s.doc()?;
    let d = &st.doc;
    if let Some(i) = artboard_at(d, p, "artboard", cmd)? {
        return Ok(Some(d.artboards[i].rect));
    }
    Ok(st.active_artboard.or(d.opened_artboard).and_then(|id| d.artboards.iter().find(|a| a.id == id)).or(d.artboards.first()).map(|a| a.rect))
}

/// A `[min, max]` criterion: absent or null is none; either end may be null for no limit.
fn range_param(p: &Value, key: &str, cmd: &str) -> Result<Option<(f64, f64)>> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let wrong = || bad(cmd, format!("`{key}` must be [min, max], each a number or null"));
    let [lo, hi] = v.as_array().map(Vec::as_slice).ok_or_else(wrong)? else { return Err(wrong()) };
    let end = |e: &Value, none: f64| if e.is_null() { Some(none) } else { e.as_f64().filter(|x| x.is_finite()) };
    let (lo, hi) = (end(lo, f64::NEG_INFINITY).ok_or_else(wrong)?, end(hi, f64::INFINITY).ok_or_else(wrong)?);
    if lo > hi {
        return Err(bad(cmd, format!("`{key}`: min is more than max")));
    }
    Ok(Some((lo, hi)))
}

/// `addon.select.find`: select the objects that meet every criterion given.
fn find(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "addon.select.find";
    let cmd = C;
    let within = text_param(p, "within", C)?.unwrap_or("document");
    if !SHAPE_SCOPES.contains(&within) {
        return Err(bad(C, "`within` must be document, artboard, layer or selection"));
    }
    let kind = text_param(p, "kind", C)?.unwrap_or("any");
    if !FIND_KINDS.contains(&kind) {
        return Err(bad(C, "`kind` must be any, path, compoundPath, group, text, image, symbol, blend, envelope, mesh or placed"));
    }
    let mode = text_param(p, "mode", C)?.unwrap_or("set");
    if !["set", "add", "remove"].contains(&mode) {
        return Err(bad(C, "`mode` must be set, add or remove"));
    }
    let flag = |key: &str| -> Result<Option<bool>> {
        match p.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(bad(C, format!("`{key}` must be true, false or null"))),
        }
    };
    let (closed, effects, clipped) = (flag("closed")?, flag("effects")?, flag("clipped")?);
    let anchors = range_param(p, "anchors", C)?;
    let length = range_param(p, "length", C)?;
    let width = range_param(p, "width", C)?;
    let height = range_param(p, "height", C)?;
    let opacity = range_param(p, "opacity", C)?;
    let blend = match text_param(p, "blend", C)? {
        None => None,
        Some(b) => Some(vectorcraft_color::BlendMode::parse(b).ok_or_else(|| bad(C, format!("unknown blend mode `{b}`")))?),
    };
    let name = text_param(p, "name", C)?.map(str::to_lowercase);

    let st = s.doc()?;
    let d = &st.doc;
    let symbols = d.symbol_boxes();
    // Only a search on an artboard needs one: for another scope `artboard` is not looked at.
    let board = if within == "artboard" { board_param(s, p, cmd)? } else { None };
    // Only a search within a layer needs one: for another scope `layer` is not looked at.
    let layer = if within == "layer" { layer_param(s, p, cmd)?.or_else(|| st.current_layer()) } else { None };
    let selected: HashSet<NodeId> = st.selection.objects.iter().copied().collect();
    let inside = |id: NodeId| match within {
        "artboard" => board.is_some_and(|r| d.node(id).is_some_and(|n| on_artboard(n, &symbols, r))),
        "layer" => layer.is_some_and(|l| d.ancestry(id).is_some_and(|a| a.contains(&l))),
        "selection" => d.ancestry(id).is_some_and(|a| a.iter().any(|i| selected.contains(i))) || selected.contains(&id),
        _ => true,
    };
    let in_range = |r: Option<(f64, f64)>, v: Option<f64>| r.is_none_or(|(lo, hi)| v.is_some_and(|v| v >= lo - 1e-9 && v <= hi + 1e-9));
    let meets = |n: &Node| -> bool {
        let Some(k) = kind_of(n) else { return false };
        if (kind == "any" && k == "group") || (kind != "any" && kind != k) || !inside(n.id) {
            return false;
        }
        let subs = subpaths(n);
        if let Some(want) = closed
            && subs.as_ref().is_none_or(|v| v.iter().all(|sp| sp.closed) != want)
        {
            return false;
        }
        let count = subs.as_ref().map(|v| v.iter().map(|sp| sp.anchors.len()).sum::<usize>() as f64);
        let long = || subs.as_ref().map(|v| v.iter().map(|sp| craft_geom::PathData::single((*sp).clone()).length()).sum::<f64>());
        let b = n.geometric_bounds_with(&symbols);
        in_range(anchors, count)
            && (length.is_none() || in_range(length, long()))
            && in_range(width, b.map(|b| b.width()))
            && in_range(height, b.map(|b| b.height()))
            // Opacity is kept as a 32-bit fraction: compare in percent at that precision.
            && opacity.is_none_or(|(lo, hi)| {
                let v = f64::from(n.opacity) * 100.0;
                v >= lo - 1e-4 && v <= hi + 1e-4
            })
            && blend.is_none_or(|m| n.blend == m)
            && name.as_ref().is_none_or(|want| n.name.as_ref().is_some_and(|have| have.to_lowercase().contains(want.as_str())))
            && effects.is_none_or(|want| n.appearance.effects.is_empty() != want)
            && clipped.is_none_or(|want| {
                let inside_clip = d
                    .ancestry(n.id)
                    .is_some_and(|a| a.iter().any(|i| *i != n.id && matches!(d.node(*i).map(|x| &x.kind), Some(NodeKind::Group { clip: true, .. }))));
                inside_clip == want
            })
    };
    let mut found: Vec<NodeId> = vec![];
    super::super::select::walk_selectable(d, st.isolation, |n| {
        if meets(n) {
            found.push(n.id);
        }
        matches!(n.kind, NodeKind::Layer { .. } | NodeKind::Group { .. })
    });
    // A group inside another one found goes with it.
    let set: HashSet<NodeId> = found.iter().copied().collect();
    found.retain(|id| !d.ancestry(*id).is_some_and(|a| a.iter().any(|i| *i != *id && set.contains(i))));
    let count = found.len();
    s.select(|_, sel| match mode {
        "add" => sel.add_all(found),
        "remove" => sel.remove_all(found),
        _ => sel.set(found),
    })?;
    Ok(json!({ "count": count, "selected": s.doc()?.selection.objects.len() }))
}

/// What a saved Select Matching Shapes search keeps.
const SELECT_SETTINGS: [&str; 9] = ["within", "scaling", "rotation", "reversal", "mirror", "tolerance", "sameFill", "sameStroke", "mode"];
/// What a saved Replace Matching Shapes search keeps.
const REPLACE_SETTINGS: [&str; 17] = [
    "within",
    "scaling",
    "rotation",
    "reversal",
    "mirror",
    "tolerance",
    "sameFill",
    "sameStroke",
    "keep",
    "pick",
    "seed",
    "keepPaint",
    "keepTransparency",
    "scale",
    "angle",
    "placeAt",
    "findOnly",
];
/// The most shape searches kept, and the longest name.
pub const MAX_SHAPE_SEARCHES: usize = 20;
const MAX_SEARCH_NAME: usize = 64;

/// `addon.select.shapeSearches`: the saved searches and the last settings.
fn shape_searches(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "searches": s.prefs.shape_searches, "last": s.prefs.shape_search_last }))
}

/// Checks `settings` as the command of `kind` checks its params; returns them.
fn checked_settings(kind: &str, settings: Option<&Value>, cmd: &str) -> Result<serde_json::Map<String, Value>> {
    let keys: &[&str] = match kind {
        "select" => &SELECT_SETTINGS,
        "replace" => &REPLACE_SETTINGS,
        _ => return Err(bad(cmd, "`kind` must be select or replace")),
    };
    let map = settings.and_then(Value::as_object).ok_or_else(|| bad(cmd, "`settings` must be an object"))?;
    if let Some(k) = map.keys().find(|k| !keys.contains(&k.as_str())) {
        return Err(bad(cmd, format!("`settings.{k}` is not a setting of {kind}")));
    }
    let p = Value::Object(map.clone());
    for k in ["scaling", "rotation", "reversal", "mirror", "sameFill", "sameStroke", "keep", "keepPaint", "keepTransparency", "findOnly"] {
        switch_or(&p, k, false, cmd)?;
    }
    let within = text_param(&p, "within", cmd)?.unwrap_or("document");
    if !SHAPE_SCOPES.contains(&within) {
        return Err(bad(cmd, "`within` must be document, artboard, layer or selection"));
    }
    if !(0.0..=SHAPE_TOLERANCE_MAX).contains(&number_or(&p, "tolerance", 0.1, cmd)?) {
        return Err(bad(cmd, "`tolerance` must be 0 to 100 pt"));
    }
    if !["set", "add", "remove"].contains(&text_param(&p, "mode", cmd)?.unwrap_or("set")) {
        return Err(bad(cmd, "`mode` must be set, add or remove"));
    }
    if !PICKS.contains(&text_param(&p, "pick", cmd)?.unwrap_or("whole")) {
        return Err(bad(cmd, "`pick` must be whole, inOrder, reversed, random or randomOnce"));
    }
    if !PLACES.contains(&text_param(&p, "placeAt", cmd)?.unwrap_or("shape")) {
        return Err(bad(cmd, "`placeAt` must be shape, anchors, firstAnchor, lastAnchor or handles"));
    }
    if !(1.0..=10_000.0).contains(&number_or(&p, "scale", 100.0, cmd)?) {
        return Err(bad(cmd, "`scale` must be 1 to 10000 %"));
    }
    if !(-360.0..=360.0).contains(&number_or(&p, "angle", 0.0, cmd)?) {
        return Err(bad(cmd, "`angle` must be -360 to 360 degrees"));
    }
    super::super::menucmds::whole_or(&p, "seed", 0, cmd)?;
    Ok(map.clone())
}

/// `addon.select.saveShapeSearch`: save settings by name, or as the last settings of their kind.
fn save_shape_search(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "addon.select.saveShapeSearch";
    let kind = text_param(p, "kind", C)?.ok_or_else(|| bad(C, "missing `kind`"))?.to_owned();
    let settings = checked_settings(&kind, p.get("settings"), C)?;
    let name = match p.get("name").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => {
            let n = v.as_str().map(str::trim).ok_or_else(|| bad(C, "`name` must be text"))?;
            if n.is_empty() || n.chars().count() > MAX_SEARCH_NAME {
                return Err(bad(C, "`name` must be 1 to 64 characters"));
            }
            Some(n.to_owned())
        }
    };
    match &name {
        None => {
            s.prefs.shape_search_last.insert(kind.clone(), settings);
        }
        Some(n) => {
            let search = crate::ShapeSearch { name: n.clone(), kind: kind.clone(), settings };
            let list = &mut s.prefs.shape_searches;
            match list.iter().position(|x| x.name == *n) {
                Some(i) => list[i] = search,
                None if list.len() >= MAX_SHAPE_SEARCHES => {
                    return Err(bad(C, "20 shape searches are saved already: delete one first"));
                }
                None => list.push(search),
            }
        }
    }
    let mut r = json!({ "kind": kind, "count": s.prefs.shape_searches.len() });
    if let Some(n) = name {
        r["name"] = json!(n);
    }
    Ok(r)
}

/// `addon.select.deleteShapeSearch`: delete a saved search.
fn delete_shape_search(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "addon.select.deleteShapeSearch";
    let name = text_param(p, "name", C)?.ok_or_else(|| bad(C, "missing `name`"))?.to_owned();
    let at = s.prefs.shape_searches.iter().position(|x| x.name == name).ok_or_else(|| bad(C, format!("no shape search named `{name}`")))?;
    s.prefs.shape_searches.remove(at);
    Ok(json!({ "deleted": name, "count": s.prefs.shape_searches.len() }))
}

/// `addon.select.byArtboards`: select the objects Select All takes that overlap, lie inside or lie
/// outside the chosen artboards.
fn by_artboards(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "addon.select.byArtboards";
    let relation = text_param(p, "relation", C)?.unwrap_or("overlap");
    if !RELATIONS.contains(&relation) {
        return Err(bad(C, "`relation` must be overlap, inside or outside"));
    }
    let listed = p.get("artboards").ok_or_else(|| bad(C, "missing `artboards`"))?;
    if listed.as_array().is_some_and(Vec::is_empty) {
        return Err(bad(C, "choose at least one artboard"));
    }
    let st = s.doc()?;
    let rects: Vec<_> =
        listed_artboards(&st.doc, listed, "artboards", C)?.into_iter().filter_map(|i| st.doc.artboards.get(i)).map(|a| a.rect).collect();
    let symbols = st.doc.symbol_boxes();
    let ids: Vec<NodeId> = selectable(&st.doc, st.isolation)
        .into_iter()
        .filter(|id| {
            let Some(n) = st.doc.node(*id) else { return false };
            match relation {
                "inside" => n.geometric_bounds_with(&symbols).is_some_and(|b| {
                    rects.iter().any(|r| {
                        vectorcraft_doc::artboard_holds(*r, Point::new(b.x0, b.y0)) && vectorcraft_doc::artboard_holds(*r, Point::new(b.x1, b.y1))
                    })
                }),
                "outside" => !rects.iter().any(|r| on_artboard(n, &symbols, *r)),
                _ => rects.iter().any(|r| on_artboard(n, &symbols, *r)),
            }
        })
        .collect();
    s.select(|_, sel| sel.set(ids))?;
    Ok(json!({ "count": s.doc()?.selection.objects.len() }))
}

/// The paths that draw the same outline as a sample, as `addon.select.byShape` finds them.
struct Matches {
    sample: NodeId,
    /// Each path found (the sample among them), with the transform laying the sample over it.
    found: Vec<(NodeId, Affine)>,
    /// Paths and compound paths not compared: more than 64 pieces, or a piece without length.
    skipped: usize,
}

/// The paths matching the sample, for `addon.select.byShape` and `addon.select.replaceByShape`
/// (`cmd`, for errors): the sample is `sample`, else `default_sample`.
fn matching(s: &Session, p: &Value, default_sample: Option<NodeId>, cmd: &str) -> Result<Matches> {
    use craft_pathops::addons::same_shape::{MAX_PIECES, Outline, SameShape, fit_pieces};
    let within = text_param(p, "within", cmd)?.unwrap_or("document");
    if !SHAPE_SCOPES.contains(&within) {
        return Err(bad(cmd, "`within` must be document, artboard, layer or selection"));
    }
    let tolerance = number_or(p, "tolerance", 0.1, cmd)?;
    if !(0.0..=SHAPE_TOLERANCE_MAX).contains(&tolerance) {
        return Err(bad(cmd, "`tolerance` must be 0 to 100 pt"));
    }
    let opts = SameShape {
        scaling: switch_or(p, "scaling", true, cmd)?,
        rotation: switch_or(p, "rotation", false, cmd)?,
        reversal: switch_or(p, "reversal", true, cmd)?,
        mirror: switch_or(p, "mirror", false, cmd)?,
        tolerance,
    };
    let (same_fill, same_stroke) = (switch_or(p, "sameFill", false, cmd)?, switch_or(p, "sameStroke", false, cmd)?);
    let tint = s.prefs.select_same_tint_percent;
    let st = s.doc()?;
    let d = &st.doc;
    // The pieces of a path or a compound path, each subpath with some length; none for a guide, or
    // with too many pieces or a piece without length.
    let pieces = |id: NodeId| -> Option<Vec<Outline>> {
        let subs: Vec<&craft_geom::SubPath> = match d.node(id).map(|n| &n.kind) {
            Some(NodeKind::Path { path, guide: false, .. }) => path.subpaths.iter().collect(),
            Some(NodeKind::Compound { children, .. }) => children.iter().filter_map(|c| c.path_data()).flat_map(|pd| &pd.subpaths).collect(),
            _ => return None,
        };
        if subs.is_empty() || subs.len() > MAX_PIECES {
            return None;
        }
        subs.into_iter().map(|sp| if sp.anchors.len() >= 2 { Outline::of(sp) } else { None }).collect()
    };
    let sample = match p.get("sample").filter(|v| !v.is_null()) {
        Some(v) => {
            let id = v.as_u64().map(NodeId).ok_or_else(|| bad(cmd, "`sample` must be an object id"))?;
            if d.node(id).is_none() {
                return Err(bad(cmd, format!("no object {}", id.0)));
            }
            id
        }
        None => match (default_sample, st.selection.objects.as_slice()) {
            (Some(id), _) | (None, &[id]) => id,
            (None, []) => return Err(bad(cmd, "select the path whose shape to look for, or give `sample`")),
            (None, _) => return Err(bad(cmd, "select only the path whose shape to look for, or give `sample`")),
        },
    };
    let sample_pieces =
        pieces(sample).ok_or_else(|| bad(cmd, "the sample must be a path or a compound path of at most 64 pieces, each with some length"))?;
    // The paint asked to be the same as the sample's, as Select › Same compares it.
    let sample_node = d.node(sample).ok_or_else(|| bad(cmd, format!("no object {}", sample.0)))?;
    let (fill, (stroke, weight)) = (fill_of(sample_node), stroke_of(sample_node));
    let painted_alike = |n: &Node| {
        let (s, w) = stroke_of(n);
        (!same_fill || same_paint(&fill, &fill_of(n), tint))
            && (!same_stroke || (same_paint(&stroke, &s, tint) && (stroke.is_none() || (weight - w).abs() < 1e-9)))
    };
    let symbols = d.symbol_boxes();
    // Only a search on an artboard needs one: for another scope `artboard` is not looked at.
    let board = if within == "artboard" { board_param(s, p, cmd)? } else { None };
    // Only a search within a layer needs one: for another scope `layer` is not looked at.
    let layer = if within == "layer" { layer_param(s, p, cmd)?.or_else(|| st.current_layer()) } else { None };
    let selected: HashSet<NodeId> = st.selection.objects.iter().copied().collect();
    let inside = |id: NodeId| match within {
        "artboard" => board.is_some_and(|r| d.node(id).is_some_and(|n| on_artboard(n, &symbols, r))),
        "layer" => layer.is_some_and(|l| d.ancestry(id).is_some_and(|a| a.contains(&l))),
        "selection" => d.ancestry(id).is_some_and(|a| a.iter().any(|i| selected.contains(i))),
        _ => true,
    };
    let (mut found, mut skipped) = (vec![], 0usize);
    super::super::select::walk_selectable(d, st.isolation, |n| match &n.kind {
        // A compound path's members make one shape together: compared as a whole, not one by one.
        NodeKind::Path { guide: false, .. } | NodeKind::Compound { .. } => {
            if inside(n.id) && painted_alike(n) {
                match pieces(n.id) {
                    Some(o) => found.extend(fit_pieces(&sample_pieces, &o, &opts).map(|fit| (n.id, fit))),
                    None => skipped += 1,
                }
            }
            false
        }
        _ => true,
    });
    Ok(Matches { sample, found, skipped })
}

fn by_shape(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "addon.select.byShape";
    let mode = text_param(p, "mode", C)?.unwrap_or("set");
    if !["set", "add", "remove"].contains(&mode) {
        return Err(bad(C, "`mode` must be set, add or remove"));
    }
    let Matches { sample, found, skipped } = matching(s, p, None, C)?;
    let found: Vec<NodeId> = found.into_iter().map(|(id, _)| id).collect();
    let count = found.len();
    s.select(|_, sel| match mode {
        "add" => sel.add_all(found),
        "remove" => sel.remove_all(found),
        _ => sel.set(found),
    })?;
    Ok(json!({ "count": count, "selected": s.doc()?.selection.objects.len(), "sample": sample.0, "skipped": skipped }))
}

/// `addon.select.step`: select the next or previous of `ids` on its own.
fn step(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "addon.select.step";
    let back = match text_param(p, "direction", C)?.unwrap_or("next") {
        "next" => false,
        "previous" => true,
        _ => return Err(bad(C, "`direction` must be next or previous")),
    };
    let listed = p.get("ids").and_then(Value::as_array).ok_or_else(|| bad(C, "`ids` must be an array of object ids"))?;
    let guides_locked = s.guides_locked();
    let st = s.doc()?;
    let locks = st.doc.locked_artboards();
    let mut ids: Vec<NodeId> = Vec::new();
    let mut seen: HashSet<NodeId> = HashSet::with_capacity(listed.len());
    for v in listed {
        let id = NodeId(v.as_u64().ok_or_else(|| bad(C, "`ids` must be an array of object ids"))?);
        // What the selection can't hold is left out too: a path made into a guide while guides are locked.
        let held = st.doc.node(id).is_some_and(|n| !(guides_locked && n.is_guide()));
        if seen.insert(id) && held && is_selectable(&st.doc, st.isolation, &locks, id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return Err(bad(C, "none of these objects is left to select"));
    }
    let n = ids.len();
    let at = match st.selection.objects.as_slice() {
        [one] => ids.iter().position(|id| id == one),
        _ => None,
    };
    let i = match (at, back) {
        (Some(i), false) => (i + 1) % n,
        (Some(i), true) => (i + n - 1) % n,
        (None, false) => 0,
        (None, true) => n - 1,
    };
    let id = ids[i];
    let b = st.doc.node(id).and_then(|node| node.geometric_bounds_with(&st.doc.symbol_boxes()));
    s.select(|_, sel| sel.set(vec![id]))?;
    Ok(json!({ "id": id.0, "index": i + 1, "count": n, "bounds": b.map(|b| [b.x0, b.y0, b.x1, b.y1]) }))
}

/// `addon.select.randomPart`: keep a random part of the selected objects, the same part for the
/// same seed.
fn random_part(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "addon.select.randomPart";
    let percent = number_or(p, "percent", 50.0, C)?;
    if !(1.0..=100.0).contains(&percent) {
        return Err(bad(C, "`percent` must be from 1 to 100"));
    }
    let seed = super::super::menucmds::whole_or(p, "seed", 0, C)?;
    let objects = s.doc()?.selection.objects.clone();
    let of = objects.len();
    if of == 0 {
        return Err(bad(C, "select the objects to keep a part of"));
    }
    let kept = ((of as f64 * percent / 100.0).round() as usize).clamp(1, of);
    let mut order: Vec<usize> = (0..of).collect();
    vectorcraft_color::recolor::Rng::new(seed).shuffle(&mut order);
    let keep: HashSet<NodeId> = order[..kept].iter().map(|i| objects[*i]).collect();
    let gone: Vec<NodeId> = objects.iter().copied().filter(|id| !keep.contains(id)).collect();
    s.select(|_, sel| sel.remove_all(gone))?;
    Ok(json!({ "kept": kept, "of": of }))
}

/// `addon.select.replaceByShape`: a copy of the replacement art on each other path drawing the
/// sample's shape, laid over it as the sample is laid over that path.
fn replace_by_shape(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "addon.select.replaceByShape";
    let keep = switch_or(p, "keep", false, C)?;
    let strokes = super::arrange::scale_strokes(s, p, C)?;
    let (default_sample, replacement) = match p.get("replacement").filter(|v| !v.is_null()) {
        Some(v) => {
            let id = v.as_u64().map(NodeId).ok_or_else(|| bad(C, "`replacement` must be an object id"))?;
            match s.doc()?.doc.node(id) {
                None => return Err(bad(C, format!("no object {}", id.0))),
                // A ruler guide or a layer can't go in a path's place inside a group.
                Some(n) if n.is_ruler_guide() || n.is_layer() => return Err(bad(C, "the replacement must be art, not a ruler guide or a layer")),
                Some(_) => {}
            }
            (None, id)
        }
        None => match selected_roots(s)?.as_slice() {
            [sample, top] => (Some(*sample), *top),
            _ => {
                return Err(bad(C, "select the path whose shape to look for and the art to put in its place above it, or give `replacement`"));
            }
        },
    };
    let pick = text_param(p, "pick", C)?.unwrap_or("whole");
    if !PICKS.contains(&pick) {
        return Err(bad(C, "`pick` must be whole, inOrder, reversed, random or randomOnce"));
    }
    let seed = super::super::menucmds::whole_or(p, "seed", 0, C)?;
    // A position, kept whole on every target: only a member's index is a `usize`.
    let pick_from: u64 = super::super::menucmds::whole_or(p, "pickFrom", 0, C)?;
    let keep_paint = switch_or(p, "keepPaint", false, C)?;
    let find_only = switch_or(p, "findOnly", false, C)?;
    let keep_transparency = switch_or(p, "keepTransparency", false, C)?;
    let scale = number_or(p, "scale", 100.0, C)?;
    if !(1.0..=10_000.0).contains(&scale) {
        return Err(bad(C, "`scale` must be 1 to 10000 %"));
    }
    let angle = number_or(p, "angle", 0.0, C)?;
    if !(-360.0..=360.0).contains(&angle) {
        return Err(bad(C, "`angle` must be -360 to 360 degrees"));
    }
    let place_at = text_param(p, "placeAt", C)?.unwrap_or("shape");
    if !PLACES.contains(&place_at) {
        return Err(bad(C, "`placeAt` must be shape, anchors, firstAnchor, lastAnchor or handles"));
    }
    let m = matching(s, p, default_sample, C)?;
    if m.sample == replacement {
        return Err(bad(C, "the replacement must be other art than the sample"));
    }
    let d = &s.doc()?.doc;
    // The sample stays, as do paths inside the replacement art and objects that hold the sample or
    // the art (removing them would remove it). A clipping path stays too: art put in its slot would
    // clip, not show.
    let holds = |id: NodeId, inner: NodeId| d.ancestry(inner).is_some_and(|up| up.contains(&id));
    let masks = clip_masks(d);
    let places: Vec<(NodeId, Affine)> = m
        .found
        .into_iter()
        .filter(|(id, _)| {
            *id != m.sample
                && !holds(replacement, *id)
                && !holds(*id, replacement)
                && !holds(*id, m.sample)
                && !masks.contains(id)
                && !matches!(d.node(*id).map(|n| &n.kind), Some(NodeKind::Path { clipping: true, .. }))
        })
        .collect();
    if places.is_empty() {
        return Err(bad(C, "no other path draws the sample's shape"));
    }
    // Only some of the paths found, when `only` names them.
    let places: Vec<(NodeId, Affine)> = match p.get("only").filter(|v| !v.is_null()) {
        Some(_) => {
            let only: HashSet<NodeId> = checked_ids_param(s, p, "only", C)?.into_iter().collect();
            let left: Vec<(NodeId, Affine)> = places.into_iter().filter(|(id, _)| only.contains(id)).collect();
            if left.is_empty() {
                return Err(bad(C, "none of the objects in `only` draws the sample's shape"));
            }
            left
        }
        None => places,
    };
    // Each place with the art put there: the whole replacement, or one member of it moved so its
    // centre is where the group's was; with each member used once, the places past the last get none.
    // The art is shared, not copied, until the edit makes each copy.
    let mut placed: Vec<(NodeId, Affine, Option<Arc<Node>>)> = Vec::with_capacity(places.len());
    // Where the member picks stop: `pickFrom` for the next run to go on from.
    let mut pick_next = pick_from;
    let symbols = d.symbol_boxes();
    let art_centre = d.node(replacement).and_then(|n| n.geometric_bounds_with(&symbols)).map(|b| b.center());
    // The extra scale and turn, about the art's centre, before the art is laid over each path.
    let extra = match art_centre {
        Some(c) => {
            Affine::translate(c.to_vec2()) * Affine::rotate(-angle.to_radians()) * Affine::scale(scale / 100.0) * Affine::translate(-c.to_vec2())
        }
        None => Affine::IDENTITY,
    };
    // Where copies go: laid over each path as the art lies over the sample, or with the art's centre
    // on points of the path, turned to run along it there.
    let places: Vec<(NodeId, Affine)> = if place_at == "shape" {
        places
    } else {
        let c = art_centre.unwrap_or_default().to_vec2();
        let mut out = vec![];
        for (id, _) in &places {
            // Every piece of a path or compound path, in order: the first anchor is the first piece's
            // first, the last the last piece's last.
            let Some(pieces) = d.node(*id).and_then(subpaths) else { continue };
            let points: Vec<(Point, craft_geom::Vec2)> = match place_at {
                "firstAnchor" => pieces.first().map(|sp| points_on(sp, place_at)).unwrap_or_default(),
                "lastAnchor" => pieces.last().map(|sp| points_on(sp, place_at)).unwrap_or_default(),
                _ => pieces.iter().flat_map(|sp| points_on(sp, place_at)).collect(),
            };
            for (at, dir) in points {
                out.push((*id, Affine::translate(at.to_vec2()) * Affine::rotate(dir.atan2()) * Affine::translate(-c)));
            }
        }
        out
    };
    // Whether a place got no member because each was used once already.
    let mut used_up = false;
    if pick == "whole" {
        let n = d.node(replacement).cloned().map(Arc::new);
        placed.extend(places.iter().map(|(id, fit)| (*id, *fit * extra, n.clone())));
    } else {
        let group = d.node(replacement);
        let members = match group.map(|n| &n.kind) {
            Some(NodeKind::Group { clip: false, children }) if !children.is_empty() => children,
            _ => return Err(bad(C, "to place one member at a time, the replacement must be a group (not a clipping group)")),
        };
        let centre = group.and_then(|g| g.geometric_bounds_with(&symbols)).map(|b| b.center());
        let count = members.len();
        let mut rng = vectorcraft_color::recolor::Rng::new(seed);
        let mut once: Vec<usize> = (0..count).collect();
        rng.shuffle(&mut once);
        // Each copy takes a position, and the next run goes on after the last: all of them must count.
        // With each member used once already, no copy takes one.
        let used_up_already = pick == "randomOnce" && pick_from >= count as u64;
        if !used_up_already && pick_from.checked_add(places.len() as u64).is_none() {
            return Err(bad(C, "`pickFrom` leaves no room to count the positions after it"));
        }
        let count_u64 = count as u64;
        for (j, (id, fit)) in places.iter().enumerate() {
            // Only saturates when every member is used already, and then no copy takes a position.
            let k = pick_from.saturating_add(j as u64);
            // Children run bottom first; "in order" starts at the top member.
            let i = match pick {
                "inOrder" => Some(count - 1 - (k % count_u64) as usize),
                "reversed" => Some((k % count_u64) as usize),
                // Each position draws its own pick, so a run goes on from any position at once.
                "random" => {
                    Some((vectorcraft_color::recolor::Rng::new(seed ^ k.wrapping_mul(0xD1B5_4A32_D192_ED03)).next_u64() % count_u64) as usize)
                }
                _ => usize::try_from(k).ok().and_then(|k| once.get(k).copied()),
            };
            let Some(member) = i.map(|i| &members[i]) else {
                used_up = true;
                continue;
            };
            // Only a position that put a copy moves on where the next run starts.
            pick_next = k + 1;
            let shift = match (centre, member.geometric_bounds_with(&symbols)) {
                (Some(c), Some(b)) => Affine::translate(c - b.center()),
                _ => Affine::IDENTITY,
            };
            placed.push((*id, *fit * extra * shift, Some(Arc::clone(member))));
        }
    }
    // Each member used once already: the paths past the last are left as they are, as documented.
    if placed.is_empty() && used_up {
        // Found only: no path would get a copy, so none is selected.
        if find_only {
            s.select(|_, sel| sel.set(vec![]))?;
        }
        return Ok(json!({ "count": 0, "ids": [], "sample": m.sample.0, "skipped": m.skipped, "pickNext": pick_next }));
    }
    if placed.iter().all(|(_, _, art)| art.is_none()) {
        return Err(bad(C, "the paths found have no point to put a copy on"));
    }
    // Found only: the paths that would get a copy, from the same plan the replacement uses.
    if find_only {
        let mut ids: Vec<NodeId> = vec![];
        let mut seen: HashSet<NodeId> = HashSet::new();
        for (id, _, art) in &placed {
            if art.is_some() && seen.insert(*id) {
                ids.push(*id);
            }
        }
        s.select(|_, sel| sel.set(ids.clone()))?;
        return Ok(
            json!({ "count": ids.len(), "ids": ids.iter().map(|i| i.0).collect::<Vec<_>>(), "sample": m.sample.0, "skipped": m.skipped, "pickNext": pick_next }),
        );
    }
    // The caller's (or a replay's) `patterns` and `corners`, with strokes as resolved.
    let mut q = p.clone();
    q["strokes"] = json!(strokes);
    let mut sc = scaling(s, &q);
    sc.patterns = transform_patterns(s, &q, &[replacement])?;
    let ids = s.edit("Replace Matching Shapes", |d, sel| {
        let mut items: Vec<(NodeId, Vec<Node>)> = Vec::with_capacity(placed.len());
        for (id, fit, art) in &placed {
            let Some(art) = art else { continue };
            let mut c = d.reid(art);
            transform_node(&mut c, *fit, sc, true);
            if let Some(found) = d.node(*id) {
                // A path placed takes the paint of the path it replaces: only its outline is the art's.
                if keep_paint && c.path_data().is_some() {
                    c.appearance = found.appearance.clone();
                }
                if keep_transparency {
                    c.opacity = found.opacity;
                    c.blend = found.blend;
                    c.isolate = found.isolate;
                    c.knockout = found.knockout;
                    c.knockout_shape = found.knockout_shape;
                }
            }
            // Copies on one path's points go beside it together.
            match items.last_mut() {
                Some((last, copies)) if last == id => copies.push(c),
                _ => items.push((*id, vec![c])),
            }
        }
        let out: Vec<NodeId> = items.iter().flat_map(|(_, c)| c.iter().map(|n| n.id)).collect();
        d.insert_beside(items, !keep)?;
        refresh_bounds_of(d, &out);
        sel.set(out.iter().copied());
        Ok(out)
    })?;
    Ok(
        json!({ "count": ids.len(), "ids": ids.iter().map(|i| i.0).collect::<Vec<_>>(), "sample": m.sample.0, "skipped": m.skipped, "pickNext": pick_next }),
    )
}

/// The clipping paths of `d`: the first object of each clip group or clipped layer, with what is
/// inside it (the members of a compound clipping path).
fn clip_masks(d: &vectorcraft_doc::Document) -> HashSet<NodeId> {
    let mut masks = HashSet::new();
    d.walk(|n| {
        if n.clips()
            && let Some(first) = n.children().and_then(|c| c.first())
        {
            first.walk(&mut |m| {
                masks.insert(m.id);
            });
        }
    });
    masks
}

/// The points of `sp` that copies go on for `place_at` (see [`PLACES`]), each with the direction
/// the path runs there: along the curve at a smooth anchor, across the line halving the corner at
/// a corner, and along the handle at a handle's end.
fn points_on(sp: &craft_geom::SubPath, place_at: &str) -> Vec<(Point, craft_geom::Vec2)> {
    let a = &sp.anchors;
    let n = a.len();
    if n == 0 {
        return vec![];
    }
    let unit = |v: craft_geom::Vec2| if v.hypot() > 1e-9 { v / v.hypot() } else { craft_geom::Vec2::ZERO };
    // The direction the path leaves anchor `i` and the one it arrives in.
    let out = |i: usize| {
        let next = if i + 1 < n {
            Some(&a[i + 1])
        } else if sp.closed {
            Some(&a[0])
        } else {
            None
        };
        // The first control point of the segment that differs from the anchor: the handle, else the
        // next anchor's incoming handle, else the next anchor (a straight segment).
        let p = a[i].p;
        let v = [Some(a[i].h_out), next.map(|b| b.h_in), next.map(|b| b.p)].into_iter().flatten().map(|q| q - p).find(|v| v.hypot() > 1e-9);
        unit(v.unwrap_or(craft_geom::Vec2::ZERO))
    };
    let into = |i: usize| {
        let prev = if i > 0 {
            Some(&a[i - 1])
        } else if sp.closed {
            Some(&a[n - 1])
        } else {
            None
        };
        let p = a[i].p;
        let v = [Some(a[i].h_in), prev.map(|b| b.h_out), prev.map(|b| b.p)].into_iter().flatten().map(|q| p - q).find(|v| v.hypot() > 1e-9);
        unit(v.unwrap_or(craft_geom::Vec2::ZERO))
    };
    let along = |i: usize| {
        let both = out(i) + into(i);
        if both.hypot() > 1e-9 {
            unit(both)
        } else if out(i).hypot() > 0.0 {
            out(i)
        } else {
            craft_geom::Vec2::new(1.0, 0.0)
        }
    };
    match place_at {
        "firstAnchor" => vec![(a[0].p, along(0))],
        "lastAnchor" => vec![(a[n - 1].p, along(n - 1))],
        "handles" => {
            a.iter().flat_map(|q| [q.h_in, q.h_out].map(move |h| (h, h - q.p))).filter(|(_, v)| v.hypot() > 1e-9).map(|(h, v)| (h, unit(v))).collect()
        }
        _ => (0..n).map(|i| (a[i].p, along(i))).collect(),
    }
}

/// The link statuses `p` asks for (`status`: one, or a list of them), each once.
fn link_statuses(p: &Value, cmd: &str) -> Result<Vec<&'static str>> {
    let given: Vec<&Value> = match p.get("status") {
        None | Some(Value::Null) => return Err(bad(cmd, "missing `status`: linked, embedded, missing or modified")),
        Some(Value::Array(v)) => v.iter().collect(),
        Some(v) => vec![v],
    };
    let mut out = vec![];
    for v in given {
        let s = v.as_str().ok_or_else(|| bad(cmd, "`status` must be linked, embedded, missing or modified, or a list of them"))?;
        let known =
            LINK_STATUSES.iter().find(|k| **k == s).ok_or_else(|| bad(cmd, format!("status `{s}`: linked, embedded, missing or modified")))?;
        if !out.contains(known) {
            out.push(*known);
        }
    }
    if out.is_empty() {
        return Err(bad(cmd, "choose at least one status"));
    }
    Ok(out)
}

/// The link status of every image object and placed document in the layers of `st`, as
/// `links.list` reports it (`ok` named `linked`), in stacking order (bottom first). Each file is
/// looked at once.
pub(crate) fn link_status_of_objects(st: &DocState) -> Vec<(NodeId, &'static str)> {
    let linked = statuses(st);
    let mut out = vec![];
    st.doc.walk(|n| {
        if matches!(n.kind, NodeKind::Image(_) | NodeKind::PlacedDocument(_)) {
            let status = match linked.get(&n.id).map(|(s, ..)| *s) {
                Some(Status::Ok) => "linked",
                Some(Status::Modified) => "modified",
                Some(Status::Missing) => "missing",
                None => "embedded",
            };
            out.push((n.id, status));
        }
    });
    out
}

/// Why object `id` of `st` can't be selected now ([`is_selectable`]): it is outside the isolated
/// group or layer, on a template layer, hidden (or inside something hidden), or locked (or inside
/// something locked, or on a locked artboard); `None` when it can be. `locks` is the document's
/// [`vectorcraft_doc::Document::locked_artboards`].
fn skip_reason(st: &DocState, locks: &LockedArtboards, id: NodeId) -> Option<&'static str> {
    let d = &st.doc;
    if is_selectable(d, st.isolation, locks, id) {
        return None;
    }
    let ancestry = d.ancestry(id).unwrap_or_default();
    // Outside the isolated container, or the isolated container itself (its art is what's taken).
    if let Some(c) = st.isolation.and_then(|i| d.node(i))
        && ancestry.iter().position(|i| *i == c.id).is_none_or(|at| at + 1 == ancestry.len() && c.is_container())
    {
        return Some("isolation");
    }
    let held: Vec<&Node> = ancestry.iter().filter_map(|i| d.node(*i)).collect();
    Some(if held.iter().any(|n| n.is_template()) {
        "template"
    } else if held.iter().any(|n| !n.visible) {
        "hidden"
    } else {
        // A locked object, group or layer, or the locked artboard that holds it.
        "locked"
    })
}

/// `addon.select.byLinkStatus`: select the images and placed documents whose link has one of the
/// statuses asked for (among `ids` when given), replacing the selection or adding to it, and list
/// those left out with the reason ([`skip_reason`]).
fn by_link_status(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "addon.select.byLinkStatus";
    let wanted = link_statuses(p, C)?;
    let add = switch_or(p, "add", false, C)?;
    let zoom = switch_or(p, "zoom", false, C)?;
    let only: Option<BTreeSet<NodeId>> = match p.get("ids") {
        None | Some(Value::Null) => None,
        Some(_) => Some(checked_ids_param(s, p, "ids", C)?.into_iter().collect()),
    };
    let st = s.doc()?;
    let locks = st.doc.locked_artboards();
    let (mut picked, mut skipped) = (vec![], vec![]);
    for (id, status) in link_status_of_objects(st) {
        if !wanted.contains(&status) || only.as_ref().is_some_and(|o| !o.contains(&id)) {
            continue;
        }
        match skip_reason(st, &locks, id) {
            None => picked.push(id),
            Some(reason) => skipped.push(json!({ "id": id.0, "reason": reason })),
        }
    }
    s.select(|_, sel| {
        if add {
            for id in &picked {
                sel.add(*id);
            }
        } else {
            sel.set(picked.iter().copied());
        }
    })?;
    let mut out = json!({ "count": picked.len(), "selected": picked.iter().map(|id| id.0).collect::<Vec<_>>(), "skipped": skipped });
    if zoom {
        out["zoom"] = json!(true);
    }
    Ok(out)
}

/// The anchor points of `path` that `refs` names, leaving out references to points it does not have.
fn on_path(path: &PathData, refs: &BTreeSet<AnchorRef>) -> BTreeSet<AnchorRef> {
    refs.iter().copied().filter(|&(si, ai)| path.subpaths.get(si).is_some_and(|sp| ai < sp.anchors.len())).collect()
}

/// The points at the ends of the segments `segments` of `path`.
fn segment_ends(path: &PathData, segments: &BTreeSet<AnchorRef>) -> BTreeSet<AnchorRef> {
    let mut ends = BTreeSet::new();
    for &(si, seg) in segments {
        if let Some(sp) = path.subpaths.get(si) {
            ends.extend([(si, seg), (si, (seg + 1) % sp.anchors.len().max(1))]);
        }
    }
    ends
}

/// Visits paths with anchors inside `n` in depth-first order until `visit` returns true.
/// Skips hidden and locked branches, a Shaper Group's original shapes, and locked guide paths.
fn any_path_inside(n: &Node, guides_locked: bool, visit: &mut impl FnMut(&Node) -> bool) -> bool {
    let originals = usize::from(n.extras().shaper.is_some());
    n.children().into_iter().flatten().skip(originals).filter(|c| c.visible && !c.locked).any(|c| match &c.kind {
        NodeKind::Path { path, guide, .. } => !(*guide && guides_locked) && path.anchors().next().is_some() && visit(c),
        NodeKind::Group { .. } | NodeKind::Compound { .. } => any_path_inside(c, guides_locked, visit),
        _ => false,
    })
}

/// Selected nodes whose ancestry is visible and unlocked, in selection order.
fn editable_point_selection(st: &DocState) -> impl Iterator<Item = &Node> {
    st.selection.objects.iter().filter_map(|&id| {
        let node = st.doc.node(id)?;
        let ancestors = st.doc.ancestry(id)?;
        ancestors.iter().all(|&id| st.doc.node(id).is_some_and(|n| n.visible && !n.locked)).then_some(node)
    })
}

/// Whether Edit Points Only has a path with anchors to act on in the selection.
pub fn selection_has_edit_points_target(s: &Session) -> bool {
    s.active().is_some_and(|st| {
        editable_point_selection(st).any(|n| match &n.kind {
            NodeKind::Path { path, .. } => path.anchors().next().is_some(),
            NodeKind::Group { .. } | NodeKind::Compound { .. } => any_path_inside(n, s.menu.guides_locked, &mut |_| true),
            _ => false,
        })
    })
}

/// `addon.select.editPointsOnly`: narrow the selection to the anchor points selected in it.
fn edit_points_only(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "addon.select.editPointsOnly";
    let keep_ends = match p.get("segmentEnds") {
        None => false,
        Some(value) => value.as_bool().ok_or_else(|| bad(C, "`segmentEnds` must be true or false"))?,
    };
    let guides_locked = s.guides_locked();
    let st = s.doc()?;
    let sel = &st.selection;
    if sel.objects.is_empty() {
        return Err(bad(C, "select anchor points or segments first"));
    }
    // Each path once, in selection order, with its points kept: `None` for all of them.
    let mut seen = HashSet::new();
    let explicit: HashSet<NodeId> = sel.objects.iter().copied().filter(|id| sel.anchors.contains_key(id)).collect();
    let mut kept: Vec<(NodeId, usize, Option<BTreeSet<AnchorRef>>)> = vec![];
    for n in editable_point_selection(st) {
        let id = n.id;
        match &n.kind {
            NodeKind::Path { path, .. } => {
                let Some(refs) = sel.anchors.get(&id) else {
                    let count = path.anchors().count();
                    if count > 0 && seen.insert(id) {
                        kept.push((id, count, None));
                    }
                    continue;
                };
                let mut picked = on_path(path, refs);
                if let Some(segments) = sel.segments.get(&id)
                    && !keep_ends
                {
                    let ends = segment_ends(path, segments);
                    picked.retain(|r| !ends.contains(r));
                }
                if !picked.is_empty() && seen.insert(id) {
                    kept.push((id, picked.len(), Some(picked)));
                }
            }
            NodeKind::Group { .. } | NodeKind::Compound { .. } => {
                any_path_inside(n, guides_locked, &mut |c| {
                    if !explicit.contains(&c.id) && seen.insert(c.id) {
                        kept.push((c.id, c.path_data().map_or(0, |path| path.anchors().count()), None));
                    }
                    false
                });
            }
            _ => {}
        }
    }
    let points: usize = kept.iter().map(|(_, n, _)| n).sum();
    let objects: Vec<NodeId> = kept.iter().map(|(id, ..)| *id).collect();
    let anchors: BTreeMap<NodeId, BTreeSet<AnchorRef>> = kept.into_iter().filter_map(|(id, _, set)| Some((id, set?))).collect();
    if objects.is_empty() {
        return Err(bad(C, "no anchor points are selected"));
    }
    let changed = objects != sel.objects || anchors != sel.anchors || !sel.segments.is_empty() || !sel.guides.is_empty();
    let count = objects.len();
    if changed {
        s.select(|_, sel| {
            let (key, key_anchor) = (sel.key.filter(|k| objects.contains(k)), sel.key_anchor);
            sel.set(objects);
            sel.anchors = anchors;
            sel.key = key;
            sel.key_anchor = key_anchor;
        })?;
    }
    Ok(json!({ "changed": changed, "count": count, "points": points }))
}
