//! Select by Artboards.

use serde_json::{Value, json};
use vectorcraft_doc::NodeId;

use crate::Session;

const C: &str = "addon.select.byArtboards";

/// A document with three 100 × 100 artboards in a row, 50 pt apart: 0 at x 0, 1 at x 150, 2 at x 300.
fn three_boards() -> Session {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 100, "height": 100})).unwrap();
    for x in [150, 300] {
        s.execute("artboard.new", &json!({"x": x, "y": 0, "width": 100, "height": 100})).unwrap();
    }
    s
}

fn rect(s: &mut Session, x: f64, y: f64, w: f64, h: f64) -> NodeId {
    NodeId(s.execute("shape.rectangle", &json!({"x": x, "y": y, "width": w, "height": h})).unwrap()["id"].as_u64().unwrap())
}

fn pick(s: &mut Session, p: Value) -> Vec<NodeId> {
    s.execute("select.none", &json!({})).unwrap();
    let r = s.execute(C, &p).unwrap();
    let mut ids = s.doc().unwrap().selection.objects.clone();
    assert_eq!(r["count"], json!(ids.len()));
    ids.sort();
    ids
}

#[test]
fn selects_by_overlap_inside_and_outside_several_artboards() {
    let mut s = three_boards();
    let a = rect(&mut s, 10.0, 10.0, 20.0, 20.0); // inside 0
    let ab = rect(&mut s, 90.0, 40.0, 80.0, 20.0); // across 0 and 1
    let b = rect(&mut s, 160.0, 10.0, 20.0, 20.0); // inside 1
    let c = rect(&mut s, 310.0, 10.0, 20.0, 20.0); // inside 2
    let off = rect(&mut s, 0.0, 200.0, 20.0, 20.0); // on no board
    let edge = rect(&mut s, 0.0, 0.0, 100.0, 100.0); // flush with board 0
    let want = |mut v: Vec<NodeId>| {
        v.sort();
        v
    };
    assert_eq!(pick(&mut s, json!({"artboards": [0, 1]})), want(vec![a, ab, b, edge]));
    assert_eq!(pick(&mut s, json!({"artboards": [0, 1], "relation": "overlap"})), want(vec![a, ab, b, edge]));
    // Wholly within one board, edges included; straddling two boards is not inside either.
    assert_eq!(pick(&mut s, json!({"artboards": [0, 1], "relation": "inside"})), want(vec![a, b, edge]));
    assert_eq!(pick(&mut s, json!({"artboards": [0, 1], "relation": "outside"})), want(vec![c, off]));
    assert_eq!(pick(&mut s, json!({"artboards": [2], "relation": "outside"})), want(vec![a, ab, b, off, edge]));
    // One board does what All on Active Artboard does.
    for i in 0..3u64 {
        s.execute("select.allOnArtboard", &json!({"artboard": i})).unwrap();
        let mut on = s.doc().unwrap().selection.objects.clone();
        on.sort();
        assert_eq!(pick(&mut s, json!({"artboards": [i]})), on, "board {i}");
    }
    // A board listed twice counts once.
    assert_eq!(pick(&mut s, json!({"artboards": [2, 2]})), vec![c]);
}

#[test]
fn hidden_locked_and_isolated_art_follow_select_all() {
    let mut s = three_boards();
    let a = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    let hidden = rect(&mut s, 40.0, 10.0, 20.0, 20.0);
    let locked = rect(&mut s, 70.0, 10.0, 20.0, 20.0);
    let far = rect(&mut s, 0.0, 300.0, 20.0, 20.0);
    s.execute("object.setProps", &json!({"ids": [hidden.0], "visible": false})).unwrap();
    s.execute("object.setProps", &json!({"ids": [locked.0], "locked": true})).unwrap();
    assert_eq!(pick(&mut s, json!({"artboards": [0]})), vec![a]);
    assert_eq!(pick(&mut s, json!({"artboards": [0], "relation": "outside"})), vec![far]);
    // Art held by a locked artboard is left out.
    s.execute("artboard.setProps", &json!({"index": 0, "locked": true})).unwrap();
    assert_eq!(pick(&mut s, json!({"artboards": [0]})), vec![]);
    s.execute("artboard.setProps", &json!({"index": 0, "locked": false})).unwrap();
    // In isolation mode only the isolated group's objects are looked at.
    let b = rect(&mut s, 20.0, 50.0, 10.0, 10.0);
    s.execute("select.none", &json!({})).unwrap();
    s.execute("select.set", &json!({"ids": [a.0, b.0]})).unwrap();
    let g = s.execute("object.group", &json!({})).unwrap()["id"].as_u64().unwrap();
    s.execute("object.isolate", &json!({"id": g})).unwrap();
    let mut both = vec![a, b];
    both.sort();
    assert_eq!(pick(&mut s, json!({"artboards": [0], "relation": "inside"})), both);
    assert_eq!(pick(&mut s, json!({"artboards": [1]})), vec![]);
}

#[test]
fn bad_params_are_errors_and_leave_the_selection() {
    let mut s = three_boards();
    let a = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    for p in [
        json!({}),
        json!({"artboards": []}),
        json!({"artboards": [3]}),
        json!({"artboards": [-1]}),
        json!({"artboards": [0.5]}),
        json!({"artboards": "0"}),
        json!({"artboards": [0], "relation": "near"}),
        json!({"artboards": [0], "relation": 1}),
        json!({"artboards": [0], "relatoin": "inside"}),
    ] {
        s.execute("select.set", &json!({"ids": [a.0]})).unwrap();
        assert!(s.execute(C, &p).is_err(), "{p}");
        assert_eq!(s.doc().unwrap().selection.objects, vec![a], "{p}");
    }
}

/// A malformed `artboards` entry is refused as one, naming the parameter, before any entry is
/// looked up; a value that is not a list, an empty list, a left-out list and a whole number past
/// the last artboard each have their own error.
#[test]
fn artboard_errors_say_what_is_wrong() {
    let mut s = three_boards();
    let a = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    let entries = "invalid parameters for `addon.select.byArtboards`: `artboards` must contain whole numbers";
    let not_a_list = "invalid parameters for `addon.select.byArtboards`: `artboards` must be a list of artboard indices";
    for (p, want) in [
        (json!({"artboards": ["1"]}), entries),
        (json!({"artboards": [-1]}), entries),
        (json!({"artboards": [1.5]}), entries),
        (json!({"artboards": [true]}), entries),
        (json!({"artboards": [9, "1"]}), entries),
        (json!({"artboards": "0"}), not_a_list),
        (json!({"artboards": null}), not_a_list),
        (json!({"artboards": []}), "invalid parameters for `addon.select.byArtboards`: choose at least one artboard"),
        (json!({}), "invalid parameters for `addon.select.byArtboards`: missing `artboards`"),
        (json!({"artboards": [9]}), "no such artboard"),
        (json!({"artboards": [0, 9]}), "no such artboard"),
    ] {
        s.execute("select.set", &json!({"ids": [a.0]})).unwrap();
        assert_eq!(s.execute(C, &p).unwrap_err().to_string(), want, "{p}");
        assert_eq!(s.doc().unwrap().selection.objects, vec![a], "{p}");
    }
    assert_eq!(pick(&mut s, json!({"artboards": [0, 0]})), vec![a]);
}

#[test]
fn a_symbol_instance_is_measured_by_its_art() {
    // The symbol's art, (100, 60) to (140, 80), drawn 50 pt up and left: (50, 10) to (90, 30), on
    // the 200 × 120 artboard, while the 20 × 20 square around the instance's origin lies off it.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="120"><defs><symbol id="Far"><rect x="100" y="60" width="40" height="20" fill="#f00"/></symbol></defs><use href="#Far" x="-50" y="-50"/></svg>"##;
    let mut s = Session::new();
    s.execute("document.open", &json!({"name": "far.svg", "dataBase64": vectorcraft_format::base64_encode(svg.as_bytes())})).unwrap();
    let mut instance = None;
    s.doc().unwrap().doc.walk(|n| {
        if matches!(n.kind, vectorcraft_doc::NodeKind::SymbolInstance { .. }) {
            instance = Some(n.id);
        }
    });
    let instance = instance.unwrap();
    assert_eq!(pick(&mut s, json!({"artboards": [0]})), vec![instance]);
    assert_eq!(pick(&mut s, json!({"artboards": [0], "relation": "inside"})), vec![instance]);
    assert_eq!(pick(&mut s, json!({"artboards": [0], "relation": "outside"})), vec![]);
}

/// Select by Link Status.
mod by_link_status {
    use serde_json::{Value, json};
    use vectorcraft_doc::{Document, NodeId};

    use crate::Session;
    use crate::tests_links::{BLUE, Folder, RED, place, png, session, write};

    const C: &str = "addon.select.byLinkStatus";

    /// One linked image whose file stays as it is (`ok`), one whose file changes (`modified`),
    /// one whose file goes (`missing`), an embedded one, and a placed document whose file goes
    /// (missing too), bottom to top.
    struct Links {
        s: Session,
        ok: NodeId,
        modified: NodeId,
        missing: NodeId,
        embedded: NodeId,
        document: NodeId,
        _dir: Folder,
    }

    /// [`Links`] in a fresh folder named after `name`: the files placed, then one changed and two
    /// removed.
    fn links(name: &str) -> Links {
        let dir = Folder::new(name);
        let (a, b, c, e, d) = (dir.file("ok.png"), dir.file("changes.png"), dir.file("goes.png"), dir.file("kept.png"), dir.file("page.vectorcraft"));
        write(&a, &png(10, 10, RED));
        write(&b, &png(12, 10, RED));
        write(&c, &png(14, 10, BLUE));
        write(&e, &png(16, 10, BLUE));
        write(&d, &vectorcraft_format::save_file(&Document::new(80.0, 50.0)));
        let mut s = session();
        let (ok, modified, missing) = (place(&mut s, &a), place(&mut s, &b), place(&mut s, &c));
        let embedded = NodeId(s.execute("file.place", &json!({"path": e, "at": [100, 100], "link": false})).unwrap()["ids"][0].as_u64().unwrap());
        let document = place(&mut s, &d);
        write(&b, &png(13, 10, BLUE));
        std::fs::remove_file(&c).unwrap();
        std::fs::remove_file(&d).unwrap();
        Links { s, ok, modified, missing, embedded, document, _dir: dir }
    }

    /// Run the command with `p`, which must succeed.
    fn run(s: &mut Session, p: Value) -> Value {
        s.execute(C, &p).unwrap_or_else(|e| panic!("{p}: {e}"))
    }

    /// `v` sorted.
    fn sorted(mut v: Vec<NodeId>) -> Vec<NodeId> {
        v.sort();
        v
    }

    /// The selected objects, sorted.
    fn selection(s: &Session) -> Vec<NodeId> {
        sorted(s.doc().unwrap().selection.objects.clone())
    }

    /// The ids of a JSON list, sorted.
    fn ids(v: &Value) -> Vec<NodeId> {
        sorted(v.as_array().unwrap().iter().map(|i| NodeId(i.as_u64().unwrap())).collect())
    }

    #[test]
    fn each_status_selects_its_images_and_placed_documents() {
        let Links { mut s, ok, modified, missing, embedded, document, _dir } = links("select-status");
        // As the Links panel lists them.
        let listed = s.execute("links.list", &json!({})).unwrap();
        let status = |id: NodeId| listed["links"].as_array().unwrap().iter().find(|r| r["id"] == id.0).unwrap()["status"].clone();
        assert_eq!([ok, modified, missing, embedded, document].map(status), ["ok", "modified", "missing", "embedded", "missing"].map(|s| json!(s)));
        let undo = s.doc().unwrap().history.undo.len();
        for (status, want) in [("linked", vec![ok]), ("modified", vec![modified]), ("missing", vec![missing, document]), ("embedded", vec![embedded])]
        {
            s.execute("select.none", &json!({})).unwrap();
            let r = run(&mut s, json!({"status": status}));
            assert_eq!((ids(&r["selected"]), r["count"].as_u64()), (sorted(want.clone()), Some(want.len() as u64)), "{status}: {r}");
            assert_eq!(selection(&s), sorted(want), "{status}");
            assert_eq!(r["skipped"], json!([]));
            assert!(r.get("zoom").is_none());
        }
        // Several at once, in stacking order (bottom first); a status listed twice counts once.
        let r = run(&mut s, json!({"status": ["missing", "linked", "missing"]}));
        assert_eq!(r["selected"], json!([ok.0, missing.0, document.0]));
        assert_eq!(s.doc().unwrap().history.undo.len(), undo, "only the selection changes");
    }

