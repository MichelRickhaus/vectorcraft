//! Fill Shape with Copies in the interface: its items in Object › Plug-ins › Arrange Tools and its
//! dialog, which previews the fill on the canvas, says how many copies fit and runs
//! `addon.packFill.make` on OK. It opens on the settings last used; with a fill selected, on that
//! fill's settings, and Preview and OK change that fill (`addon.packFill.edit`, naming it) whatever
//! is selected by then. New Seed draws another arrangement.

use std::borrow::Cow;

use std::hash::BuildHasher;

use craft::menu::Node;
use craft::ui::contract::Bind;
use craft::ui::patterns::form_dialogs::{DialogFields, FieldValue, HostedParamDialog, Param, ParamDialog, ParamKind};
use craft::ui::runtime::env::UnitKind;
use craft::ui::runtime::memory::{SaveKey, saved_value, set_saved_value};
use craft::ui::sections::{DialogRole, FooterButton};
use serde_json::{Value, json};
use vectorcraft_doc::NodeId;

use super::dialogs::{Extras, Spec};
use crate::VectorcraftApp;
use crate::menus::c;

/// The dialog's key and the command its OK runs.
pub const COMMAND: &str = "addon.packFill.make";

/// The command OK runs when the dialog opened on a fill: it changes that fill whatever is selected by then.
pub const EDIT: &str = "addon.packFill.edit";

static SPEC: Spec = Spec { command: COMMAND, params, found: Some(found), pin_opening_artboard: false };
static EDIT_SPEC: Spec = Spec { command: EDIT, params, found: Some(found), pin_opening_artboard: false };

/// The New Seed button and keeping the values OK used.
pub(crate) static EXTRAS: Extras = Extras { act, watch, done };

/// The New Seed button's action.
const NEW_SEED: &str = "newSeed";

/// The largest seed the Seed field holds.
const SEED_MAX: i64 = 999_999_999;

/// The fields (not shown) holding a fill's seed that is larger than the Seed field holds (as the
/// JSON the fill has, so it reaches the command unchanged), and the seed the field showed for it.
/// Until the Seed field is changed or New Seed is pressed, the fill keeps its own seed; after that,
/// the stored seed is dropped (made empty).
const STORED_SEED: &str = "storedSeed";
const SHOWN_SEED: &str = "shownSeed";

/// The field (not shown) holding the id of the fill the dialog opened on.
const FILL: &str = "fill";

/// Where the values OK last used are kept for the next open.
const LAST_USED: SaveKey = SaveKey::new("vectorcraft.addon.packFill");

/// The menu items.
pub fn menu() -> Vec<Node> {
    vec![
        c("Fill Shape with Copies…", COMMAND),
        c("Release Fill with Copies", "addon.packFill.release"),
        c("Expand Fill with Copies", "addon.packFill.expand"),
    ]
}

fn check(key: &str, label: &'static str, default: bool) -> Param {
    Param::new(key, tl!(label), ParamKind::bool(default))
}

/// The dialog's rows.
fn rows() -> Vec<Param> {
    let method = [("centers", "Center Points"), ("outlines", "Outlines, No Overlap")];
    let method = method.iter().map(|&(id, text)| (id.to_string(), tl!(text).into())).collect();
    vec![
        Param::new("seed", tl!("Seed:"), ParamKind::int(Some(0), Some(SEED_MAX), 0)),
        Param::new("copies", tl!("Copies of Each Piece:"), ParamKind::int(Some(1), Some(9999), 20)),
        Param::new("method", tl!("Place By:"), ParamKind::choice(method, Some("centers".into()))),
        Param::new("evenness", tl!("Even Spacing (1–10):"), ParamKind::int(Some(1), Some(10), 7)),
        Param::number("scale", tl!("Size of Every Copy:"), 100.0, 1.0, 1).bounds(Some(0.1), Some(10000.0)).unit(UnitKind::Percent),
        check("varySizeOn", "Vary Size", false),
        Param::number("varySize", tl!("Size Range (× and ÷):"), 2.0, 0.1, 2).bounds(Some(1.0), Some(10.0)).enabled_when("varySizeOn", true),
        check("varyRotationOn", "Vary Rotation", false),
        Param::number("varyRotation", tl!("Up to Either Way:"), 45.0, 1.0, 1)
            .bounds(Some(0.0), Some(180.0))
            .unit(UnitKind::Degrees)
            .enabled_when("varyRotationOn", true),
        Param::number("rotationStep", tl!("In Steps Of (0: Any):"), 0.0, 1.0, 1)
            .bounds(Some(0.0), Some(360.0))
            .unit(UnitKind::Degrees)
            .enabled_when("varyRotationOn", true),
        check("opacityOn", "Vary Opacity", false),
        Param::number("opacityMin", tl!("From:"), 40.0, 1.0, 0)
            .bounds(Some(0.0), Some(100.0))
            .unit(UnitKind::Percent)
            .enabled_when("opacityOn", true),
        Param::number("opacityMax", tl!("To:"), 100.0, 1.0, 0).bounds(Some(0.0), Some(100.0)).unit(UnitKind::Percent).enabled_when("opacityOn", true),
        check("clip", "Clip to the Shape", false),
        check("scaleStrokes", "Scale Strokes & Effects", false),
    ]
}

