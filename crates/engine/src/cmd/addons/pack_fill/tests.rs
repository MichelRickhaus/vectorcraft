use serde_json::{Value, json};
use vectorcraft_doc::{NodeId, NodeKind};

use crate::Session;

fn id(v: &Value) -> NodeId {
    NodeId(v["id"].as_u64().unwrap())
}

/// A 300 × 300 square to fill and two small pieces of art beside it, all selected.
fn setup() -> (Session, NodeId, [NodeId; 2]) {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
    let shape = id(&s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 300, "height": 300})).unwrap());
    let dot = id(&s.execute("shape.ellipse", &json!({"x": 400, "y": 20, "width": 10, "height": 10})).unwrap());
    let bar = id(&s.execute("shape.rectangle", &json!({"x": 450, "y": 20, "width": 20, "height": 6})).unwrap());
    s.execute("select.set", &json!({"ids": [shape.0, dot.0, bar.0]})).unwrap();
    (s, shape, [dot, bar])
}

/// The copies' boxes in the result group `g` (the hidden pieces and the shape, the first two
/// children, left out).
fn copies(s: &Session, g: NodeId) -> Vec<craft_geom::Rect> {
    let d = &s.doc().unwrap().doc;
    let kids = d.node(g).unwrap().children().unwrap().clone();
    let mut out = vec![];
    for c in kids.iter().skip(2) {
        match &c.kind {
            NodeKind::Group { children, clip: true } => out.extend(children.iter().skip(1).filter_map(|n| n.geometric_bounds())),
            _ => out.extend(c.geometric_bounds()),
        }
    }
    out
}

/// The pieces (hidden), the shape and the copies become one group in the shape's place; every copy's
/// centre is inside the shape; one undo puts everything back.
#[test]
fn the_shape_is_filled_with_copies_of_the_art_in_one_step() {
    let (mut s, shape, pieces) = setup();
    let undo = s.doc().unwrap().history.undo.len();
    let r = s.execute("addon.packFill.make", &json!({"copies": 20, "seed": 3})).unwrap();
    assert_eq!((r["placed"].clone(), r["asked"].clone()), (json!(40), json!(40)), "{r}");
    let g = id(&r);
    let d = &s.doc().unwrap().doc;
    let kids = d.node(g).unwrap().children().unwrap();
    assert_eq!(kids[1].id, shape, "the shape is above the hidden pieces");
    assert!(!kids[0].visible && kids[0].children().unwrap().iter().map(|n| n.id).eq(pieces), "the pieces are kept, hidden, at the bottom");
    assert_eq!(s.doc().unwrap().selection.objects, vec![g]);
    let boxes = copies(&s, g);
    assert_eq!(boxes.len(), 40);
    assert!(
        boxes.iter().all(|b| {
            let c = b.center();
            (0.0..=300.0).contains(&c.x) && (0.0..=300.0).contains(&c.y)
        }),
        "centres inside"
    );
    assert_eq!(s.doc().unwrap().history.undo.len(), undo + 1);
    s.execute("edit.undo", &json!({})).unwrap();
    let d = &s.doc().unwrap().doc;
    assert!(pieces.iter().all(|p| d.node(*p).is_some()) && d.node(g).is_none(), "one undo puts it back");
}

/// Kept apart by outline, no copy reaches past the shape; clipped, the copies sit in a clip group
/// cut by a copy of the shape.
#[test]
fn outlines_keep_copies_inside_and_clip_cuts_them_by_the_shape() {
    let (mut s, _, _) = setup();
    let r = s.execute("addon.packFill.make", &json!({"copies": 30, "method": "outlines", "scale": 300, "varyRotation": 90})).unwrap();
    let boxes = copies(&s, id(&r));
    assert!(boxes.iter().all(|b| b.x0 >= -0.01 && b.y0 >= -0.01 && b.x1 <= 300.01 && b.y1 <= 300.01), "{boxes:?}");
    s.execute("edit.undo", &json!({})).unwrap();
    let r = s.execute("addon.packFill.make", &json!({"copies": 5, "clip": true})).unwrap();
    let d = &s.doc().unwrap().doc;
    let kids = d.node(id(&r)).unwrap().children().unwrap().clone();
    assert!(matches!(&kids[2].kind, NodeKind::Group { clip: true, children } if children.len() == 11), "a clip group: the cut and 10 copies");
}

