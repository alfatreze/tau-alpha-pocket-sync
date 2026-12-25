//! Rebuild the TAU library (`tau-library.tdb` and the name sidecar) from the music already on the card.
//!
//! The index and the name sidecar are made by Tau Omega's `tau-core` (one builder, shared; Omega message 016, D-023).
//! This module only decides which files go in, and writes safely: the new index goes to a temp file, is read back and
//! parsed, then swapped in with the old one kept until the new one is in place. Nothing is renamed or deleted among
//! the user's music: a file the Pocket cannot open (a name outside code page 437, or a path over 200 bytes) is left
//! out and listed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use tau_core::compat::{CardIndexCapability, blockers_text, card_index_capability};
use tau_core::name_sidecar::{BIN_NAME, JSON_NAME};
use tau_core::{
    ascii_text, card_name, name_sidecar, parse, root_prefix, scan_dir_plain,
    scan_dir_with_progress, verify,
};

use crate::scan::MEDIA_ROOT;

pub const INDEX_NAME: &str = "tau-library.tdb";
const TEMP_NAME: &str = ".tau-library.tdb.tmp";
const PREVIOUS_NAME: &str = ".tau-library.tdb.prev";

/// What the library on the card says about itself, read from its header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexInfo {
    pub version: u16,
    /// Chapters in the marks section of a version 2 index (0 when there is none).
    pub chapters: u32,
}

impl IndexInfo {
    /// A version 2 index holds cue tracks or chapters.
    pub fn has_cue_data(&self) -> bool {
        self.version >= 2
    }
}

const TDB_MAGIC: u32 = 0x4249_4C54; // "TLIB", little-endian

/// Reads the version (and the chapter count of a version 2 index) from `tau-library.tdb`; `None` when there is no
/// readable library there.
pub fn index_info(root: &Path) -> Option<IndexInfo> {
    let b = fs::read(root.join(INDEX_NAME)).ok()?;
    let u16_at = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]));
    let u32_at = |o: usize| {
        b.get(o..o + 4)
            .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
    };
    if u32_at(0)? != TDB_MAGIC {
        return None;
    }
    let version = u16_at(4)?;
    let mut chapters = 0;
    if version >= 2 {
        let ext = u32_at(120)? as usize;
        if ext != 0 && b.get(ext..ext + 4) == Some(b"TMRK") {
            chapters = u32_at(ext + 12).unwrap_or(0);
        }
    }
    Some(IndexInfo { version, chapters })
}

/// The refusal shown when a rebuild would replace a library with cue or chapter data by a plain one: a Tau core on the
/// card reads index version 1 only, so the index this plugin (like Tau Omega) writes for the card is a plain one.
pub fn cue_blocked(blockers: &str) -> String {
    format!(
        "This library has cue or chapter data, but {blockers} read the older index only, so an update would remove it. \
Nothing was written. Update those cores, or use Tau Omega's \"write the cue index anyway\" test option."
    )
}

/// What a rebuild would do, read-only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub tracks: usize,
    /// The music files behind the tracks, except those a cue sheet divides.
    pub files: Vec<String>,
    pub albums: usize,
    pub playlists: usize,
    /// Files the Pocket cannot open (a character outside code page 437): left out.
    pub unreachable: Vec<String>,
    /// Files whose path is over the 200-byte budget: left out.
    pub too_long: Vec<String>,
    /// Tracks with no title or artist tag (the file name is used).
    pub missing_tags: usize,
    /// Warnings from the tag reader, as text (capped).
    pub notes: Vec<String>,
    /// The library on the card now: tracks in it, or `None` when there is none or it does not parse.
    pub current_tracks: Option<u16>,
    /// The library on the card is exactly what a rebuild would write now (index and name sidecar), so nothing needs
    /// writing for the library itself.
    pub up_to_date: bool,
    /// The library on the card is version 2 (cue tracks or chapters).
    pub cue_index: Option<IndexInfo>,
    /// A rebuild writes a version 2 index (cue sheets and chapters listed): every Tau core on the card reads it, or none can be told.
    pub writes_v2: bool,
    /// Tau cores on the card that read the older index only (text, e.g. "alfatreze.TAU 0.7.5"); then the rebuilt index is a plain one.
    pub v1_cores: String,
}

impl Plan {
    /// A rebuild would replace a library that has cue or chapter data by a plain one (a core on the card reads the older index only), so it is refused.
    pub fn blocked(&self) -> bool {
        self.cue_index.is_some_and(|i| i.has_cue_data()) && !self.writes_v2
    }
}

