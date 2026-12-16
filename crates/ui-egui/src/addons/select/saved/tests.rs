use serde_json::json;
use vectorcraft_doc::NodeId;
use vectorcraft_engine::Session;

use crate::addons::dialogs::tests as host;
use crate::{VectorcraftApp, menus};

/// An app with a window and two squares of different sizes, the first selected.
fn app() -> (VectorcraftApp, [NodeId; 2]) {
    let mut app = crate::testing::windowed(VectorcraftApp::new(Session::new(), Default::default()));
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    let ids = [(10.0, 20.0), (100.0, 40.0)]
        .map(|(x, w)| NodeId(app.run("shape.rectangle", json!({"x": x, "y": 10, "width": w, "height": w})).unwrap()["id"].as_u64().unwrap()));
    app.run("select.set", json!({"ids": [ids[0].0]})).unwrap();
    (app, ids)
}

/// The labels of the shown items of Selection Tools › `sub` (and below it).
fn shown(app: &VectorcraftApp, sub: &[&str]) -> Vec<String> {
    let mut path = vec!["Object", "Plug-ins", "Selection Tools"];
    path.extend_from_slice(sub);
    menus::menu_entries(app).into_iter().filter(|e| e.path == path && e.enabled && e.command.is_some()).map(|e| e.label).collect()
}

/// Clicks Selection Tools › `sub` › `label`.
fn click(app: &mut VectorcraftApp, sub: &[&str], label: &str) {
    let mut path = vec!["Object", "Plug-ins", "Selection Tools"];
    path.extend_from_slice(sub);
    let entries = menus::menu_entries(app);
    let item = entries.iter().find(|e| e.path == path && e.label == label).expect(label);
    let (id, p) = menus::click_target(&item.label, item.command.as_deref().unwrap(), &item.params);
    menus::invoke(app, &id, p);
}

/// Select Matching Shapes opens on the settings it last ran with; Save Settings As saves them under
/// a name, which Saved Shape Searches lists and opens the dialog on; Delete Saved Shape Search
/// deletes it.
#[test]
fn the_dialog_keeps_its_settings_and_saves_them_by_name() {
    let (mut app, [a, b]) = app();
    assert!(shown(&app, &["Saved Shape Searches"]).is_empty(), "no saved search yet");
    host::open_item(&mut app, "Selection Tools", "Select Matching Shapes…");
    let id = host::dialog_id(&app);
    host::set(&app, id, "scaling", json!(false));
    host::set(&app, id, "tolerance", json!(0.5));
    host::set(&app, id, "saveAs", json!("Same Size Squares"));
    host::frame(&mut app);
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert_eq!(app.session.doc().unwrap().selection.objects, vec![a], "the bigger square is another size");
    assert_eq!(app.ui.status, "Saved the settings as Same Size Squares.");
    let last = &app.session.prefs.shape_search_last["select"];
    assert_eq!((last["scaling"].clone(), last["tolerance"].clone()), (json!(false), json!(0.5)));
    assert!(last.get("saveAs").is_none() && last.get("sample").is_none(), "{last:?}");

    // Opened again: the last settings, an empty name.
    host::open_item(&mut app, "Selection Tools", "Select Matching Shapes…");
    let id = host::dialog_id(&app);
    assert_eq!(host::read(&app, id, |f| f.bool("scaling")), Some(false));
    assert_eq!(host::read(&app, id, |f| f.text("saveAs").map(str::to_owned)), Some(String::new()));
    host::set(&app, id, "scaling", json!(true));
    host::frame(&mut app);
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert_eq!(app.session.doc().unwrap().selection.objects.len(), 2, "any size now: {b:?} too");

    // The saved search keeps what was saved, not the last run.
    assert_eq!(shown(&app, &["Saved Shape Searches"]), vec!["Same Size Squares"]);
    app.run("select.set", json!({"ids": [a.0]})).unwrap();
    click(&mut app, &["Saved Shape Searches"], "Same Size Squares");
    let id = host::dialog_id(&app);
    assert_eq!(host::read(&app, id, |f| f.bool("scaling")), Some(false));
    host::cancel(&app, id);
    host::frame(&mut app);

    assert_eq!(shown(&app, &["Saved Shape Searches", "Delete Saved Shape Search"]), vec!["Same Size Squares"]);
    click(&mut app, &["Saved Shape Searches", "Delete Saved Shape Search"], "Same Size Squares");
    assert!(app.session.prefs.shape_searches.is_empty());
    assert!(shown(&app, &["Saved Shape Searches"]).is_empty());
}

/// Replace Matching Shapes keeps One Match at a Time with its other settings, and a saved Replace
/// search opens Replace.
#[test]
fn replace_keeps_one_match_at_a_time_and_its_saved_search_opens_replace() {
    let (mut app, [a, _]) = app();
    let art = NodeId(app.run("shape.ellipse", json!({"x": 10, "y": 200, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap());
    app.run("select.set", json!({"ids": [a.0, art.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace Matching Shapes…");
    let id = host::dialog_id(&app);
    host::set(&app, id, "replace", json!("oneAtATime"));
    host::set(&app, id, "placeAt", json!("anchors"));
    host::set(&app, id, "saveAs", json!("Dots on Corners"));
    host::frame(&mut app);
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert!(super::super::step::can_replace(&app), "stepping started");
    assert_eq!(app.session.prefs.shape_searches[0].kind, "replace");

    app.run("select.set", json!({"ids": [a.0, art.0]})).unwrap();
    click(&mut app, &["Saved Shape Searches"], "Dots on Corners");
    let id = host::dialog_id(&app);
    assert_eq!(host::read(&app, id, |f| f.text("replace").map(str::to_owned)), Some("oneAtATime".into()));
    assert_eq!(host::read(&app, id, |f| f.text("placeAt").map(str::to_owned)), Some("anchors".into()));
    host::cancel(&app, id);
    host::frame(&mut app);
}

/// Review: every search Save Settings As keeps (up to 20) shows in the menus.
#[test]
fn every_saved_search_shows_in_the_menus() {
    let (mut app, _) = app();
    for i in 0..20 {
        app.run("addon.select.saveShapeSearch", json!({"kind": "select", "name": format!("S{i}"), "settings": {}})).unwrap();
    }
    assert_eq!(shown(&app, &["Saved Shape Searches"]).len(), 20);
    assert_eq!(shown(&app, &["Saved Shape Searches", "Delete Saved Shape Search"]).len(), 20);
}

/// Review: an id ending in 0 stands for no slot (slots count from 1), without a panic.
#[test]
fn slot_zero_is_no_slot() {
    assert_eq!(super::slot("addon.select.savedSearch0"), None);
    assert_eq!(super::slot("addon.select.deleteSavedSearch0"), None);
    assert_eq!(super::slot("addon.select.savedSearch1"), Some((0, false)));
}