/// Nothing to fill with, only open paths, or bad values: refused, the document
/// as it was.
#[test]
fn the_fill_needs_a_closed_shape_and_art() {
    let (mut s, shape, _) = setup();
    s.execute("select.set", &json!({"ids": [shape.0]})).unwrap();
    assert!(s.execute("addon.packFill.make", &json!({})).is_err(), "no art");
    let open = id(&s.execute("path.create", &json!({"anchors": [{"x": 0, "y": 350}, {"x": 100, "y": 350}, {"x": 50, "y": 390}]})).unwrap());
    let line = id(&s.execute("path.create", &json!({"anchors": [{"x": 400, "y": 300}, {"x": 420, "y": 310}]})).unwrap());
    s.execute("select.set", &json!({"ids": [open.0, line.0]})).unwrap();
    assert!(s.execute("addon.packFill.make", &json!({})).is_err(), "an open path is no shape to fill");
    let dot = id(&s.execute("shape.ellipse", &json!({"x": 400, "y": 300, "width": 10, "height": 10})).unwrap());
    s.execute("select.set", &json!({"ids": [shape.0, dot.0]})).unwrap();
    for bad in [json!({"evenness": 11}), json!({"copies": 0}), json!({"opacity": [10]}), json!({"method": "random"}), json!({"seed": -1})] {
        assert!(s.execute("addon.packFill.make", &bad).is_err(), "{bad}");
    }
    assert!(s.doc().unwrap().doc.node(dot).is_some());
}

/// The ids of the copies in fill `g`.
fn copy_count(s: &Session, g: NodeId) -> usize {
    copies(s, g).len()
}

/// A fill keeps its settings: changing one makes the copies again in the same group, the others
/// staying; the same settings give the same copies; one undo per change.
#[test]
fn a_fill_can_be_changed_and_keeps_the_settings_not_given() {
    let (mut s, _, _) = setup();
    let g = id(&s.execute("addon.packFill.make", &json!({"copies": 10, "seed": 4, "varyRotation": 30})).unwrap());
    let first = copies(&s, g);
    let undo = s.doc().unwrap().history.undo.len();
    let r = s.execute("addon.packFill.edit", &json!({"copies": 15})).unwrap();
    assert_eq!(id(&r), g, "the same group");
    assert_eq!(copy_count(&s, g), 30);
    let params = s.doc().unwrap().doc.node(g).unwrap().pack_fill().unwrap().params.clone();
    assert_eq!((params["seed"].clone(), params["varyRotation"].clone(), params["copies"].clone()), (json!(4), json!(30), json!(15)));
    s.execute("addon.packFill.edit", &json!({"copies": 10})).unwrap();
    assert_eq!(copies(&s, g), first, "the same settings give the same copies");
    assert_eq!(s.doc().unwrap().history.undo.len(), undo + 2);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(copy_count(&s, g), 30);
    // Make with the fill alone selected changes it too (the dialog's OK).
    s.execute("select.set", &json!({"ids": [g.0]})).unwrap();
    let r = s.execute("addon.packFill.make", &json!({"copies": 2})).unwrap();
    assert_eq!((id(&r), copy_count(&s, g)), (g, 4));
    // Opacity null gives the art's own back.
    s.execute("addon.packFill.edit", &json!({"opacity": [10, 20]})).unwrap();
    s.execute("addon.packFill.edit", &json!({"opacity": null})).unwrap();
    assert!(s.doc().unwrap().doc.node(g).unwrap().pack_fill().unwrap().params.get("opacity").is_none());
}