/// What a rebuild did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub tracks: usize,
    pub albums: usize,
    pub playlists: usize,
    pub index_bytes: usize,
    pub name_records: usize,
    pub name_removed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// `Assets/tau/common` is not on the card.
    NoMediaRoot,
    /// Something went wrong (text for the user). The old library is untouched unless the text says otherwise.
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoMediaRoot => write!(f, "There is no {MEDIA_ROOT} folder on the card."),
            Error::Failed(m) => write!(f, "{m}"),
        }
    }
}

fn fail(e: impl std::fmt::Display) -> Error {
    Error::Failed(e.to_string())
}

fn media_root(card: &Path) -> Result<PathBuf, Error> {
    let root = card.join(MEDIA_ROOT);
    if root.is_dir() {
        Ok(root)
    } else {
        Err(Error::NoMediaRoot)
    }
}

/// The tracks that go into the index, with the files left out.
struct Selection {
    scan: tau_core::Scan,
    cap: CardIndexCapability,
    entries: Vec<tau_core::Entry>,
    playlists: Vec<tau_core::Playlist>,
    prefix: String,
    unreachable: Vec<String>,
    too_long: Vec<String>,
}

fn select(root: &Path, progress: &mut dyn FnMut(usize, usize)) -> Result<Selection, Error> {
    let prefix = root_prefix(root).map_err(fail)?;
    let cap = card_index_capability(root);
    let scan = if cap.writes_v2() {
        let mut each = |p: tau_core::Progress| {
            progress(p.done as usize, p.total as usize);
            true
        };
        scan_dir_with_progress(root, true, &mut Some(&mut each))
    } else {
        scan_dir_plain(root, true)
    }
    .map_err(fail)?;
    let (mut entries, mut unreachable, mut too_long) = (Vec::new(), Vec::new(), Vec::new());
    for e in &scan.entries {
        if !card_name::reachable(&e.rel) {
            unreachable.push(e.rel.clone());
        } else if prefix.len() + e.rel.len() > card_name::MAX_PATH {
            too_long.push(e.rel.clone());
        } else {
            entries.push(e.clone());
        }
    }
    let position: BTreeMap<&str, usize> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.rel.as_str(), i))
        .collect();
    let playlists = scan
        .playlists
        .iter()
        .zip(playlist_names(&scan.playlists))
        .map(|(p, name)| {
            let mut p = p.clone();
            p.name = name;
            p.rel_ids = p
                .rel_ids
                .iter()
                .filter_map(|&i| position.get(scan.entries.get(i)?.rel.as_str()).copied())
                .collect();
            p
        })
        .collect();
    Ok(Selection {
        scan,
        cap,
        entries,
        playlists,
        prefix,
        unreachable,
        too_long,
    })
}

/// The names of the playlists: up to 63 characters, as titles have. `tau-core` 0.6.8 keeps 31, which cuts long names;
/// its rule is repeated here with Tau Alpha's limits (`tau_library.py`), so a later `tau-core` gives the same names.
fn playlist_names(playlists: &[tau_core::Playlist]) -> Vec<String> {
    let mut used = BTreeSet::new();
    playlists
        .iter()
        .map(|p| {
            let (dir, file) = p.file.rsplit_once('/').unwrap_or(("", &p.file));
            let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
            let mut base = ascii_text(stem, 63);
            if base.is_empty() || base.eq_ignore_ascii_case("playlist") {
                base = ascii_text(dir.rsplit('/').next().unwrap_or(""), 63);
            }
            if base.is_empty() {
                base = "Playlist".into();
            }
            let mut name = base.clone();
            let mut n = 2;
            while !used.insert(name.to_lowercase()) {
                name = format!("{} {n}", base.chars().take(60).collect::<String>());
                n += 1;
            }
            name
        })
        .collect()
}

fn current_tracks(root: &Path) -> Option<u16> {
    let bytes = fs::read(root.join(INDEX_NAME)).ok()?;
    parse(&bytes).ok().map(|ix| ix.counts.tracks)
}

