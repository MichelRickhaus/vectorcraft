use serde_json::{Value, json};
use vectorcraft_doc::NodeId;
use vectorcraft_engine::Session;

use crate::VectorcraftApp;
use crate::addons::dialogs::tests as host;

fn id(v: &Value) -> NodeId {
    NodeId(v["id"].as_u64().unwrap())
}

/// An app with a window, a square to fill and a dot beside it, both selected.
fn app() -> (VectorcraftApp, NodeId, NodeId) {
    let mut app = crate::testing::windowed(VectorcraftApp::new(Session::new(), Default::default()));
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    let shape = id(&app.run("shape.rectangle", json!({"x": 10, "y": 10, "width": 200, "height": 200})).unwrap());
    let dot = id(&app.run("shape.ellipse", json!({"x": 300, "y": 20, "width": 8, "height": 8})).unwrap());
    app.run("select.set", json!({"ids": [shape.0, dot.0]})).unwrap();
    (app, shape, dot)
}

/// How many objects the fill holding `shape` has besides its hidden pieces and the shape (the
/// copies), if any.
fn copies(app: &VectorcraftApp, shape: NodeId) -> Option<usize> {
    let d = &app.session.doc().unwrap().doc;
    let up = d.ancestry(shape)?;
    let parent = d.node(*up.get(up.len().checked_sub(2)?)?)?;
    Some(parent.children()?.len() - 2)
}

/// The dialog previews the fill, follows its fields, makes it one undo step on OK and leaves the
/// document as it was on Cancel.
#[test]
fn the_dialog_previews_the_fill_and_makes_it_on_ok() {
    let (mut app, shape, dot) = app();
    let undo = app.session.doc().unwrap().history.undo.len();
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    let dlg = host::dialog_id(&app);
    host::frame(&mut app);
    assert_eq!(copies(&app, shape), Some(20), "20 copies of the one piece, by default");
    host::set(&app, dlg, "copies", json!(35));
    host::frame(&mut app);
    assert_eq!(copies(&app, shape), Some(35));
    host::cancel(&app, dlg);
    host::frame(&mut app);
    assert!(app.session.doc().unwrap().doc.node(dot).is_some(), "Cancel puts the art back");
    assert_eq!(app.session.doc().unwrap().history.undo.len(), undo);

    app.run("select.set", json!({"ids": [shape.0, dot.0]})).unwrap();
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    let dlg = host::dialog_id(&app);
    host::frame(&mut app);
    assert!(host::confirm(&app, dlg));
    host::frame(&mut app);
    assert!(!app.any_dialog_open());
    assert_eq!(copies(&app, shape), Some(20));
    assert_eq!(app.session.doc().unwrap().history.undo.len(), undo + 1, "one undo step");
}

/// With only one object selected there is nothing to fill with: the dialog doesn't open and says why.
#[test]
fn the_dialog_needs_a_shape_and_art() {
    let (mut app, shape, _) = app();
    app.run("select.set", json!({"ids": [shape.0]})).unwrap();
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    assert!(!app.any_dialog_open());
    assert!(app.ui.status.contains("fill"), "{}", app.ui.status);
}

/// With a fill selected, the dialog opens on its settings, and OK changes them in the same fill.
#[test]
fn the_dialog_changes_a_selected_fill() {
    let (mut app, shape, _) = app();
    let g = id(&app.run("addon.packFill.make", json!({"copies": 12, "seed": 5, "varyRotation": 40})).unwrap());
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    let dlg = host::dialog_id(&app);
    host::frame(&mut app);
    let seen = host::read(&app, dlg, |f| (f.int("copies"), f.int("seed"), f.bool("varyRotationOn"), f.number("varyRotation")));
    assert_eq!(seen, (Some(12), Some(5), Some(true), Some(40.0)));
    host::set(&app, dlg, "varyRotationOn", json!(false));
    host::set(&app, dlg, "copies", json!(3));
    host::frame(&mut app);
    assert!(host::confirm(&app, dlg));
    host::frame(&mut app);
    assert_eq!(copies(&app, shape), Some(3));
    let params = app.session.doc().unwrap().doc.node(g).unwrap().pack_fill().unwrap().params.clone();
    assert_eq!((params["copies"].clone(), params["varyRotation"].clone()), (json!(3), json!(0.0)), "{params}");
}