/// Moved and scaled, a fill made again fills the shape where it is now, with copies of the
/// pieces at their new size; the hidden pieces don't count in the fill's bounds.
#[test]
fn a_moved_fill_is_made_again_where_it_is() {
    let (mut s, _, _) = setup();
    let g = id(&s.execute("addon.packFill.make", &json!({"copies": 10, "method": "outlines"})).unwrap());
    let b = s.doc().unwrap().doc.node(g).unwrap().geometric_bounds().unwrap();
    assert!(b.x1 <= 300.01 && b.y1 <= 300.01, "the pieces beside the shape don't count: {b:?}");
    s.execute("object.move", &json!({"dx": 1000, "dy": 0})).unwrap();
    s.execute("addon.packFill.edit", &json!({"seed": 9})).unwrap();
    let boxes = copies(&s, g);
    assert!(boxes.iter().all(|b| b.x0 >= 999.99 && b.x1 <= 1300.01), "{boxes:?}");
}

/// Release gives back the shape and the pieces as they were, the copies gone; Expand keeps the
/// shape and the copies as a plain group.
#[test]
fn release_and_expand() {
    let (mut s, shape, pieces) = setup();
    let g = id(&s.execute("addon.packFill.make", &json!({"copies": 5})).unwrap());
    let r = s.execute("addon.packFill.release", &json!({})).unwrap();
    let ids: Vec<u64> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert_eq!(ids, vec![shape.0, pieces[0].0, pieces[1].0]);
    let d = &s.doc().unwrap().doc;
    assert!(d.node(g).is_none() && ids.iter().all(|i| d.node(NodeId(*i)).is_some_and(|n| n.visible)));
    assert_eq!(d.node(pieces[0]).unwrap().geometric_bounds().unwrap().x0.round(), 400.0, "the piece where it was");
    s.execute("edit.undo", &json!({})).unwrap();
    s.execute("select.set", &json!({"ids": [g.0]})).unwrap();
    s.execute("addon.packFill.expand", &json!({})).unwrap();
    let n = s.doc().unwrap().doc.node(g).unwrap().clone();
    assert!(n.pack_fill().is_none() && n.extras().pack_fill.is_none());
    let kids = n.children().unwrap();
    assert_eq!((kids[0].id, kids.len()), (shape, 11), "the shape and 10 copies, no pieces");
    assert!(s.execute("addon.packFill.edit", &json!({})).is_err(), "no longer a fill");
}

/// The settings go into the file with the fill and come back.
#[test]
fn a_fill_is_saved_with_its_settings() {
    let (mut s, _, _) = setup();
    let g = id(&s.execute("addon.packFill.make", &json!({"copies": 3, "seed": 7})).unwrap());
    let n = s.doc().unwrap().doc.node(g).unwrap().clone();
    let back: vectorcraft_doc::Node = serde_json::from_value(serde_json::to_value(&n).unwrap()).unwrap();
    assert_eq!(back, n);
    assert_eq!(back.pack_fill().unwrap().params["seed"], json!(7));
}

/// Review: the copies' objects together are bounded, as Step and Repeat's are.
#[test]
fn a_fill_holding_too_many_objects_is_refused() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
    let shape = id(&s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 300, "height": 300})).unwrap());
    let dots: Vec<u64> =
        (0..30).map(|i| id(&s.execute("shape.ellipse", &json!({"x": 400 + i, "y": 20, "width": 2, "height": 2})).unwrap()).0).collect();
    s.execute("select.set", &json!({"ids": dots})).unwrap();
    let group = id(&s.execute("object.group", &json!({})).unwrap_or_else(|_| json!({"id": 0})));
    let group = if group.0 == 0 { s.doc().unwrap().selection.objects[0] } else { group };
    s.execute("select.set", &json!({"ids": [shape.0, group.0]})).unwrap();
    let e = s.execute("addon.packFill.make", &json!({"copies": 9999})).unwrap_err().to_string();
    assert!(e.contains("250000 objects"), "{e}");
}