/// The command's params for the dialog's `fields`: a variation switched off is given as none, so
/// it also switches it off in a fill being changed.
fn params(f: &DialogFields) -> Value {
    let on = |key: &str| f.bool(key) == Some(true);
    let mut p = json!({
        "seed": f.int("seed").unwrap_or(0),
        "copies": f.int("copies").unwrap_or(1),
        "method": f.text("method").unwrap_or("centers"),
        "evenness": f.int("evenness").unwrap_or(7),
        "scale": f.number("scale").unwrap_or(100.0),
        "clip": on("clip"),
        "scaleStrokes": on("scaleStrokes"),
        "varySize": 1.0,
        "varyRotation": 0.0,
        "rotationStep": 0.0,
        "opacity": null,
    });
    if on("varySizeOn") {
        p["varySize"] = json!(f.number("varySize").unwrap_or(1.0));
    }
    if on("varyRotationOn") {
        p["varyRotation"] = json!(f.number("varyRotation").unwrap_or(0.0));
        p["rotationStep"] = json!(f.number("rotationStep").unwrap_or(0.0));
    }
    if on("opacityOn") {
        p["opacity"] = json!([f.number("opacityMin").unwrap_or(0.0), f.number("opacityMax").unwrap_or(100.0)]);
    }
    // A seed too large for the field, left alone, stays as the fill has it.
    if let Some(stored) = f.text(STORED_SEED).and_then(|t| serde_json::from_str::<Value>(t).ok())
        && f.int("seed") == f.int(SHOWN_SEED)
    {
        p["seed"] = stored;
    }
    // Opened on a fill: that fill changes, whatever is selected by then.
    if let Some(fill) = f.int(FILL) {
        p["id"] = json!(fill);
    }
    p
}

/// The dialog's fields for a fill's settings `kept`, over `defaults`.
fn fields_of_fill(kept: &Value, defaults: &mut Value) {
    for key in ["seed", "copies", "method", "evenness", "scale", "clip", "scaleStrokes"] {
        if let Some(v) = kept.get(key) {
            defaults[key] = v.clone();
        }
    }
    let number = |key: &str| kept.get(key).and_then(Value::as_f64);
    if let Some(v) = number("varySize").filter(|v| *v > 1.0) {
        defaults["varySizeOn"] = json!(true);
        defaults["varySize"] = json!(v);
    }
    if let Some(v) = number("varyRotation").filter(|v| *v > 0.0) {
        defaults["varyRotationOn"] = json!(true);
        defaults["varyRotation"] = json!(v);
        defaults["rotationStep"] = json!(number("rotationStep").unwrap_or(0.0));
    }
    if let Some([lo, hi]) = kept.get("opacity").and_then(Value::as_array).map(Vec::as_slice) {
        defaults["opacityOn"] = json!(true);
        defaults["opacityMin"] = lo.clone();
        defaults["opacityMax"] = hi.clone();
    }
}

/// "N of M copies placed" from a make or edit's answer.
fn placed(answer: &Value) -> String {
    let n = |key: &str| answer[key].as_u64().unwrap_or(0).to_string();
    crate::i18n::fmt(tl!("{placed} of {asked} copies placed"), &[("placed", &n("placed")), ("asked", &n("asked"))])
}

/// Shows under the rows how many copies the preview placed.
fn found(dialog: &mut HostedParamDialog, answer: Result<&Value, &str>) {
    dialog.set_notes(answer.map(|a| vec![placed(a).into()]).unwrap_or_default());
}

/// Drops a stored large seed once the Seed field shows another value: changed back later, the
/// field's own value is used.
fn watch(dialog: &mut HostedParamDialog) {
    let f = dialog.fields();
    if f.text(STORED_SEED).is_some_and(|t| !t.is_empty()) && f.int("seed") != f.int(SHOWN_SEED) {
        dialog.set_field(STORED_SEED, FieldValue::Text(String::new()));
    }
}

