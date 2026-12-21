//! Next Match and Previous Match (Object › Plug-ins › Selection Tools): step through the objects
//! selected, as Select Matching Shapes leaves them, one at a time. The first step takes the
//! selection as the list; each step selects the next object of it on its own
//! (`addon.select.step`), brings it to the middle of the view and says "Match n of N". Replace
//! This Match replaces the match selected, when Replace Matching Shapes started the stepping with
//! One Match at a Time, and goes on to the next.

use craft::menu::Node;
use craft_geom::Point;
use serde_json::{Value, json};
use vectorcraft_doc::NodeId;

use crate::VectorcraftApp;
use crate::menus::c;

/// Next Match.
pub const NEXT: &str = "addon.select.nextMatch";
/// Previous Match.
pub const PREVIOUS: &str = "addon.select.previousMatch";
/// Replace This Match.
pub const REPLACE: &str = "addon.select.replaceMatch";

/// The objects being stepped through, the document they are in, and, when Replace Matching Shapes
/// started the stepping, its params for Replace This Match.
#[derive(Clone, Default)]
struct Stepping {
    document: u64,
    ids: Vec<NodeId>,
    replace: Option<Value>,
    /// Where Replace This Match's member picks go on (`pickFrom`).
    pick_from: u64,
    /// The replacement group's members when the stepping began, while it places one member a time:
    /// `pick_from` counts picks in that list, so a change to it ends the stepping.
    members: Vec<NodeId>,
    /// The document's history restores (Undo, Redo, a history state), File › Revert replacements and
    /// rollbacks (leaving symbol editing unchanged) when the stepping began: one since may have freed
    /// ids the list or the params name, so it ends the stepping.
    restores: (u64, u64, u64),
    /// With Current Artboard, the artboard the matches were found on: Replace This Match searches
    /// it, whichever artboard is active by then.
    artboard: Option<u32>,
}

fn key() -> egui::Id {
    egui::Id::unique("vectorcraft.addon.select.stepping")
}

/// The menu items.
pub fn menu() -> Vec<Node> {
    vec![c("Next Match", NEXT), c("Previous Match", PREVIOUS), c("Replace This Match", REPLACE)]
}

/// Whether there is something to step through: several objects selected, or one of the list.
pub(crate) fn enabled(app: &VectorcraftApp) -> bool {
    list(app).is_some()
}

/// Whether Replace This Match can run: one match of a stepping Replace Matching Shapes started is selected.
pub(crate) fn can_replace(app: &VectorcraftApp) -> bool {
    kept(app).is_some_and(|k| k.replace.is_some())
}

/// The list kept, while the one object selected is in it.
fn kept(app: &VectorcraftApp) -> Option<Stepping> {
    let st = app.session.active()?;
    let sel = &st.selection.objects;
    let kept = app.ui_ctx.as_ref()?.data(|d| d.get_temp::<Stepping>(key()))?;
    (kept.document == st.uid && sel.len() == 1 && kept.ids.contains(&sel[0])).then_some(kept)
}

/// The document's history restores, File › Revert replacements and rollbacks so far.
fn restores(st: &vectorcraft_engine::DocState) -> (u64, u64, u64) {
    (st.history_restores, st.reverts, st.rollbacks)
}

/// The objects to step through: the selection when it has several; else the list kept, unless the
/// document went back to an earlier state since (its ids may name other art now).
fn list(app: &VectorcraftApp) -> Option<Stepping> {
    let st = app.session.active()?;
    if st.selection.objects.len() >= 2 {
        return Some(Stepping {
            document: st.uid,
            ids: st.selection.objects.clone(),
            replace: None,
            pick_from: 0,
            members: vec![],
            restores: restores(st),
            artboard: None,
        });
    }
    kept(app).filter(|k| k.restores == restores(st))
}