/// Review: kept apart by outline, a stroke counts: a small path with a stroke wider than the shape
/// gets no copy.
#[test]
fn a_stroke_counts_in_the_outline() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
    let shape = id(&s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 100, "height": 100})).unwrap());
    let piece = id(&s.execute("shape.rectangle", &json!({"x": 300, "y": 20, "width": 10, "height": 10})).unwrap());
    s.execute("select.set", &json!({"ids": [piece.0]})).unwrap();
    s.execute("stroke.set", &json!({"weight": 100})).unwrap();
    s.execute("select.set", &json!({"ids": [shape.0, piece.0]})).unwrap();
    let r = s.execute("addon.packFill.make", &json!({"copies": 3, "method": "outlines"})).unwrap();
    assert_eq!(r["placed"], json!(0), "{r}");
}

/// Review: a fill whose pieces group was renamed is still a fill.
#[test]
fn a_renamed_pieces_group_keeps_the_fill() {
    let (mut s, _, _) = setup();
    let g = id(&s.execute("addon.packFill.make", &json!({"copies": 5, "seed": 3})).unwrap());
    let pieces = s.doc().unwrap().doc.node(g).unwrap().children().unwrap()[0].id;
    s.execute("object.setProps", &json!({"id": pieces.0, "name": "Sources"})).unwrap();
    s.execute("select.set", &json!({"ids": [g.0]})).unwrap();
    let r = s.execute("addon.packFill.edit", &json!({"id": g.0, "copies": 2})).unwrap();
    assert_eq!(r["asked"], json!(4), "{r}");
}

/// Review: the pieces count in the fill's bounds once their eye is on.
#[test]
fn visible_pieces_count_in_the_bounds() {
    let (mut s, _, _) = setup();
    let g = id(&s.execute("addon.packFill.make", &json!({"copies": 5, "seed": 3})).unwrap());
    let hidden = s.doc().unwrap().doc.node(g).unwrap().geometric_bounds().unwrap();
    assert!(hidden.x1 <= 300.5, "pieces left out while hidden: {hidden:?}");
    let pieces = s.doc().unwrap().doc.node(g).unwrap().children().unwrap()[0].id;
    s.execute("object.setProps", &json!({"id": pieces.0, "visible": true})).unwrap();
    let shown = s.doc().unwrap().doc.node(g).unwrap().geometric_bounds().unwrap();
    assert!(shown.x1 >= 469.5, "pieces counted once shown: {shown:?}");
}

/// Review: kept apart by outline, a copy of pixel-aligned art stays where it fits (no snap moves it
/// out of the shape).
#[test]
fn pixel_aligned_copies_stay_where_they_fit() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
    let shape = id(&s.execute("shape.rectangle", &json!({"x": 0.4, "y": 0.4, "width": 1.2, "height": 1.2})).unwrap());
    let unit = id(&s.execute("shape.rectangle", &json!({"x": 300, "y": 20, "width": 1, "height": 1})).unwrap());
    s.execute("select.set", &json!({"ids": [unit.0]})).unwrap();
    s.execute("stroke.set", &json!({"weight": 0})).unwrap_or_default();
    s.execute("object.setPixelAligned", &json!({"id": unit.0})).unwrap();
    s.execute("select.set", &json!({"ids": [shape.0, unit.0]})).unwrap();
    let r = s.execute("addon.packFill.make", &json!({"copies": 1, "seed": 58, "evenness": 1, "method": "outlines"})).unwrap();
    for b in copies(&s, id(&r)) {
        assert!(b.x0 >= 0.4 - 1e-9 && b.y0 >= 0.4 - 1e-9 && b.x1 <= 1.6 + 1e-9 && b.y1 <= 1.6 + 1e-9, "{b:?} out of the shape ({r})");
    }
}

