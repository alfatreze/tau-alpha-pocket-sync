//! Plain-text rendering of a scan for the plugin's log window (one line per fact, no colour, no markup).

use crate::scan::{Report, SETTINGS_FILE_BYTES, SETTINGS_FILES, SettingsFile};
use crate::user_state::{self, State};

pub const TAU_OMEGA_URL: &str = "https://github.com/alfatreze/Tau-Omega/releases/latest";

/// What Tau Omega 0.6.9 does beyond this plugin.
pub fn omega() -> String {
    format!(
        "{}\n  The free desktop app for everything else:\n  \
• Sync music and convert any format\n  \
• Edit your Pocket's favorites and playlists\n  \
• Fix tags, covers and lyrics\n  \
• Make themes, meter looks and EQ presets\n  \
• Install and update TAU and other Pocket cores\n",
        header("↗ TAU OMEGA")
    )
}

const PRAISE: [&str; 10] = [
    "Not a note out of place. Go press play.",
    "Your library is perfectly in tune.",
    "All that's missing is your headphones.",
    "Zero skips, zero scratches, zero to do.",
    "The band is ready when you are.",
    "Everything is in its groove.",
    "Nothing to fix. Side B awaits.",
    "Sound check passed. Lights down, volume up.",
    "Your Pocket called. It wants to dance.",
    "Every track is on its mark. Hit it!",
];

/// What to say when there is nothing to do: another line each time, starting anywhere.
pub fn praise() -> &'static str {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static START: OnceLock<usize> = OnceLock::new();
    static SAID: AtomicUsize = AtomicUsize::new(0);
    let start = START.get_or_init(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as usize % PRAISE.len())
    });
    PRAISE[(start + SAID.fetch_add(1, Ordering::Relaxed)) % PRAISE.len()]
}

/// A section heading as a visible rule (the log window of the hosts drops blank lines, so the spacing has to be drawn):
/// `── CARD ──────────────────`.
pub fn header(title: &str) -> String {
    // Pocket Sync's window is 600 px wide with a proportional font: a longer rule wraps
    let used = title.chars().count() + 4;
    format!("── {title} {}", "─".repeat(26usize.saturating_sub(used)))
}

