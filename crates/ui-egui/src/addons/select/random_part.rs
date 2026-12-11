//! Select a Random Part in the interface: its item in Object › Plug-ins › Selection Tools and its
//! dialog, which previews the part kept on the canvas and runs `addon.select.randomPart` on OK;
//! Cancel puts the selection back. After Select Matching Shapes it picks a random part of the
//! matches, for Edit › Clear or Object › Hide to act on.

use std::borrow::Cow;

use craft::menu::Node;
use craft::ui::contract::Bind;
use craft::ui::patterns::form_dialogs::{DialogFields, Param, ParamDialog, ParamKind};
use serde_json::{Map, Value, json};

use crate::VectorcraftApp;
use crate::addons::dialogs::Spec;
use crate::dialogs::form;
use crate::menus::c;

/// Select a Random Part: the dialog's key and the command its OK runs.
pub const COMMAND: &str = "addon.select.randomPart";

static SPEC: Spec = Spec { command: COMMAND, params, found: None, pin_opening_artboard: false };

/// The menu item.
pub fn menu() -> Vec<Node> {
    vec![c("Select a Random Part…", COMMAND)]
}

/// The dialog's rows.
fn rows() -> Vec<Param> {
    vec![
        Param::new("percent", tl!("Percent to Keep"), ParamKind::number(Some(1.0), Some(100.0), 50.0, 1.0, 0)),
        Param::new("seed", tl!("Seed"), ParamKind::number(Some(0.0), Some(999_999_999.0), 0.0, 1.0, 0)),
    ]
}

/// The command's params for the dialog's `fields`.
fn params(fields: &DialogFields) -> Value {
    let mut p = form::json_of(&rows(), fields);
    // Whole numbers: the fields show no decimals, but a typed one would be refused.
    for key in ["percent", "seed"] {
        if let Some(n) = p.get(key).and_then(Value::as_f64) {
            p.insert(key.into(), json!(n.round() as u64));
        }
    }
    Value::Object(p)
}

/// Opens the dialog on the active document, keeping half.
pub(crate) fn open(app: &mut VectorcraftApp) -> Result<Value, String> {
    if app.session.active().is_none() {
        return Err("no document".into());
    }
    let mut opening = Map::new();
    opening.insert("percent".into(), json!(50));
    opening.insert("seed".into(), json!(0));
    let fields = form::fields_of(&rows(), &opening);
    crate::addons::dialogs::open(app, &SPEC, fields, |fields| {
        ParamDialog::new(COMMAND, tl!("Select a Random Part"), Cow::Owned(rows())).previews(true).values(Bind::bound(fields))
    })
}

#[cfg(test)]
mod tests;