    #[test]
    fn ids_add_and_zoom() {
        let Links { mut s, ok, modified, embedded, document, _dir, .. } = links("select-options");
        // Only among the ids given; other objects among them (a rectangle) are passed over.
        let rect = s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 5, "height": 5})).unwrap()["id"].as_u64().unwrap();
        let r = run(&mut s, json!({"status": "missing", "ids": [document.0, ok.0, rect]}));
        assert_eq!(r["selected"], json!([document.0]));
        assert_eq!(selection(&s), vec![document]);
        // Added to the selection.
        let r = run(&mut s, json!({"status": "embedded", "add": true}));
        assert_eq!((r["count"].as_u64(), r["selected"].clone()), (Some(1), json!([embedded.0])));
        assert_eq!(selection(&s), sorted(vec![document, embedded]));
        // Replacing it by default.
        run(&mut s, json!({"status": "modified"}));
        assert_eq!(selection(&s), vec![modified]);
        // Nothing to select: added, the selection stays; replacing, it empties.
        let r = run(&mut s, json!({"status": "linked", "ids": [embedded.0], "add": true}));
        assert_eq!((r["count"].as_u64(), r["selected"].clone(), r["skipped"].clone()), (Some(0), json!([]), json!([])));
        assert_eq!(selection(&s), vec![modified]);
        run(&mut s, json!({"status": "linked", "ids": [embedded.0]}));
        assert_eq!(selection(&s), vec![]);
        // Zoom is reported for the caller (the desktop app zooms).
        assert_eq!(run(&mut s, json!({"status": "linked", "zoom": true}))["zoom"], true);
        assert!(run(&mut s, json!({"status": "linked", "zoom": false})).get("zoom").is_none());
    }

    #[test]
    fn hidden_locked_template_and_isolated_ones_are_skipped_with_the_reason() {
        let dir = Folder::new("select-skipped");
        let files: Vec<String> = (0..6).map(|i| dir.file(&format!("img{i}.png"))).collect();
        for (i, f) in files.iter().enumerate() {
            write(f, &png(10 + i as u32, 10, RED));
        }
        let mut s = session();
        let [free, hidden, locked, in_group, mate] = [0, 1, 2, 3, 4].map(|i| place(&mut s, &files[i]));
        s.execute("object.setProps", &json!({"ids": [hidden.0], "visible": false})).unwrap();
        s.execute("object.setProps", &json!({"ids": [locked.0], "locked": true})).unwrap();
        // Inside a locked group.
        s.execute("select.set", &json!({"ids": [in_group.0]})).unwrap();
        let g = s.execute("object.group", &json!({})).unwrap()["id"].as_u64().unwrap();
        s.execute("object.setProps", &json!({"ids": [g], "locked": true})).unwrap();
        // On a template layer.
        let layer = s.execute("layer.new", &json!({"name": "Trace"})).unwrap()["id"].as_u64().unwrap();
        let on_template = place(&mut s, &files[5]);
        s.execute("layer.setProps", &json!({"id": layer, "template": true})).unwrap();
        let r = run(&mut s, json!({"status": "linked"}));
        assert_eq!(ids(&r["selected"]), sorted(vec![free, mate]), "{r}");
        let mut reasons: Vec<(u64, String)> =
            r["skipped"].as_array().unwrap().iter().map(|k| (k["id"].as_u64().unwrap(), k["reason"].as_str().unwrap().to_string())).collect();
        reasons.sort();
        let mut want: Vec<(u64, String)> = [(hidden, "hidden"), (locked, "locked"), (in_group, "locked"), (on_template, "template")]
            .into_iter()
            .map(|(id, why)| (id.0, why.to_string()))
            .collect();
        want.sort();
        assert_eq!(reasons, want, "{r}");
        assert!(reasons.iter().all(|(_, why)| ["hidden", "locked", "template", "isolation"].contains(&why.as_str())));
        // In isolation mode, those outside the isolated group are left out.
        s.execute("select.set", &json!({"ids": [mate.0]})).unwrap();
        let iso = s.execute("object.group", &json!({})).unwrap()["id"].as_u64().unwrap();
        s.execute("object.isolate", &json!({"id": iso})).unwrap();
        let r = run(&mut s, json!({"status": "linked"}));
        assert_eq!(r["selected"], json!([mate.0]), "{r}");
        let why = |id: NodeId| r["skipped"].as_array().unwrap().iter().find(|k| k["id"] == id.0).map(|k| k["reason"].clone());
        assert_eq!(why(free), Some(json!("isolation")));
        assert_eq!(why(hidden), Some(json!("isolation")));
    }

    #[test]
    fn bad_params_are_errors_and_leave_the_selection() {
        let Links { mut s, ok, _dir, .. } = links("select-bad");
        for p in [
            json!({}),
            json!({"status": null}),
            json!({"status": []}),
            json!({"status": "lost"}),
            json!({"status": ["linked", "lost"]}),
            json!({"status": 3}),
            json!({"status": [true]}),
            json!({"status": "linked", "add": "yes"}),
            json!({"status": "linked", "zoom": 1}),
            json!({"status": "linked", "ids": "1"}),
            json!({"status": "linked", "ids": [999_999]}),
            json!({"status": "linked", "ids": [-1]}),
            json!({"status": "linked", "stauts": "missing"}),
        ] {
            s.execute("select.set", &json!({"ids": [ok.0]})).unwrap();
            assert!(s.execute(C, &p).is_err(), "{p}");
            assert_eq!(s.doc().unwrap().selection.objects, vec![ok], "{p}");
        }
        // Without a document it is off, not a crash.
        assert!(Session::new().execute(C, &json!({"status": "linked"})).is_err());
    }
}

/// Edit Points Only.
mod edit_points_only {
    use std::collections::{BTreeMap, BTreeSet};

    use serde_json::{Value, json};
    use vectorcraft_doc::NodeId;

    use super::rect;
    use crate::Session;

    const C: &str = "addon.select.editPointsOnly";

    /// A document with two rectangles, `a` and `b` (four anchors each, anchor 0 first).
    fn two() -> (Session, NodeId, NodeId) {
        let mut s = Session::new();
        s.execute("file.new", &json!({"width": 400, "height": 300})).unwrap();
        let a = rect(&mut s, 10.0, 10.0, 50.0, 50.0);
        let b = rect(&mut s, 100.0, 10.0, 50.0, 50.0);
        (s, a, b)
    }

    /// Anchors 0 and 1 of `a`, anchor 3 of `b`, and then segment 1 of `b` (its ends are anchors 1 and 2).
    fn mixed(s: &mut Session, a: NodeId, b: NodeId) {
        let items = json!([{"id": a.0, "anchors": [[0, 0], [0, 1]]}, {"id": b.0, "anchors": [[0, 3]]}]);
        s.execute("select.anchorsMany", &json!({"items": items})).unwrap();
        s.execute("select.segments", &json!({"id": b.0, "segments": [[0, 1]], "mode": "add"})).unwrap();
    }

    fn refs(v: &[(usize, usize)]) -> BTreeSet<(usize, usize)> {
        v.iter().copied().collect()
    }

    /// Selected objects, with the selected anchors of those selected in part.
    type Picked = (Vec<NodeId>, BTreeMap<NodeId, BTreeSet<(usize, usize)>>);

    /// The selected objects and their selected anchors.
    fn picked(s: &Session) -> Picked {
        let sel = &s.doc().unwrap().selection;
        (sel.objects.clone(), sel.anchors.clone())
    }

    #[test]
    fn selected_segments_drop_out_and_the_anchor_points_stay() {
        let (mut s, a, b) = two();
        mixed(&mut s, a, b);
        let before = s.doc().unwrap().selection.clone();
        assert_eq!(before.anchors[&b], refs(&[(0, 1), (0, 2), (0, 3)]), "a segment's ends move with it");
        let undo = s.doc().unwrap().history.undo.len();
        let r = s.execute(C, &json!({})).unwrap();
        assert_eq!(r, json!({"changed": true, "count": 2, "points": 3}));
        let sel = &s.doc().unwrap().selection;
        assert_eq!(sel.objects, vec![a, b]);
        assert_eq!(sel.anchors[&a], refs(&[(0, 0), (0, 1)]));
        assert_eq!(sel.anchors[&b], refs(&[(0, 3)]), "the segment's ends leave the selection");
        assert!(sel.segments.is_empty(), "no segment stays selected");
        assert_eq!(s.doc().unwrap().history.undo.len(), undo, "only the selection changes");
    }

    #[test]
    fn segment_ends_stay_as_anchor_points_when_asked() {
        let (mut s, a, b) = two();
        mixed(&mut s, a, b);
        let r = s.execute(C, &json!({"segmentEnds": true})).unwrap();
        assert_eq!(r, json!({"changed": true, "count": 2, "points": 5}));
        let sel = &s.doc().unwrap().selection;
        assert_eq!(sel.anchors[&b], refs(&[(0, 1), (0, 2), (0, 3)]));
        assert!(sel.segments.is_empty());
        // With the default, a path holding only a selected segment leaves the selection.
        s.execute("select.segments", &json!({"id": b.0, "segments": [[0, 0]]})).unwrap();
        s.execute("select.anchors", &json!({"id": a.0, "anchors": [[0, 2]], "mode": "add"})).unwrap();
        let r = s.execute(C, &json!({"segmentEnds": false})).unwrap();
        assert_eq!(r, json!({"changed": true, "count": 1, "points": 1}));
        assert_eq!(picked(&s), (vec![a], BTreeMap::from([(a, refs(&[(0, 2)]))])));
    }

    #[test]
    fn a_selection_of_anchor_points_alone_is_left_as_it_is() {
        let (mut s, a, b) = two();
        s.execute("select.anchors", &json!({"id": a.0, "anchors": [[0, 0], [0, 2]]})).unwrap();
        let before = picked(&s);
        assert_eq!(s.execute(C, &json!({})).unwrap(), json!({"changed": false, "count": 1, "points": 2}));
        assert_eq!(picked(&s), before);
        // Paths selected whole keep all their points.
        s.execute("select.set", &json!({"ids": [a.0, b.0]})).unwrap();
        assert_eq!(s.execute(C, &json!({})).unwrap(), json!({"changed": false, "count": 2, "points": 8}));
        assert_eq!(picked(&s), (vec![a, b], BTreeMap::new()));
    }

    #[test]
    fn explicit_anchor_picks_override_group_expansion_in_either_order() {
        for group_first in [true, false] {
            let (mut s, a, b) = two();
            s.execute("select.set", &json!({"ids": [a.0, b.0]})).unwrap();
            let group = NodeId(s.execute("object.group", &json!({})).unwrap()["id"].as_u64().unwrap());
            s.select(|_, sel| {
                sel.set(if group_first { vec![group, a] } else { vec![a, group] });
                sel.anchors.insert(a, refs(&[(0, 0)]));
            })
            .unwrap();
            let before = s.doc().unwrap().doc.node(a).unwrap().path_data().unwrap().clone();
            assert_eq!(s.execute(C, &json!({})).unwrap(), json!({"changed": true, "count": 2, "points": 5}));
            assert_eq!(s.doc().unwrap().selection.anchors[&a], refs(&[(0, 0)]));
            s.execute("object.move", &json!({"dx": 10, "dy": 20})).unwrap();
            let after = s.doc().unwrap().doc.node(a).unwrap().path_data().unwrap();
            for ((_, i, old), (_, _, new)) in before.anchors().zip(after.anchors()) {
                if i == 0 {
                    assert_ne!(new.p, old.p);
                } else {
                    assert_eq!(new.p, old.p, "unselected anchors stay in place");
                }
            }
        }
    }