/// Review: turned copies of stroked art that packing fitted are kept: only copies the pixel grid
/// moved are checked again (an axis-aligned painted box of a turned copy is larger than its outline).
#[test]
fn turned_stroked_copies_that_fit_are_kept() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
    let anchors: Vec<Value> = [(130.0, 100.0), (100.0, 130.0), (70.0, 100.0), (100.0, 70.0)].iter().map(|(x, y)| json!({"x": x, "y": y})).collect();
    let shape = id(&s.execute("path.create", &json!({"anchors": anchors, "closed": true})).unwrap());
    let piece = id(&s.execute("shape.rectangle", &json!({"x": 300, "y": 20, "width": 10, "height": 10})).unwrap());
    s.execute("select.set", &json!({"ids": [piece.0]})).unwrap();
    s.execute("stroke.set", &json!({"weight": 2})).unwrap();
    s.execute("select.set", &json!({"ids": [shape.0, piece.0]})).unwrap();
    let r = s
        .execute("addon.packFill.make", &json!({"copies": 6, "seed": 6, "evenness": 1, "varyRotation": 45, "rotationStep": 45, "method": "outlines"}))
        .unwrap();
    assert!(r["placed"].as_u64().unwrap() >= 3, "{r}");
}

/// Review: the work of drawing the places is bounded: a very detailed shape with many copies is
/// refused before any work.
#[test]
fn a_fill_too_costly_to_place_is_refused() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
    // A star of 20,000 points.
    let anchors: Vec<Value> = (0..20000)
        .map(|i| {
            let a = i as f64 * std::f64::consts::TAU / 20000.0;
            let r = if i % 2 == 0 { 150.0 } else { 140.0 };
            json!({"x": 200.0 + r * a.cos(), "y": 200.0 + r * a.sin()})
        })
        .collect();
    let shape = id(&s.execute("path.create", &json!({"anchors": anchors, "closed": true})).unwrap());
    let dot = id(&s.execute("shape.ellipse", &json!({"x": 500, "y": 20, "width": 2, "height": 2})).unwrap());
    s.execute("select.set", &json!({"ids": [shape.0, dot.0]})).unwrap();
    let e = s.execute("addon.packFill.make", &json!({"copies": 9999})).unwrap_err().to_string();
    assert!(e.contains("too detailed"), "{e}");
}

/// Review: snapping can round a scaled stroke up without moving the outline; such a copy is checked
/// again too, so no copy's painted box leaves the shape.
#[test]
fn a_stroke_rounded_by_the_pixel_grid_keeps_copies_inside() {
    for seed in 0..300u64 {
        let mut s = Session::new();
        s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
        let shape =
            id(&s.execute("shape.rectangle", &json!({"x": 0.010114069433551975, "y": -0.0281478196980256, "width": 9.9, "height": 9.9})).unwrap());
        let piece = id(&s.execute("shape.rectangle", &json!({"x": 300, "y": 20, "width": 10, "height": 10})).unwrap());
        s.execute("select.set", &json!({"ids": [piece.0]})).unwrap();
        s.execute("stroke.set", &json!({"weight": 2})).unwrap();
        s.execute("object.setPixelAligned", &json!({"id": piece.0})).unwrap();
        s.execute("select.set", &json!({"ids": [shape.0, piece.0]})).unwrap();
        let r = s
            .execute(
                "addon.packFill.make",
                &json!({"container": shape.0, "copies": 1, "seed": seed, "evenness": 1, "scale": 80, "scaleStrokes": true, "method": "outlines"}),
            )
            .unwrap();
        let d = &s.doc().unwrap().doc;
        for c in d.node(id(&r)).unwrap().children().unwrap().iter().skip(2) {
            let b = c.visual_bounds().unwrap();
            assert!(
                b.x0 >= 0.010114069433551975 - 1e-6
                    && b.y0 >= -0.0281478196980256 - 1e-6
                    && b.x1 <= 9.910114069433552 + 1e-6
                    && b.y1 <= 9.871852180301974 + 1e-6,
                "seed {seed}: {b:?}"
            );
        }
    }
}