/// Release and Expand are in the menu and work on the selected fill.
#[test]
fn release_and_expand_from_the_menu() {
    let (mut app, shape, dot) = app();
    let g = id(&app.run("addon.packFill.make", json!({"copies": 4})).unwrap());
    host::open_item(&mut app, "Arrange Tools", "Release Fill with Copies");
    host::frame(&mut app);
    let d = &app.session.doc().unwrap().doc;
    assert!(d.node(g).is_none() && d.node(dot).is_some_and(|n| n.visible) && d.node(shape).is_some());
    app.run("edit.undo", json!({})).unwrap();
    app.run("select.set", json!({"ids": [g.0]})).unwrap();
    host::open_item(&mut app, "Arrange Tools", "Expand Fill with Copies");
    host::frame(&mut app);
    assert!(app.session.doc().unwrap().doc.node(g).unwrap().pack_fill().is_none());
}

/// OK says how many of the copies asked for found room.
#[test]
fn ok_says_how_many_copies_were_placed() {
    let (mut app, shape, _) = app();
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    let dlg = host::dialog_id(&app);
    for (key, value) in [("method", json!("outlines")), ("scale", json!(1000.0)), ("copies", json!(30))] {
        host::set(&app, dlg, key, value);
    }
    host::frame(&mut app);
    assert!(host::confirm(&app, dlg));
    host::frame(&mut app);
    let placed = copies(&app, shape).unwrap();
    assert!(placed < 30, "80 pt copies can't all fit in a 200 pt square");
    assert_eq!(app.ui.status, format!("{placed} of 30 copies placed"));
}

/// A new fill's dialog opens on the values OK last used; a selected fill's on its own.
#[test]
fn the_dialog_opens_on_the_values_last_used() {
    let (mut app, shape, dot) = app();
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    let dlg = host::dialog_id(&app);
    host::set(&app, dlg, "copies", json!(35));
    host::set(&app, dlg, "seed", json!(9));
    host::set(&app, dlg, "varyRotationOn", json!(true));
    host::frame(&mut app);
    assert!(host::confirm(&app, dlg));
    host::frame(&mut app);

    let other = id(&app.run("shape.rectangle", json!({"x": 10, "y": 220, "width": 60, "height": 60})).unwrap());
    let dot2 = id(&app.run("shape.ellipse", json!({"x": 300, "y": 250, "width": 8, "height": 8})).unwrap());
    app.run("select.set", json!({"ids": [other.0, dot2.0]})).unwrap();
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    let dlg = host::dialog_id(&app);
    let seen = host::read(&app, dlg, |f| (f.int("copies"), f.int("seed"), f.bool("varyRotationOn")));
    assert_eq!(seen, (Some(35), Some(9), Some(true)));
    host::cancel(&app, dlg);
    host::frame(&mut app);

    let fill = app.session.doc().unwrap().doc.ancestry(shape).unwrap();
    let fill = fill[fill.len() - 2];
    app.run("select.set", json!({"ids": [fill.0]})).unwrap();
    app.run("addon.packFill.edit", json!({"id": fill.0, "copies": 7, "seed": 2})).unwrap();
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    let dlg = host::dialog_id(&app);
    assert_eq!(host::read(&app, dlg, |f| (f.int("copies"), f.int("seed"))), (Some(7), Some(2)), "the fill's own");
    let _ = dot;
}

/// New Seed puts another seed in the field, and the preview follows it.
#[test]
fn new_seed_draws_another_arrangement() {
    let (mut app, shape, _) = app();
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    let dlg = host::dialog_id(&app);
    host::frame(&mut app);
    let first = |app: &VectorcraftApp| {
        let d = &app.session.doc().unwrap().doc;
        let up = d.ancestry(shape).unwrap();
        d.node(up[up.len() - 2]).unwrap().children().unwrap()[2].geometric_bounds()
    };
    let before = first(&app);
    app.dialogs().unwrap().with(|h| super::act(h.get_mut_by_id(dlg).unwrap(), super::NEW_SEED));
    host::frame(&mut app);
    let seed = host::read(&app, dlg, |f| f.int("seed"));
    assert!(seed.is_some_and(|s| s != 0), "{seed:?}");
    assert_ne!(first(&app), before, "the copies moved");
}

/// Review: a fill made without `copies` opens on the command's default, one of each piece, so an
/// unchanged OK changes nothing.
#[test]
fn a_fill_opens_on_the_settings_it_left_to_the_command() {
    let (mut app, _, _) = app();
    app.run("addon.packFill.make", json!({})).unwrap();
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    let dlg = host::dialog_id(&app);
    host::frame(&mut app);
    assert_eq!(host::read(&app, dlg, |f| f.int("copies")), Some(1));
}