    #[test]
    fn hidden_or_locked_selected_nodes_and_their_ancestors_are_left_out() {
        for locked in [false, true] {
            for target in ["path", "group", "ancestor", "layer"] {
                let (mut s, a, b) = two();
                let good = rect(&mut s, 200.0, 10.0, 20.0, 20.0);
                s.execute("select.set", &json!({"ids": [a.0, b.0]})).unwrap();
                let group = NodeId(s.execute("object.group", &json!({})).unwrap()["id"].as_u64().unwrap());
                let blocked = match target {
                    "path" => a,
                    "layer" => s.doc().unwrap().doc.layers[0].id,
                    _ => group,
                };
                let doc = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().doc);
                let node = doc.node_mut(blocked).unwrap();
                if locked {
                    node.locked = true;
                } else {
                    node.visible = false;
                }
                let selected = if matches!(target, "path" | "ancestor") { a } else { group };
                s.execute("select.set", &json!({"ids": [good.0, selected.0]})).unwrap();
                if target == "layer" {
                    let before = s.doc().unwrap().selection.clone();
                    assert!(s.execute(C, &json!({})).is_err());
                    assert_eq!(s.doc().unwrap().selection, before);
                } else {
                    s.execute(C, &json!({})).unwrap();
                    assert_eq!(picked(&s), (vec![good], BTreeMap::new()), "{target}, locked: {locked}");
                }
            }
        }
    }

    #[test]
    fn group_expansion_selects_each_descendant_path() {
        let (mut s, _, _) = two();
        let mut groups = vec![];
        let mut paths = vec![];
        for x in [10.0, 100.0, 200.0] {
            let a = rect(&mut s, x, 100.0, 20.0, 20.0);
            let b = rect(&mut s, x, 150.0, 20.0, 20.0);
            s.execute("select.set", &json!({"ids": [a.0, b.0]})).unwrap();
            groups.push(NodeId(s.execute("object.group", &json!({})).unwrap()["id"].as_u64().unwrap()));
            paths.extend([a, b]);
        }
        s.select(|_, sel| sel.set(groups)).unwrap();
        s.execute(C, &json!({})).unwrap();
        assert_eq!(picked(&s), (paths, BTreeMap::new()));
    }

    #[test]
    fn appearance_row_commands_survive_preview_replacement_and_cancel() {
        for index in [json!(1), Value::Null] {
            for selection_preview in [false, true] {
                let (mut s, a, b) = two();
                mixed(&mut s, a, b);
                s.execute("appearance.addFill", &json!({})).unwrap();
                s.execute("appearance.setActiveItem", &json!({"index": 0})).unwrap();
                s.begin_interaction("Drag").unwrap();
                s.doc_mut().unwrap().interaction.as_mut().unwrap().tool = !selection_preview;
                if selection_preview {
                    s.preview(C, &json!({})).unwrap();
                    assert_eq!(s.appearance_item(), None);
                } else {
                    s.preview("object.move", &json!({"dx": 10, "dy": 0})).unwrap();
                }
                s.execute("appearance.setActiveItem", &json!({"index": index})).unwrap();
                let expected = index.as_u64().map(|i| i as usize);
                s.preview("object.move", &json!({"dx": 20, "dy": 0})).unwrap();
                assert_eq!(s.appearance_item(), expected, "replacement preserves the explicit row command");
                s.cancel_interaction().unwrap();
                assert_eq!(s.appearance_item(), expected, "cancel preserves the explicit row command");
            }
        }
    }

    #[test]
    fn cancel_preserves_an_appearance_row_command_without_another_preview() {
        for index in [json!(1), Value::Null] {
            let (mut s, a, b) = two();
            mixed(&mut s, a, b);
            s.execute("appearance.addFill", &json!({})).unwrap();
            s.execute("appearance.setActiveItem", &json!({"index": 0})).unwrap();
            s.begin_interaction("Drag").unwrap();
            s.doc_mut().unwrap().interaction.as_mut().unwrap().tool = true;
            s.preview(C, &json!({})).unwrap();
            s.execute("appearance.setActiveItem", &json!({"index": index})).unwrap();
            s.cancel_interaction().unwrap();
            assert_eq!(s.appearance_item(), index.as_u64().map(|i| i as usize));
        }
    }

    #[test]
    fn canceling_a_selection_preview_restores_the_active_appearance_item() {
        let (mut s, a, b) = two();
        mixed(&mut s, a, b);
        s.execute("appearance.addFill", &json!({})).unwrap();
        s.execute("appearance.setActiveItem", &json!({"index": 0})).unwrap();
        let before = s.doc().unwrap().doc.node(a).unwrap().appearance.items.clone();
        s.begin_interaction("Edit Points Only").unwrap();
        s.preview(C, &json!({})).unwrap();
        assert_eq!(s.appearance_item(), None);
        s.preview(C, &json!({"segmentEnds": true})).unwrap();
        assert_eq!(s.appearance_item(), None);
        s.cancel_interaction().unwrap();
        assert_eq!(s.appearance_item(), Some(0));
        s.execute("paint.setFill", &json!({"color": "#ff0000"})).unwrap();
        let after = &s.doc().unwrap().doc.node(a).unwrap().appearance.items;
        assert_ne!(after[0], before[0]);
        assert_eq!(&after[1..], &before[1..]);
    }

    #[test]
    fn whole_paths_keep_object_transforms_and_stroke_scaling() {
        let (mut s, a, _) = two();
        s.execute("select.set", &json!({"ids": [a.0]})).unwrap();
        s.execute("stroke.set", &json!({"weight": 4})).unwrap();
        let before = s.doc().unwrap().doc.node(a).unwrap().appearance.stroke_width();
        s.execute(C, &json!({})).unwrap();
        assert!(!s.doc().unwrap().selection.anchors.contains_key(&a));
        s.execute("object.transform", &json!({"matrix": [2, 0, 0, 2, 0, 0], "strokes": true})).unwrap();
        assert!(s.doc().unwrap().doc.node(a).unwrap().appearance.stroke_width() > before);
    }

    #[test]
    fn groups_and_compound_paths_give_way_to_their_paths_and_other_objects_leave() {
        let (mut s, a, b) = two();
        let c = rect(&mut s, 200.0, 10.0, 20.0, 20.0);
        let hidden = rect(&mut s, 200.0, 100.0, 20.0, 20.0);
        let text = NodeId(s.execute("text.create", &json!({"x": 20, "y": 200, "text": "Points"})).unwrap()["id"].as_u64().unwrap());
        s.execute("select.set", &json!({"ids": [b.0, c.0, hidden.0, text.0]})).unwrap();
        let group = s.execute("object.group", &json!({})).unwrap()["id"].as_u64().unwrap();
        s.execute("select.set", &json!({"ids": [hidden.0]})).unwrap();
        s.execute("object.hide", &json!({})).unwrap();
        let d = rect(&mut s, 20.0, 20.0, 10.0, 10.0);
        s.execute("select.set", &json!({"ids": [a.0, d.0]})).unwrap();
        s.execute("object.compoundPath.make", &json!({})).unwrap();
        let compound = s.doc().unwrap().selection.objects.clone();
        assert_eq!(compound.len(), 1);
        let members: Vec<NodeId> = s.doc().unwrap().doc.node(compound[0]).unwrap().children().unwrap().iter().map(|m| m.id).collect();
        assert_eq!(members.len(), 2);
        s.execute("select.set", &json!({"ids": [compound[0].0, group]})).unwrap();
        let r = s.execute(C, &json!({})).unwrap();
        assert_eq!(r, json!({"changed": true, "count": 4, "points": 16}), "{r}");
        let mut want = members;
        want.extend([b, c]);
        assert_eq!(picked(&s), (want, BTreeMap::new()), "the hidden path and the type are left out");
    }

    #[test]
    fn guide_paths_in_a_group_are_left_out_while_guides_are_locked() {
        let (mut s, a, b) = two();
        s.execute("select.set", &json!({"ids": [b.0]})).unwrap();
        s.execute("view.guides.make", &json!({})).unwrap();
        let text = NodeId(s.execute("text.create", &json!({"x": 20, "y": 200, "text": "Points"})).unwrap()["id"].as_u64().unwrap());
        s.execute("select.set", &json!({"ids": [b.0, text.0]})).unwrap();
        let group = s.execute("object.group", &json!({})).unwrap()["id"].as_u64().unwrap();
        s.execute("view.guides.lock", &json!({"locked": true})).unwrap();
        s.execute("select.set", &json!({"ids": [group]})).unwrap();
        let before = s.doc().unwrap().selection.clone();
        let e = s.execute(C, &json!({})).unwrap_err().to_string();
        assert!(e.contains("no anchor points are selected"), "{e}");
        assert_eq!(s.doc().unwrap().selection, before);
        s.execute("select.set", &json!({"ids": [a.0, group]})).unwrap();
        assert_eq!(s.execute(C, &json!({})).unwrap(), json!({"changed": true, "count": 1, "points": 4}));
        assert_eq!(picked(&s), (vec![a], BTreeMap::new()));
        // Unlocked, the guide path is a path like any other.
        s.execute("view.guides.lock", &json!({"locked": false})).unwrap();
        s.execute("select.set", &json!({"ids": [group]})).unwrap();
        assert_eq!(s.execute(C, &json!({})).unwrap(), json!({"changed": true, "count": 1, "points": 4}));
        assert_eq!(picked(&s), (vec![b], BTreeMap::new()));
    }

    #[test]
    fn nothing_to_keep_is_an_error_that_leaves_the_selection() {
        let (mut s, a, b) = two();
        let text = NodeId(s.execute("text.create", &json!({"x": 20, "y": 200, "text": "Points"})).unwrap()["id"].as_u64().unwrap());
        s.execute("select.none", &json!({})).unwrap();
        assert!(s.execute(C, &json!({})).is_err(), "nothing selected");
        s.execute("select.segments", &json!({"id": a.0, "segments": [[0, 0]]})).unwrap();
        s.execute("select.add", &json!({"ids": [text.0]})).unwrap();
        let before = s.doc().unwrap().selection.clone();
        let e = s.execute(C, &json!({})).unwrap_err().to_string();
        assert!(e.contains("no anchor points are selected"), "{e}");
        assert_eq!(s.doc().unwrap().selection, before);
        for p in [
            json!({"segmentEnds": null}),
            json!({"segmentEnds": "yes"}),
            json!({"segmentEnds": 1}),
            json!({"segmentEnds": [true]}),
            json!({"segmentEnd": true}),
        ] {
            s.execute("select.anchors", &json!({"id": b.0, "anchors": [[0, 0]]})).unwrap();
            s.execute("select.segments", &json!({"id": a.0, "segments": [[0, 0]], "mode": "add"})).unwrap();
            let before = s.doc().unwrap().selection.clone();
            assert!(s.execute(C, &p).is_err(), "{p}");
            assert_eq!(s.doc().unwrap().selection, before, "{p}");
        }
        assert!(Session::new().execute(C, &Value::Null).is_err(), "without a document");
    }
}

/// An "L" of six corners at (x, y), `k` times its size and turned by `turn` radians about its corner.
fn ell(s: &mut Session, x: f64, y: f64, k: f64, turn: f64) -> NodeId {
    let (sin, cos) = turn.sin_cos();
    let pts: Vec<Value> = [(0.0, 0.0), (30.0, 0.0), (30.0, 10.0), (10.0, 10.0), (10.0, 50.0), (0.0, 50.0)]
        .iter()
        .map(|(px, py)| {
            let (px, py) = (px * k, py * k);
            json!({"x": x + cos * px - sin * py, "y": y + sin * px + cos * py})
        })
        .collect();
    NodeId(s.execute("path.create", &json!({"anchors": pts, "closed": true})).unwrap()["id"].as_u64().unwrap())
}

