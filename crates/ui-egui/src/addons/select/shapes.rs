//! Select Matching Shapes and Replace Matching Shapes in the interface: their items in Object ›
//! Plug-ins › Selection Tools and their dialogs. Select takes the selected path as the shape to
//! look for, previews the paths it finds as the selection, and runs `addon.select.byShape` on OK;
//! Cancel puts the selection back. Replace takes the lower of two selected objects as the shape
//! and the upper as the art to put in place, previews the copies on the canvas, and runs
//! `addon.select.replaceByShape` on OK; with One Match at a Time it previews the matches as the
//! selection, and OK starts stepping through them for Replace This Match ([`super::step`]).

use std::borrow::Cow;

use craft::menu::Node;
use craft::ui::contract::Bind;
use craft::ui::patterns::form_dialogs::{DialogFields, FieldValue, Param, ParamDialog, ParamKind};
use craft::ui::runtime::env::UnitKind;
use serde_json::{Map, Value, json};
use vectorcraft_doc::NodeKind;

use crate::VectorcraftApp;
use crate::addons::dialogs::Spec;
use crate::canvas::rulers::general_lengths;
use crate::dialogs::form;
use crate::menus::c;

/// Select Matching Shapes: the dialog's key and the command its OK runs.
pub const COMMAND: &str = "addon.select.byShape";

static SPEC: Spec = Spec { command: COMMAND, params, found: None, pin_opening_artboard: false };

/// Replace Matching Shapes: the dialog's key and the command its OK runs.
pub const REPLACE: &str = "addon.select.replaceByShape";

static REPLACE_SPEC: Spec = Spec { command: REPLACE, params: replace_params, found: None, pin_opening_artboard: false };

/// Where the dialog looks: (value, label).
pub(crate) const WITHIN: [(&str, &str); 4] =
    [("document", "Whole Document"), ("artboard", "Current Artboard"), ("layer", "Current Layer"), ("selection", "Selected Objects")];
/// What the paths found do to the selection: (value, label).
pub(crate) const MODES: [(&str, &str); 3] =
    [("set", "Select Them"), ("add", "Add Them to the Selection"), ("remove", "Take Them Out of the Selection")];

/// What Replace puts on each path found (`pick`): (value, label).
const PICKS: [(&str, &str); 5] = [
    ("whole", "The Whole Art"),
    ("inOrder", "One Group Member Each, Top First"),
    ("reversed", "One Group Member Each, Bottom First"),
    ("random", "A Random Group Member Each"),
    ("randomOnce", "A Random Group Member, Each Used Once"),
];

/// Whether Replace replaces every match at once or starts stepping through them (`findOnly`).
const HOW: [(&str, &str); 2] = [("every", "Every Match"), ("oneAtATime", "One Match at a Time")];

/// Where Replace puts copies (`placeAt`): (value, label).
const PLACES: [(&str, &str); 5] = [
    ("shape", "Laid Over Each Path"),
    ("anchors", "On Every Anchor Point"),
    ("firstAnchor", "On the First Anchor Point"),
    ("lastAnchor", "On the Last Anchor Point"),
    ("handles", "On Every Handle End"),
];

/// The menu item.
pub fn menu() -> Vec<Node> {
    vec![c("Select Matching Shapes…", COMMAND), c("Replace Matching Shapes…", REPLACE)]
}

