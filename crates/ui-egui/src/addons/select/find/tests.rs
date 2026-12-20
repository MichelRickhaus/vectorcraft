use serde_json::json;
use vectorcraft_doc::NodeId;
use vectorcraft_engine::Session;

use crate::VectorcraftApp;
use crate::addons::dialogs::tests as host;

fn selected(app: &VectorcraftApp) -> Vec<NodeId> {
    let mut v = app.session.doc().unwrap().selection.objects.clone();
    v.sort();
    v
}

/// The dialog previews what its criteria find as the selection, a From or To left off sets no
/// limit, OK keeps it without an undo step, and Cancel puts the selection back.
#[test]
fn the_dialog_previews_what_its_criteria_find() {
    let mut app = crate::testing::windowed(VectorcraftApp::new(Session::new(), Default::default()));
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    let id = |v: serde_json::Value| NodeId(v["id"].as_u64().unwrap());
    let small = id(app.run("shape.rectangle", json!({"x": 10, "y": 10, "width": 10, "height": 10})).unwrap());
    let big = id(app.run("shape.rectangle", json!({"x": 100, "y": 10, "width": 80, "height": 80})).unwrap());
    let line = id(app.run("path.create", json!({"anchors": [{"x": 10, "y": 200}, {"x": 200, "y": 200}], "closed": false})).unwrap());
    app.run("select.set", json!({"ids": [small.0]})).unwrap();
    let undo = app.session.doc().unwrap().history.undo.len();

    host::open_item(&mut app, "Selection Tools", "Find Objects…");
    let d = host::dialog_id(&app);
    host::frame(&mut app);
    assert_eq!(
        selected(&app),
        {
            let mut v = vec![small, big, line];
            v.sort();
            v
        },
        "no criterion: everything"
    );
    host::set(&app, d, "closed", json!("open"));
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![line]);
    host::set(&app, d, "closed", json!("closed"));
    host::set(&app, d, "widthMin", json!(50));
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![big], "From alone: at least 50 wide");
    host::cancel(&app, d);
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![small], "Cancel puts the selection back");

    host::open_item(&mut app, "Selection Tools", "Find Objects…");
    let d = host::dialog_id(&app);
    host::set(&app, d, "anchorsMax", json!(2));
    host::frame(&mut app);
    assert!(host::confirm(&app, d));
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![line], "To alone: at most 2 anchor points");
    assert_eq!(app.session.doc().unwrap().history.undo.len(), undo, "only the selection changed");
}

/// Review: Current Layer means the layer current when the dialog opened, in every preview and on
/// OK, though a preview's selection makes another layer current.
#[test]
fn current_layer_is_the_one_current_when_the_dialog_opened() {
    let mut app = crate::testing::windowed(VectorcraftApp::new(Session::new(), Default::default()));
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    let id = |v: serde_json::Value| NodeId(v["id"].as_u64().unwrap());
    let a = id(app.run("shape.rectangle", json!({"x": 10, "y": 10, "width": 10, "height": 10})).unwrap());
    app.run("layer.new", json!({})).unwrap();
    id(app.run("shape.rectangle", json!({"x": 100, "y": 10, "width": 10, "height": 10})).unwrap());
    app.run("select.set", json!({"ids": [a.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Find Objects…");
    let d = host::dialog_id(&app);
    host::frame(&mut app);
    host::set(&app, d, "within", json!("layer"));
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![a], "the preview");
    assert!(host::confirm(&app, d));
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![a], "OK keeps what the preview showed");
}

/// Review: the layer Current Layer means is the one current when the dialog opened; after the
/// document went back to an earlier state its id may name another layer, so OK refuses. Another
/// scope needs no layer and still runs.
#[test]
fn current_layer_refuses_after_the_document_went_back() {
    let mut app = crate::testing::windowed(VectorcraftApp::new(Session::new(), Default::default()));
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    let a = NodeId(app.run("shape.rectangle", json!({"x": 10, "y": 10, "width": 10, "height": 10})).unwrap()["id"].as_u64().unwrap());
    app.run("select.none", json!({})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Find Objects…");
    let d = host::dialog_id(&app);
    host::set(&app, d, "within", json!("layer"));
    host::frame(&mut app);
    app.session.doc_mut().unwrap().history_restores += 1;
    assert!(host::confirm(&app, d));
    host::frame(&mut app);
    assert_eq!(app.ui.status, "The document went back to an earlier state. Open this dialog again to go on.");

    app.run("select.none", json!({})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Find Objects…");
    let d = host::dialog_id(&app);
    host::frame(&mut app);
    app.session.doc_mut().unwrap().history_restores += 1;
    assert!(host::confirm(&app, d));
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![a], "Whole Document still runs");
}