/// Select Matching Shapes finds copies of the sample anywhere, inside groups too, at another size
/// when scaling is allowed and turned only when rotation is; another shape and hidden copies stay
/// out.
#[test]
fn matching_shapes_are_found_wherever_they_are() {
    const S: &str = "addon.select.byShape";
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 400, "height": 400})).unwrap();
    let sample = ell(&mut s, 10.0, 10.0, 1.0, 0.0);
    let moved = ell(&mut s, 200.0, 20.0, 1.0, 0.0);
    let bigger = ell(&mut s, 60.0, 100.0, 2.0, 0.0);
    let turned = ell(&mut s, 300.0, 200.0, 1.0, 0.7);
    let grouped = ell(&mut s, 100.0, 300.0, 1.0, 0.0);
    s.execute("select.set", &json!({"ids": [grouped.0]})).unwrap();
    s.execute("object.group", &json!({})).unwrap();
    let hidden = ell(&mut s, 250.0, 300.0, 1.0, 0.0);
    s.edit("hide", |d, _| {
        d.node_mut(hidden).unwrap().visible = false;
        Ok(())
    })
    .unwrap();
    rect(&mut s, 150.0, 150.0, 30.0, 50.0);
    let sorted = |mut v: Vec<NodeId>| {
        v.sort();
        v
    };
    s.execute("select.set", &json!({"ids": [sample.0]})).unwrap();
    let r = s.execute(S, &json!({})).unwrap();
    assert_eq!(r["count"], json!(4), "{r}");
    assert_eq!(sorted(s.doc().unwrap().selection.objects.clone()), sorted(vec![sample, moved, bigger, grouped]));
    let r = s.execute(S, &json!({"sample": sample.0, "rotation": true})).unwrap();
    assert_eq!(r["count"], json!(5), "turned too: {r}");
    assert!(s.doc().unwrap().selection.objects.contains(&turned));
    let r = s.execute(S, &json!({"sample": sample.0, "scaling": false, "mode": "remove"})).unwrap();
    assert_eq!(r["count"], json!(3), "{r}");
    assert_eq!(sorted(s.doc().unwrap().selection.objects.clone()), sorted(vec![bigger, turned]), "the same-size ones left the selection");
    // Within the selection: only what is selected is looked at.
    s.execute("select.set", &json!({"ids": [sample.0, moved.0, bigger.0]})).unwrap();
    let r = s.execute(S, &json!({"sample": sample.0, "within": "selection", "scaling": false})).unwrap();
    assert_eq!(r["count"], json!(2), "{r}");
}

#[test]
fn matching_shapes_needs_one_path_to_compare_with() {
    const S: &str = "addon.select.byShape";
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 400, "height": 400})).unwrap();
    let a = ell(&mut s, 10.0, 10.0, 1.0, 0.0);
    let b = ell(&mut s, 100.0, 10.0, 1.0, 0.0);
    s.execute("select.none", &json!({})).unwrap();
    assert!(s.execute(S, &json!({})).is_err(), "nothing selected");
    s.execute("select.set", &json!({"ids": [a.0, b.0]})).unwrap();
    assert!(s.execute(S, &json!({})).is_err(), "two selected");
    assert!(s.execute(S, &json!({"sample": a.0, "tolerance": -1})).is_err());
    assert!(s.execute(S, &json!({"sample": a.0, "within": "page"})).is_err());
    assert_eq!(s.execute(S, &json!({"sample": a.0})).unwrap()["count"], json!(2));
}

/// Replace Matching Shapes puts a copy of the art above the sample on each other copy of the
/// sample's shape, laid as the sample is laid over it (moved, turned, scaled), in its place, in
/// one undo step; the sample and the art stay, and Keep keeps the paths found.
#[test]
fn matching_shapes_are_replaced_by_art_laid_alike() {
    const R: &str = "addon.select.replaceByShape";
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 400, "height": 400})).unwrap();
    let sample = ell(&mut s, 10.0, 10.0, 1.0, 0.0);
    let found = [(200.0, 20.0, 1.0, 0.0), (60.0, 100.0, 2.0, 0.0), (300.0, 200.0, 1.0, 0.7)];
    let copies: Vec<NodeId> = found.iter().map(|&(x, y, k, t)| ell(&mut s, x, y, k, t)).collect();
    let other = rect(&mut s, 150.0, 150.0, 30.0, 50.0);
    // A small square over the sample's corner, its centre 5 pt in from the corner both ways.
    let art = NodeId(
        s.execute(
            "path.create",
            &json!({"anchors": [{"x": 10, "y": 10}, {"x": 20, "y": 10}, {"x": 20, "y": 20}, {"x": 10, "y": 20}], "closed": true}),
        )
        .unwrap()["id"]
            .as_u64()
            .unwrap(),
    );
    let centre = |s: &Session, id: NodeId| {
        let n = s.doc().unwrap().doc.node(id).cloned().unwrap();
        let anchors = &n.path_data().unwrap().subpaths[0].anchors;
        let k = anchors.len() as f64;
        anchors.iter().fold((0.0, 0.0), |(x, y), a| (x + a.p.x / k, y + a.p.y / k))
    };
    s.execute("select.set", &json!({"ids": [sample.0, art.0]})).unwrap();
    assert!(s.execute(R, &json!({"keep": true, "rotation": false})).unwrap()["count"] == json!(2), "the turned copy needs Any Angle");
    s.execute("edit.undo", &json!({})).unwrap();
    s.execute("select.set", &json!({"ids": [sample.0, art.0]})).unwrap();
    let r = s.execute(R, &json!({"rotation": true})).unwrap();
    assert_eq!(r["count"], json!(3), "{r}");
    let placed: Vec<NodeId> = r["ids"].as_array().unwrap().iter().map(|v| NodeId(v.as_u64().unwrap())).collect();
    let d = &s.doc().unwrap().doc;
    assert!(copies.iter().all(|id| d.node(*id).is_none()), "the paths found are replaced");
    assert!(d.node(sample).is_some() && d.node(art).is_some() && d.node(other).is_some());
    for (&(x, y, k, t), id) in found.iter().zip(&placed) {
        let (sin, cos) = f64::sin_cos(t);
        let want = (x + k * (cos * 5.0 - sin * 5.0), y + k * (sin * 5.0 + cos * 5.0));
        let got = centre(&s, *id);
        assert!((got.0 - want.0).hypot(got.1 - want.1) < 0.5, "copy at {got:?}, expected {want:?}");
    }
    let mut sel = s.doc().unwrap().selection.objects.clone();
    sel.sort();
    assert_eq!(sel, placed, "the copies are selected");
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(copies.iter().all(|id| s.doc().unwrap().doc.node(*id).is_some()), "one undo brings them back");
    // One object selected, or the art as its own sample: refused.
    s.execute("select.set", &json!({"ids": [sample.0]})).unwrap();
    assert!(s.execute(R, &json!({})).is_err());
    assert!(s.execute(R, &json!({"sample": sample.0, "replacement": sample.0})).is_err());
}

/// Same Fill and Same Stroke narrow the matches to copies painted as the sample: another fill
/// colour, or another stroke colour or weight, is left out only when asked.
#[test]
fn matching_shapes_can_ask_for_the_same_paint() {
    const S: &str = "addon.select.byShape";
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 400, "height": 400})).unwrap();
    let sample = ell(&mut s, 10.0, 10.0, 1.0, 0.0);
    let alike = ell(&mut s, 100.0, 10.0, 1.0, 0.0);
    let red = ell(&mut s, 200.0, 10.0, 1.0, 0.0);
    let thick = ell(&mut s, 300.0, 10.0, 1.0, 0.0);
    for id in [sample, alike, red, thick] {
        s.execute("paint.setFill", &json!({"ids": [id.0], "color": "#2050c0"})).unwrap();
        s.execute("paint.setStroke", &json!({"ids": [id.0], "color": "#000000"})).unwrap();
    }
    s.execute("paint.setFill", &json!({"ids": [red.0], "color": "#cc2200"})).unwrap();
    s.execute("select.set", &json!({"ids": [thick.0]})).unwrap();
    s.execute("stroke.set", &json!({"weight": 4})).unwrap();
    let found = |s: &mut Session, p: Value| {
        let r = s.execute(S, &p).unwrap();
        let mut v = s.doc().unwrap().selection.objects.clone();
        v.sort();
        (r["count"].clone(), v)
    };
    assert_eq!(found(&mut s, json!({"sample": sample.0})).0, json!(4), "paint doesn't count by default");
    assert_eq!(found(&mut s, json!({"sample": sample.0, "sameFill": true})).1, vec![sample, alike, thick]);
    assert_eq!(found(&mut s, json!({"sample": sample.0, "sameStroke": true})).1, vec![sample, alike, red]);
    assert_eq!(found(&mut s, json!({"sample": sample.0, "sameFill": true, "sameStroke": true})).1, vec![sample, alike]);
}

/// Step Through Objects selects each of the listed objects in turn, both ways round, and leaves out
/// those deleted, hidden or locked since.
#[test]
fn step_goes_through_the_objects_in_turn() {
    let mut s = three_boards();
    let [a, b, c, d] = [10.0, 40.0, 70.0, 160.0].map(|x| rect(&mut s, x, 10.0, 20.0, 20.0));
    let ids = json!([a.0, b.0, c.0, d.0]);
    let go = |s: &mut Session, dir: &str| {
        let r = s.execute("addon.select.step", &json!({"ids": ids, "direction": dir})).unwrap();
        assert_eq!(s.doc().unwrap().selection.objects, vec![NodeId(r["id"].as_u64().unwrap())]);
        (NodeId(r["id"].as_u64().unwrap()), r["index"].as_u64().unwrap(), r["count"].as_u64().unwrap())
    };
    s.execute("select.all", &json!({})).unwrap();
    assert_eq!(go(&mut s, "next"), (a, 1, 4), "several selected: the first");
    assert_eq!(go(&mut s, "next"), (b, 2, 4));
    assert_eq!(go(&mut s, "previous"), (a, 1, 4));
    assert_eq!(go(&mut s, "previous"), (d, 4, 4), "before the first, the last");
    assert_eq!(go(&mut s, "next"), (a, 1, 4), "after the last, the first");
    let r = s.execute("addon.select.step", &json!({"ids": [d.0]})).unwrap();
    assert_eq!(r["bounds"], json!([160.0, 10.0, 180.0, 30.0]));

    s.execute("select.set", &json!({"ids": [b.0]})).unwrap();
    s.execute("object.hide", &json!({})).unwrap();
    s.execute("select.set", &json!({"ids": [c.0]})).unwrap();
    s.execute("edit.clear", &json!({})).unwrap();
    s.execute("select.set", &json!({"ids": [a.0]})).unwrap();
    assert_eq!(go(&mut s, "next"), (d, 2, 2), "the hidden and the deleted are left out");

    for bad in [json!({}), json!({"ids": [a.0], "direction": "up"}), json!({"ids": [b.0, c.0]})] {
        assert!(s.execute("addon.select.step", &bad).is_err(), "{bad}");
    }
}

