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

/// A sample square below what is drawn after it.
fn sample(app: &mut VectorcraftApp) -> NodeId {
    NodeId(app.run("shape.rectangle", json!({"x": 10, "y": 200, "width": 20, "height": 20})).unwrap()["id"].as_u64().unwrap())
}

/// Replace (One Match at a Time) with `sample` and the art above it selected; the matches
/// `[a, b, c]` of `app()`, the first selected.
fn one_at_a_time(app: &mut VectorcraftApp, sample: NodeId, art: NodeId, pick: &str) {
    app.run("select.set", json!({"ids": [sample.0, art.0]})).unwrap();
    host::open_item(app, "Selection Tools", "Replace Matching Shapes…");
    let id = host::dialog_id(app);
    host::set(app, id, "replace", json!("oneAtATime"));
    host::set(app, id, "pick", json!(pick));
    host::frame(app);
    assert!(host::confirm(app, id));
    host::frame(app);
}

/// Review: with one member of a group per match, each Replace This Match takes the next member,
/// as replacing them all at once does.
#[test]
fn replace_this_match_goes_on_through_the_group_members() {
    let (mut app, [a, b, c]) = app();
    let square = sample(&mut app);
    let dot = app.run("shape.ellipse", json!({"x": 10, "y": 250, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap();
    let tri = app.run("shape.polygon", json!({"cx": 30, "cy": 252, "radius": 3, "sides": 3})).unwrap()["id"].as_u64().unwrap();
    app.run("select.set", json!({"ids": [dot, tri]})).unwrap();
    app.run("object.group", json!({})).unwrap();
    let group = selected(&app)[0];
    one_at_a_time(&mut app, square, group, "inOrder");
    let mut anchors = vec![];
    for _ in [a, b, c] {
        host::open_item(&mut app, "Selection Tools", "Replace This Match");
        let d = &app.session.doc().unwrap().doc;
        // The copy is the object the replaced match's place holds: find the newest path.
        let newest = d.layers[0]
            .children()
            .unwrap()
            .iter()
            .filter_map(|n| n.path_data().map(|p| (n.id, p.subpaths[0].anchors.len())))
            .max_by_key(|(id, _)| id.0)
            .unwrap();
        anchors.push(newest.1);
    }
    assert_eq!(anchors, vec![3, 4, 3], "top member, the other, the top again");
}

/// Review: a match deleted while stepping is left out of the count, and the stepping goes on.
#[test]
fn a_match_deleted_while_stepping_is_left_out() {
    let (mut app, [a, b, c]) = app();
    let square = sample(&mut app);
    let art = NodeId(app.run("shape.ellipse", json!({"x": 10, "y": 250, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap());
    one_at_a_time(&mut app, square, art, "whole");
    assert_eq!(selected(&app), vec![a]);
    app.run("select.set", json!({"ids": [b.0]})).unwrap();
    app.run("edit.clear", json!({})).unwrap();
    app.run("select.set", json!({"ids": [a.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    assert_eq!(selected(&app), vec![c]);
    assert_eq!(app.ui.status, "Match 1 of 1");
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    assert_eq!(app.ui.status, "Every match is replaced.");
}

/// Review: when the replacement group changes while stepping one member a time, the picks so far
/// no longer say which members were used: Replace This Match ends the stepping and says why,
/// leaving the match as it is.
#[test]
fn a_changed_group_ends_the_stepping() {
    let (mut app, [a, b, c]) = app();
    let square = sample(&mut app);
    let dot = app.run("shape.ellipse", json!({"x": 10, "y": 250, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap();
    let tri = app.run("shape.polygon", json!({"cx": 30, "cy": 252, "radius": 3, "sides": 3})).unwrap()["id"].as_u64().unwrap();
    app.run("select.set", json!({"ids": [dot, tri]})).unwrap();
    app.run("object.group", json!({})).unwrap();
    let group = selected(&app)[0];
    one_at_a_time(&mut app, square, group, "randomOnce");
    assert_eq!(app.ui.status, "Match 1 of 3");
    let first = selected(&app);
    app.run("select.set", json!({"ids": [tri]})).unwrap();
    app.run("edit.clear", json!({})).unwrap();
    app.run("select.set", json!({"ids": first.iter().map(|i| i.0).collect::<Vec<_>>()})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    assert_eq!(app.ui.status, "The replacement group changed. Open Replace Matching Shapes again to go on.");
    let d = &app.session.doc().unwrap().doc;
    assert!(d.node(first[0]).is_some());
    assert_eq!([a, b, c].iter().filter(|id| d.node(**id).is_some()).count(), 3);
}

/// Review: an Undo while stepping (which may free ids the stepping names) ends it, and says so.
#[test]
fn an_undo_ends_the_stepping() {
    let (mut app, [a, ..]) = app();
    let square = sample(&mut app);
    let art = NodeId(app.run("shape.ellipse", json!({"x": 10, "y": 250, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap());
    one_at_a_time(&mut app, square, art, "whole");
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    let next = selected(&app);
    app.run("edit.undo", json!({})).unwrap();
    app.run("select.set", json!({"ids": next.iter().map(|i| i.0).collect::<Vec<_>>()})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    assert_eq!(app.ui.status, "The document went back to an earlier state. Open Replace Matching Shapes again to go on.");
    assert!(app.session.doc().unwrap().doc.node(a).is_some(), "the undone replacement stays undone");
}

/// Review: File › Revert (which replaces the document, ids and all) ends the stepping too.
#[test]
fn a_revert_ends_the_stepping() {
    let (mut app, _) = app();
    let square = sample(&mut app);
    let art = NodeId(app.run("shape.ellipse", json!({"x": 10, "y": 250, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap());
    one_at_a_time(&mut app, square, art, "whole");
    app.session.doc_mut().unwrap().reverts += 1;
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    assert_eq!(app.ui.status, "The document went back to an earlier state. Open Replace Matching Shapes again to go on.");
}

/// Review: a rollback (leaving symbol editing unchanged puts the document back) ends the stepping.
#[test]
fn a_rollback_ends_the_stepping() {
    let (mut app, _) = app();
    let square = sample(&mut app);
    let art = NodeId(app.run("shape.ellipse", json!({"x": 10, "y": 250, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap());
    one_at_a_time(&mut app, square, art, "whole");
    app.session.doc_mut().unwrap().rollbacks += 1;
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    assert_eq!(app.ui.status, "The document went back to an earlier state. Open Replace Matching Shapes again to go on.");
}

/// Review: after the document goes back to an earlier state (here File › Revert), the list kept no
/// longer steps: its ids may name other art now. Selecting one of them alone gives nothing to step.
#[test]
fn a_revert_drops_the_list_next_match_follows() {
    let (mut app, [a, b, _]) = app();
    host::open_item(&mut app, "Selection Tools", "Next Match");
    assert_eq!(selected(&app), vec![a]);
    app.run("select.set", json!({"ids": [b.0]})).unwrap();
    assert!(super::enabled(&app), "b is in the list kept");
    app.session.doc_mut().unwrap().reverts += 1;
    assert!(!super::enabled(&app), "the list is gone after a revert");
    host::open_item(&mut app, "Selection Tools", "Next Match");
    assert_eq!(selected(&app), vec![b], "nothing stepped");
    app.session.doc_mut().unwrap().history_restores += 1;
    app.run("select.set", json!({"ids": [a.0, b.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Next Match");
    assert_eq!(selected(&app), vec![a], "a new list from the selection steps again");
    host::open_item(&mut app, "Selection Tools", "Next Match");
    assert_eq!(selected(&app), vec![b]);
}

/// Review: with each group member used once, One Match at a Time still steps through every match,
/// not only the first ones the members would reach replacing them all at once: a match skipped
/// leaves its member for a later one.
#[test]
fn one_member_at_a_time_steps_through_every_match() {
    let (mut app, [a, b, c]) = app();
    let square = sample(&mut app);
    let dot = app.run("shape.ellipse", json!({"x": 10, "y": 250, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap();
    let tri = app.run("shape.polygon", json!({"cx": 30, "cy": 252, "radius": 3, "sides": 3})).unwrap()["id"].as_u64().unwrap();
    app.run("select.set", json!({"ids": [dot, tri]})).unwrap();
    app.run("object.group", json!({})).unwrap();
    let group = selected(&app)[0];
    one_at_a_time(&mut app, square, group, "randomOnce");
    assert_eq!(app.ui.status, "Match 1 of 3");
    let mut seen = selected(&app);
    for _ in 0..2 {
        host::open_item(&mut app, "Selection Tools", "Next Match");
        seen.extend(selected(&app));
    }
    seen.sort();
    assert_eq!(seen, vec![a, b, c], "Next Match reaches every match");
}

/// Review: when no match left can be selected after Replace This Match (here they were locked),
/// the replacement stays done and the stepping ends, saying why.
#[test]
fn replace_this_match_ends_when_no_match_left_can_be_selected() {
    let (mut app, [a, b, c]) = app();
    let square = sample(&mut app);
    let art = NodeId(app.run("shape.ellipse", json!({"x": 10, "y": 250, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap());
    one_at_a_time(&mut app, square, art, "whole");
    assert_eq!(selected(&app), vec![a]);
    app.run("select.set", json!({"ids": [b.0, c.0]})).unwrap();
    app.run("object.lock", json!({})).unwrap();
    app.run("select.set", json!({"ids": [a.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    assert!(app.session.doc().unwrap().doc.node(a).is_none(), "a is replaced");
    assert_eq!(app.ui.status, "No match left can be selected.");
    assert!(!super::can_replace(&app));
}

/// Review: with Current Artboard, Replace This Match searches the artboard the matches were found
/// on, though another artboard became active since; with that artboard deleted it ends the
/// stepping and says why.
#[test]
fn replace_this_match_keeps_the_artboard_the_matches_were_found_on() {
    let (mut app, [a, b, _]) = app();
    app.run("artboard.new", json!({"x": 0, "y": 1000, "width": 300, "height": 300})).unwrap();
    let square = sample(&mut app);
    let art = NodeId(app.run("shape.ellipse", json!({"x": 10, "y": 250, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap());
    // The active artboard is the view's.
    app.view_mut().unwrap().artboard = 0;
    app.run("select.set", json!({"ids": [square.0, art.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace Matching Shapes…");
    let id = host::dialog_id(&app);
    host::set(&app, id, "replace", json!("oneAtATime"));
    host::set(&app, id, "within", json!("artboard"));
    host::frame(&mut app);
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    assert_eq!(selected(&app), vec![a]);
    app.view_mut().unwrap().artboard = 1;
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    assert!(app.session.doc().unwrap().doc.node(a).is_none(), "a is replaced: {}", app.ui.status);
    assert_eq!(app.view().unwrap().artboard, 1, "the active artboard stays");
    let other = app.session.doc().unwrap().doc.artboards[1].id;
    assert_eq!(app.session.doc().unwrap().active_artboard, Some(other));
    assert_eq!(selected(&app), vec![b]);

    app.run("artboard.delete", json!({"index": 0})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    assert!(app.session.doc().unwrap().doc.node(b).is_some(), "b stays");
    assert_eq!(app.ui.status, "The artboard the matches were found on was deleted. Open Replace Matching Shapes again to go on.");
}

/// Replace This Match's journal entry names the artboard the matches were found on: replayed while
/// another artboard is active, it replaces the same match.
#[test]
fn replace_this_match_replays_on_the_artboard_the_matches_were_found_on() {
    let (mut app, [a, _, _]) = app();
    app.run("artboard.new", json!({"x": 0, "y": 1000, "width": 300, "height": 300})).unwrap();
    let square = sample(&mut app);
    let art = NodeId(app.run("shape.ellipse", json!({"x": 10, "y": 250, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap());
    app.view_mut().unwrap().artboard = 0;
    app.run("select.set", json!({"ids": [square.0, art.0]})).unwrap();
    host::open_item(&mut app, "Selection Tools", "Replace Matching Shapes…");
    let id = host::dialog_id(&app);
    host::set(&app, id, "replace", json!("oneAtATime"));
    host::set(&app, id, "within", json!("artboard"));
    host::frame(&mut app);
    assert!(host::confirm(&app, id));
    host::frame(&mut app);
    app.view_mut().unwrap().artboard = 1;
    host::open_item(&mut app, "Selection Tools", "Replace This Match");
    assert!(app.session.doc().unwrap().doc.node(a).is_none(), "a is replaced: {}", app.ui.status);
    // Stepping on to the next match comes after the replacement in the journal.
    let (cmd, p) = app.session.journal.iter().rev().find(|(cmd, _)| cmd == super::super::shapes::REPLACE).unwrap().clone();
    while app.session.doc().unwrap().doc.node(a).is_none() {
        app.run("edit.undo", json!({})).unwrap();
    }
    let other = app.session.doc().unwrap().doc.artboards[1].id;
    app.session.active_mut().unwrap().active_artboard = Some(other);
    let r = app.session.replay(&cmd, &p);
    assert!(r.is_ok(), "{r:?}");
    assert!(app.session.doc().unwrap().doc.node(a).is_none(), "a is replaced again");
}