/// Selects the next object of the list, or the previous one with `back`, and brings it into view.
pub(crate) fn run(app: &mut VectorcraftApp, back: bool) -> Result<Value, String> {
    let stepping = list(app).ok_or_else(|| tl!("Select the objects to step through first, for example with Select Matching Shapes.").to_owned())?;
    go(app, stepping, back)
}

/// Starts stepping through the selected objects, the matches Replace Matching Shapes found, so that
/// Replace This Match replaces each with `replace`, its params.
pub(crate) fn start(app: &mut VectorcraftApp, replace: Value) -> Result<Value, String> {
    let st = app.session.active().ok_or("no document")?;
    let members = members(app, &replace);
    let artboard = if replace["within"] == "artboard" { st.active_artboard } else { None };
    let stepping = Stepping {
        document: st.uid,
        ids: st.selection.objects.clone(),
        replace: Some(replace),
        pick_from: 0,
        members,
        restores: restores(st),
        artboard,
    };
    go(app, stepping, false)
}

/// The members of the replacement group, in order, when `replace` places one member a time; none
/// with the whole art.
fn members(app: &VectorcraftApp, replace: &Value) -> Vec<NodeId> {
    if replace["pick"].as_str().is_none_or(|p| p == "whole") {
        return vec![];
    }
    let Some(id) = replace["replacement"].as_u64().map(NodeId) else { return vec![] };
    let Some(st) = app.session.active() else { return vec![] };
    st.doc.node(id).and_then(|n| n.children()).map(|c| c.iter().map(|m| m.id).collect()).unwrap_or_default()
}

/// Replace This Match: replaces the match selected as Replace Matching Shapes was set, as one undo
/// step, and goes on to the next match.
pub(crate) fn replace(app: &mut VectorcraftApp) -> Result<Value, String> {
    let mut k =
        kept(app).filter(|k| k.replace.is_some()).ok_or_else(|| tl!("Choose One Match at a Time in Replace Matching Shapes first.").to_owned())?;
    let current = app.session.active().and_then(|st| st.selection.objects.first().copied()).ok_or("no document")?;
    let i = k.ids.iter().position(|id| *id == current).ok_or("no match selected")?;
    let mut p = k.replace.clone().unwrap_or_default();
    // An Undo since may have freed ids the params name (the replacement could be other art now).
    if app.session.active().is_some_and(|st| restores(st) != k.restores) {
        if let Some(ctx) = app.ui_ctx.clone() {
            ctx.data_mut(|d| d.remove::<Stepping>(key()));
        }
        return Err(tl!("The document went back to an earlier state. Open Replace Matching Shapes again to go on.").to_owned());
    }
    // The picks so far count in the members as they were: another set of members ends the stepping.
    if members(app, &p) != k.members {
        if let Some(ctx) = app.ui_ctx.clone() {
            ctx.data_mut(|d| d.remove::<Stepping>(key()));
        }
        return Err(tl!("The replacement group changed. Open Replace Matching Shapes again to go on.").to_owned());
    }
    p["only"] = json!([current.0]);
    p["pickFrom"] = json!(k.pick_from);
    // The search runs on the artboard the matches were found on, as long as it is there.
    if let Some(board) = k.artboard
        && app.session.active().is_none_or(|st| !st.doc.artboards.iter().any(|a| a.id == board))
    {
        if let Some(ctx) = app.ui_ctx.clone() {
            ctx.data_mut(|d| d.remove::<Stepping>(key()));
        }
        return Err(tl!("The artboard the matches were found on was deleted. Open Replace Matching Shapes again to go on.").to_owned());
    }
    let r = on_artboard(app, k.artboard, |app| app.run(super::shapes::REPLACE, p))?;
    // Each group member used once already: nothing was replaced, and nothing more will be.
    if r["count"].as_u64() == Some(0) {
        if let Some(ctx) = app.ui_ctx.clone() {
            ctx.data_mut(|d| d.remove::<Stepping>(key()));
        }
        app.status(tl!("Every group member is used. The matches left stay as they are."));
        return Ok(r);
    }
    k.pick_from = r["pickNext"].as_u64().unwrap_or(k.pick_from);
    k.ids.remove(i);
    // Matches deleted since are no longer counted (the one replaced among them, unless kept).
    let i = k.ids[..i].iter().filter(|id| exists(app, **id)).count();
    k.ids.retain(|id| exists(app, *id));
    if k.ids.is_empty() {
        if let Some(ctx) = app.ui_ctx.clone() {
            ctx.data_mut(|d| d.remove::<Stepping>(key()));
        }
        app.status(tl!("Every match is replaced."));
        return Ok(r);
    }
    // The match after the one replaced comes first, while the copies are selected.
    let n = k.ids.len();
    let i = i % n;
    let rotated: Vec<NodeId> = k.ids[i..].iter().chain(&k.ids[..i]).copied().collect();
    // The replacement is done: with no match left to select (hidden or locked since), the stepping ends.
    match app.run("addon.select.step", json!({ "ids": rotated.iter().map(|i| i.0).collect::<Vec<_>>(), "direction": "next" })) {
        Ok(next) => {
            show(app, k, &next, i + 1, n);
            Ok(next)
        }
        Err(_) => {
            if let Some(ctx) = app.ui_ctx.clone() {
                ctx.data_mut(|d| d.remove::<Stepping>(key()));
            }
            app.status(tl!("No match left can be selected."));
            Ok(r)
        }
    }
}

