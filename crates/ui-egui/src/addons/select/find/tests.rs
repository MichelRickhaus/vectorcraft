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