#[test]
fn random_part_keeps_that_share_of_the_selection_the_same_for_a_seed() {
    let mut s = three_boards();
    let all: Vec<NodeId> = (0..10).map(|i| rect(&mut s, 5.0 + 9.0 * i as f64, 10.0, 6.0, 6.0)).collect();
    let part = |s: &mut Session, p: Value| {
        s.execute("select.set", &json!({"ids": all.iter().map(|id| id.0).collect::<Vec<_>>()})).unwrap();
        let r = s.execute("addon.select.randomPart", &p).unwrap();
        let mut kept = s.doc().unwrap().selection.objects.clone();
        assert_eq!((r["kept"].clone(), r["of"].clone()), (json!(kept.len()), json!(10)));
        assert!(kept.iter().all(|id| all.contains(id)));
        kept.sort();
        kept
    };
    assert_eq!(part(&mut s, json!({})).len(), 5, "half by default");
    assert_eq!(part(&mut s, json!({"percent": 34})).len(), 3, "rounded to the nearest whole object");
    assert_eq!(part(&mut s, json!({"percent": 1})).len(), 1, "at least one");
    assert_eq!(part(&mut s, json!({"percent": 100})).len(), 10);
    let one = part(&mut s, json!({"percent": 50, "seed": 7}));
    assert_eq!(part(&mut s, json!({"percent": 50, "seed": 7})), one, "the same seed keeps the same part");
    let others: Vec<Vec<NodeId>> = (8..14).map(|seed| part(&mut s, json!({"percent": 50, "seed": seed}))).collect();
    assert!(others.iter().any(|o| *o != one), "other seeds keep other parts");

    let before = s.doc().unwrap().selection.objects.clone();
    for bad in [json!({"percent": 0}), json!({"percent": 101}), json!({"percent": "50"}), json!({"seed": -1}), json!({"seed": 1.5})] {
        assert!(s.execute("addon.select.randomPart", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.doc().unwrap().selection.objects, before);
    s.execute("select.none", &json!({})).unwrap();
    assert!(s.execute("addon.select.randomPart", &json!({})).is_err(), "nothing selected");
}

/// With a group as the replacement, `pick` puts one member on each path found, its centre where
/// the group's centre would go: top first, bottom first, at random (the same for a seed) or each
/// member once, leaving the paths past the last member as they are.
#[test]
fn matching_shapes_can_each_take_one_member_of_a_group() {
    const R: &str = "addon.select.replaceByShape";
    let scene = || {
        let mut s = Session::new();
        s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
        let sample = ell(&mut s, 10.0, 10.0, 1.0, 0.0);
        let found: Vec<NodeId> = (1..=4).map(|i| ell(&mut s, 10.0 + 100.0 * i as f64, 200.0, 1.0, 0.0)).collect();
        // Squares 4, 6 and 8 pt wide, bottom to top, side by side over the sample.
        let members: Vec<NodeId> = [(10.0, 4.0), (20.0, 6.0), (30.0, 8.0)].iter().map(|&(x, w)| rect(&mut s, x, 10.0, w, w)).collect();
        s.execute("select.set", &json!({"ids": members.iter().map(|m| m.0).collect::<Vec<_>>()})).unwrap();
        s.execute("object.group", &json!({})).unwrap();
        let group = s.doc().unwrap().selection.objects[0];
        (s, sample, found, group)
    };
    let bounds = |s: &Session, id: NodeId| {
        let d = &s.doc().unwrap().doc;
        d.node(id).unwrap().geometric_bounds_with(&d.symbol_boxes()).unwrap()
    };
    let run = |p: Value| {
        let (mut s, sample, found, group) = scene();
        let g = bounds(&s, group).center();
        let mut p = p;
        p["sample"] = json!(sample.0);
        p["replacement"] = json!(group.0);
        let r = s.execute(R, &p).unwrap();
        let placed: Vec<NodeId> = r["ids"].as_array().unwrap().iter().map(|v| NodeId(v.as_u64().unwrap())).collect();
        let widths: Vec<f64> = placed.iter().map(|id| (bounds(&s, *id).width() * 10.0).round() / 10.0).collect();
        // Each sits where the group's centre goes: the found path is the sample moved along.
        for (i, id) in placed.iter().enumerate() {
            let c = bounds(&s, *id).center();
            let want = (g.x + 100.0 * (i + 1) as f64, g.y + 190.0);
            assert!((c.x - want.0).hypot(c.y - want.1) < 0.01, "copy {i} at {c:?}, expected {want:?}");
        }
        let left = found.iter().filter(|id| s.doc().unwrap().doc.node(**id).is_some()).count();
        (widths, left)
    };
    assert_eq!(run(json!({"pick": "inOrder"})), (vec![8.0, 6.0, 4.0, 8.0], 0), "top first, then round again");
    assert_eq!(run(json!({"pick": "reversed"})), (vec![4.0, 6.0, 8.0, 4.0], 0));
    let (once, left) = run(json!({"pick": "randomOnce", "seed": 3}));
    let mut sorted_once = once.clone();
    sorted_once.sort_by(f64::total_cmp);
    assert_eq!((sorted_once, left), (vec![4.0, 6.0, 8.0], 1), "each member once; the last path stays: {once:?}");
    let (random, _) = run(json!({"pick": "random", "seed": 5}));
    assert!(random.len() == 4 && random.iter().all(|w| [4.0, 6.0, 8.0].contains(w)), "{random:?}");
    assert_eq!(run(json!({"pick": "random", "seed": 5})).0, random, "the same seed picks the same members");
    let others: Vec<Vec<f64>> = (6..12).map(|seed| run(json!({"pick": "random", "seed": seed})).0).collect();
    assert!(others.iter().any(|o| *o != random), "other seeds pick others");
    assert_eq!(run(json!({})).0, vec![28.0; 4], "the whole group by default: 10 to 38 pt across");

    let (mut s, sample, _, group) = scene();
    let square = rect(&mut s, 300.0, 10.0, 5.0, 5.0);
    for bad in [
        json!({"sample": sample.0, "replacement": square.0, "pick": "inOrder"}),
        json!({"sample": sample.0, "replacement": group.0, "pick": "shuffle"}),
        json!({"sample": sample.0, "replacement": group.0, "pick": "random", "seed": -2}),
    ] {
        assert!(s.execute(R, &bad).is_err(), "{bad}");
    }
}

/// Keep Paint gives a path placed the paint of the path it goes on, so only the outline comes from
/// the art; Keep Transparency gives each copy that path's opacity and blending mode.
#[test]
fn matching_shapes_replaced_can_keep_their_paint_and_transparency() {
    const R: &str = "addon.select.replaceByShape";
    let run = |p: Value| {
        let mut s = Session::new();
        s.execute("file.new", &json!({"width": 400, "height": 400})).unwrap();
        let sample = ell(&mut s, 10.0, 10.0, 1.0, 0.0);
        let found = ell(&mut s, 200.0, 10.0, 1.0, 0.0);
        s.execute("paint.setFill", &json!({"ids": [found.0], "color": "#cc2200"})).unwrap();
        s.execute("object.setProps", &json!({"id": found.0, "opacity": 50, "blend": "Multiply"})).unwrap();
        let look = s.doc().unwrap().doc.node(found).unwrap().appearance.clone();
        let art = rect(&mut s, 10.0, 10.0, 8.0, 8.0);
        s.execute("paint.setFill", &json!({"ids": [art.0], "color": "#2050c0"})).unwrap();
        let mut p = p;
        p["sample"] = json!(sample.0);
        p["replacement"] = json!(art.0);
        let r = s.execute(R, &p).unwrap();
        let copy = s.doc().unwrap().doc.node(NodeId(r["ids"][0].as_u64().unwrap())).cloned().unwrap();
        (copy.appearance == look, copy.opacity, format!("{:?}", copy.blend))
    };
    let (painted, opacity, blend) = run(json!({}));
    assert!(!painted && (opacity - 1.0).abs() < 1e-6 && blend == "Normal", "the art as it is: {opacity} {blend}");
    assert!(run(json!({"keepPaint": true})).0, "the found path's paint");
    let (painted, opacity, blend) = run(json!({"keepTransparency": true}));
    assert!(!painted && (opacity - 0.5).abs() < 1e-6 && blend == "Multiply", "{opacity} {blend}");
}

/// Scale and Angle scale and turn each copy by that much more, about the art's centre, which stays
/// where it would go.
#[test]
fn matching_shapes_replaced_can_be_scaled_and_turned_more() {
    const R: &str = "addon.select.replaceByShape";
    let run = |p: Value| {
        let mut s = Session::new();
        s.execute("file.new", &json!({"width": 400, "height": 400})).unwrap();
        let sample = ell(&mut s, 10.0, 10.0, 1.0, 0.0);
        ell(&mut s, 200.0, 10.0, 1.0, 0.0);
        let art = rect(&mut s, 10.0, 10.0, 8.0, 4.0);
        let mut p = p;
        p["sample"] = json!(sample.0);
        p["replacement"] = json!(art.0);
        let r = s.execute(R, &p)?;
        let d = &s.doc().unwrap().doc;
        let b = d.node(NodeId(r["ids"][0].as_u64().unwrap())).unwrap().geometric_bounds_with(&d.symbol_boxes()).unwrap();
        let round = |v: f64| (v * 100.0).round() / 100.0;
        Ok::<_, crate::EngineError>([b.width(), b.height(), b.center().x, b.center().y].map(round))
    };
    assert_eq!(run(json!({})).unwrap(), [8.0, 4.0, 204.0, 12.0]);
    assert_eq!(run(json!({"scale": 200})).unwrap(), [16.0, 8.0, 204.0, 12.0]);
    assert_eq!(run(json!({"angle": 90})).unwrap(), [4.0, 8.0, 204.0, 12.0]);
    assert_eq!(run(json!({"scale": 50, "angle": -90})).unwrap(), [2.0, 4.0, 204.0, 12.0]);
    for bad in [json!({"scale": 0}), json!({"scale": 10001}), json!({"angle": 361}), json!({"angle": "90"})] {
        assert!(run(bad.clone()).is_err(), "{bad}");
    }
}

/// Place At puts the art's centre on each anchor, the first or last one, or each handle's end, at
/// its own size, turned to run the way the path runs there: across the line halving a corner.
#[test]
fn matching_shapes_replaced_can_take_copies_on_their_points() {
    const R: &str = "addon.select.replaceByShape";
    let line = |s: &mut Session, x: f64, y: f64| {
        let pts = json!([{"x": x, "y": y}, {"x": x + 100.0, "y": y}, {"x": x + 100.0, "y": y + 100.0}]);
        NodeId(s.execute("path.create", &json!({"anchors": pts, "closed": false})).unwrap()["id"].as_u64().unwrap())
    };
    let run = |place: &str| {
        let mut s = Session::new();
        s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
        let sample = line(&mut s, 10.0, 10.0);
        let found = line(&mut s, 300.0, 200.0);
        let art = rect(&mut s, 0.0, 0.0, 10.0, 2.0);
        let r = s.execute(R, &json!({"sample": sample.0, "replacement": art.0, "placeAt": place}));
        let d = &s.doc().unwrap().doc;
        let round = |v: f64| (v * 100.0).round() / 100.0;
        r.map(|r| {
            let boxes: Vec<[f64; 4]> = r["ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| d.node(NodeId(v.as_u64().unwrap())).unwrap().geometric_bounds_with(&d.symbol_boxes()).unwrap())
                .map(|b| [b.center().x, b.center().y, b.width(), b.height()].map(round))
                .collect();
            (boxes, d.node(found).is_some())
        })
    };
    let corner = round2(12.0 / 2f64.sqrt());
    assert_eq!(
        run("anchors").unwrap(),
        (vec![[300.0, 200.0, 10.0, 2.0], [400.0, 200.0, corner, corner], [400.0, 300.0, 2.0, 10.0]], false),
        "along the line at the ends, at 45° on the corner; the path found goes"
    );
    assert_eq!(run("firstAnchor").unwrap().0, vec![[300.0, 200.0, 10.0, 2.0]]);
    assert_eq!(run("lastAnchor").unwrap().0, vec![[400.0, 300.0, 2.0, 10.0]]);
    assert!(run("handles").is_err(), "straight lines have no handles");
    assert!(run("middle").is_err());
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[test]
fn a_circle_found_takes_a_copy_on_each_handle_end() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
    let circle = |s: &mut Session, x: f64| {
        NodeId(s.execute("shape.ellipse", &json!({"x": x, "y": 10, "width": 60, "height": 60})).unwrap()["id"].as_u64().unwrap())
    };
    let sample = circle(&mut s, 10.0);
    circle(&mut s, 200.0);
    let art = rect(&mut s, 0.0, 200.0, 4.0, 4.0);
    let anchors = s.doc().unwrap().doc.node(sample).unwrap().path_data().map_or(0, |pd| pd.subpaths[0].anchors.len());
    let r = s.execute("addon.select.replaceByShape", &json!({"sample": sample.0, "replacement": art.0, "placeAt": "handles"})).unwrap();
    assert_eq!(r["count"], json!(2 * anchors), "two handles at each smooth anchor: {r}");
}

/// `findOnly` selects the paths that would get copies and changes nothing; `only` replaces just the
/// paths found among those it names, as one undo step, and is an error when it names no match.
#[test]
fn matching_shapes_can_be_found_first_and_replaced_one_at_a_time() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 600, "height": 400})).unwrap();
    let sample = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    let a = rect(&mut s, 100.0, 10.0, 20.0, 20.0);
    let b = rect(&mut s, 200.0, 10.0, 40.0, 40.0);
    let other = NodeId(s.execute("shape.ellipse", &json!({"x": 300, "y": 10, "width": 30, "height": 10})).unwrap()["id"].as_u64().unwrap());
    let art = rect(&mut s, 10.0, 200.0, 5.0, 5.0);
    let base = json!({"sample": sample.0, "replacement": art.0});
    let objects = |s: &Session| s.doc().unwrap().doc.layers[0].children().map_or(0, Vec::len);
    let before = objects(&s);

    let mut p = base.clone();
    p["findOnly"] = json!(true);
    let r = s.execute("addon.select.replaceByShape", &p).unwrap();
    assert_eq!(r["ids"], json!([a.0, b.0]), "the sample and the ellipse are not among them: {r}");
    assert_eq!(s.doc().unwrap().selection.objects, vec![a, b]);
    assert_eq!(objects(&s), before, "nothing changed");

    let mut p = base.clone();
    p["only"] = json!([b.0, other.0]);
    let r = s.execute("addon.select.replaceByShape", &p).unwrap();
    assert_eq!(r["count"], json!(1), "{r}");
    let d = &s.doc().unwrap().doc;
    assert!(d.node(a).is_some() && d.node(b).is_none(), "only b is replaced");

    let mut p = base;
    p["only"] = json!([other.0]);
    let e = s.execute("addon.select.replaceByShape", &p).unwrap_err().to_string();
    assert!(e.contains("none of the objects in `only`"), "{e}");
}