/// The marks of a text as the log window shows them: `!` as a triangle and `->` as an arrow.
pub fn pretty(text: &str) -> String {
    text.split('\n')
        .map(|line| {
            let mark = line.trim_start();
            let line = match mark.strip_prefix("! ") {
                Some(rest) => format!("{}▲ {rest}", &line[..line.len() - mark.len()]),
                None => line.to_string(),
            };
            line.replace("-> ", "→ ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// "1 track", "3 tracks".
pub fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The Check text, as short as it can be: the facts, then only what needs doing. Plain text for a log window (the
/// plugin protocol has no bold, colour or style): `!` marks a problem, `-` a list item, `->` the menu item that fixes it.
pub fn render(r: &Report) -> String {
    let mut card: Vec<String> = Vec::new();
    let mut todo: Vec<String> = Vec::new();
    if r.cores.is_empty() {
        todo.push("! TAU not installed (Tau Omega can do it)".into());
    }
    for (name, version) in &r.cores {
        // a test build has its number in both
        let known = name
            .rsplit(' ')
            .next()
            .is_some_and(|n| version.ends_with(&format!("-dev.{n}")));
        card.push(match version.as_str() {
            v if known || v.is_empty() => name.clone(),
            v => format!("{name}: {v}"),
        });
    }
    if !r.media_root_found {
        todo.push("! No music folder: copy MP3 and FLAC albums to Assets/tau/common".into());
    } else {
        card.push(format!(
            "Music: {} ({} MP3, {} FLAC), {}",
            plural(r.tracks(), "track", "tracks"),
            r.mp3,
            r.flac,
            plural(r.albums, "album", "albums")
        ));
        let mut fix = false;
        let cue_index = r.index_info.filter(|i| i.has_cue_data());
        match r.index_bytes {
            Some(_) => card.push(match cue_index {
                Some(i) => format!(
                    "Library: there (v{}, {})",
                    i.version,
                    plural(u64::from(i.chapters), "chapter", "chapters")
                ),
                None => "Library: there".into(),
            }),
            None => {
                card.push("Library: missing".into());
                todo.push("! No library: TAU shows nothing".into());
                fix = true;
            }
        }
        if r.albums > 0 {
            let missing = r.albums.saturating_sub(r.albums_with_cover);
            let makeable = r.covers_to_make.unwrap_or(missing).min(missing);
            card.push(if missing == 0 {
                "Covers: all there".into()
            } else if makeable < missing {
                format!(
                    "Covers: {} of {} ({} no picture to make one from)",
                    r.albums_with_cover,
                    r.albums,
                    plural(missing - makeable, "album has", "albums have")
                )
            } else {
                format!("Covers: {} of {}", r.albums_with_cover, r.albums)
            });
            if makeable > 0 {
                todo.push(format!(
                    "! {} no cover: slow track changes",
                    plural(makeable, "album has", "albums have")
                ));
                fix = true;
            }
        }
        if r.cue_files > 0 {
            card.push(format!("Cue: {}", plural(r.cue_files, "sheet", "sheets")));
            if cue_index.is_none() && r.index_bytes.is_some() {
                todo.push(
                    "! cue sheets are not in the library: TAU plays those files as single tracks"
                        .into(),
                );
                fix = true;
            }
        }
        for f in r.user_files.iter().filter(|f| f.installed) {
            if f.state == State::Waiting {
                todo.push(format!("! {}: favorites wait for a sync", f.core));
                fix = true;
            }
        }
        if let Some(n) = r.lyrics {
            card.push(format!(
                "Lyrics: {}",
                plural(u64::from(n), "track", "tracks")
            ));
        }
        if fix {
            todo.push("  -> Update Library".into());
        }
        if r.unsupported_total() > 0 {
            let kinds: Vec<String> = r.unsupported.keys().map(|e| format!(".{e}")).collect();
            todo.push(format!(
                "! {} TAU can't play ({}); Tau Omega converts",
                plural(r.unsupported_total(), "file", "files"),
                kinds.join(" ")
            ));
        }
    }
    if !r.languages_missing.is_empty() {
        todo.push(format!(
            "! Menu languages missing ({}): TAU shows English; install TAU again",
            r.languages_missing.join(" ")
        ));
    }
    for f in r.user_files.iter().filter(|f| f.installed) {
        let who = &f.core;
        match f.state {
            State::Current if f.has_data() => card.push(format!("Kept in {who}: {}", f.contents())),
            State::Current | State::Empty | State::Waiting => {}
            State::Unmatched => todo.push(format!(
                "! {who}: older favorites can't be matched to this library; TAU keeps them aside"
            )),
            State::Newer => card.push(format!("Favorites in {who}: file is from a newer TAU")),
            State::Damaged => todo.push(format!(
                "! {who}: favorites file is damaged; TAU starts a new one"
            )),
            State::WrongSize(n) => {
                todo.push(format!(
                    "! {who}: favorites file is {n} bytes, not {}: TAU will not start",
                    user_state::FILE_BYTES
                ));
                todo.push(format!("  -> delete {}; TAU makes a new one", f.rel));
            }
        }
    }
    // The meter-settings file (TAU 0.7.5 and later). Missing is normal (the Pocket makes it at your first change); a file of another size stops TAU.
    for (core, state) in &r.settings_files {
        let rel = SETTINGS_FILES
            .iter()
            .find(|(c, _)| c == core)
            .map(|(_, p)| *p)
            .unwrap_or("");
        let who = if core == "TAU" {
            String::new()
        } else {
            format!("{core}: ")
        };
        match state {
            SettingsFile::Ok => {
                if core == "TAU" {
                    card.push("Settings: meter settings file ok".into());
                }
            }
            SettingsFile::NewerVersion => {
                card.push(format!("Settings: {who}file is from a newer TAU: ignored"))
            }
            SettingsFile::WrongSize(n) => {
                todo.push(format!(
                    "! {who}settings file is {n} bytes, not {SETTINGS_FILE_BYTES}: TAU will not start"
                ));
                todo.push(format!(
                    "  -> delete {rel} (computer or Pocket Sync's files); TAU makes a new one"
                ));
            }
        }
    }
    if r.junk > 0 {
        card.push(format!("Stubs: {} macOS junk files", r.junk));
    }
    if r.truncated {
        todo.push("! Scan stopped at its limit: counts are lower bounds".into());
    }
    for e in &r.errors {
        todo.push(format!("! Could not read: {e}"));
    }
    let mut o = String::new();
    if !card.is_empty() {
        o.push_str(&format!("{}\n", header("CARD")));
        for l in &card {
            o.push_str(&format!("  {l}\n"));
        }
    }
    if todo.is_empty() {
        o.push_str(&format!("{}\n  ♪ {}\n", header("✓ ALL GOOD"), praise()));
    } else {
        o.push_str(&format!("{}\n", header("TO DO")));
        for l in &todo {
            o.push_str(&format!("  {l}\n"));
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(files: Vec<(&str, SettingsFile)>) -> String {
        let r = Report {
            cores: vec![("TAU".into(), "0.7.5".into())],
            media_root_found: true,
            index_bytes: Some(1),
            settings_files: files.into_iter().map(|(c, s)| (c.to_string(), s)).collect(),
            ..Report::default()
        };
        render(&r)
    }

    #[test]
    fn praise_changes_and_fits_a_row() {
        let two = (praise(), praise());
        assert!(PRAISE.contains(&two.0) && PRAISE.contains(&two.1));
        for line in PRAISE.iter().copied().chain(omega().lines()) {
            assert!(line.chars().count() <= 50, "{line}");
        }
    }

    #[test]
    fn no_file_says_nothing_about_it() {
        assert!(!with(vec![]).contains("ettings"));
    }

    #[test]
    fn a_good_file_is_one_card_line() {
        let t = with(vec![("TAU", SettingsFile::Ok)]);
        assert!(t.contains("Settings: meter settings file ok"), "{t}");
        // A problem line starts with "! "; the closing line may well have an exclamation mark.
        assert!(!t.lines().any(|l| l.trim_start().starts_with('!')), "{t}");
    }

    #[test]
    fn a_wrong_size_says_tau_will_not_start_and_how_to_fix_it() {
        let t = with(vec![("TAU", SettingsFile::WrongSize(8191))]);
        assert!(
            t.contains("! settings file is 8191 bytes, not 8192: TAU will not start"),
            "{t}"
        );
        assert!(
            t.contains("-> delete Saves/tau/alfatreze.TAU/tau-meter-settings.bin"),
            "{t}"
        );
        assert!(t.contains("TO DO"), "{t}");
    }

    #[test]
    fn the_diagnostics_file_is_named_only_when_it_has_a_problem() {
        let ok = with(vec![
            ("TAU", SettingsFile::Ok),
            ("TAU Diagnostics", SettingsFile::Ok),
        ]);
        assert_eq!(ok.matches("Settings: ").count(), 1, "{ok}");
        let bad = with(vec![("TAU Diagnostics", SettingsFile::WrongSize(5))]);
        assert!(
            bad.contains("! TAU Diagnostics: settings file is 5 bytes"),
            "{bad}"
        );
        assert!(
            bad.contains("alfatreze.TAU Diagnostics/tau-meter-settings.bin"),
            "{bad}"
        );
    }

    #[test]
    fn a_newer_file_is_a_note_not_a_problem() {
        let t = with(vec![("TAU", SettingsFile::NewerVersion)]);
        assert!(
            t.contains("Settings: file is from a newer TAU: ignored"),
            "{t}"
        );
        assert!(t.contains("ALL GOOD"), "{t}");
    }

    fn cue_card(index: Option<crate::rebuild::IndexInfo>, sheets: u64) -> String {
        render(&Report {
            cores: vec![("TAU".into(), "0.8.0".into())],
            media_root_found: true,
            flac: 2,
            albums: 1,
            albums_with_cover: 1,
            index_bytes: Some(1),
            index_info: index,
            cue_files: sheets,
            ..Report::default()
        })
    }

    #[test]
    fn a_version_2_library_is_shown_with_its_cue_sheets() {
        let t = cue_card(
            Some(crate::rebuild::IndexInfo {
                version: 2,
                chapters: 24,
            }),
            3,
        );
        assert!(t.contains("Library: there (v2, 24 chapters)"), "{t}");
        assert!(t.contains("Cue: 3 sheets"), "{t}");
        assert!(!t.contains("Update is off"), "{t}");
        assert!(!t.contains("not in the library"), "{t}");
    }

    #[test]
    fn cue_sheets_with_a_version_1_library_say_they_play_as_single_tracks() {
        let t = cue_card(
            Some(crate::rebuild::IndexInfo {
                version: 1,
                chapters: 0,
            }),
            1,
        );
        assert!(t.contains("Cue: 1 sheet\n"), "{t}");
        assert!(t.contains("cue sheets are not in the library"), "{t}");
        assert!(t.contains("-> Update Library"), "{t}");
    }
}