/// Runs `run` with `board` as the active document's active artboard (in place of the view's), then
/// puts back the one that was active; with no `board`, as it is.
fn on_artboard<T>(app: &mut VectorcraftApp, board: Option<u32>, run: impl FnOnce(&mut VectorcraftApp) -> T) -> T {
    let Some(board) = board else { return run(app) };
    let saved = app.session.active_mut().map(|st| st.active_artboard.replace(board));
    let pinned = std::mem::replace(&mut app.addon_dialogs.using_opening_artboard, true);
    let answer = run(app);
    app.addon_dialogs.using_opening_artboard = pinned;
    if let (Some(saved), Some(st)) = (saved, app.session.active_mut()) {
        st.active_artboard = saved;
    }
    answer
}

/// Whether object `id` is still in the active document.
fn exists(app: &VectorcraftApp, id: NodeId) -> bool {
    app.session.active().is_some_and(|st| st.doc.node(id).is_some())
}

/// Steps through `stepping` with `addon.select.step` and keeps it.
fn go(app: &mut VectorcraftApp, stepping: Stepping, back: bool) -> Result<Value, String> {
    let r = app.run(
        "addon.select.step",
        json!({ "ids": stepping.ids.iter().map(|i| i.0).collect::<Vec<_>>(), "direction": if back { "previous" } else { "next" } }),
    )?;
    let n = |k: &str| r[k].as_u64().unwrap_or(0) as usize;
    let (index, count) = (n("index"), n("count"));
    show(app, stepping, &r, index, count);
    Ok(r)
}

/// Keeps `stepping`, brings the match `addon.select.step` selected (its answer `r`) to the middle of
/// the view and says "Match n of N".
fn show(app: &mut VectorcraftApp, stepping: Stepping, r: &Value, index: usize, count: usize) {
    if let Some(ctx) = app.ui_ctx.clone() {
        ctx.data_mut(|d| d.insert_temp(key(), stepping));
    }
    if let (Some([x0, y0, x1, y1]), Some(v)) = (bounds(&r["bounds"]), app.view_mut()) {
        v.center = Point::new((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    }
    app.status(crate::i18n::fmt(tl!("Match {n} of {count}"), &[("n", &index.to_string()), ("count", &count.to_string())]));
}

fn bounds(v: &Value) -> Option<[f64; 4]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?, a.get(3)?.as_f64()?])
}

#[cfg(test)]
mod tests;