/// New Seed: a seed other than the one in the field.
fn act(dialog: &mut HostedParamDialog, action: &str) {
    if action != NEW_SEED {
        return;
    }
    dialog.set_field(STORED_SEED, FieldValue::Text(String::new()));
    let now = dialog.fields().int("seed");
    let seed = (1u64..).map(|i| (std::collections::hash_map::RandomState::new().hash_one(i) % 1_000_000_000) as i64).find(|s| Some(*s) != now);
    dialog.set_field("seed", FieldValue::Int(seed.unwrap_or(1)));
}

/// After OK: says how many copies were placed and keeps the values for the next open.
fn done(app: &mut VectorcraftApp, fields: &DialogFields, answer: &Value) {
    app.status(placed(answer));
    if let Some(ctx) = app.ui_ctx.clone() {
        set_saved_value(&ctx, &LAST_USED, Some(ParamDialog::remembered(&rows(), fields)));
    }
}

/// Opens the dialog; the fill previews on the canvas while it is open.
pub(crate) fn open(app: &mut VectorcraftApp) -> Result<Value, String> {
    // The selected fill and its settings, or why the dialog can't open.
    let opening = |app: &VectorcraftApp| -> Result<Option<(NodeId, Value)>, String> {
        let st = app.session.active().ok_or("no document")?;
        let fill = match st.selection.objects[..] {
            [id] => st.doc.node(id).and_then(|n| n.pack_fill()).map(|f| (id, f.params.clone())),
            _ => None,
        };
        if st.selection.objects.len() < 2 && fill.is_none() {
            return Err(tl!("Select the shape to fill and the art to fill it with.").to_owned());
        }
        Ok(fill)
    };
    // Another add-on dialog's preview holds no fill of ours: a refusal leaves that dialog open.
    if !matches!(super::dialogs::open_command(app), Some(COMMAND | EDIT)) {
        opening(app)?;
    }
    // Reopened, the dialog reads the selection and the fill after its own preview is rolled back,
    // not the previewed fill (which the rollback removes) or its previewed settings.
    super::dialogs::close_open(app);
    let fill = opening(app)?;
    let mut defaults = json!({
        "seed": 0, "copies": 20, "method": "centers", "evenness": 7, "scale": 100.0,
        "varySizeOn": false, "varySize": 2.0, "varyRotationOn": false, "varyRotation": 45.0, "rotationStep": 0.0,
        "opacityOn": false, "opacityMin": 40.0, "opacityMax": 100.0, "clip": false,
        "scaleStrokes": app.session.prefs.scale_strokes,
    });
    if let Some((_, kept)) = &fill {
        // A fill keeps only the settings it was given: the others are the command's defaults.
        defaults["copies"] = json!(1);
        fields_of_fill(kept, &mut defaults);
    }
    let mut fields = crate::dialogs::form::fields_of(&rows(), defaults.as_object().ok_or("no defaults")?);
    if let Some((id, kept)) = &fill {
        fields.set(FILL, FieldValue::Int(id.0 as i64));
        // Whole numbers beyond the field, also written as floats (1e16): the engine reads them as such.
        if let Some(seed) = kept.get("seed").filter(|s| s.as_f64().is_some_and(|v| v > SEED_MAX as f64 && v.fract() == 0.0)) {
            fields.set("seed", FieldValue::Int(SEED_MAX));
            fields.set(STORED_SEED, FieldValue::Text(seed.to_string()));
            fields.set(SHOWN_SEED, FieldValue::Int(SEED_MAX));
        }
    }
    // A new fill starts from the values OK last used; a fill being changed from its own.
    let saved = app.ui_ctx.as_ref().and_then(|ctx| saved_value::<Option<DialogFields>>(ctx, &LAST_USED));
    if let (None, Some(saved)) = (&fill, saved) {
        for (key, value) in ParamDialog::remembered(&rows(), &saved).iter() {
            fields.set(key, value.clone());
        }
    }
    let spec = if fill.is_some() { &EDIT_SPEC } else { &SPEC };
    super::dialogs::open(app, spec, fields, |fields| {
        ParamDialog::new(COMMAND, tl!("Fill Shape with Copies"), Cow::Owned(rows()))
            .previews(true)
            .extra_buttons(vec![(NEW_SEED.to_string(), FooterButton::new(tl!("New Seed"), DialogRole::Other).stays_open(true))])
            .values(Bind::bound(fields))
    })
}

#[cfg(test)]
mod tests;