/// Shape searches are saved by name (a name again replaces it), listed in the order saved, kept in
/// the preferences file and by Reset Preferences, checked as the commands check their params, and
/// deleted by name; without a name the settings become that kind's last.
#[test]
fn shape_searches_are_saved_listed_kept_and_deleted() {
    let mut s = Session::new();
    let save = |s: &mut Session, p: Value| s.execute("addon.select.saveShapeSearch", &p);
    save(&mut s, json!({"kind": "select", "name": "Stars", "settings": {"rotation": true, "tolerance": 0.5}})).unwrap();
    save(&mut s, json!({"kind": "replace", "name": " Dots ", "settings": {"placeAt": "anchors", "scale": 50}})).unwrap();
    let r = save(&mut s, json!({"kind": "select", "name": "Stars", "settings": {"mirror": true}})).unwrap();
    assert_eq!(r["count"], json!(2), "the same name replaces: {r}");
    save(&mut s, json!({"kind": "replace", "settings": {"keep": true}})).unwrap();
    let r = s.execute("addon.select.shapeSearches", &json!({})).unwrap();
    assert_eq!(
        r["searches"],
        json!([
            {"name": "Stars", "kind": "select", "settings": {"mirror": true}},
            {"name": "Dots", "kind": "replace", "settings": {"placeAt": "anchors", "scale": 50}}
        ])
    );
    assert_eq!(r["last"], json!({"replace": {"keep": true}}));

    let file = s.prefs.to_json();
    assert_eq!(file["shapeSearches"][1]["name"], json!("Dots"), "kept with the preferences");
    s.execute("prefs.reset", &json!({})).unwrap();
    assert_eq!(s.prefs.shape_searches.len(), 2, "Reset Preferences keeps them");

    for (p, why) in [
        (json!({"kind": "select", "settings": {"keep": true}}), "is not a setting of select"),
        (json!({"kind": "replace", "settings": {"scale": 0}}), "`scale`"),
        (json!({"kind": "select", "settings": {"artboard": 0}}), "`settings.artboard` is not a setting of select"),
        (json!({"kind": "replace", "settings": {"artboard": 0}}), "`settings.artboard` is not a setting of replace"),
        (json!({"kind": "replace", "settings": {"layer": 1}}), "`settings.layer` is not a setting of replace"),
        (json!({"kind": "select", "settings": {"within": "galaxy"}}), "`within`"),
        (json!({"kind": "select", "settings": {"mirror": "yes"}}), "mirror"),
        (json!({"kind": "other", "settings": {}}), "`kind`"),
        (json!({"kind": "select", "name": "  ", "settings": {}}), "`name`"),
    ] {
        let e = save(&mut s, p.clone()).unwrap_err().to_string();
        assert!(e.contains(why), "{p}: {e}");
    }
    for i in 0..18 {
        save(&mut s, json!({"kind": "select", "name": format!("S{i}"), "settings": {}})).unwrap();
    }
    let e = save(&mut s, json!({"kind": "select", "name": "One too many", "settings": {}})).unwrap_err().to_string();
    assert!(e.contains("20 shape searches"), "{e}");

    let r = s.execute("addon.select.deleteShapeSearch", &json!({"name": "Stars"})).unwrap();
    assert_eq!(r, json!({"deleted": "Stars", "count": 19}));
    assert!(s.execute("addon.select.deleteShapeSearch", &json!({"name": "Stars"})).is_err());
}

/// A ring made as a compound path at (`x`, `y`), `k` times the size: an outer circle and a smaller
/// one beside its middle, so the turn shows.
fn ring(s: &mut Session, x: f64, y: f64, k: f64) -> NodeId {
    let outer = s.execute("shape.ellipse", &json!({"x": x, "y": y, "width": 40.0 * k, "height": 40.0 * k})).unwrap()["id"].as_u64().unwrap();
    let inner = s.execute("shape.ellipse", &json!({"x": x + 5.0 * k, "y": y + 15.0 * k, "width": 10.0 * k, "height": 10.0 * k})).unwrap()["id"]
        .as_u64()
        .unwrap();
    s.execute("select.set", &json!({"ids": [outer, inner]})).unwrap();
    s.execute("object.compoundPath.make", &json!({})).unwrap();
    s.doc().unwrap().selection.objects[0]
}

/// Compound paths match as a whole: a copy, a bigger copy (with scaling) and a mirrored one (with
/// mirror) are found, not the lone circle nor a ring with its hole elsewhere; Replace lays copies
/// over them.
#[test]
fn compound_paths_are_found_and_replaced_as_a_whole() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 800, "height": 400})).unwrap();
    let sample = ring(&mut s, 10.0, 10.0, 1.0);
    let copy = ring(&mut s, 100.0, 10.0, 1.0);
    let big = ring(&mut s, 200.0, 10.0, 2.0);
    // The hole on the right: the sample mirrored.
    let outer = s.execute("shape.ellipse", &json!({"x": 400, "y": 10, "width": 40, "height": 40})).unwrap()["id"].as_u64().unwrap();
    let inner = s.execute("shape.ellipse", &json!({"x": 425, "y": 25, "width": 10, "height": 10})).unwrap()["id"].as_u64().unwrap();
    s.execute("select.set", &json!({"ids": [outer, inner]})).unwrap();
    s.execute("object.compoundPath.make", &json!({})).unwrap();
    let mirrored = s.doc().unwrap().selection.objects[0];
    let lone = s.execute("shape.ellipse", &json!({"x": 500, "y": 10, "width": 40, "height": 40})).unwrap()["id"].as_u64().unwrap();

    let find = |s: &mut Session, p: Value| {
        let mut p = p;
        p["sample"] = json!(sample.0);
        s.execute("addon.select.byShape", &p).unwrap();
        let mut v = s.doc().unwrap().selection.objects.clone();
        v.sort();
        v
    };
    assert_eq!(find(&mut s, json!({"scaling": false})), vec![sample, copy]);
    assert_eq!(find(&mut s, json!({})), vec![sample, copy, big]);
    assert_eq!(find(&mut s, json!({"mirror": true})), vec![sample, copy, big, mirrored]);
    assert!(!find(&mut s, json!({"mirror": true, "rotation": true})).contains(&NodeId(lone)), "one piece is another shape");

    let art = rect(&mut s, 10.0, 300.0, 4.0, 4.0);
    let r = s.execute("addon.select.replaceByShape", &json!({"sample": sample.0, "replacement": art.0})).unwrap();
    assert_eq!(r["count"], json!(2), "{r}");
    let d = &s.doc().unwrap().doc;
    assert!(d.node(copy).is_none() && d.node(big).is_none() && d.node(mirrored).is_some());
    // The copy on the big ring is twice the art's size.
    let ids: Vec<NodeId> = r["ids"].as_array().unwrap().iter().map(|v| NodeId(v.as_u64().unwrap())).collect();
    let b = d.bounds_of(&ids[1..], false).unwrap();
    assert!((b.width() - 8.0).abs() < 0.05, "twice the size on the big ring: {b:?}");
}

/// Find Objects selects what meets every criterion given: kind, open or closed, anchors, length,
/// size, opacity, blend mode, name, effects and clipping; groups only with kind group; a criterion
/// an object has no value for leaves it out.
#[test]
fn find_objects_selects_what_meets_every_criterion() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 800, "height": 400})).unwrap();
    let small = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    let big = rect(&mut s, 100.0, 10.0, 80.0, 40.0);
    let id = |v: Value| NodeId(v["id"].as_u64().unwrap());
    let line = id(s.execute("path.create", &json!({"anchors": [{"x": 300, "y": 10}, {"x": 400, "y": 10}], "closed": false})).unwrap());
    let text = id(s.execute("text.create", &json!({"x": 10, "y": 300, "text": "Hi", "size": 20})).unwrap());
    let a = rect(&mut s, 500.0, 10.0, 10.0, 10.0);
    let b = rect(&mut s, 520.0, 10.0, 10.0, 10.0);
    s.execute("select.set", &json!({"ids": [a.0, b.0]})).unwrap();
    s.execute("object.group", &json!({})).unwrap();
    let group = s.doc().unwrap().selection.objects[0];
    let clip = rect(&mut s, 600.0, 0.0, 100.0, 100.0);
    let clipped = rect(&mut s, 610.0, 10.0, 30.0, 30.0);
    s.execute("select.set", &json!({"ids": [clipped.0, clip.0]})).unwrap();
    s.execute("object.clippingMask.make", &json!({})).unwrap();
    let clip_group = s.doc().unwrap().selection.objects[0];
    s.execute("transparency.set", &json!({"ids": [big.0], "opacity": 50, "blend": "Multiply"})).unwrap();
    s.edit("name", |d, _| {
        d.node_mut(small).unwrap().name = Some("Red Dot".into());
        Ok(())
    })
    .unwrap();

    let find = |s: &mut Session, p: Value| {
        s.execute("addon.select.find", &p).unwrap();
        let mut v = s.doc().unwrap().selection.objects.clone();
        v.sort();
        v
    };
    let sorted = |mut v: Vec<NodeId>| {
        v.sort();
        v
    };
    assert_eq!(find(&mut s, json!({"closed": false})), vec![line]);
    assert_eq!(find(&mut s, json!({"anchors": [2, 2]})), vec![line]);
    assert_eq!(find(&mut s, json!({"kind": "text"})), vec![text]);
    assert_eq!(find(&mut s, json!({"kind": "group"})), sorted(vec![group, clip_group]), "a clipping group is a group too");
    assert_eq!(find(&mut s, json!({"width": [50, null]})), sorted(vec![big, line, clip]));
    assert_eq!(find(&mut s, json!({"length": [399, 401]})), vec![clip], "the 100 by 100 square is 400 round");
    assert_eq!(find(&mut s, json!({"length": [99, 101]})), vec![line]);
    assert_eq!(find(&mut s, json!({"opacity": [null, 60]})), vec![big]);
    assert_eq!(find(&mut s, json!({"blend": "Multiply"})), vec![big]);
    assert_eq!(find(&mut s, json!({"name": "red"})), vec![small]);
    assert_eq!(find(&mut s, json!({"clipped": true, "kind": "path"})), sorted(vec![clip, clipped]));
    assert_eq!(find(&mut s, json!({"effects": true})), vec![]);
    s.execute("select.set", &json!({"ids": [small.0]})).unwrap();
    s.execute("effect.apply", &json!({"effect": "stylize.dropShadow"})).unwrap();
    assert_eq!(find(&mut s, json!({"effects": true})), vec![small]);
    assert!(!find(&mut s, json!({"effects": false})).contains(&small));
    // Everything together: closed paths of 4 anchors, at most 30 wide, not in a clipping group.
    assert_eq!(
        find(&mut s, json!({"kind": "path", "closed": true, "anchors": [4, 4], "width": [null, 30], "clipped": false})),
        sorted(vec![small, a, b])
    );
    for (p, why) in [
        (json!({"kind": "star"}), "`kind`"),
        (json!({"width": [5, 1]}), "min is more"),
        (json!({"width": "wide"}), "`width`"),
        (json!({"blend": "Glow"}), "blend mode"),
        (json!({"closed": "yes"}), "`closed`"),
    ] {
        let e = s.execute("addon.select.find", &p).unwrap_err().to_string();
        assert!(e.contains(why), "{p}: {e}");
    }
}

