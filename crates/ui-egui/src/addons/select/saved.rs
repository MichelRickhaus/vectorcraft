//! Saved Shape Searches (Object › Plug-ins › Selection Tools): a slot per search saved with Select
//! or Replace Matching Shapes' Save Settings As, opening that dialog on its settings, and Delete
//! Saved Shape Search with a slot per search. Slots without a search are left out of the menu.

use craft::menu::Node;
use serde_json::{Value, json};

use crate::VectorcraftApp;
use crate::menus::{Sep, c, sub};

/// The slots that open a saved search, first saved first.
pub const OPEN_IDS: [&str; 20] = [
    "addon.select.savedSearch1",
    "addon.select.savedSearch2",
    "addon.select.savedSearch3",
    "addon.select.savedSearch4",
    "addon.select.savedSearch5",
    "addon.select.savedSearch6",
    "addon.select.savedSearch7",
    "addon.select.savedSearch8",
    "addon.select.savedSearch9",
    "addon.select.savedSearch10",
    "addon.select.savedSearch11",
    "addon.select.savedSearch12",
    "addon.select.savedSearch13",
    "addon.select.savedSearch14",
    "addon.select.savedSearch15",
    "addon.select.savedSearch16",
    "addon.select.savedSearch17",
    "addon.select.savedSearch18",
    "addon.select.savedSearch19",
    "addon.select.savedSearch20",
];
/// The slots that delete one.
pub const DELETE_IDS: [&str; 20] = [
    "addon.select.deleteSavedSearch1",
    "addon.select.deleteSavedSearch2",
    "addon.select.deleteSavedSearch3",
    "addon.select.deleteSavedSearch4",
    "addon.select.deleteSavedSearch5",
    "addon.select.deleteSavedSearch6",
    "addon.select.deleteSavedSearch7",
    "addon.select.deleteSavedSearch8",
    "addon.select.deleteSavedSearch9",
    "addon.select.deleteSavedSearch10",
    "addon.select.deleteSavedSearch11",
    "addon.select.deleteSavedSearch12",
    "addon.select.deleteSavedSearch13",
    "addon.select.deleteSavedSearch14",
    "addon.select.deleteSavedSearch15",
    "addon.select.deleteSavedSearch16",
    "addon.select.deleteSavedSearch17",
    "addon.select.deleteSavedSearch18",
    "addon.select.deleteSavedSearch19",
    "addon.select.deleteSavedSearch20",
];

/// The menu items.
pub fn menu() -> Vec<Node> {
    let mut v: Vec<Node> = OPEN_IDS.iter().map(|id| c("Saved Shape Search", id)).collect();
    v.push(Sep);
    v.push(sub("Delete Saved Shape Search", DELETE_IDS.iter().map(|id| c("Saved Shape Search", id)).collect()));
    vec![sub("Saved Shape Searches", v)]
}

/// The 0-based search slot `id` stands for, and whether it deletes it; `None` for another id.
pub(crate) fn slot(id: &str) -> Option<(usize, bool)> {
    let (n, delete) = match id.strip_prefix("addon.select.deleteSavedSearch") {
        Some(n) => (n, true),
        None => (id.strip_prefix("addon.select.savedSearch")?, false),
    };
    let n: usize = n.parse().ok()?;
    (1..=OPEN_IDS.len()).contains(&n).then_some((n - 1, delete))
}

/// The name of the search slot `id` stands for, if there is one.
pub(crate) fn name(app: &VectorcraftApp, id: &str) -> Option<String> {
    let (n, _) = slot(id)?;
    app.session.prefs.shape_searches.get(n).map(|s| s.name.clone())
}

/// Runs slot `id`: opens its search's dialog, or deletes the search.
pub(crate) fn run(app: &mut VectorcraftApp, id: &str) -> Result<Value, String> {
    let (n, delete) = slot(id).ok_or("not a saved search slot")?;
    let name = name(app, id).ok_or("no saved search there")?;
    if delete {
        let r = app.run("addon.select.deleteShapeSearch", json!({ "name": name }))?;
        app.status(crate::i18n::fmt(tl!("Deleted the saved search {name}."), &[("name", &name)]));
        Ok(r)
    } else {
        super::shapes::open_saved(app, n)
    }
}

#[cfg(test)]
mod tests;