/// Kept apart by outline, copies the pixel grid moved are checked against the others again: two
/// copies apart before snapping may overlap after.
#[test]
fn copies_rounded_by_the_pixel_grid_stay_apart() {
    let mut overlapped = vec![];
    for seed in 0..300u64 {
        let mut s = Session::new();
        s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
        let shape = id(&s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 100, "height": 100})).unwrap());
        let piece = id(&s.execute("shape.rectangle", &json!({"x": 300, "y": 20, "width": 10, "height": 10})).unwrap());
        s.execute("select.set", &json!({"ids": [piece.0]})).unwrap();
        s.execute("stroke.set", &json!({"weight": 2})).unwrap();
        s.execute("object.setPixelAligned", &json!({"id": piece.0})).unwrap();
        s.execute("select.set", &json!({"ids": [shape.0, piece.0]})).unwrap();
        let r = s
            .execute(
                "addon.packFill.make",
                &json!({"container": shape.0, "copies": 2, "seed": seed, "evenness": 1, "scale": 80, "scaleStrokes": true, "method": "outlines"}),
            )
            .unwrap();
        let d = &s.doc().unwrap().doc;
        let boxes: Vec<_> = d.node(id(&r)).unwrap().children().unwrap().iter().skip(2).filter_map(|c| c.visual_bounds()).collect();
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                let o = a.intersect(*b);
                if o.width() > 1e-6 && o.height() > 1e-6 {
                    overlapped.push((seed, *a, *b));
                }
            }
        }
    }
    assert!(overlapped.is_empty(), "{} overlaps, first {:?}", overlapped.len(), overlapped.first());
}

/// A small live fill whose hidden piece lies far from its shape, inside a 300 × 300 square to
/// fill with it, both selected: → (session, the square, the small fill).
fn nested_setup() -> (Session, NodeId, NodeId) {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
    let small = id(&s.execute("shape.rectangle", &json!({"x": 400, "y": 370, "width": 20, "height": 20})).unwrap());
    let far = id(&s.execute("shape.ellipse", &json!({"x": 590, "y": 0, "width": 4, "height": 4})).unwrap());
    s.execute("select.set", &json!({"ids": [small.0, far.0]})).unwrap();
    let inner = id(&s.execute("addon.packFill.make", &json!({"container": small.0, "copies": 3})).unwrap());
    let square = id(&s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 300, "height": 300})).unwrap());
    s.execute("select.set", &json!({"ids": [square.0, inner.0]})).unwrap();
    (s, square, inner)
}

/// Kept apart by outline, a live fill used as art is measured by what it draws: its hidden pieces,
/// far from its shape, don't make its outline too big to fit.
#[test]
fn a_fills_hidden_pieces_do_not_count_in_its_outline() {
    let (mut s, square, _) = nested_setup();
    let r = s.execute("addon.packFill.make", &json!({"container": square.0, "copies": 20, "method": "outlines"})).unwrap();
    assert_eq!((r["placed"].clone(), r["asked"].clone()), (json!(20), json!(20)), "{r}");
}

/// Release and Expand with a fill and a fill among its pieces both selected act on the outer one.
#[test]
fn release_and_expand_with_a_fill_inside_a_selected_fill() {
    let (mut s, square, inner) = nested_setup();
    let outer = id(&s.execute("addon.packFill.make", &json!({"container": square.0, "copies": 2})).unwrap());
    s.execute("select.set", &json!({"ids": [outer.0, inner.0]})).unwrap();
    let r = s.execute("addon.packFill.expand", &json!({})).unwrap();
    assert_eq!(r["ids"], json!([outer.0]));
    let d = &s.doc().unwrap().doc;
    assert!(d.node(outer).unwrap().pack_fill().is_none() && d.node(inner).is_none(), "the outer fill expanded, its pieces gone");
    s.execute("edit.undo", &json!({})).unwrap();
    s.execute("select.set", &json!({"ids": [outer.0, inner.0]})).unwrap();
    let r = s.execute("addon.packFill.release", &json!({})).unwrap();
    assert_eq!(r["ids"], json!([square.0, inner.0]));
    let d = &s.doc().unwrap().doc;
    assert!(d.node(outer).is_none() && d.node(inner).is_some_and(|n| n.pack_fill().is_some()), "the inner fill given back, still live");
}

