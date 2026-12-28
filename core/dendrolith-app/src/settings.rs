//! What can be set. Kept as JSON: what isn't there is as it was made.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    /// system, light, dark
    pub look: String,
    /// always, system, off
    pub motion: String,

    /// Lines around a change.
    pub context: u32,
    /// Changes of blanks aren't shown.
    pub blank: bool,
    pub tab: u32,
    /// Slashes in the names of branches are folders.
    pub group: bool,

    /// Minutes between two fetches by itself; 0 is never.
    pub fetch: u32,
    pub prune: bool,
    pub tags: bool,
    /// Pulling puts own commits on top instead of merging.
    pub rebase: bool,
    /// Changes are put aside while pulling and rebasing, and brought back.
    pub autostash: bool,
    /// Submodules follow when their parent is pulled or switched.
    pub follow: bool,
    /// A commit in a submodule is taken into its parents too.
    pub pointers: bool,

    /// Names of programs.
    pub editor: String,
    pub terminal: String,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            theme: "facets".into(),
            look: "system".into(),
            motion: "always".into(),
            context: 3,
            blank: false,
            tab: 4,
            group: true,
            fetch: 15,
            prune: true,
            tags: true,
            rebase: false,
            autostash: true,
            follow: true,
            pointers: false,
            editor: String::new(),
            terminal: "Terminal".into(),
        }
    }
}

impl Settings {
    pub fn read(s: &str) -> Settings {
        serde_json::from_str(s).unwrap_or_default()
    }
    pub fn write(&self) -> String {
        serde_json::to_string_pretty(self).expect("it can be written")
    }
    /// One of them, by its name; false if there is none or the value doesn't suit.
    pub fn set(&mut self, k: &str, v: serde_json::Value) -> bool {
        let mut all = serde_json::to_value(&*self).expect("it can be written");
        if all.get(k).is_none() {
            return false;
        }
        all[k] = v;
        match serde_json::from_value(all) {
            Ok(s) => {
                *self = s;
                true
            }
            Err(_) => false,
        }
    }
    pub fn flag(&self, k: &str) -> Option<bool> {
        serde_json::to_value(self).ok()?.get(k)?.as_bool()
    }
}