/// Whether the index on the card is byte for byte what a rebuild would write, and the name sidecar is there exactly when
/// it is needed. Any problem building it counts as "not current" (the run then reports the problem).
fn is_current(root: &Path, s: &Selection) -> bool {
    if s.entries.is_empty() {
        return false;
    }
    let Ok((index, names)) =
        tau_core::build_index_with_names(&s.entries, &s.playlists, &s.prefix, &mut Vec::new())
    else {
        return false;
    };
    if fs::read(root.join(INDEX_NAME)).ok().as_deref() != Some(index.as_slice()) {
        return false;
    }
    let Ok(ix) = parse(&index) else { return false };
    let counts = (
        usize::from(ix.counts.tracks),
        usize::from(ix.counts.albums),
        usize::from(ix.counts.artists),
    );
    let Ok(side) = name_sidecar::build_sidecar(ix.build_id, &names, &BTreeMap::new(), counts)
    else {
        return false;
    };
    // Current unless a sidecar is needed and missing (one that is there stays: it may hold originals of renamed files).
    root.join(JSON_NAME).is_file() || side.is_empty()
}

/// Reads the tags and says what a rebuild would do. Writes nothing.
/// The Tau cores that read the older index only, in words ("alfatreze.TAU 0.7.5"); empty when none.
fn v1_cores_text(cap: &CardIndexCapability) -> String {
    match cap {
        CardIndexCapability::V1Only { blockers } | CardIndexCapability::Forced { blockers } => {
            blockers_text(blockers)
        }
        CardIndexCapability::V2 => String::new(),
    }
}

pub fn plan(card: &Path) -> Result<Plan, Error> {
    Ok(read(card, &mut |_, _| {})?.plan())
}

/// The music on the card, read once: for a plan, and for writing the library it describes.
pub struct Music {
    root: PathBuf,
    selection: Selection,
}

/// Reads every track (this is what takes the time). `progress(done, total)` is called after each one.
pub fn read(card: &Path, progress: &mut dyn FnMut(usize, usize)) -> Result<Music, Error> {
    let root = media_root(card)?;
    let selection = select(&root, progress)?;
    Ok(Music { root, selection })
}

impl Music {
    /// What a rebuild would do. Writes nothing.
    pub fn plan(&self) -> Plan {
        plan_of(&self.root, &self.selection)
    }

    /// Writes the library, see `run`. Only right after reading: what changed since is not in it.
    pub fn write(self) -> Result<Done, Error> {
        write(&self.root, &self.selection)
    }
}

fn plan_of(root: &Path, s: &Selection) -> Plan {
    let albums: BTreeSet<&str> = s.entries.iter().map(|e| e.dir.as_str()).collect();
    let missing_tags = s
        .entries
        .iter()
        .filter(|e| {
            !(e.tags.contains_key("TIT2")
                && (e.tags.contains_key("TPE1") || e.tags.contains_key("TPE2")))
        })
        .count();
    let up_to_date = is_current(root, s);
    Plan {
        up_to_date,
        tracks: s.entries.len(),
        files: s
            .entries
            .iter()
            .filter(|e| e.marks.is_none())
            .map(|e| e.rel.clone())
            .collect(),
        albums: albums.len(),
        playlists: s.playlists.len(),
        unreachable: s.unreachable.clone(),
        too_long: s.too_long.clone(),
        missing_tags,
        notes: s
            .scan
            .warnings
            .iter()
            .take(20)
            .map(|w| w.message.clone())
            .collect(),
        current_tracks: current_tracks(root),
        cue_index: index_info(root).filter(IndexInfo::has_cue_data),
        writes_v2: s.cap.writes_v2(),
        v1_cores: v1_cores_text(&s.cap),
    }
}

/// Writes the new `tau-library.tdb` and the name sidecar. The old library is kept until the new one is read back,
/// parsed and swapped in; a failure before the swap leaves it as it was.
pub fn run(card: &Path) -> Result<Done, Error> {
    read(card, &mut |_, _| {})?.write()
}