/// A fill replays from the journal as it was made, whatever Scale Corners is set to then: the
/// recorded value wins over the preference.
#[test]
fn a_fill_replays_with_the_scale_corners_value_it_was_made_with() {
    use vectorcraft_doc::LiveShape;
    let radius = |s: &Session| {
        let d = &s.doc().unwrap().doc;
        let g = d.layers[0].children().unwrap().last().unwrap().clone();
        match g.children().unwrap()[2].live_shape() {
            Some(LiveShape::Rectangle { radii, xf, .. }) => radii[0] * xf.as_coeffs()[0],
            _ => panic!("not a live rectangle"),
        }
    };
    for (made_with, replayed_with, want) in [(true, false, 8.0), (false, true, 4.0)] {
        let mut s = Session::new();
        s.prefs.scale_corners = made_with;
        s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
        let shape = id(&s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 300, "height": 300})).unwrap());
        let piece = id(&s.execute("shape.rectangle", &json!({"x": 400, "y": 20, "width": 20, "height": 20, "radius": 4})).unwrap());
        s.execute("select.set", &json!({"ids": [shape.0, piece.0]})).unwrap();
        s.execute("addon.packFill.make", &json!({"container": shape.0, "scale": 200})).unwrap();
        assert!((radius(&s) - want).abs() < 1e-9, "made with {made_with}: radius {}", radius(&s));
        let mut r = Session::new();
        r.prefs.scale_corners = replayed_with;
        for (cmd, p) in &s.journal {
            r.execute(cmd, p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
        }
        assert!((radius(&r) - want).abs() < 1e-9, "made with {made_with}, replayed with {replayed_with}: radius {}", radius(&r));
    }
}

/// Two fills side by side, the second one selected: → (session, first, second).
fn two_fills() -> (Session, NodeId, NodeId) {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
    let mut fill = |x: f64| {
        let shape = id(&s.execute("shape.rectangle", &json!({"x": x, "y": 0, "width": 100, "height": 100})).unwrap());
        let piece = id(&s.execute("shape.ellipse", &json!({"x": x, "y": 200, "width": 10, "height": 10})).unwrap());
        s.execute("select.set", &json!({"ids": [shape.0, piece.0]})).unwrap();
        id(&s.execute("addon.packFill.make", &json!({"container": shape.0, "copies": 3})).unwrap())
    };
    let (a, b) = (fill(0.0), fill(300.0));
    (s, a, b)
}

/// A locked fill is not changed, released or expanded when named, whatever is selected; the
/// state is as it was. A fill that can be edited is, when named with nothing selected.
#[test]
fn a_locked_fill_is_left_alone_and_a_named_fill_needs_no_selection() {
    let (mut s, a, b) = two_fills();
    s.execute("select.set", &json!({"ids": [a.0]})).unwrap();
    s.execute("object.lock", &json!({})).unwrap();
    s.execute("select.set", &json!({"ids": [b.0]})).unwrap();
    let before = s.doc().unwrap().doc.node(a).unwrap().clone();
    assert!(s.execute("addon.packFill.edit", &json!({"id": a.0, "copies": 5})).is_err());
    assert!(s.execute("addon.packFill.release", &json!({"ids": [a.0]})).is_err());
    assert!(s.execute("addon.packFill.expand", &json!({"ids": [a.0]})).is_err());
    assert_eq!(s.doc().unwrap().doc.node(a), Some(&before), "the locked fill is as it was");
    s.execute("select.set", &json!({"ids": []})).unwrap();
    s.execute("addon.packFill.edit", &json!({"id": b.0, "copies": 2})).unwrap();
    assert_eq!(copy_count(&s, b), 2);
    s.execute("select.set", &json!({"ids": []})).unwrap();
    let r = s.execute("addon.packFill.expand", &json!({"ids": [b.0]})).unwrap();
    assert_eq!(r["ids"], json!([b.0]));
    assert!(s.doc().unwrap().doc.node(b).unwrap().pack_fill().is_none());
}

/// `corners` and `patterns` are true or false.
#[test]
fn corners_and_patterns_must_be_true_or_false() {
    let (mut s, _, _) = setup();
    for key in ["corners", "patterns"] {
        let e = s.execute("addon.packFill.make", &json!({ key: "yes" })).unwrap_err().to_string();
        assert!(e.contains(key), "{e}");
    }
}