/// Opened on a fill, the dialog changes that fill, even when another one is selected before OK.
#[test]
fn the_dialog_changes_the_fill_it_opened_on() {
    let (mut app, shape, _) = app();
    let a = id(&app.run("addon.packFill.make", json!({"copies": 12})).unwrap());
    let other = id(&app.run("shape.rectangle", json!({"x": 250, "y": 150, "width": 100, "height": 100})).unwrap());
    let dot = id(&app.run("shape.ellipse", json!({"x": 380, "y": 280, "width": 6, "height": 6})).unwrap());
    app.run("select.set", json!({"ids": [other.0, dot.0]})).unwrap();
    let b = id(&app.run("addon.packFill.make", json!({"container": other.0, "copies": 3})).unwrap());
    app.run("select.set", json!({"ids": [a.0]})).unwrap();
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    let dlg = host::dialog_id(&app);
    host::frame(&mut app);
    host::set(&app, dlg, "copies", json!(7));
    host::frame(&mut app);
    app.session.execute("select.set", &json!({"ids": [b.0]})).unwrap();
    assert!(host::confirm(&app, dlg));
    host::frame(&mut app);
    assert_eq!((copies(&app, shape), copies(&app, other)), (Some(7), Some(3)), "the fill the dialog opened on changed, the other one not");
}

/// Opened on a fill, the dialog changes that fill when nothing or an ordinary object is selected
/// before OK.
#[test]
fn the_dialog_changes_its_fill_with_nothing_or_other_art_selected() {
    for select_other in [false, true] {
        let (mut app, shape, _) = app();
        let a = id(&app.run("addon.packFill.make", json!({"copies": 12})).unwrap());
        let other = id(&app.run("shape.rectangle", json!({"x": 250, "y": 150, "width": 40, "height": 40})).unwrap());
        app.run("select.set", json!({"ids": [a.0]})).unwrap();
        host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
        let dlg = host::dialog_id(&app);
        host::frame(&mut app);
        host::set(&app, dlg, "copies", json!(7));
        host::frame(&mut app);
        let ids: Vec<u64> = if select_other { vec![other.0] } else { vec![] };
        app.session.execute("select.set", &json!({ "ids": ids })).unwrap();
        host::set(&app, dlg, "copies", json!(6));
        host::frame(&mut app);
        assert_eq!(copies(&app, shape), Some(6), "the preview follows on the fill (other art selected: {select_other})");
        assert!(host::confirm(&app, dlg));
        host::frame(&mut app);
        assert_eq!(copies(&app, shape), Some(6), "OK changed the fill (other art selected: {select_other}); status: {}", app.ui.status);
    }
}

/// Reopened while a new fill previews, the dialog opens on the shape and art again (not on the
/// previewed fill, which the reopening rolls back) and makes the fill on OK.
#[test]
fn reopened_during_a_new_fills_preview_it_makes_the_fill() {
    let (mut app, shape, _) = app();
    app.run("ui.menuDialog", json!({"command": super::COMMAND})).unwrap();
    host::frame(&mut app);
    assert_eq!(copies(&app, shape), Some(20), "previewed");
    app.run("ui.menuDialog", json!({"command": super::COMMAND})).unwrap();
    let dlg = host::dialog_id(&app);
    host::frame(&mut app);
    assert_eq!(copies(&app, shape), Some(20), "the reopened dialog previews the fill; status: {}", app.ui.status);
    assert!(host::confirm(&app, dlg));
    host::frame(&mut app);
    assert_eq!(copies(&app, shape), Some(20), "OK made the fill; status: {}", app.ui.status);
}

/// Reopened while a change to a fill previews, the dialog opens on the fill's own settings, not on
/// the previewed ones.
#[test]
fn reopened_during_a_fill_change_preview_it_opens_on_the_fills_settings() {
    let (mut app, shape, _) = app();
    let g = id(&app.run("addon.packFill.make", json!({"copies": 12})).unwrap());
    app.run("select.set", json!({"ids": [g.0]})).unwrap();
    app.run("ui.menuDialog", json!({"command": super::COMMAND})).unwrap();
    let dlg = host::dialog_id(&app);
    host::frame(&mut app);
    host::set(&app, dlg, "copies", json!(7));
    host::frame(&mut app);
    assert_eq!(copies(&app, shape), Some(7), "previewed");
    app.run("ui.menuDialog", json!({"command": super::COMMAND})).unwrap();
    let dlg = host::dialog_id(&app);
    assert_eq!(host::read(&app, dlg, |f| f.int("copies")), Some(12));
}

