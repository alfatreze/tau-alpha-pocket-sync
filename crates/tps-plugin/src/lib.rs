//! The plugin: the message protocol of the Pocket plugin reference (`openfpga-library/pocket-plugin`, MIT) and menus
//! around `tps-core`. The host maps the card as `pocket/` and a private desktop folder as `host/`.

use extism_pdk::*;
use serde::Serialize;
use tps_core::{check, library, progress::Drawing, report};

#[derive(Clone, Serialize, ToBytes)]
#[encoding(Json)]
enum PluginMessage {
    Choice {
        name: String,
        query: String,
        choices: Vec<String>,
    },
    Exit,
}

/// The host functions of the plugin ABI: the only unsafe code in the project.
#[allow(unsafe_code)]
mod host {
    use extism_pdk::*;

    #[host_fn]
    unsafe extern "ExtismHost" {
        fn open_url(url: &str) -> ();
        fn print_msg(message: &str) -> ();
    }

    /// print_msg is a print, not a println: the plugin owns its newlines.
    pub fn print(text: &str) {
        unsafe {
            let _ = print_msg(text);
        }
    }

    pub fn say(msg: &str) {
        print(&format!("{}\n", tps_core::report::pretty(msg)));
    }

    pub fn open(url: &str) -> Result<(), Error> {
        unsafe { open_url(url) }
    }
}
use host::{open, print, say};

const CARD: &str = "pocket";
const CHECK: &str = "Check the card (read only)";
const REBUILD: &str = "Update Library";
const WRITE: &str = "Write now";
const SKIP: &str = "Skip those files and write";
const CANCEL: &str = "Cancel";
/// Where backups go (renamed files, favorites, the library they belong to): the plugin's private folder on the computer, never on the card.
const BACKUP: &str = "host/tau-backups";
const OMEGA: &str = "↗ Get Tau Omega";

/// Tau Omega's part is told once per window: the button stays.
fn omega_once() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static TOLD: AtomicBool = AtomicBool::new(false);
    if !TOLD.swap(true, Ordering::Relaxed) {
        say(report::omega().trim_end());
    }
}

fn menu(query: &str) -> PluginMessage {
    PluginMessage::Choice {
        name: "main".into(),
        query: query.into(),
        choices: vec![CHECK.into(), REBUILD.into(), OMEGA.into()],
    }
}

#[plugin_fn]
pub fn start() -> FnResult<PluginMessage> {
    say(&format!(
        "TAU Library {}. Nothing is written without your OK.",
        env!("CARGO_PKG_VERSION")
    ));
    Ok(menu("What do you want to do?"))
}

/// There is no Exit item: the host's window stays open until the user closes it, which sends the kill signal.
/// The host sends `{"Answer":{"name":..,"value":..}}` or a kill signal (the string `"Kill"` or `{"Kill":{}}`; both are accepted).
#[plugin_fn]
pub fn handle_response(Json(msg): Json<serde_json::Value>) -> FnResult<PluginMessage> {
    let killed = msg.as_str() == Some("Kill") || msg.get("Kill").is_some();
    if killed {
        return Ok(PluginMessage::Exit);
    }
    let value = msg
        .pointer("/Answer/value")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let asked = msg
        .pointer("/Answer/name")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if asked == "confirm" {
        return Ok(confirmed(value));
    }
    let (card, backups) = (std::path::Path::new(CARD), std::path::Path::new(BACKUP));
    match value {
        CHECK => {
            say("Reading the card...");
            say(&report::render(&check(card, backups)));
            omega_once();
            Ok(menu("Anything else?"))
        }
        REBUILD => Ok(rebuild_plan()),
        OMEGA => {
            open(report::TAU_OMEGA_URL)?;
            Ok(menu("Anything else?"))
        }
        _ => Ok(menu("What do you want to do?")),
    }
}

fn confirm_menu(renames: usize) -> PluginMessage {
    let mut choices = Vec::new();
    if renames > 0 {
        choices.push(format!("Rename {renames} and write"));
        choices.push(SKIP.to_string());
    } else {
        choices.push(WRITE.to_string());
    }
    choices.push(CANCEL.to_string());
    PluginMessage::Choice {
        name: "confirm".into(),
        query: if renames > 0 {
            "Rename them (originals are kept, a backup goes to the plugin's host folder)?".into()
        } else {
            "Write now?".into()
        },
        choices,
    }
}

/// Reads the tags, folders and names and shows what a rebuild would do; nothing is written.
fn rebuild_plan() -> PluginMessage {
    let mut drawing = Drawing::new(print);
    let plan = library::plan(
        std::path::Path::new(CARD),
        std::path::Path::new(BACKUP),
        &mut |step, done, total| drawing.at(step, done, total),
    );
    drawing.close();
    match plan {
        Ok(p) => {
            say(&library::render_plan(&p));
            if p.library.tracks == 0 {
                say("No MP3 or FLAC to list.");
                menu("Anything else?")
            } else if p.blocked() || p.nothing_to_do() {
                menu("Anything else?")
            } else {
                confirm_menu(p.renames.as_ref().map_or(0, |n| n.files.len()))
            }
        }
        Err(e) => {
            say(&e.to_string());
            menu("Anything else?")
        }
    }
}

/// The answer to the confirmation. "Rename ..." renames the files the Pocket cannot open (with a backup), "Write now"
/// and "Skip those files" leave them out, anything else writes nothing.
fn confirmed(value: &str) -> PluginMessage {
    let rename = value.starts_with("Rename ");
    if !rename && value != WRITE && value != SKIP {
        say("Nothing written.");
        return menu("Anything else?");
    }
    say(&report::header("UPDATING"));
    say("  Keep the card in.");
    let mut drawing = Drawing::new(print);
    let done = library::run(
        std::path::Path::new(CARD),
        &mut |step, done, total| drawing.at(step, done, total),
        rename,
        std::path::Path::new(BACKUP),
    );
    drawing.close();
    match done {
        Ok(d) => {
            say(&library::render_done(&d));
            say("Eject the card before removing it.");
            omega_once();
        }
        Err(e) => say(&format!("Failed: {e}")),
    }
    menu("Anything else?")
}
