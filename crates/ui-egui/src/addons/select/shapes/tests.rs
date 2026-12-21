use serde_json::json;
use vectorcraft_doc::NodeId;
use vectorcraft_engine::Session;

use crate::VectorcraftApp;
use crate::addons::dialogs::tests as host;

/// An app with a window and three "L" paths: two the same size, one twice as big, the first selected.
fn app() -> (VectorcraftApp, [NodeId; 3]) {
    let mut app = crate::testing::windowed(VectorcraftApp::new(Session::new(), Default::default()));
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    let mut ell = |x: f64, k: f64| {
        let pts: Vec<_> = [(0.0, 0.0), (30.0, 0.0), (30.0, 10.0), (10.0, 10.0), (10.0, 50.0), (0.0, 50.0)]
            .iter()
            .map(|(px, py)| json!({"x": x + px * k, "y": 20.0 + py * k}))
            .collect();
        NodeId(app.run("path.create", json!({"anchors": pts, "closed": true})).unwrap()["id"].as_u64().unwrap())
    };
    let ids = [ell(10.0, 1.0), ell(100.0, 1.0), ell(200.0, 2.0)];
    app.run("select.set", json!({"ids": [ids[0].0]})).unwrap();
    (app, ids)
}

fn selected(app: &VectorcraftApp) -> Vec<NodeId> {
    let mut v = app.session.doc().unwrap().selection.objects.clone();
    v.sort();
    v
}

