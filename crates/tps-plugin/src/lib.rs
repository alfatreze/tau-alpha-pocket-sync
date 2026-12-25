//! The plugin: the message protocol of the Pocket plugin reference (`openfpga-library/pocket-plugin`, MIT) and menus
//! around `tps-core`. The host maps the card as `pocket/` and a private desktop folder as `host/`.

use extism_pdk::*;
use serde::Serialize;
use tps_core::{Limits, library, mine, report, scan, user_state};

#[derive(Clone, Serialize, ToBytes)]
#[encoding(Json)]
enum PluginMessage {
    Choice {
        name: String,
        query: String,
        choices: Vec<String>,
    },
    Text {
        name: String,
        query: String,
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
    pub fn say(msg: &str) {
        unsafe {
            let _ = print_msg(&format!("{msg}\n"));
        }
    }

    pub fn open(url: &str) -> Result<(), Error> {
        unsafe { open_url(url) }
    }
}
use host::{open, say};

const CARD: &str = "pocket";
const CHECK: &str = "Check the card (read only)";
const REBUILD: &str = "Rebuild the library (shows the plan first)";
const MINE: &str = "Favorites and playlists";
const WRITE: &str = "Write now";
const SKIP: &str = "Skip those files and write";
const CANCEL: &str = "Cancel";
/// Where backups go (renamed files, favorites, the library they belong to): the plugin's private folder on the computer, never on the card.
const BACKUP: &str = "host/tau-backups";
const OMEGA: &str = "↗ Get Tau Omega";

fn menu(query: &str) -> PluginMessage {
    PluginMessage::Choice {
        name: "main".into(),
        query: query.into(),
        choices: vec![CHECK.into(), REBUILD.into(), MINE.into(), OMEGA.into()],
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
    if mine::is_mine(asked) {
        return Ok(show(mine::answer(card, backups, asked, value)));
    }
    match value {
        MINE => {
            say("Every change is saved at once, with a backup on this computer.");
            Ok(show(mine::open(card, backups)))
        }
        CHECK => {
            say("Reading the card...");
            let card = std::path::Path::new(CARD);
            let mut r = scan(card, Limits::default());
            r.user_files = user_state::inspect(card, std::path::Path::new(BACKUP));
            say(&report::render(&r));
            say(report::OMEGA_NUDGE);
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

fn show(s: mine::Screen) -> PluginMessage {
    for line in &s.say {
        say(line);
    }
    match s.ask {
        mine::Ask::Choice {
            name,
            query,
            choices,
        } => PluginMessage::Choice {
            name,
            query,
            choices,
        },
        mine::Ask::Text { name, query } => PluginMessage::Text { name, query },
        mine::Ask::Main => menu("Anything else?"),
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
    say("Reading the card...");
    match library::plan(std::path::Path::new(CARD), std::path::Path::new(BACKUP)) {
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
    say("Writing. Keep the card in...");
    let mut progress = |done: usize, total: usize| {
        if done == total || done.is_multiple_of(10) {
            say(&format!("  cover {done}/{total}"));
        }
    };
    match library::run(
        std::path::Path::new(CARD),
        &mut progress,
        rename,
        std::path::Path::new(BACKUP),
    ) {
        Ok(d) => {
            say(&library::render_done(&d));
            say("Eject the card before removing it.");
            say(report::OMEGA_NUDGE);
        }
        Err(e) => say(&format!("Failed: {e}")),
    }
    menu("Anything else?")
}