/// Asked for with only one ordinary object selected, the dialog is refused and leaves another open
/// add-on dialog (and its fields) as it was.
#[test]
fn a_refused_open_keeps_another_open_dialog() {
    let (mut app, shape, _) = app();
    app.run("select.set", json!({"ids": [shape.0]})).unwrap();
    app.run("ui.menuDialog", json!({"command": crate::addons::color::random_fill::COMMAND})).unwrap();
    let dlg = host::dialog_id(&app);
    host::set(&app, dlg, "seed", json!(77));
    host::frame(&mut app);
    let _ = app.run("ui.menuDialog", json!({"command": super::COMMAND}));
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    host::frame(&mut app);
    assert!(app.any_dialog_open(), "the other dialog stays open; status: {}", app.ui.status);
    assert_eq!(host::dialog_id(&app), dlg);
    assert_eq!(host::read(&app, dlg, |f| f.int("seed")), Some(77), "its fields as they were");
}

/// A fill made with a seed larger than the dialog's Seed field holds (by a script, or in a saved
/// file) keeps that seed through the dialog when the field is left alone, so OK rearranges nothing.
#[test]
fn a_large_seed_the_field_cannot_hold_is_kept() {
    for seed in [json!(5_000_000_000_000u64), json!(18_446_744_073_709_551_000u64)] {
        let (mut app, _, _) = app();
        let g = id(&app.run("addon.packFill.make", json!({"copies": 6, "seed": seed})).unwrap());
        app.run("select.set", json!({"ids": [g.0]})).unwrap();
        host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
        let dlg = host::dialog_id(&app);
        host::frame(&mut app);
        assert!(host::confirm(&app, dlg));
        host::frame(&mut app);
        let kept = app.session.doc().unwrap().doc.node(g).unwrap().pack_fill().unwrap().params["seed"].clone();
        assert_eq!(kept, seed, "status: {}", app.ui.status);
        // A seed typed in the field is the one used.
        host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
        let dlg = host::dialog_id(&app);
        host::set(&app, dlg, "seed", json!(42));
        host::frame(&mut app);
        assert!(host::confirm(&app, dlg));
        host::frame(&mut app);
        assert_eq!(app.session.doc().unwrap().doc.node(g).unwrap().pack_fill().unwrap().params["seed"], json!(42));
    }
}

/// The boxes of a fill's copies, to tell one arrangement from another.
fn arrangement(app: &VectorcraftApp, g: NodeId) -> Vec<Option<craft_geom::Rect>> {
    let d = &app.session.doc().unwrap().doc;
    d.node(g).unwrap().children().unwrap().iter().skip(2).map(|c| c.geometric_bounds()).collect()
}

/// A large seed replaced in the field stays replaced, even when the field is set back to the value
/// it showed on opening.
#[test]
fn a_large_seed_replaced_in_the_field_stays_replaced() {
    let (mut app, _, _) = app();
    let g = id(&app.run("addon.packFill.make", json!({"copies": 6, "seed": 5_000_000_000_000u64})).unwrap());
    app.run("select.set", json!({"ids": [g.0]})).unwrap();
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    let dlg = host::dialog_id(&app);
    host::frame(&mut app);
    host::set(&app, dlg, "seed", json!(42));
    host::frame(&mut app);
    host::set(&app, dlg, "seed", json!(999_999_999));
    host::frame(&mut app);
    assert!(host::confirm(&app, dlg));
    host::frame(&mut app);
    assert_eq!(app.session.doc().unwrap().doc.node(g).unwrap().pack_fill().unwrap().params["seed"], json!(999_999_999));
}

/// A large seed written as a whole float (1e16, by a script or in a file) is kept too, and OK
/// gives the same arrangement.
#[test]
fn a_large_seed_written_as_a_float_is_kept() {
    let (mut app, _, _) = app();
    let g = id(&app.run("addon.packFill.make", json!({"copies": 6, "seed": 1e16})).unwrap());
    let before = arrangement(&app, g);
    app.run("select.set", json!({"ids": [g.0]})).unwrap();
    host::open_item(&mut app, "Arrange Tools", "Fill Shape with Copies…");
    let dlg = host::dialog_id(&app);
    host::frame(&mut app);
    assert!(host::confirm(&app, dlg));
    host::frame(&mut app);
    assert_eq!(app.session.doc().unwrap().doc.node(g).unwrap().pack_fill().unwrap().params["seed"], json!(1e16));
    assert_eq!(arrangement(&app, g), before, "the same arrangement");
}