fn id_of(v: Value) -> NodeId {
    NodeId(v["id"].as_u64().unwrap())
}

/// Review: an object at 10 % opacity is found by opacity [10, 10], though it keeps 0.1 as a
/// 32-bit number.
#[test]
fn find_objects_takes_an_opacity_at_the_ends_of_the_range() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 400, "height": 400})).unwrap();
    let a = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    s.execute("transparency.set", &json!({"ids": [a.0], "opacity": 10})).unwrap();
    s.execute("addon.select.find", &json!({"opacity": [10, 10]})).unwrap();
    assert_eq!(s.doc().unwrap().selection.objects, vec![a]);
}

/// Review: Replace leaves alone a match that holds the replacement art, which removing it would
/// remove; the art stays.
#[test]
fn replace_leaves_a_match_that_holds_the_replacement() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 800, "height": 400})).unwrap();
    let sample = ring(&mut s, 10.0, 10.0, 1.0);
    let other = ring(&mut s, 100.0, 10.0, 1.0);
    let third = ring(&mut s, 200.0, 10.0, 1.0);
    let inner = s.doc().unwrap().doc.node(other).unwrap().children().unwrap()[0].id;
    let r = s.execute("addon.select.replaceByShape", &json!({"sample": sample.0, "replacement": inner.0})).unwrap();
    assert_eq!(r["count"], json!(1), "only the third ring: {r}");
    let d = &s.doc().unwrap().doc;
    assert!(d.node(inner).is_some() && d.node(other).is_some() && d.node(third).is_none());
}

/// Review: a clipping path that matches is not replaced: art in its place would clip, not show.
#[test]
fn replace_leaves_clipping_paths() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 800, "height": 400})).unwrap();
    let sample = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    // Art that is not a square, under a square clipping path.
    let art = rect(&mut s, 100.0, 10.0, 60.0, 40.0);
    let clip = rect(&mut s, 110.0, 20.0, 20.0, 20.0);
    s.execute("select.set", &json!({"ids": [art.0, clip.0]})).unwrap();
    s.execute("object.clippingMask.make", &json!({})).unwrap();
    let plain = rect(&mut s, 300.0, 10.0, 20.0, 20.0);
    let dot = s.execute("shape.ellipse", &json!({"x": 10, "y": 300, "width": 4, "height": 4})).unwrap()["id"].as_u64().unwrap();
    let r = s.execute("addon.select.replaceByShape", &json!({"sample": sample.0, "replacement": dot})).unwrap();
    assert_eq!(r["count"], json!(1), "{r}");
    let d = &s.doc().unwrap().doc;
    assert!(d.node(clip).is_some() && d.node(plain).is_none());
}

/// Review: findOnly lists only the paths the replacement would put copies on: on handles, a
/// straight line without handles gets none.
#[test]
fn find_only_lists_the_paths_that_get_copies() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 800, "height": 400})).unwrap();
    let line = |s: &mut Session, y: f64, handles: bool| {
        let (o, i) = if handles { (json!([30, y]), json!([70, y])) } else { (json!([0, y]), json!([100, y])) };
        id_of(s.execute("path.create", &json!({"anchors": [{"x": 0, "y": y, "out": o}, {"x": 100, "y": y, "in": i}]})).unwrap())
    };
    let sample = line(&mut s, 10.0, false);
    let _bare = line(&mut s, 50.0, false);
    let handled = line(&mut s, 90.0, true);
    let dot = rect(&mut s, 10.0, 300.0, 4.0, 4.0);
    let r = s
        .execute(
            "addon.select.replaceByShape",
            &json!({"sample": sample.0, "replacement": dot.0, "placeAt": "handles", "findOnly": true, "scaling": false}),
        )
        .unwrap();
    assert_eq!(r["ids"], json!([handled.0]), "{r}");
}

/// Review: copies on points go on every piece of a path of several pieces and of a compound path.
#[test]
fn copies_on_points_go_on_every_piece() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 800, "height": 400})).unwrap();
    let two = |s: &mut Session, x: f64| {
        id_of(s.execute("path.create", &json!({"anchors": [], "d": format!("M{x} 10 L{} 10 M{x} 50 L{} 80", x + 40.0, x + 30.0)})).unwrap())
    };
    let sample = two(&mut s, 10.0);
    two(&mut s, 200.0);
    let dot = rect(&mut s, 10.0, 300.0, 4.0, 4.0);
    let r = s.execute("addon.select.replaceByShape", &json!({"sample": sample.0, "replacement": dot.0, "placeAt": "anchors"})).unwrap();
    assert_eq!(r["count"], json!(4), "two anchors on each piece: {r}");
    // A compound path's pieces too.
    let a = ring(&mut s, 400.0, 10.0, 1.0);
    let b = ring(&mut s, 500.0, 10.0, 1.0);
    let r = s.execute("addon.select.replaceByShape", &json!({"sample": a.0, "replacement": dot.0, "placeAt": "anchors"})).unwrap();
    let anchors: usize =
        s.doc().unwrap().doc.node(a).unwrap().children().unwrap().iter().map(|c| c.path_data().unwrap().subpaths[0].anchors.len()).sum();
    assert_eq!(r["count"], json!(anchors), "{r}");
    assert!(s.doc().unwrap().doc.node(b).is_none());
}

/// Review: the copies' corners follow `corners`, as a replay passes it, not only the preference.
#[test]
fn replace_takes_corners_as_given() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 800, "height": 400})).unwrap();
    let sample = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    rect(&mut s, 100.0, 10.0, 40.0, 40.0);
    let art = id_of(s.execute("shape.rectangle", &json!({"x": 12, "y": 12, "width": 16, "height": 16, "radius": 4})).unwrap());
    let radius = |s: &Session, id: NodeId| match s.doc().unwrap().doc.node(id).unwrap().live_shape() {
        Some(vectorcraft_doc::LiveShape::Rectangle { radii, xf, .. }) => radii[0] * xf.as_coeffs()[0],
        _ => f64::NAN,
    };
    for (corners, want) in [(false, 4.0), (true, 8.0)] {
        let r =
            s.execute("addon.select.replaceByShape", &json!({"sample": sample.0, "replacement": art.0, "keep": true, "corners": corners})).unwrap();
        let copy = NodeId(r["ids"][0].as_u64().unwrap());
        assert!((radius(&s, copy) - want).abs() < 1e-6, "corners {corners}: {}", radius(&s, copy));
        s.execute("edit.undo", &json!({})).unwrap();
    }
}

/// Review: one member at a time goes on from `pickFrom`, and says where the next run goes on.
#[test]
fn member_picks_go_on_from_pick_from() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 800, "height": 400})).unwrap();
    let sample = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    let m = [rect(&mut s, 100.0, 10.0, 20.0, 20.0), rect(&mut s, 150.0, 10.0, 20.0, 20.0), rect(&mut s, 200.0, 10.0, 20.0, 20.0)];
    let a = s.execute("shape.ellipse", &json!({"x": 10, "y": 300, "width": 4, "height": 4})).unwrap()["id"].as_u64().unwrap();
    let b = s.execute("shape.polygon", &json!({"cx": 30, "cy": 302, "radius": 3, "sides": 3})).unwrap()["id"].as_u64().unwrap();
    s.execute("select.set", &json!({"ids": [a, b]})).unwrap();
    s.execute("object.group", &json!({})).unwrap();
    let group = s.doc().unwrap().selection.objects[0];
    let kind = |s: &Session, r: &Value| {
        let id = NodeId(r["ids"][0].as_u64().unwrap());
        s.doc().unwrap().doc.node(id).unwrap().path_data().unwrap().subpaths[0].anchors.len()
    };
    let mut from = 0;
    let mut seen = vec![];
    for target in m {
        let r = s
            .execute(
                "addon.select.replaceByShape",
                &json!({"sample": sample.0, "replacement": group.0, "pick": "inOrder", "only": [target.0], "pickFrom": from}),
            )
            .unwrap();
        seen.push(kind(&s, &r));
        from = r["pickNext"].as_u64().unwrap() as usize;
    }
    // Top member first (the triangle, 3 anchors), then the circle (4), then the triangle again.
    assert_eq!(seen, vec![3, 4, 3]);
}

/// Review: `layer` says which layer `within: "layer"` means.
#[test]
fn layer_says_which_layer_within_layer_means() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 400, "height": 400})).unwrap();
    let first_layer = s.doc().unwrap().doc.layers[0].id;
    let a = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    s.execute("layer.new", &json!({})).unwrap();
    let b = rect(&mut s, 100.0, 10.0, 20.0, 20.0);
    s.execute("addon.select.find", &json!({"within": "layer"})).unwrap();
    assert_eq!(s.doc().unwrap().selection.objects, vec![b], "the current layer by default");
    s.execute("addon.select.find", &json!({"within": "layer", "layer": first_layer.0})).unwrap();
    assert_eq!(s.doc().unwrap().selection.objects, vec![a]);
    assert!(s.execute("addon.select.find", &json!({"within": "layer", "layer": a.0})).is_err());
}

/// Review: the copy's direction at a collapsed handle comes from the segment's next control point.
#[test]
fn a_collapsed_handle_takes_the_direction_of_the_next_control_point() {
    let mut sp = craft_geom::SubPath::polyline(&[craft_geom::Point::new(0.0, 0.0), craft_geom::Point::new(100.0, 0.0)], false);
    sp.anchors[1].h_in = craft_geom::Point::new(100.0, 100.0);
    let (_, dir) = super::points_on(&sp, "firstAnchor")[0];
    assert!((dir.atan2() - std::f64::consts::FRAC_PI_4).abs() < 1e-9, "{dir:?}");
}