/// A fill given twice is expanded once: its shape stays.
#[test]
fn a_fill_given_twice_is_expanded_once() {
    let (mut s, shape, _) = setup();
    let g = id(&s.execute("addon.packFill.make", &json!({"copies": 2})).unwrap());
    let r = s.execute("addon.packFill.expand", &json!({"ids": [g.0, g.0]})).unwrap();
    assert_eq!(r["ids"], json!([g.0]));
    let kids = s.doc().unwrap().doc.node(g).unwrap().children().unwrap().clone();
    assert_eq!((kids[0].id, kids.len()), (shape, 5), "the shape and 4 copies");
    s.execute("edit.undo", &json!({})).unwrap();
    let r = s.execute("addon.packFill.release", &json!({"ids": [g.0, g.0]})).unwrap();
    assert_eq!(r["ids"].as_array().unwrap().len(), 3, "{r}");
}

/// Given by id, a fill among the pieces of another one given goes with that one, as it does
/// when both are selected.
#[test]
fn a_fill_given_inside_another_given_one_goes_with_it() {
    let (mut s, square, inner) = nested_setup();
    let outer = id(&s.execute("addon.packFill.make", &json!({"container": square.0, "copies": 2})).unwrap());
    let r = s.execute("addon.packFill.release", &json!({"ids": [outer.0, inner.0]})).unwrap();
    assert_eq!(r["ids"], json!([square.0, inner.0]));
    s.execute("edit.undo", &json!({})).unwrap();
    let r = s.execute("addon.packFill.expand", &json!({"ids": [inner.0, outer.0]})).unwrap();
    assert_eq!(r["ids"], json!([outer.0]));
}

/// An id that is not a fill is refused even when it lies inside a fill given with it.
#[test]
fn an_id_inside_a_given_fill_that_is_not_a_fill_is_refused() {
    let (mut s, _, _) = setup();
    let g = id(&s.execute("addon.packFill.make", &json!({"copies": 2})).unwrap());
    let copy = s.doc().unwrap().doc.node(g).unwrap().children().unwrap()[2].id;
    for cmd in ["addon.packFill.release", "addon.packFill.expand"] {
        let e = s.execute(cmd, &json!({"ids": [g.0, copy.0]})).unwrap_err().to_string();
        assert!(e.contains("not a fill"), "{cmd}: {e}");
    }
    assert!(s.doc().unwrap().doc.node(g).unwrap().pack_fill().is_some(), "the fill is as it was");
}

/// Edit with a fill named changes that fill whatever is selected: another fill, nothing or other
/// art. A fill that is gone is refused. Make takes no fill to change.
#[test]
fn edit_with_a_named_fill_changes_that_fill_whatever_is_selected() {
    let (mut s, a, b) = two_fills();
    let art = id(&s.execute("shape.rectangle", &json!({"x": 500, "y": 300, "width": 20, "height": 20})).unwrap());
    for (selected, copies) in [(vec![b.0], 5), (vec![], 6), (vec![art.0], 7)] {
        s.execute("select.set", &json!({ "ids": selected })).unwrap();
        s.execute("addon.packFill.edit", &json!({"id": a.0, "copies": copies})).unwrap();
        assert_eq!((copy_count(&s, a), copy_count(&s, b)), (copies, 3));
    }
    s.execute("select.set", &json!({"ids": [b.0]})).unwrap();
    assert!(s.execute("addon.packFill.make", &json!({"id": a.0, "copies": 4})).is_err(), "make takes no `id`");
    s.execute("select.set", &json!({"ids": [a.0]})).unwrap();
    s.execute("edit.clear", &json!({})).unwrap();
    s.execute("select.set", &json!({"ids": [b.0]})).unwrap();
    assert!(s.execute("addon.packFill.edit", &json!({"id": a.0, "copies": 4})).is_err());
    assert_eq!(copy_count(&s, b), 3, "the selected fill is left alone");
}
