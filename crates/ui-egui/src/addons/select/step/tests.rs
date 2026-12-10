use serde_json::json;
use vectorcraft_doc::NodeId;
use vectorcraft_engine::Session;

use crate::VectorcraftApp;
use crate::addons::dialogs::tests as host;

/// An app with a window and three squares far apart, all selected.
fn app() -> (VectorcraftApp, [NodeId; 3]) {
    let mut app = crate::testing::windowed(VectorcraftApp::new(Session::new(), Default::default()));
    app.run("file.new", json!({"width": 2000, "height": 300})).unwrap();
    let ids = [100.0, 900.0, 1700.0]
        .map(|x| NodeId(app.run("shape.rectangle", json!({"x": x, "y": 100, "width": 20, "height": 20})).unwrap()["id"].as_u64().unwrap()));
    app.run("select.set", json!({"ids": ids.map(|i| i.0)})).unwrap();
    (app, ids)
}

fn selected(app: &VectorcraftApp) -> Vec<NodeId> {
    app.session.doc().unwrap().selection.objects.clone()
}

/// Next Match takes the selection as the list and selects each in turn, centring it in the view and
/// saying which it is; Previous Match goes back; a step from another object is refused.
#[test]
fn next_and_previous_match_step_through_the_selection() {
    let (mut app, [a, b, c]) = app();
    host::open_item(&mut app, "Selection Tools", "Next Match");
    assert_eq!(selected(&app), vec![a]);
    assert_eq!(app.ui.status, "Match 1 of 3");
    host::open_item(&mut app, "Selection Tools", "Next Match");
    assert_eq!(selected(&app), vec![b]);
    let centre = app.view().unwrap().center;
    assert_eq!((centre.x, centre.y), (910.0, 110.0), "the match is in the middle of the view");
    host::open_item(&mut app, "Selection Tools", "Previous Match");
    host::open_item(&mut app, "Selection Tools", "Previous Match");
    assert_eq!(selected(&app), vec![c]);
    assert_eq!(app.ui.status, "Match 3 of 3");

    let other = NodeId(app.run("shape.ellipse", json!({"x": 10, "y": 10, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap());
    app.run("select.set", json!({"ids": [other.0]})).unwrap();
    assert!(!super::enabled(&app), "nothing to step through");
}

/// Replace Matching Shapes with One Match at a Time previews the matches as the selection; OK
/// selects the first and Replace This Match replaces it (one undo step) and goes on; Next Match
/// skips one; after the last the stepping ends.
#[test]
fn replace_one_match_at_a_time_steps_through_the_matches() {
    let (mut app, [a, b, c]) = app();
    let sample = NodeId(app.run("shape.rectangle", json!({"x": 10, "y": 200, "width": 20, "height": 20})).unwrap()["id"].as_u64().unwrap());
    let art = NodeId(app.run("shape.ellipse", json!({"x": 10, "y": 250, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap());
    app.run("select.set", json!({"ids": [sample.0, art.0]})).unwrap();
    assert!(!super::can_replace(&app));
    host::open_item(&mut app, "Selection Tools", "Replace Matching Shapes…");
    let id = host::dialog_id(&app);
    host::set(&app, id, "replace", json!("oneAtATime"));
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![a, b, c], "the preview selects the matches");
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![a]);
    assert_eq!(app.ui.status, "Match 1 of 3");
    assert!(super::can_replace(&app));

    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    let d = &app.session.doc().unwrap().doc;
    assert!(d.node(a).is_none() && d.node(b).is_some() && d.node(c).is_some(), "only a is replaced");
    assert_eq!(selected(&app), vec![b]);
    assert_eq!(app.ui.status, "Match 1 of 2");
    host::open_item(&mut app, "Selection Tools", "Next Match");
    assert_eq!(selected(&app), vec![c], "Next Match skips b");
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    assert_eq!(selected(&app), vec![b], "after the last, round to the first left");
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    assert_eq!(app.ui.status, "Every match is replaced.");
    assert!(app.session.doc().unwrap().doc.node(b).is_none());
    assert!(!super::can_replace(&app));

    app.run("edit.undo", json!({})).unwrap();
    assert!(app.session.doc().unwrap().doc.node(b).is_some(), "each replacement is its own undo step");
}