fn choice(options: &[(&str, &'static str)], default: &str) -> ParamKind {
    ParamKind::choice(options.iter().map(|(v, l)| ((*v).to_owned(), tl!(*l).into())).collect(), Some(default.into()))
}

/// The dialog's rows.
fn rows(app: Option<&VectorcraftApp>) -> Vec<Param> {
    let mut tolerance = Param::new("tolerance", tl!("Tolerance"), ParamKind::number(Some(0.0), Some(100.0), 0.1, 0.01, 3));
    if let Some(app) = app {
        tolerance = tolerance.length(general_lengths(app));
    }
    vec![
        Param::new("within", tl!("Look In"), choice(&WITHIN, "document")),
        Param::new("scaling", tl!("Any Size"), ParamKind::bool(true)),
        Param::new("rotation", tl!("Any Angle"), ParamKind::bool(false)),
        Param::new("reversal", tl!("Either Direction"), ParamKind::bool(true)),
        Param::new("mirror", tl!("Mirror Images Too"), ParamKind::bool(false)),
        tolerance,
        Param::new("sameFill", tl!("Only Paths with the Same Fill"), ParamKind::bool(false)),
        Param::new("sameStroke", tl!("Only Paths with the Same Stroke"), ParamKind::bool(false)),
        Param::new("mode", tl!("Paths Found"), choice(&MODES, "set")),
        save_as(),
    ]
}

/// The row that saves the dialog's settings under a name on OK.
fn save_as() -> Param {
    Param::new("saveAs", tl!("Save Settings As"), ParamKind::text(""))
}

/// Replace's rows: where to look and what may differ, as Select's, and whether the paths found stay.
fn replace_rows(app: Option<&VectorcraftApp>) -> Vec<Param> {
    let mut rows: Vec<Param> = rows(app).into_iter().filter(|r| r.key != "mode" && r.key != "saveAs").collect();
    rows.push(Param::new("replace", tl!("Replace"), choice(&HOW, "every")));
    rows.push(Param::new("keep", tl!("Keep the Paths Found Under the Copies"), ParamKind::bool(false)));
    rows.push(Param::new("placeAt", tl!("Place Copies"), choice(&PLACES, "shape")));
    rows.push(Param::number("scale", tl!("Scale Copies By"), 100.0, 1.0, 0).bounds(Some(1.0), Some(10_000.0)).unit(UnitKind::Percent));
    rows.push(Param::number("angle", tl!("Turn Copies By"), 0.0, 1.0, 1).bounds(Some(-360.0), Some(360.0)).unit(UnitKind::Degrees));
    rows.push(Param::new("keepPaint", tl!("Paths Placed Keep the Paint of the Paths Found"), ParamKind::bool(false)));
    rows.push(Param::new("keepTransparency", tl!("Copies Keep the Opacity and Blending of the Paths Found"), ParamKind::bool(false)));
    rows.push(Param::new("pick", tl!("Art to Place"), choice(&PICKS, "whole")));
    let random = [FieldValue::Text("random".into()), FieldValue::Text("randomOnce".into())];
    rows.push(
        Param::new("seed", tl!("Seed"), ParamKind::number(Some(0.0), Some(999_999_999.0), 0.0, 1.0, 0))
            .under_row("pick")
            .enabled_when_in("pick", random),
    );
    rows.push(save_as());
    rows
}

/// Replace's params for the dialog's `fields`: its rows, and the sample and art taken when it opened.
fn replace_params(fields: &DialogFields) -> Value {
    let mut p = form::json_of(&replace_rows(None), fields);
    // A whole number: the field shows no decimals, but a typed one would be refused.
    if let Some(seed) = p.get("seed").and_then(Value::as_f64) {
        p.insert("seed".into(), json!(seed.round() as u64));
    }
    p.remove("saveAs");
    let one_at_a_time = p.remove("replace").is_some_and(|v| v == "oneAtATime");
    if one_at_a_time {
        p.insert("findOnly".into(), json!(true));
    }
    p.insert("sample".into(), json!(fields.int("sample").unwrap_or(-1)));
    p.insert("replacement".into(), json!(fields.int("replacement").unwrap_or(-1)));
    layer_param(fields, &mut p);
    Value::Object(p)
}

/// Opens Replace with the lower of the two selected objects, a path, as the shape to look for and
/// the upper as the art to put in its place.
pub(crate) fn open_replace(app: &mut VectorcraftApp) -> Result<Value, String> {
    open_replace_with(app, None)
}

/// Opens Replace on `settings` (a saved search's), else on the settings it last ran with.
fn open_replace_with(app: &mut VectorcraftApp, settings: Option<Map<String, Value>>) -> Result<Value, String> {
    // A preview of another dialog may have selected art it made: put it back before reading the selection.
    crate::addons::dialogs::close_open(app);
    const WHY: &str = "Select the path or compound path whose shape to look for and, above it, the art to put in its place.";
    let st = app.session.active().ok_or("no document")?;
    let d = &st.doc;
    let [mut sample, mut art] = match st.selection.objects.as_slice() {
        [a, b] => [*a, *b],
        _ => return Err(tl!(WHY).to_owned()),
    };
    if d.index_path(sample) > d.index_path(art) {
        std::mem::swap(&mut sample, &mut art);
    }
    if !is_shape(d.node(sample)) {
        return Err(tl!(WHY).to_owned());
    }
    let defaults = json!({"within": "document", "scaling": true, "rotation": false, "reversal": true, "mirror": false, "tolerance": 0.1, "sameFill": false, "sameStroke": false, "replace": "every", "keep": false, "placeAt": "shape", "scale": 100, "angle": 0, "keepPaint": false, "keepTransparency": false, "pick": "whole", "seed": 0, "saveAs": ""});
    let mut values = defaults.as_object().cloned().ok_or("no defaults")?;
    let mut settings = settings.or_else(|| last(app, "replace")).unwrap_or_default();
    // One Match at a Time is the dialog's own choice, `findOnly` to the command.
    if settings.remove("findOnly") == Some(Value::Bool(true)) {
        values.insert("replace".into(), json!("oneAtATime"));
    }
    values.extend(settings);
    let mut fields = form::fields_of(&replace_rows(Some(app)), &values);
    let id = |n: vectorcraft_doc::NodeId| FieldValue::Int(i64::try_from(n.0).unwrap_or(-1));
    fields.set("sample", id(sample));
    fields.set("replacement", id(art));
    fields.set(crate::addons::dialogs::HISTORY_AT_OPEN, FieldValue::Int(i64::try_from(st_restores(app)).unwrap_or(-1)));
    if let Some(st) = app.session.active() {
        fields.set(crate::addons::dialogs::SYMBOL_EDIT_AT_OPEN, FieldValue::Int(crate::addons::dialogs::symbol_edit_marker(st)));
    }
    set_layer(app, &mut fields);
    let shown = replace_rows(Some(app));
    crate::addons::dialogs::open(app, &REPLACE_SPEC, fields, move |fields| {
        ParamDialog::new(REPLACE, tl!("Replace Matching Shapes"), Cow::Owned(shown.clone())).previews(true).values(Bind::bound(fields))
    })
}

/// The command's params for the dialog's `fields`: its rows, and the sample taken when it opened.
fn params(fields: &DialogFields) -> Value {
    let mut p = form::json_of(&rows(None), fields);
    p.remove("saveAs");
    layer_param(fields, &mut p);
    p.insert("sample".into(), json!(fields.int("sample").unwrap_or(-1)));
    Value::Object(p)
}

/// Opens the dialog with the one selected path as the shape to look for.
pub(crate) fn open(app: &mut VectorcraftApp) -> Result<Value, String> {
    open_with(app, None)
}

/// Opens Select on `settings` (a saved search's), else on the settings it last ran with.
fn open_with(app: &mut VectorcraftApp, settings: Option<Map<String, Value>>) -> Result<Value, String> {
    crate::addons::dialogs::close_open(app);
    let st = app.session.active().ok_or("no document")?;
    let sample = match st.selection.objects.as_slice() {
        [one] if is_shape(st.doc.node(*one)) => *one,
        _ => return Err(tl!("Select the one path or compound path whose shape to look for.").to_owned()),
    };
    let defaults = json!({"within": "document", "scaling": true, "rotation": false, "reversal": true, "mirror": false, "tolerance": 0.1, "sameFill": false, "sameStroke": false, "mode": "set", "saveAs": ""});
    let mut values = defaults.as_object().cloned().ok_or("no defaults")?;
    values.extend(settings.or_else(|| last(app, "select")).unwrap_or_default());
    let mut fields = form::fields_of(&rows(Some(app)), &values);
    fields.set("sample", FieldValue::Int(i64::try_from(sample.0).unwrap_or(-1)));
    fields.set(crate::addons::dialogs::HISTORY_AT_OPEN, FieldValue::Int(i64::try_from(st_restores(app)).unwrap_or(-1)));
    if let Some(st) = app.session.active() {
        fields.set(crate::addons::dialogs::SYMBOL_EDIT_AT_OPEN, FieldValue::Int(crate::addons::dialogs::symbol_edit_marker(st)));
    }
    set_layer(app, &mut fields);
    let shown = rows(Some(app));
    crate::addons::dialogs::open(app, &SPEC, fields, move |fields| {
        ParamDialog::new(COMMAND, tl!("Select Matching Shapes"), Cow::Owned(shown.clone())).previews(true).values(Bind::bound(fields))
    })
}

/// Keeps in `fields` the layer current as the dialog opens: Current Layer means it in every
/// preview and on OK, though a preview's selection may make another layer current.
pub(crate) fn set_layer(app: &VectorcraftApp, fields: &mut DialogFields) {
    if let Some(l) = app.session.active().and_then(|st| st.current_layer()) {
        fields.set("layer", FieldValue::Int(i64::try_from(l.0).unwrap_or(-1)));
    }
}

/// The command's `layer` from the layer [`set_layer`] kept, in place of the field.
pub(crate) fn layer_param(fields: &DialogFields, p: &mut Map<String, Value>) {
    p.remove("layer");
    if let Some(l) = fields.int("layer").filter(|l| *l >= 0) {
        p.insert("layer".into(), json!(l));
    }
}

/// The active document's history restores, for the dialogs' check that the ids they hold still name
/// the same art.
fn st_restores(app: &VectorcraftApp) -> u64 {
    app.session.active().map_or(0, |st| st.history_restores)
}

/// Whether `node` can be the shape to look for: a path (not a guide) or a compound path.
fn is_shape(node: Option<&vectorcraft_doc::Node>) -> bool {
    matches!(node.map(|n| &n.kind), Some(NodeKind::Path { guide: false, .. } | NodeKind::Compound { .. }))
}

/// The settings the dialog of `kind` (`select` or `replace`) last ran with.
fn last(app: &VectorcraftApp, kind: &str) -> Option<Map<String, Value>> {
    app.session.prefs.shape_search_last.get(kind).cloned()
}

/// After a dialog's OK ran `command` with `params`: Select and Replace Matching Shapes keep their
/// settings for next time and, with Save Settings As filled in, save them under that name; Replace
/// with One Match at a Time starts stepping through the matches it selected. Other commands: nothing.
pub(crate) fn committed(app: &mut VectorcraftApp, command: &str, fields: &DialogFields, params: Value) {
    let kind = match command {
        COMMAND => "select",
        REPLACE => "replace",
        _ => return,
    };
    let mut settings = params.as_object().cloned().unwrap_or_default();
    for k in ["sample", "replacement", "only", "scaleStrokes", "layer", "pickFrom"] {
        settings.remove(k);
    }
    // The last settings are a convenience: a refusal leaves the old ones.
    let _ = app.run("addon.select.saveShapeSearch", json!({ "kind": kind, "settings": settings }));
    if let Some(name) = fields.text("saveAs").map(str::trim).filter(|n| !n.is_empty()) {
        match app.run("addon.select.saveShapeSearch", json!({ "kind": kind, "settings": settings, "name": name })) {
            Ok(_) => app.status(crate::i18n::fmt(tl!("Saved the settings as {name}."), &[("name", name)])),
            Err(e) => app.status(e),
        }
    }
    if kind == "replace" && settings.get("findOnly") == Some(&Value::Bool(true)) {
        // Replace, One Match at a Time: step through the matches found, to replace each in turn.
        let mut replace = params;
        if let Some(p) = replace.as_object_mut() {
            p.remove("findOnly");
        }
        // The preview selected the paths that replacing them all at once would reach. One member a
        // time, each match is a candidate until the members are used, so step through every path
        // with a point to put a copy on.
        if replace["pick"].as_str().is_some_and(|p| p != "whole") {
            let mut every = replace.clone();
            every["pick"] = json!("whole");
            every["findOnly"] = json!(true);
            if let Err(error) = app.run(REPLACE, every) {
                app.status(error);
                return;
            }
        }
        if let Err(error) = super::step::start(app, replace) {
            app.status(error);
        }
    }
}

/// Opens the dialog of saved search `n` (0-based) on its settings.
pub(crate) fn open_saved(app: &mut VectorcraftApp, n: usize) -> Result<Value, String> {
    let search = app.session.prefs.shape_searches.get(n).cloned().ok_or("no saved search there")?;
    match search.kind.as_str() {
        "replace" => open_replace_with(app, Some(search.settings)),
        _ => open_with(app, Some(search.settings)),
    }
}

#[cfg(test)]
mod tests;
