//! Settings › Calls: whether this PC takes the iPhone's calls, and your CRM's address. Both are off or empty
//! until you say so. They're kept with Pickup's other settings, under names the page's general
//! `set_setting` can't write.

use std::path::Path;
use std::process::Command;

use serde::Deserialize;

use super::crm;
use super::program::hidden;
use crate::store::Store;

const ON: &str = "calls.on";
const CRM: &str = "calls.crm";
const CRM_NAME: &str = "calls.crmName";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    /// This PC takes the iPhone's calls. Off: nothing in `calls` does anything.
    pub on: bool,
    /// Its address, always one on this PC.
    pub crm: Option<String>,
    /// What it calls itself, for while it isn't running.
    pub crm_name: String,
}

impl Settings {
    pub fn read(store: &Store) -> Self {
        let get = |key| store.setting(key).ok().flatten();
        Self {
            on: get(ON).as_deref() == Some("true"),
            crm: get(CRM).and_then(|a| crm::local_address(&a)),
            crm_name: get(CRM_NAME).unwrap_or_default(),
        }
    }

    /// Calls can be recorded at all: only with a CRM to give them to. It still takes a press on Record.
    pub fn records(&self) -> bool {
        self.on && self.crm.is_some()
    }
}

/// One change from the page, like `{"on": true}`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Change {
    On(bool),
    /// No CRM any more. Calls that wait for it stay.
    Disconnect,
}

impl Change {
    pub fn save(self, store: &Store) -> Result<(), String> {
        match self {
            Self::On(on) => store.set_setting(ON, &on.to_string()),
            Self::Disconnect => store.delete_setting(CRM),
        }
        .map_err(|e| e.to_string())
    }
}

/// A CRM that answered at this address, and said its name.
pub fn connect(store: &Store, address: &str, name: &str) -> Result<(), String> {
    let address = crm::local_address(address).ok_or(crm::NOT_LOCAL)?;
    store
        .set_setting(CRM_NAME, name)
        .and_then(|()| store.set_setting(CRM, &address))
        .map_err(|e| e.to_string())
}

/// How to start your CRM when a call comes in and it isn't running: `{"crm": [program, arguments]}` in
/// `calls\settings.json` in Pickup's local folder. A file and not a setting in the window, so no page can
/// choose what gets run.
pub fn crm_command(dir: &Path) -> Option<Command> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct File {
        crm: Vec<String>,
    }
    let text = std::fs::read_to_string(dir.join("settings.json")).ok()?;
    let file: File = serde_json::from_str(text.trim_start_matches('\u{FEFF}'))
        .map_err(|e| log::warn!("calls: settings.json can't be read (line {})", e.line()))
        .ok()?;
    let (program, args) = file.crm.split_first()?;
    // Only by its full path: a bare name could be found anywhere.
    if !Path::new(program).is_absolute() {
        log::warn!("calls: settings.json needs the program's full path");
        return None;
    }
    let mut command = hidden(Path::new(program));
    command.args(args);
    Some(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(json: &str) -> Change {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn everything_is_off_until_you_say_so() {
        let store = Store::in_memory().unwrap();
        assert_eq!(Settings::read(&store), Settings::default());
        change(r#"{"on": true}"#).save(&store).unwrap();
        assert!(!Settings::read(&store).records(), "not without a CRM");
        connect(&store, " http://127.0.0.1:8765/ ", "Corner Desk").unwrap();
        let all = Settings {
            on: true,
            crm: Some("http://127.0.0.1:8765".into()),
            crm_name: "Corner Desk".into(),
        };
        assert_eq!(Settings::read(&store), all);
        assert!(all.records());
        assert!(!Settings { on: false, ..all }.records());
        change(r#""disconnect""#).save(&store).unwrap();
        assert_eq!(Settings::read(&store).crm, None);
    }

    #[test]
    fn a_wrong_value_changes_nothing() {
        let store = Store::in_memory().unwrap();
        connect(&store, "http://localhost:8765", "Corner Desk").unwrap();
        let before = Settings::read(&store);
        for address in ["http://192.168.1.20:8765", "https://localhost:8765", ""] {
            assert!(connect(&store, address, "x").is_err(), "{address}");
            assert_eq!(Settings::read(&store), before);
        }
        assert!(serde_json::from_str::<Change>(r#"{"program": "x"}"#).is_err());
        // Left there by an earlier Pickup, they're nothing to this one.
        store.set_setting("calls.place", "PA").unwrap();
        store.set_setting("calls.record", "false").unwrap();
        assert_eq!(Settings::read(&store), before);
        // Put there by something else, it still isn't used.
        store.set_setting(CRM, "http://example.com").unwrap();
        assert_eq!(Settings::read(&store).crm, None);
        // The page's general way to save a setting only takes "ui." names.
        assert!([ON, CRM, CRM_NAME].iter().all(|key| !key.starts_with("ui.")));
    }

    #[test]
    fn only_a_full_path_from_the_file_is_started() {
        let dir = std::env::temp_dir().join(format!("pickup-calls-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let with = |text: &str| {
            std::fs::write(dir.join("settings.json"), text).unwrap();
            crm_command(&dir)
        };
        assert!(crm_command(&dir).is_none(), "no file, nothing to start");
        let command = with("\u{FEFF}{\"crm\": [\"C:\\\\py\\\\pythonw.exe\", \"crm.pyw\"]}").unwrap();
        assert_eq!(command.get_program(), r"C:\py\pythonw.exe");
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["crm.pyw"]);
        for wrong in [r#"{"crm": ["pythonw.exe"]}"#, r#"{"crm": []}"#, "{}", "{oops"] {
            assert!(with(wrong).is_none(), "{wrong}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