/// Review: pickNext moves on only for copies that took a member: with each of two members used
/// once and four matches, it is 2.
#[test]
fn pick_next_counts_only_copies_that_took_a_member() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 800, "height": 400})).unwrap();
    let sample = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    for x in [100.0, 150.0, 200.0, 250.0] {
        rect(&mut s, x, 10.0, 20.0, 20.0);
    }
    let a = s.execute("shape.ellipse", &json!({"x": 10, "y": 300, "width": 4, "height": 4})).unwrap()["id"].as_u64().unwrap();
    let b = s.execute("shape.ellipse", &json!({"x": 30, "y": 300, "width": 4, "height": 4})).unwrap()["id"].as_u64().unwrap();
    s.execute("select.set", &json!({"ids": [a, b]})).unwrap();
    s.execute("object.group", &json!({})).unwrap();
    let group = s.doc().unwrap().selection.objects[0];
    let r = s.execute("addon.select.replaceByShape", &json!({"sample": sample.0, "replacement": group.0, "pick": "randomOnce"})).unwrap();
    assert_eq!((r["count"].clone(), r["pickNext"].clone()), (json!(2), json!(2)), "{r}");
}

/// Review: with randomOnce, once every member has been used, nothing changes and the result says
/// so (count 0), not an error about points.
#[test]
fn random_once_past_the_last_member_changes_nothing() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 800, "height": 400})).unwrap();
    let sample = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    let other = rect(&mut s, 100.0, 10.0, 20.0, 20.0);
    let a = s.execute("shape.ellipse", &json!({"x": 10, "y": 300, "width": 4, "height": 4})).unwrap()["id"].as_u64().unwrap();
    let b = s.execute("shape.ellipse", &json!({"x": 30, "y": 300, "width": 4, "height": 4})).unwrap()["id"].as_u64().unwrap();
    s.execute("select.set", &json!({"ids": [a, b]})).unwrap();
    s.execute("object.group", &json!({})).unwrap();
    let group = s.doc().unwrap().selection.objects[0];
    let r =
        s.execute("addon.select.replaceByShape", &json!({"sample": sample.0, "replacement": group.0, "pick": "randomOnce", "pickFrom": 2})).unwrap();
    assert_eq!((r["count"].clone(), r["pickNext"].clone()), (json!(0), json!(2)), "{r}");
    assert!(s.doc().unwrap().doc.node(other).is_some());
}

/// Review: a sublayer can be the search layer, as the dialogs pass the current layer (selecting a
/// path in a sublayer makes it current); an object that is not a layer still cannot.
#[test]
fn a_sublayer_can_be_the_search_layer() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 400, "height": 400})).unwrap();
    let top = s.doc().unwrap().doc.layers[0].id;
    let a = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    let sub = s.execute("layer.newSublayer", &json!({"parent": top.0})).unwrap()["id"].as_u64().unwrap();
    for (c, p) in [
        ("addon.select.find", json!({"within": "layer", "layer": sub})),
        ("addon.select.byShape", json!({"sample": a.0, "within": "layer", "layer": sub})),
    ] {
        let r = s.execute(c, &p).unwrap_or_else(|e| panic!("{c}: {e}"));
        assert_eq!(r["count"], json!(0), "{c}: nothing is in the sublayer");
    }
    assert!(s.execute("addon.select.find", &json!({"within": "layer", "layer": a.0})).is_err());
}

/// Review: a ruler guide is not art to put in place of the matches.
#[test]
fn a_ruler_guide_is_no_replacement() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 400, "height": 400})).unwrap();
    let sample = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    let other = rect(&mut s, 100.0, 10.0, 20.0, 20.0);
    s.execute("guide.add", &json!({"pos": 200})).unwrap();
    let guide = s.execute("guide.list", &json!({})).unwrap()[0]["id"].as_u64().unwrap();
    assert!(s.execute("addon.select.replaceByShape", &json!({"sample": sample.0, "replacement": guide})).is_err());
    assert!(s.doc().unwrap().doc.node(other).is_some(), "the match stays");
}

/// A sample square, three matches to its right and above them a group of a triangle (3 anchors,
/// the top member) and a circle (4).
fn three_matches_and_two_members() -> (Session, NodeId, [NodeId; 3], NodeId) {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 800, "height": 400})).unwrap();
    let sample = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    let m = [100.0, 150.0, 200.0].map(|x| rect(&mut s, x, 10.0, 20.0, 20.0));
    let a = s.execute("shape.ellipse", &json!({"x": 10, "y": 300, "width": 4, "height": 4})).unwrap()["id"].as_u64().unwrap();
    let b = s.execute("shape.polygon", &json!({"cx": 30, "cy": 302, "radius": 3, "sides": 3})).unwrap()["id"].as_u64().unwrap();
    s.execute("select.set", &json!({"ids": [a, b]})).unwrap();
    s.execute("object.group", &json!({})).unwrap();
    let group = s.doc().unwrap().selection.objects[0];
    (s, sample, m, group)
}

/// Review: a run goes on from the `pickNext` the last one returned, however far on it is: one
/// match at a time takes the members replacing them all at once from there takes, also at random.
#[test]
fn every_returned_pick_next_goes_on() {
    let anchors = |s: &Session, r: &Value| -> Vec<usize> {
        r["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| s.doc().unwrap().doc.node(NodeId(id.as_u64().unwrap())).unwrap().path_data().unwrap().subpaths[0].anchors.len())
            .collect()
    };
    for pick in ["inOrder", "random"] {
        for start in [0u64, 1_000_000, 1 << 40] {
            let (mut s, sample, _, group) = three_matches_and_two_members();
            let p = json!({"sample": sample.0, "replacement": group.0, "pick": pick, "seed": 7, "pickFrom": start});
            let r = s.execute("addon.select.replaceByShape", &p).unwrap();
            let at_once = anchors(&s, &r);
            let (mut s, sample, m, group) = three_matches_and_two_members();
            let (mut from, mut one_by_one) = (start, vec![]);
            for target in m {
                let p = json!({"sample": sample.0, "replacement": group.0, "pick": pick, "seed": 7, "pickFrom": from, "only": [target.0]});
                let r = s.execute("addon.select.replaceByShape", &p).unwrap_or_else(|e| panic!("{pick} from {from}: {e}"));
                one_by_one.extend(anchors(&s, &r));
                from = r["pickNext"].as_u64().unwrap();
            }
            assert_eq!(one_by_one, at_once, "{pick} from {start}");
        }
    }
}

/// Review: with every member used once, find-only selects nothing, as no path would get a copy.
#[test]
fn find_only_past_the_last_member_selects_nothing() {
    let (mut s, sample, _, group) = three_matches_and_two_members();
    s.execute("select.set", &json!({"ids": [group.0]})).unwrap();
    let p = json!({"sample": sample.0, "replacement": group.0, "pick": "randomOnce", "pickFrom": 2, "findOnly": true});
    let r = s.execute("addon.select.replaceByShape", &p).unwrap();
    assert_eq!(r["ids"], json!([]));
    assert!(s.doc().unwrap().selection.objects.is_empty(), "the group no longer selected");
}

/// Review: stepping leaves out what the selection can't hold, a path made into a guide while
/// guides are locked, so it reaches the objects after it. (A ruler guide's id is refused.)
#[test]
fn step_leaves_out_what_cannot_be_selected() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 400, "height": 400})).unwrap();
    let a = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    let made = rect(&mut s, 100.0, 10.0, 20.0, 20.0);
    s.execute("select.set", &json!({"ids": [made.0]})).unwrap();
    s.execute("view.guides.make", &json!({})).unwrap();
    s.execute("view.guides.lock", &json!({"locked": true})).unwrap();
    s.execute("select.none", &json!({})).unwrap();
    let r = s.execute("addon.select.step", &json!({"ids": [made.0, a.0]})).unwrap();
    assert_eq!((r["id"].clone(), r["count"].clone()), (json!(a.0), json!(1)), "{r}");
    assert_eq!(s.doc().unwrap().selection.objects, vec![a]);
    s.execute("guide.add", &json!({"pos": 200})).unwrap();
    let guide = s.execute("guide.list", &json!({})).unwrap()[0]["id"].as_u64().unwrap();
    assert!(s.execute("addon.select.step", &json!({"ids": [guide, a.0]})).is_err(), "a ruler guide's id is refused");
}

/// Review: a `pickFrom` so far on that the positions after it can't be counted is an error, not a
/// run that takes one position for every copy.
#[test]
fn pick_from_without_room_to_go_on_is_an_error() {
    let (mut s, sample, _, group) = three_matches_and_two_members();
    let run = |s: &mut Session, from: u64| {
        s.execute(
            "addon.select.replaceByShape",
            &json!({"sample": sample.0, "replacement": group.0, "pick": "inOrder", "pickFrom": from, "findOnly": true}),
        )
    };
    assert!(run(&mut s, u64::MAX).is_err());
    assert!(run(&mut s, u64::MAX - 3).is_ok(), "room for three copies and where the next run goes on");
}

/// Review: with every member used once, even at the last position, nothing changes and the result
/// says so: no copy takes a position, so there is no position to run out of.
#[test]
fn random_once_used_up_at_the_last_position_changes_nothing() {
    let (mut s, sample, _, group) = three_matches_and_two_members();
    let p = json!({"sample": sample.0, "replacement": group.0, "pick": "randomOnce", "pickFrom": u64::MAX});
    let r = s.execute("addon.select.replaceByShape", &p).unwrap();
    assert_eq!((r["count"].clone(), r["pickNext"].clone()), (json!(0), json!(u64::MAX)), "{r}");
    s.execute("select.set", &json!({"ids": [group.0]})).unwrap();
    let p = json!({"sample": sample.0, "replacement": group.0, "pick": "randomOnce", "pickFrom": u64::MAX, "findOnly": true});
    s.execute("addon.select.replaceByShape", &p).unwrap();
    assert!(s.doc().unwrap().selection.objects.is_empty());
}

/// Review: `layer` counts only for `within: "layer"`; for another scope a layer that is gone is
/// not an error.
#[test]
fn layer_counts_only_within_a_layer() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"width": 400, "height": 400})).unwrap();
    let a = rect(&mut s, 10.0, 10.0, 20.0, 20.0);
    let gone = 999_999;
    for (c, p) in [
        ("addon.select.find", json!({"within": "document", "layer": gone})),
        ("addon.select.byShape", json!({"sample": a.0, "within": "document", "layer": gone})),
    ] {
        s.execute(c, &p).unwrap_or_else(|e| panic!("{c}: {e}"));
    }
    assert!(s.execute("addon.select.find", &json!({"within": "layer", "layer": gone})).is_err());
}

/// `artboard` names the artboard Current Artboard searches, in place of the active one; an index
/// with no artboard is an error, and other scopes do not look at it.
#[test]
fn artboard_names_the_artboard_searched() {
    let mut s = three_boards();
    let first = ell(&mut s, 10.0, 10.0, 1.0, 0.0);
    let third = ell(&mut s, 310.0, 10.0, 1.0, 0.0);
    let active = s.doc().unwrap().doc.artboards[0].id;
    s.doc_mut().unwrap().active_artboard = Some(active);
    let found = |s: &mut Session, c: &str, p: Value| {
        s.execute("select.none", &json!({})).unwrap();
        s.execute(c, &p).unwrap_or_else(|e| panic!("{c}: {e}"));
        s.doc().unwrap().selection.objects.clone()
    };
    for (c, p) in [
        ("addon.select.find", json!({"within": "artboard", "kind": "path"})),
        ("addon.select.byShape", json!({"sample": first.0, "within": "artboard"})),
    ] {
        assert_eq!(found(&mut s, c, p.clone()), vec![first], "{c}: the active one");
        let mut on_third = p.clone();
        on_third["artboard"] = json!(2);
        assert_eq!(found(&mut s, c, on_third), vec![third], "{c}: artboard 2");
        let mut gone = p.clone();
        gone["artboard"] = json!(3);
        assert!(s.execute(c, &gone).is_err(), "{c}: no artboard 3");
        let mut elsewhere = p;
        elsewhere["within"] = json!("document");
        elsewhere["artboard"] = json!(3);
        assert_eq!(found(&mut s, c, elsewhere).len(), 2, "{c}: the whole document");
    }
}
