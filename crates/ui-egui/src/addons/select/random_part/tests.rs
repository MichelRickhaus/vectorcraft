use serde_json::json;
use vectorcraft_doc::NodeId;
use vectorcraft_engine::Session;

use crate::VectorcraftApp;
use crate::addons::dialogs::tests as host;

/// An app with a window and ten small squares, all selected.
fn app() -> (VectorcraftApp, Vec<NodeId>) {
    let mut app = crate::testing::windowed(VectorcraftApp::new(Session::new(), Default::default()));
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    let ids: Vec<NodeId> = (0..10)
        .map(|i| NodeId(app.run("shape.rectangle", json!({"x": 10 + 20 * i, "y": 10, "width": 10, "height": 10})).unwrap()["id"].as_u64().unwrap()))
        .collect();
    app.run("select.set", json!({"ids": ids.iter().map(|id| id.0).collect::<Vec<_>>()})).unwrap();
    (app, ids)
}

fn selected(app: &VectorcraftApp) -> Vec<NodeId> {
    app.session.doc().unwrap().selection.objects.clone()
}

#[test]
fn the_dialog_previews_each_value_from_the_whole_selection_and_cancel_puts_it_back() {
    let (mut app, ids) = app();
    let undo = app.session.doc().unwrap().history.undo.len();
    host::open_item(&mut app, "Selection Tools", "Select a Random Part…");
    host::frame(&mut app);
    let id = host::dialog_id(&app);
    assert_eq!(selected(&app).len(), 5, "half to start");
    host::set(&app, id, "percent", json!(30));
    host::frame(&mut app);
    assert_eq!(selected(&app).len(), 3, "each preview starts from the whole selection");
    host::set(&app, id, "percent", json!(80));
    host::frame(&mut app);
    assert_eq!(selected(&app).len(), 8);
    host::cancel(&app, id);
    host::frame(&mut app);
    assert_eq!(selected(&app), ids, "Cancel puts the selection back");
    assert_eq!(app.session.doc().unwrap().history.undo.len(), undo);
}

#[test]
fn ok_keeps_the_part_the_seed_gives_without_an_undo_step() {
    let (mut app, ids) = app();
    let undo = app.session.doc().unwrap().history.undo.len();
    app.run("addon.select.randomPart", json!({"percent": 40, "seed": 12})).unwrap();
    let want = selected(&app);
    assert_eq!(want.len(), 4);
    app.run("select.set", json!({"ids": ids.iter().map(|id| id.0).collect::<Vec<_>>()})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Select a Random Part…");
    let id = host::dialog_id(&app);
    host::set(&app, id, "percent", json!(40));
    host::set(&app, id, "seed", json!(12));
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert!(!app.any_dialog_open());
    assert_eq!(selected(&app), want);
    assert_eq!(app.session.doc().unwrap().history.undo.len(), undo, "a selection change is not an undo step");
}