/// The dialog takes the selected path as the shape, previews what it finds as the selection, and
/// keeps it on OK without an undo step; Cancel puts the selection back.
#[test]
fn the_dialog_previews_the_matching_shapes_and_keeps_them_on_ok() {
    let (mut app, [a, b, big]) = app();
    let undo = app.session.doc().unwrap().history.undo.len();
    host::open_item(&mut app, "Selection Tools", "Select Matching Shapes…");
    let id = host::dialog_id(&app);
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![a, b, big], "any size, by default");
    host::set(&app, id, "scaling", json!(false));
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![a, b], "the same size only");
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert!(!app.any_dialog_open());
    assert_eq!(selected(&app), vec![a, b]);
    assert_eq!(app.session.doc().unwrap().history.undo.len(), undo, "a selection change is not an undo step");

    app.run("select.set", json!({"ids": [a.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Select Matching Shapes…");
    let id = host::dialog_id(&app);
    host::frame(&mut app);
    host::cancel(&app, id);
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![a], "Cancel puts the selection back");
}

/// Without one path selected there is no shape to look for: the dialog doesn't open and says why.
#[test]
fn the_dialog_needs_one_selected_path() {
    let (mut app, [a, b, _]) = app();
    app.run("select.set", json!({"ids": [a.0, b.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Select Matching Shapes…");
    assert!(!app.any_dialog_open());
    assert!(app.ui.status.contains("path"), "{}", app.ui.status);
}

/// Replace takes the lower of two selected objects as the shape and the upper as the art, shows the
/// copies while open, makes them one undo step on OK, and leaves the document as it was on Cancel.
#[test]
fn replace_previews_the_copies_and_makes_them_on_ok() {
    let (mut app, [a, b, big]) = app();
    let art = NodeId(
        app.run("path.create", json!({"anchors": [{"x": 10, "y": 20}, {"x": 20, "y": 20}, {"x": 20, "y": 30}], "closed": true})).unwrap()["id"]
            .as_u64()
            .unwrap(),
    );
    let exists = |app: &VectorcraftApp, id: NodeId| app.session.doc().unwrap().doc.node(id).is_some();
    let undo = app.session.doc().unwrap().history.undo.len();
    app.run("select.set", json!({"ids": [art.0, a.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace Matching Shapes…");
    let id = host::dialog_id(&app);
    host::frame(&mut app);
    assert!(!exists(&app, b) && !exists(&app, big), "the preview replaces the copies");
    assert!(exists(&app, a) && exists(&app, art), "the sample and the art stay");
    host::cancel(&app, id);
    host::frame(&mut app);
    assert!(exists(&app, b) && exists(&app, big), "Cancel puts them back");
    assert_eq!(app.session.doc().unwrap().history.undo.len(), undo);

    app.run("select.set", json!({"ids": [a.0, art.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace Matching Shapes…");
    let id = host::dialog_id(&app);
    host::frame(&mut app);
    host::set(&app, id, "keep", json!(true));
    host::frame(&mut app);
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert!(exists(&app, b) && exists(&app, big), "kept under the copies");
    assert_eq!(selected(&app).len(), 2, "the copies are selected");
    assert_eq!(app.session.doc().unwrap().history.undo.len(), undo + 1, "one undo step");
}

/// Art to Place puts one member of a group art on each path found: with the top member first, the
/// first path found takes the top member (6 pt) and the next, twice the size, the one under it (4 pt, so 8).
#[test]
fn replace_can_place_one_member_of_a_group_on_each() {
    let (mut app, [a, ..]) = app();
    let mut tri = |w: f64| {
        let pts = json!([{"x": 10, "y": 20}, {"x": 10.0 + w, "y": 20}, {"x": 10, "y": 20.0 + w}]);
        NodeId(app.run("path.create", json!({"anchors": pts, "closed": true})).unwrap()["id"].as_u64().unwrap())
    };
    let (bottom, top) = (tri(4.0), tri(6.0));
    app.run("select.set", json!({"ids": [bottom.0, top.0]})).unwrap();
    app.run("object.group", json!({})).unwrap();
    let group = app.session.doc().unwrap().selection.objects[0];
    app.run("select.set", json!({"ids": [a.0, group.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace Matching Shapes…");
    let id = host::dialog_id(&app);
    assert_eq!(host::read(&app, id, |f| f.text("pick").map(str::to_owned)), Some("whole".into()));
    host::set(&app, id, "pick", json!("inOrder"));
    host::frame(&mut app);
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    let st = app.session.doc().unwrap();
    let widths: Vec<f64> = st
        .selection
        .objects
        .iter()
        .map(|id| {
            let n = st.doc.node(*id).unwrap();
            assert!(n.path_data().is_some(), "a member, not the group");
            n.geometric_bounds_with(&st.doc.symbol_boxes()).unwrap().width()
        })
        .collect();
    // The first path found is the same size as the sample, the second twice as big.
    let mut widths = widths;
    widths.sort_by(f64::total_cmp);
    assert!(widths.len() == 2 && (widths[0] - 6.0).abs() < 0.01 && (widths[1] - 8.0).abs() < 0.01, "the top member first: {widths:?}");
}

/// The two Keep switches reach the command: a path placed takes the found path's paint, and its
/// opacity.
#[test]
fn replace_can_keep_the_paint_and_opacity_of_the_paths_found() {
    let (mut app, [a, b, _]) = app();
    app.run("paint.setFill", json!({"ids": [b.0], "color": "#cc2200"})).unwrap();
    app.run("object.setProps", json!({"id": b.0, "opacity": 40})).unwrap();
    let look = app.session.doc().unwrap().doc.node(b).unwrap().appearance.clone();
    let art = NodeId(
        app.run("path.create", json!({"anchors": [{"x": 10, "y": 20}, {"x": 20, "y": 20}, {"x": 20, "y": 30}], "closed": true})).unwrap()["id"]
            .as_u64()
            .unwrap(),
    );
    app.run("select.set", json!({"ids": [a.0, art.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace Matching Shapes…");
    let id = host::dialog_id(&app);
    host::set(&app, id, "keepPaint", json!(true));
    host::set(&app, id, "keepTransparency", json!(true));
    host::frame(&mut app);
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    let st = app.session.doc().unwrap();
    let on_b = st.selection.objects.iter().map(|id| st.doc.node(*id).unwrap()).find(|n| (n.opacity - 0.4).abs() < 1e-6);
    assert!(on_b.is_some_and(|n| n.appearance == look), "the copy on the red path is red and at 40 %");
}

/// Scale Copies By reaches the command: at 200 % each copy is twice as wide as without it.
#[test]
fn replace_can_scale_the_copies_more() {
    let widths = |scale: Option<f64>| {
        let (mut app, [a, ..]) = app();
        let art = NodeId(
            app.run("path.create", json!({"anchors": [{"x": 10, "y": 20}, {"x": 20, "y": 20}, {"x": 20, "y": 30}], "closed": true})).unwrap()["id"]
                .as_u64()
                .unwrap(),
        );
        app.run("select.set", json!({"ids": [a.0, art.0]})).unwrap();
        host::open_item(&mut app, "Selection Tools", "Replace Matching Shapes…");
        let id = host::dialog_id(&app);
        assert_eq!(host::read(&app, id, |f| f.number("scale")), Some(100.0));
        if let Some(scale) = scale {
            host::set(&app, id, "scale", json!(scale));
        }
        host::frame(&mut app);
        assert!(host::confirm(&app, id));
        host::frame(&mut app);
        let st = app.session.doc().unwrap();
        let mut w: Vec<f64> =
            st.selection.objects.iter().map(|id| st.doc.node(*id).unwrap().geometric_bounds_with(&st.doc.symbol_boxes()).unwrap().width()).collect();
        w.sort_by(f64::total_cmp);
        w
    };
    let (plain, doubled) = (widths(None), widths(Some(200.0)));
    assert!(plain.len() == 2 && plain.iter().zip(&doubled).all(|(p, d)| (d - 2.0 * p).abs() < 0.01), "{plain:?} {doubled:?}");
}

/// Place Copies reaches the command: on every anchor point, each "L" found takes six copies.
#[test]
fn replace_can_place_a_copy_on_every_anchor() {
    let (mut app, [a, ..]) = app();
    let art = NodeId(app.run("shape.rectangle", json!({"x": 300, "y": 200, "width": 4, "height": 4})).unwrap()["id"].as_u64().unwrap());
    app.run("select.set", json!({"ids": [a.0, art.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace Matching Shapes…");
    let id = host::dialog_id(&app);
    host::set(&app, id, "placeAt", json!("anchors"));
    host::frame(&mut app);
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert_eq!(selected(&app).len(), 12, "six anchors on each of the two paths found");
}

/// A compound path can be the shape to look for: the dialog opens on it and finds its copy.
#[test]
fn a_compound_path_opens_the_dialog_and_finds_its_copy() {
    let mut app = crate::testing::windowed(VectorcraftApp::new(Session::new(), Default::default()));
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    let ring = |app: &mut VectorcraftApp, x: f64| {
        let a = app.run("shape.ellipse", json!({"x": x, "y": 10, "width": 40, "height": 40})).unwrap()["id"].as_u64().unwrap();
        let b = app.run("shape.ellipse", json!({"x": x + 5.0, "y": 25, "width": 10, "height": 10})).unwrap()["id"].as_u64().unwrap();
        app.run("select.set", json!({"ids": [a, b]})).unwrap();
        app.run("object.compoundPath.make", json!({})).unwrap();
        app.session.doc().unwrap().selection.objects[0]
    };
    let copy = ring(&mut app, 200.0);
    let sample = ring(&mut app, 10.0);
    host::open_item(&mut app, "Selection Tools", "Select Matching Shapes…");
    let id = host::dialog_id(&app);
    host::frame(&mut app);
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert_eq!(selected(&app), {
        let mut v = vec![copy, sample];
        v.sort();
        v
    });
}

/// Review: opening Select Matching Shapes while Replace previews puts the preview back first, so
/// the new dialog never takes a preview's copy, gone once the preview ends, as its shape.
#[test]
fn another_dialog_does_not_take_a_previews_copy_as_its_shape() {
    let (mut app, [a, _, _]) = app();
    let art = NodeId(app.run("shape.ellipse", json!({"x": 10, "y": 250, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap());
    app.run("select.set", json!({"ids": [a.0, art.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace Matching Shapes…");
    host::frame(&mut app);
    let copies = selected(&app);
    assert!(!copies.contains(&a), "the preview selects its copies");
    host::open_item(&mut app, "Selection Tools", "Select Matching Shapes…");
    host::frame(&mut app);
    // The preview is gone and its copies with it; the selection is the two objects again, which
    // Select Matching Shapes refuses rather than taking a copy that no longer exists.
    let d = &app.session.doc().unwrap().doc;
    assert!(copies.iter().all(|c| d.node(*c).is_none() || *c == a || *c == art));
    if let Some(sample) =
        app.dialogs().unwrap().with(|h| h.open_dialogs().first().map(|o| o.id)).and_then(|id| host::read(&app, id, |f| f.int("sample")))
    {
        assert!(app.session.doc().unwrap().doc.node(NodeId(sample as u64)).is_some(), "the shape exists");
    }
}

/// Review: an Undo or Redo while Replace is open may free the ids it took on opening (later art could
/// reuse them): OK refuses and the preview's changes go.
#[test]
fn replace_refuses_after_the_document_went_back() {
    let (mut app, [a, b, big]) = app();
    let art = NodeId(
        app.run("path.create", json!({"anchors": [{"x": 10, "y": 20}, {"x": 20, "y": 20}, {"x": 20, "y": 30}], "closed": true})).unwrap()["id"]
            .as_u64()
            .unwrap(),
    );
    let exists = |app: &VectorcraftApp, id: NodeId| app.session.doc().unwrap().doc.node(id).is_some();
    let undo = app.session.doc().unwrap().history.undo.len();
    app.run("select.set", json!({"ids": [art.0, a.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace Matching Shapes…");
    let id = host::dialog_id(&app);
    host::frame(&mut app);
    app.session.doc_mut().unwrap().history_restores += 1;
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert_eq!(app.ui.status, "The document went back to an earlier state. Open this dialog again to go on.");
    assert!(exists(&app, b) && exists(&app, big), "nothing replaced");
    assert_eq!(app.session.doc().unwrap().history.undo.len(), undo);
}

/// Review: leaving a symbol unchanged puts back the drawing from before its art was taken out to
/// edit, so ids the dialog took there may name other art after: OK refuses.
#[test]
fn select_refuses_after_leaving_symbol_editing() {
    let (mut app, [a, _, big]) = app();
    app.run("symbol.new", json!({"name": "Ell", "ids": [big.0]})).unwrap();
    app.run("symbol.edit", json!({"name": "Ell"})).unwrap();
    let d = &app.session.doc().unwrap().doc;
    let layer = d.symbol_edit.as_ref().unwrap().layer;
    let mut inside = None;
    d.node(layer).unwrap().walk(&mut |n| {
        if n.path_data().is_some() {
            inside = Some(n.id);
        }
    });
    app.run("select.set", json!({"ids": [inside.unwrap().0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Select Matching Shapes…");
    let id = host::dialog_id(&app);
    host::frame(&mut app);
    app.run("symbol.exitEditing", json!({})).unwrap();
    app.run("select.set", json!({"ids": [a.0]})).unwrap();
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert_eq!(app.ui.status, "The document went back to an earlier state. Open this dialog again to go on.");
    assert_eq!(selected(&app), vec![a], "nothing selected by the stale sample");
}

/// Review: going from editing one symbol straight to editing another leaves the first, which can
/// put back the drawing from before; the second's editing layer may even take the first's id.
/// OK refuses.
#[test]
fn select_refuses_after_switching_to_another_symbol() {
    let (mut app, [_, b, big]) = app();
    app.run("symbol.new", json!({"name": "First", "ids": [big.0]})).unwrap();
    app.run("symbol.new", json!({"name": "Second", "ids": [b.0]})).unwrap();
    app.run("symbol.edit", json!({"name": "First"})).unwrap();
    let d = &app.session.doc().unwrap().doc;
    let layer = d.symbol_edit.as_ref().unwrap().layer;
    let mut inside = None;
    d.node(layer).unwrap().walk(&mut |n| {
        if n.path_data().is_some() {
            inside = Some(n.id);
        }
    });
    app.run("select.set", json!({"ids": [inside.unwrap().0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Select Matching Shapes…");
    let id = host::dialog_id(&app);
    host::frame(&mut app);
    app.run("symbol.edit", json!({"name": "Second"})).unwrap();
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert_eq!(app.ui.status, "The document went back to an earlier state. Open this dialog again to go on.");
}

/// Review: leaving a symbol unchanged and editing it again from another instance gives art with
/// the same ids, layer and symbol name, laid out for that instance: OK refuses.
#[test]
fn select_refuses_after_editing_the_symbol_again_from_another_instance() {
    let (mut app, [_, _, big]) = app();
    let first = app.run("symbol.new", json!({"name": "Ell", "ids": [big.0]})).unwrap()["id"].as_u64().unwrap();
    let second = app.run("symbol.place", json!({"name": "Ell", "x": 320, "y": 220})).unwrap()["id"].as_u64().unwrap();
    app.run("symbol.edit", json!({"id": first})).unwrap();
    let d = &app.session.doc().unwrap().doc;
    let layer = d.symbol_edit.as_ref().unwrap().layer;
    let mut inside = None;
    d.node(layer).unwrap().walk(&mut |n| {
        if n.path_data().is_some() {
            inside = Some(n.id);
        }
    });
    app.run("select.set", json!({"ids": [inside.unwrap().0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Select Matching Shapes…");
    let id = host::dialog_id(&app);
    host::frame(&mut app);
    app.run("symbol.exitEditing", json!({})).unwrap();
    app.run("symbol.edit", json!({"id": second})).unwrap();
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert_eq!(app.ui.status, "The document went back to an earlier state. Open this dialog again to go on.");
}
