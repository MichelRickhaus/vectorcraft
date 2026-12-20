//! Find Objects in the interface: its item in Object › Plug-ins › Selection Tools and its dialog,
//! which picks the criteria (kind, open or closed, anchor points, length, size, opacity, blend
//! mode, name, live effects, clipping), previews the objects found as the selection and runs
//! `addon.select.find` on OK; Cancel puts the selection back. A From or To left off sets no limit.

use std::borrow::Cow;

use craft::menu::Node;
use craft::ui::contract::Bind;
use craft::ui::patterns::form_dialogs::{DialogFields, Param, ParamDialog, ParamKind};
use craft::ui::runtime::env::UnitKind;
use serde_json::{Map, Value, json};

use crate::VectorcraftApp;
use crate::addons::dialogs::Spec;
use crate::canvas::rulers::general_lengths;
use crate::dialogs::form;
use crate::menus::c;

/// Find Objects: the dialog's key and the command its OK runs.
pub const COMMAND: &str = "addon.select.find";

static SPEC: Spec = Spec { command: COMMAND, params, found: None, pin_opening_artboard: false };

/// The kinds to look for: (value, label).
const KINDS: [(&str, &str); 11] = [
    ("any", "Any Kind but Groups"),
    ("path", "Paths"),
    ("compoundPath", "Compound Paths"),
    ("group", "Groups"),
    ("text", "Text"),
    ("image", "Images"),
    ("symbol", "Symbol Instances"),
    ("blend", "Blends"),
    ("envelope", "Envelopes"),
    ("mesh", "Meshes"),
    ("placed", "Placed Files"),
];
const CLOSED: [(&str, &str); 3] = [("either", "Either"), ("open", "Open"), ("closed", "Closed")];
const EFFECTS: [(&str, &str); 3] = [("either", "Either"), ("with", "With Live Effects"), ("without", "Without Live Effects")];
const CLIPPED: [(&str, &str); 3] = [("either", "Either"), ("inside", "Inside One"), ("outside", "Not Inside One")];
/// The blend modes: (command name, label).
const BLENDS: [(&str, &str); 17] = [
    ("any", "Any"),
    ("Normal", "Normal"),
    ("Darken", "Darken"),
    ("Multiply", "Multiply"),
    ("ColorBurn", "Color Burn"),
    ("Lighten", "Lighten"),
    ("Screen", "Screen"),
    ("ColorDodge", "Color Dodge"),
    ("Overlay", "Overlay"),
    ("SoftLight", "Soft Light"),
    ("HardLight", "Hard Light"),
    ("Difference", "Difference"),
    ("Exclusion", "Exclusion"),
    ("Hue", "Hue"),
    ("Saturation", "Saturation"),
    ("Color", "Color"),
    ("Luminosity", "Luminosity"),
];
/// The From and To rows of each range criterion: (command key, From label, To label).
const RANGES: [(&str, &str, &str); 5] = [
    ("anchors", "Anchor Points From", "Anchor Points To"),
    ("length", "Length From", "Length To"),
    ("width", "Width From", "Width To"),
    ("height", "Height From", "Height To"),
    ("opacity", "Opacity From", "Opacity To"),
];

/// The menu item.
pub fn menu() -> Vec<Node> {
    vec![c("Find Objects…", COMMAND)]
}

fn choice(options: &[(&str, &'static str)], default: &str) -> ParamKind {
    ParamKind::choice(options.iter().map(|(v, l)| ((*v).to_owned(), tl!(*l).into())).collect(), Some(default.into()))
}

/// The dialog's rows.
fn rows(app: Option<&VectorcraftApp>) -> Vec<Param> {
    let mut rows = vec![
        Param::new("within", tl!("Look In"), choice(&super::shapes::WITHIN, "document")),
        Param::new("kind", tl!("Kind"), choice(&KINDS, "any")),
        Param::new("closed", tl!("Open or Closed"), choice(&CLOSED, "either")),
    ];
    for (key, from, to) in RANGES {
        for (end, label) in [("Min", from), ("Max", to)] {
            let (max, initial, decimals) = match key {
                "anchors" => (1e6, 4.0, 0),
                "opacity" => (100.0, 100.0, 0),
                _ => (1e7, 100.0, 2),
            };
            let mut row = Param::new(format!("{key}{end}"), tl!(label), ParamKind::optional_number(0.0, max, None, initial, decimals));
            match (key, app) {
                ("opacity", _) => row = row.unit(UnitKind::Percent),
                ("anchors", _) | (_, None) => {}
                (_, Some(app)) => row = row.length(general_lengths(app)),
            }
            rows.push(row);
        }
    }
    rows.extend([
        Param::new("blend", tl!("Blend Mode"), choice(&BLENDS, "any")),
        Param::new("name", tl!("Name Contains"), ParamKind::text("")),
        Param::new("effects", tl!("Live Effects"), choice(&EFFECTS, "either")),
        Param::new("clipped", tl!("In a Clipping Group"), choice(&CLIPPED, "either")),
        Param::new("mode", tl!("Objects Found"), choice(&super::shapes::MODES, "set")),
    ]);
    rows
}

/// The command's params for the dialog's `fields`: each choice of Either, Any or an empty name
/// left out, and each range as `[min, max]` with null for an end left off.
fn params(fields: &DialogFields) -> Value {
    let values = form::json_of(&rows(None), fields);
    let mut p = Map::new();
    for key in ["within", "kind", "mode"] {
        if let Some(v) = values.get(key) {
            p.insert(key.into(), v.clone());
        }
    }
    let either = |key: &str, yes: &str| match values.get(key).and_then(Value::as_str) {
        Some(v) if v == yes => Some(true),
        Some("either") | None => None,
        Some(_) => Some(false),
    };
    for (key, yes) in [("closed", "closed"), ("effects", "with"), ("clipped", "inside")] {
        if let Some(on) = either(key, yes) {
            p.insert(key.into(), json!(on));
        }
    }
    for (key, ..) in RANGES {
        let end = |e: &str| values.get(&format!("{key}{e}")).and_then(Value::as_f64);
        if let (lo, hi) = (end("Min"), end("Max"))
            && (lo.is_some() || hi.is_some())
        {
            p.insert(key.into(), json!([lo, hi]));
        }
    }
    if let Some(b) = values.get("blend").and_then(Value::as_str).filter(|b| *b != "any") {
        p.insert("blend".into(), json!(b));
    }
    if let Some(n) = values.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()) {
        p.insert("name".into(), json!(n));
    }
    super::shapes::layer_param(fields, &mut p);
    Value::Object(p)
}

/// Opens the dialog on the active document, with no criterion set.
pub(crate) fn open(app: &mut VectorcraftApp) -> Result<Value, String> {
    if app.session.active().is_none() {
        return Err("no document".into());
    }
    crate::addons::dialogs::close_open(app);
    let opening = json!({"within": "document", "kind": "any", "closed": "either", "blend": "any", "name": "", "effects": "either", "clipped": "either", "mode": "set"});
    let mut fields = form::fields_of(&rows(Some(app)), opening.as_object().ok_or("no defaults")?);
    super::shapes::set_layer(app, &mut fields);
    crate::addons::dialogs::hold_opening_state(app, &mut fields);
    let shown = rows(Some(app));
    crate::addons::dialogs::open(app, &SPEC, fields, move |fields| {
        ParamDialog::new(COMMAND, tl!("Find Objects"), Cow::Owned(shown.clone())).previews(true).values(Bind::bound(fields))
    })
}

#[cfg(test)]
mod tests;