fn write(root: &Path, s: &Selection) -> Result<Done, Error> {
    if index_info(root).is_some_and(|i| i.has_cue_data()) && !s.cap.writes_v2() {
        return Err(Error::Failed(cue_blocked(&v1_cores_text(&s.cap))));
    }
    if s.entries.is_empty() {
        return Err(Error::Failed(
            "No playable track (MP3 or FLAC) was found, so nothing was written.".into(),
        ));
    }
    let (index, names) =
        tau_core::build_index_with_names(&s.entries, &s.playlists, &s.prefix, &mut Vec::new())
            .map_err(fail)?;
    let parsed = parse(&index).map_err(fail)?;
    let missing = verify(&index, Some(root)).map_err(fail)?;
    if !missing.is_empty() {
        return Err(Error::Failed(format!(
            "The new library does not match the files ({} missing); nothing was written.",
            missing.len()
        )));
    }
    swap_in(root, &index)?;
    let outcome = name_sidecar::write_sidecar(root, &index, &names, &BTreeMap::new());
    let (name_records, name_removed) = match outcome {
        Ok(o) => (o.records, o.removed),
        Err(e) => {
            return Err(Error::Failed(format!(
                "The library was written, but the name sidecar was not ({}). The Pocket shows the index text.",
                e.message
            )));
        }
    };
    Ok(Done {
        tracks: usize::from(parsed.counts.tracks),
        albums: usize::from(parsed.counts.albums),
        playlists: s.playlists.len(),
        index_bytes: index.len(),
        name_records,
        name_removed,
    })
}

/// Temp file, read back, then swap: the old index is renamed to a `.prev` file first (an exFAT card cannot rename over
/// an existing file), the new one is renamed in, and the `.prev` is removed. If the second rename fails, the old
/// index is put back.
fn swap_in(root: &Path, index: &[u8]) -> Result<(), Error> {
    let (temp, live, prev) = (
        root.join(TEMP_NAME),
        root.join(INDEX_NAME),
        root.join(PREVIOUS_NAME),
    );
    fs::write(&temp, index).map_err(fail)?;
    if fs::read(&temp).map_err(fail)? != index {
        let _ = fs::remove_file(&temp);
        return Err(Error::Failed(
            "The new library did not read back the same; the old one is untouched.".into(),
        ));
    }
    let _ = fs::remove_file(&prev);
    let had_old = live.exists();
    if had_old {
        fs::rename(&live, &prev).map_err(fail)?;
    }
    if let Err(e) = fs::rename(&temp, &live) {
        if had_old {
            let _ = fs::rename(&prev, &live);
        }
        let _ = fs::remove_file(&temp);
        return Err(Error::Failed(format!(
            "Could not put the new library in place ({e}); the old one was put back."
        )));
    }
    let _ = fs::remove_file(&prev);
    Ok(())
}

/// The generated files a rebuild owns (for tests and the report).
pub const GENERATED: [&str; 3] = [INDEX_NAME, JSON_NAME, BIN_NAME];

/// The plan as short lines (the caller adds the heading). `skip_names` leaves out the "can't open" line, for when the
/// caller offers to rename those files instead.
pub fn plan_lines(p: &Plan, skip_names: bool) -> Vec<String> {
    use crate::report::plural;
    let mut o = Vec::new();
    if p.blocked() {
        o.push(format!(
            "! Library has cue data (index v2), but {} read the older index: the update is off",
            p.v1_cores
        ));
        return o;
    }
    if p.up_to_date {
        o.push("Library: up to date".into());
    } else {
        let now = match p.current_tracks {
            Some(n) => plural(u64::from(n), "track", "tracks"),
            None => "none".into(),
        };
        o.push(format!(
            "Library: {now} -> {}, {}",
            plural(p.tracks as u64, "track", "tracks"),
            plural(p.albums as u64, "album", "albums")
        ));
    }
    if p.writes_v2 && !p.up_to_date {
        o.push("Index: version 2 (cue sheets and chapters listed)".into());
    } else if !p.v1_cores.is_empty() && !p.up_to_date {
        o.push(format!(
            "Index: plain: {} read the older index only (cue sheets stay plain files)",
            p.v1_cores
        ));
    }
    if !skip_names && !p.unreachable.is_empty() {
        o.push(format!(
            "! {} left out: name the Pocket can't open",
            plural(p.unreachable.len() as u64, "file", "files")
        ));
    }
    if !p.too_long.is_empty() {
        o.push(format!(
            "! {} left out: path over 200 bytes",
            plural(p.too_long.len() as u64, "file", "files")
        ));
    }
    o
}

/// What was written, as short lines.
pub fn done_lines(d: &Done) -> Vec<String> {
    use crate::report::plural;
    let mut o = vec![format!(
        "Library: {}, {}",
        plural(d.tracks as u64, "track", "tracks"),
        plural(d.albums as u64, "album", "albums")
    )];
    if d.name_records > 0 {
        o.push(format!(
            "Names: {} kept",
            plural(d.name_records as u64, "original", "originals")
        ));
    }
    o
}

#[cfg(test)]
mod tests;
