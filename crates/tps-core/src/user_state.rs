//! Favorites and statistics (`Saves/<platform>/<core>/tau-user.bin`, TAU 0.9) across a rebuild of the library.
//!
//! The player keeps them by track number, and a rebuild changes the numbers, so every tool that replaces the library
//! has to move them to the new numbers. For that it needs the old library, which is why it is copied to the backup
//! folder first. The file and the rule are Tau Alpha's (`USER_STATE_FILE_SPEC.md`, sections 9 and 11; reference
//! `tools/user_state.py`); the example files in `tests/golden/user_state` must come out byte for byte.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tau_core::{Index, TF_CUE, parse, track_path};

use crate::rebuild::{Error, INDEX_NAME};
use crate::scan::MEDIA_ROOT;
use crate::track_key::track_key;

pub const FILE_NAME: &str = "tau-user.bin";
/// The one size the Pocket accepts (`size_exact` in TAU's data.json).
pub const FILE_BYTES: usize = 2 * BANK;
const BANK: usize = 65536;
const HEADER: usize = 32;
const VERSION: u16 = 1;
const MAX_SECTIONS: usize = 16;
const TRACKS: usize = 16384;
const FAVS: ([u8; 4], usize) = (*b"FAVS", TRACKS / 8);
const STAT: ([u8; 4], usize) = (*b"STAT", 4 + 3 * TRACKS);
const SOVF: ([u8; 4], usize) = (*b"SOVF", 4096);
const PLST: [u8; 4] = *b"PLST";
const RECORD: usize = 10;
const USED: u8 = 0x80;
const FAV: u8 = 0x01;
const UNFAV: u8 = 0x02;
/// Records a move may leave for tracks that are not in the library; the other 109 stay free for the player.
const KEEP_ASIDE: usize = 300;
/// How many copies the backup folder keeps, of the user files and of old libraries.
const KEEP_BACKUPS: usize = 20;

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// The usual CRC-32 (zlib's).
fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |c, &b| {
        (0..8).fold(c ^ u32::from(b), |c, _| {
            (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    })
}

#[derive(Debug, Clone)]
struct Generation {
    bank: usize,
    seq: u32,
    build: u32,
    sections: Vec<([u8; 4], Vec<u8>)>,
}

impl Generation {
    /// A section of a fixed size; zeros when the file has none.
    fn fixed(&self, (id, len): ([u8; 4], usize)) -> Vec<u8> {
        self.sections
            .iter()
            .find(|(i, _)| *i == id)
            .map_or_else(|| vec![0; len], |(_, p)| p.clone())
    }
    /// How many playlists it has: their section starts with its version and that number.
    fn playlists(&self) -> usize {
        self.sections
            .iter()
            .find(|(id, p)| *id == PLST && p.first() == Some(&1))
            .and_then(|(_, p)| p.get(1))
            .map_or(0, |&n| n.into())
    }
}

/// What a file holds, before looking at any library.
enum Parsed {
    Ok(Generation),
    /// Never written by the player (all zeros).
    Empty,
    /// No complete generation in it, but not empty either.
    Damaged,
    Newer,
    WrongSize,
}

fn section_crc(id: &[u8; 4], payload: &[u8]) -> u32 {
    let mut b = id.to_vec();
    b.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    b.extend_from_slice(payload);
    crc32(&b)
}

/// `Err(true)` = written by a newer version, `Err(false)` = not a complete generation.
fn generation(data: &[u8], bank: usize) -> Result<Generation, bool> {
    let g = &data[bank * BANK..(bank + 1) * BANK];
    if &g[..4] != b"TUSR" {
        return Err(false);
    }
    let (version, count) = (u16_at(g, 4), usize::from(u16_at(g, 6)));
    if version > VERSION {
        return Err(true);
    }
    let used = u32_at(g, 16) as usize;
    if version != VERSION
        || count > MAX_SECTIONS
        || used > BANK - HEADER
        || g[20..28].iter().any(|&b| b != 0)
    {
        return Err(false);
    }
    let body = &g[HEADER..HEADER + used];
    let mut head = g[..28].to_vec();
    let mut sections: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    let mut pos = 0;
    for _ in 0..count {
        if pos + 12 > used {
            return Err(false);
        }
        let id = [body[pos], body[pos + 1], body[pos + 2], body[pos + 3]];
        let len = u32_at(body, pos + 4) as usize;
        let wrong_len = [FAVS, STAT, SOVF]
            .iter()
            .any(|(i, l)| *i == id && *l != len);
        if len > used - pos - 12 || wrong_len || sections.iter().any(|(i, _)| *i == id) {
            return Err(false);
        }
        let payload = &body[pos + 12..pos + 12 + len];
        let crc = u32_at(body, pos + 8);
        if section_crc(&id, payload) != crc {
            return Err(false);
        }
        head.extend_from_slice(&crc.to_le_bytes());
        sections.push((id, payload.to_vec()));
        pos += 12 + len.next_multiple_of(4);
    }
    if pos != used || crc32(&head) != u32_at(g, 28) {
        return Err(false);
    }
    Ok(Generation {
        bank,
        seq: u32_at(g, 8),
        build: u32_at(g, 12),
        sections,
    })
}

fn read(data: &[u8]) -> Parsed {
    if data.len() != FILE_BYTES {
        return Parsed::WrongSize;
    }
    match (generation(data, 0), generation(data, 1)) {
        (Err(true), _) | (_, Err(true)) => Parsed::Newer,
        (Ok(a), Ok(b)) => Parsed::Ok(if (b.seq.wrapping_sub(a.seq) as i32) > 0 {
            b
        } else {
            a
        }),
        (Ok(g), _) | (_, Ok(g)) => Parsed::Ok(g),
        _ if data.iter().all(|&b| b == 0) => Parsed::Empty,
        _ => Parsed::Damaged,
    }
}

/// One whole 64 KiB generation; `None` when the sections do not fit.
fn write_generation(seq: u32, build: u32, sections: &[([u8; 4], Vec<u8>)]) -> Option<Vec<u8>> {
    let (mut body, mut crcs) = (Vec::new(), Vec::new());
    for (id, payload) in sections {
        let crc = section_crc(id, payload).to_le_bytes();
        body.extend_from_slice(id);
        body.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        body.extend_from_slice(&crc);
        body.extend_from_slice(payload);
        body.resize(body.len().next_multiple_of(4), 0);
        crcs.extend_from_slice(&crc);
    }
    if sections.len() > MAX_SECTIONS || body.len() > BANK - HEADER {
        return None;
    }
    let mut out = b"TUSR".to_vec();
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(sections.len() as u16).to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&build.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&[0; 8]);
    let crc = crc32(&[out.as_slice(), crcs.as_slice()].concat());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend(body);
    out.resize(BANK, 0);
    Some(out)
}

/// The track keys of a library index, by track number.
pub struct Library {
    build: u32,
    keys: Vec<u64>,
    /// The one track with a key; `None` when two have it (then neither is chosen).
    by_key: HashMap<u64, Option<usize>>,
}

impl Library {
    /// `None` when `bytes` is not a library this plugin can read.
    pub fn read(bytes: &[u8]) -> Option<Library> {
        let ix = parse(bytes).ok()?;
        let keys = (0..ix.counts.tracks)
            .map(|id| Self::key(&ix, id))
            .collect::<Option<Vec<u64>>>()?;
        let mut by_key = HashMap::new();
        for (i, &k) in keys.iter().enumerate() {
            by_key.entry(k).and_modify(|e| *e = None).or_insert(Some(i));
        }
        Some(Library {
            build: ix.build_id,
            keys,
            by_key,
        })
    }

    fn key(ix: &Index, id: u16) -> Option<u64> {
        let path = track_path(ix, id).ok()?;
        let root = format!("/{MEDIA_ROOT}/");
        let rel = path.strip_prefix(root.as_str())?;
        let cue = if ix.track_flags(id) & TF_CUE != 0 {
            Some(ix.track_mark(id)?.0)
        } else {
            None
        };
        track_key(rel, cue)
    }

    fn track(&self, key: u64) -> Option<usize> {
        self.by_key.get(&key).copied().flatten()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Values {
    fav: bool,
    plays: u8,
    day: u16,
}

impl Values {
    fn any(&self) -> bool {
        self.fav || self.plays > 0
    }
}

/// The two tables that go by track number.
struct Tables {
    favs: Vec<u8>,
    stat: Vec<u8>,
}

impl Tables {
    fn get(&self, id: usize) -> Values {
        Values {
            fav: self.favs[id / 8] >> (id % 8) & 1 != 0,
            plays: self.stat[4 + 3 * id],
            day: u16_at(&self.stat, 5 + 3 * id),
        }
    }
    fn set(&mut self, id: usize, v: Values) {
        let bit = 1 << (id % 8);
        self.favs[id / 8] = self.favs[id / 8] & !bit | if v.fav { bit } else { 0 };
        self.stat[4 + 3 * id] = v.plays;
        self.stat[5 + 3 * id..7 + 3 * id].copy_from_slice(&v.day.to_le_bytes());
    }
}

/// A record the player wrote while the library was not the one the tables belong to.
struct Record {
    key: u64,
    plays: u8,
    flags: u8,
    day: u16,
}

fn records(sovf: &[u8]) -> Vec<Record> {
    let (all, _) = sovf.as_chunks::<RECORD>();
    all.iter()
        .filter(|r| r[7] & USED != 0)
        .map(|r| Record {
            key: u64::from_le_bytes([r[0], r[1], r[2], r[3], r[4], r[5], 0, 0]),
            plays: r[6],
            flags: r[7],
            day: u16_at(r, 8),
        })
        .collect()
}

/// What a move did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Moved {
    /// Favorites and played tracks in the library after it.
    pub favorites: usize,
    pub played: usize,
    /// Tracks that are not in the library any more: their values wait in the file for them to come back.
    pub aside: usize,
    /// The same, but without room for them in the file (they are in the backup).
    pub dropped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The library the file belongs to is not known any more.
    UnknownLibrary,
    /// Two tracks of the old library cannot be told apart, or the file names tracks it never had.
    Unclear,
    NoRoom,
}

/// Moves a file to the library `new`. `old` is the library with the file's build id. `Ok(None)`: nothing to do.
/// Returns the new file and the number of the half (generation) that changed.
fn rebase(
    data: &[u8],
    g: &Generation,
    old: Option<&Library>,
    new: &Library,
) -> Result<Option<(Vec<u8>, Moved)>, Refusal> {
    let recs = records(&g.fixed(SOVF));
    let same = g.build == new.build;
    if g.build == 0 || (same && !recs.iter().any(|r| new.track(r.key).is_some())) {
        return Ok(None);
    }
    let mut now = Tables {
        favs: g.fixed(FAVS),
        stat: g.fixed(STAT),
    };
    let mut aside: BTreeMap<u64, Values> = BTreeMap::new();
    if !same {
        let old = old
            .filter(|o| o.build == g.build)
            .ok_or(Refusal::UnknownLibrary)?;
        let mut next = Tables {
            favs: vec![0; FAVS.1],
            stat: vec![0; STAT.1],
        };
        next.stat[..4].copy_from_slice(&now.stat[..4]); // seconds listened, all tracks together
        for id in 0..TRACKS {
            let v = now.get(id);
            if !v.any() {
                continue;
            }
            let key = *old.keys.get(id).ok_or(Refusal::Unclear)?;
            if old.track(key).is_none() {
                return Err(Refusal::Unclear);
            }
            match new.track(key) {
                Some(t) => next.set(t, v),
                None => {
                    aside.insert(key, v);
                }
            }
        }
        now = next;
    }
    // The records are newer than the tables: the favorite mark wins, plays add up.
    for r in &recs {
        let target = new.track(r.key);
        let mut v = match target {
            Some(t) => now.get(t),
            None => aside.get(&r.key).copied().unwrap_or_default(),
        };
        if r.flags & (FAV | UNFAV) != 0 {
            v.fav = r.flags & FAV != 0;
        }
        v.plays = v.plays.saturating_add(r.plays);
        if r.day != 0 {
            v.day = r.day;
        }
        match target {
            Some(t) => now.set(t, v),
            None => {
                aside.insert(r.key, v);
            }
        }
    }
    let mut left: Vec<(u64, Values)> = aside.into_iter().filter(|(_, v)| v.any()).collect();
    left.sort_by_key(|&(k, v)| (!v.fav, u8::MAX - v.plays, k));
    let dropped = left.len().saturating_sub(KEEP_ASIDE);
    left.truncate(KEEP_ASIDE);
    let mut sovf = Vec::with_capacity(SOVF.1);
    for (key, v) in &left {
        sovf.extend_from_slice(&key.to_le_bytes()[..6]);
        sovf.extend_from_slice(&[v.plays, USED | if v.fav { FAV } else { 0 }]);
        sovf.extend_from_slice(&v.day.to_le_bytes());
    }
    sovf.resize(SOVF.1, 0);
    let (favorites, played) = counts(&now);
    let playlists = g
        .sections
        .iter()
        .find(|(i, _)| *i == PLST)
        .map_or_else(Vec::new, |(_, p)| p.clone());
    let mut sections = vec![
        (FAVS.0, now.favs),
        (STAT.0, now.stat),
        (SOVF.0, sovf),
        (PLST, playlists),
    ];
    let known = [FAVS.0, STAT.0, SOVF.0, PLST];
    sections.extend(
        g.sections
            .iter()
            .filter(|(i, _)| !known.contains(i))
            .cloned(),
    );
    let bank =
        write_generation(g.seq.wrapping_add(1), new.build, &sections).ok_or(Refusal::NoRoom)?;
    let at = (1 - g.bank) * BANK;
    let mut out = data.to_vec();
    out[at..at + BANK].copy_from_slice(&bank);
    Ok(Some((
        out,
        Moved {
            favorites,
            played,
            aside: left.len(),
            dropped,
        },
    )))
}

fn counts(t: &Tables) -> (usize, usize) {
    let fav = t.favs.iter().map(|b| b.count_ones() as usize).sum();
    (fav, (0..TRACKS).filter(|&i| t.get(i).plays > 0).count())
}

/// `rebase` on whole files, for the comparison with Tau Alpha's reference. `None`: refused or nothing to do.
pub fn rebase_file(data: &[u8], old_index: &[u8], new_index: &[u8]) -> Option<Vec<u8>> {
    let Parsed::Ok(g) = read(data) else {
        return None;
    };
    let (old, new) = (Library::read(old_index)?, Library::read(new_index)?);
    rebase(data, &g, Some(&old), &new)
        .ok()
        .flatten()
        .map(|r| r.0)
}

/// What Check and the plan say about one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// The player has not saved anything in it.
    Empty,
    /// Belongs to the library on the card.
    Current,
    /// Belongs to an older library this plugin still has: a rebuild moves it over.
    Waiting,
    /// Belongs to a library that is not known any more: it stays as it is.
    Unmatched,
    Newer,
    Damaged,
    WrongSize(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserFile {
    /// The core's folder without the author: "TAU", "TAU Diagnostics".
    pub core: String,
    /// Relative to the card root.
    pub rel: String,
    /// The core is on the card. A removed core's file stays; it is moved along but not talked about.
    pub installed: bool,
    pub state: State,
    pub favorites: usize,
    pub played: usize,
    /// Playlists made on the Pocket.
    pub playlists: usize,
}

impl UserFile {
    pub fn has_data(&self) -> bool {
        self.favorites + self.played + self.playlists > 0
    }
    /// "3 favorites, 7 tracks played, 1 playlist"
    pub fn contents(&self) -> String {
        what(self.favorites, self.played, self.playlists)
    }
}

/// Every `Saves/<platform>/<core>/tau-user.bin`: (core, path relative to the card).
fn find(card: &Path) -> Vec<(String, String)> {
    let folders = |p: &Path| -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(p)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    };
    let saves = card.join("Saves");
    let mut out = Vec::new();
    for platform in folders(&saves) {
        for core in folders(&saves.join(&platform)) {
            let rel = format!("Saves/{platform}/{core}/{FILE_NAME}");
            if fs::symlink_metadata(card.join(&rel)).is_ok_and(|m| m.is_file()) {
                let label = core.strip_prefix("alfatreze.").unwrap_or(&core).to_string();
                out.push((label, rel));
            }
        }
    }
    out
}

/// Whether the core a file belongs to is still on the card.
fn installed(card: &Path, rel: &str) -> bool {
    let core = rel.rsplit('/').nth(1).unwrap_or_default();
    card.join("Cores").join(core).is_dir()
}

fn kept_library(backups: &Path, build: u32) -> PathBuf {
    backups.join("libraries").join(format!("{build:08x}.tdb"))
}

/// The libraries that can be asked for by build id: the one on the card and the kept copies.
struct Libraries<'a> {
    backups: &'a Path,
    current: Option<Library>,
    kept: BTreeMap<u32, Option<Library>>,
}

impl<'a> Libraries<'a> {
    fn open(card: &Path, backups: &'a Path) -> Self {
        Libraries {
            backups,
            current: fs::read(card.join(MEDIA_ROOT).join(INDEX_NAME))
                .ok()
                .and_then(|b| Library::read(&b)),
            kept: BTreeMap::new(),
        }
    }
    fn load(&mut self, build: u32) {
        if self.current.as_ref().is_none_or(|c| c.build != build) {
            let path = kept_library(self.backups, build);
            self.kept.entry(build).or_insert_with(|| {
                fs::read(path)
                    .ok()
                    .and_then(|b| Library::read(&b))
                    .filter(|l| l.build == build)
            });
        }
    }
    fn get(&self, build: u32) -> Option<&Library> {
        self.current
            .as_ref()
            .filter(|c| c.build == build)
            .or_else(|| self.kept.get(&build)?.as_ref())
    }
}

/// Looks at every user file. Writes nothing. `backups` is the plugin's folder on the computer (old libraries).
pub fn inspect(card: &Path, backups: &Path) -> Vec<UserFile> {
    let mut libs = Libraries::open(card, backups);
    let mut out = Vec::new();
    for (core, rel) in find(card) {
        let path = card.join(&rel);
        let mut f = UserFile {
            installed: installed(card, &rel),
            core,
            rel,
            state: State::Empty,
            favorites: 0,
            played: 0,
            playlists: 0,
        };
        let size = fs::metadata(&path).map_or(0, |m| m.len());
        if size != FILE_BYTES as u64 {
            f.state = State::WrongSize(size);
            out.push(f);
            continue;
        }
        let Ok(data) = fs::read(&path) else {
            f.state = State::Damaged;
            out.push(f);
            continue;
        };
        f.state = match read(&data) {
            Parsed::Empty => State::Empty,
            Parsed::Damaged => State::Damaged,
            Parsed::Newer => State::Newer,
            Parsed::WrongSize => State::WrongSize(data.len() as u64),
            Parsed::Ok(g) => {
                (f.favorites, f.played) = counts(&Tables {
                    favs: g.fixed(FAVS),
                    stat: g.fixed(STAT),
                });
                f.playlists = g.playlists();
                libs.load(g.build);
                match &libs.current {
                    None => State::Current,
                    Some(now) => match rebase(&data, &g, libs.get(g.build), now) {
                        Ok(None) => State::Current,
                        Ok(Some(_)) => State::Waiting,
                        Err(_) => State::Unmatched,
                    },
                }
            }
        };
        out.push(f);
    }
    out
}

/// Before anything on the card changes: copies the user files and the library they belong to into `backups`. Without
/// the old library the favorites could never be matched again, so a copy that fails stops the rebuild.
pub fn back_up(card: &Path, backups: &Path) -> Result<(), Error> {
    let fail = |e: std::io::Error| {
        Error::Failed(format!(
            "Could not back up your favorites ({e}). Nothing was written."
        ))
    };
    let mut files = Vec::new();
    for (_, rel) in find(card) {
        let data = fs::read(card.join(&rel)).map_err(fail)?;
        if let Parsed::Ok(g) = read(&data) {
            files.push((rel, data, g.build));
        }
    }
    if files.is_empty() {
        return Ok(());
    }
    if let Ok(index) = fs::read(card.join(MEDIA_ROOT).join(INDEX_NAME))
        && let Some(lib) = Library::read(&index)
        && files.iter().any(|f| f.2 == lib.build)
    {
        write_checked(&kept_library(backups, lib.build), &index).map_err(fail)?;
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let sets = backups.join("user-data");
    let set = (0..)
        .map(|n| sets.join(format!("{secs:012}-{n:02}")))
        .find(|p| !p.exists())
        .unwrap_or_else(|| sets.join("last"));
    for (rel, data, _) in &files {
        write_checked(&set.join(rel), data).map_err(fail)?;
    }
    prune(&sets);
    prune(&backups.join("libraries"));
    Ok(())
}

fn write_checked(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, data)?;
    if fs::read(path)? != data {
        return Err(std::io::Error::other("the copy did not read back the same"));
    }
    Ok(())
}

/// Keeps the newest copies in one of the plugin's own backup folders. A problem here is not worth stopping for.
fn prune(dir: &Path) {
    let mut all: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| {
            let when = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(UNIX_EPOCH);
            (when, e.file_name(), e.path())
        })
        .collect();
    all.sort();
    let extra = all.len().saturating_sub(KEEP_BACKUPS);
    for (_, _, path) in all.into_iter().take(extra) {
        let _ = if path.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
    }
}

/// How one file fared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Synced {
    pub core: String,
    /// Playlists made on the Pocket; they are in the file as before.
    pub playlists: usize,
    /// `Err`: left as it was, with the reason.
    pub result: Result<Moved, String>,
}

/// Moves every file that belongs to an older library to the one on the card now. A file that cannot be moved stays as
/// it was. Files with nothing to move are not listed.
pub fn sync(card: &Path, backups: &Path) -> Vec<Synced> {
    let mut libs = Libraries::open(card, backups);
    let mut out = Vec::new();
    for (core, rel) in find(card) {
        let path = card.join(&rel);
        // the file of a core that was removed is moved too, but there is nobody to tell
        let quiet = !installed(card, &rel);
        let Ok(data) = fs::read(&path) else {
            if !quiet {
                out.push(Synced {
                    core,
                    playlists: 0,
                    result: Err("the file could not be read".into()),
                });
            }
            continue;
        };
        let Parsed::Ok(g) = read(&data) else { continue };
        libs.load(g.build);
        let Some(now) = &libs.current else { continue };
        let result = match rebase(&data, &g, libs.get(g.build), now) {
            Ok(None) => continue,
            Ok(Some((new, moved))) => put(&path, &new, 1 - g.bank)
                .map(|()| moved)
                .map_err(|e| format!("could not write: {e}")),
            Err(Refusal::UnknownLibrary) => Err("their old library is not known".into()),
            Err(Refusal::Unclear) => Err("they do not fit their old library".into()),
            Err(Refusal::NoRoom) => Err("the file is full".into()),
        };
        if !quiet {
            out.push(Synced {
                core,
                playlists: g.playlists(),
                result,
            });
        }
    }
    out
}

/// Writes one half of the file, its first word last: until then the player still finds the other half, untouched.
fn put(path: &Path, new: &[u8], bank: usize) -> std::io::Result<()> {
    let at = bank * BANK;
    let mut f = fs::OpenOptions::new().read(true).write(true).open(path)?;
    f.seek(SeekFrom::Start(at as u64))?;
    f.write_all(&[0; 4])?;
    f.sync_all()?;
    f.write_all(&new[at + 4..at + BANK])?;
    f.sync_all()?;
    f.seek(SeekFrom::Start(at as u64))?;
    f.write_all(&new[at..at + 4])?;
    f.sync_all()?;
    drop(f);
    if fs::read(path)? != new {
        let mut f = fs::OpenOptions::new().write(true).open(path)?;
        f.seek(SeekFrom::Start(at as u64))?;
        f.write_all(&[0; 4])?;
        return Err(std::io::Error::other("it did not read back the same"));
    }
    Ok(())
}

fn what(favorites: usize, played: usize, playlists: usize) -> String {
    use crate::report::plural;
    let mut o = format!(
        "{}, {} played",
        plural(favorites as u64, "favorite", "favorites"),
        plural(played as u64, "track", "tracks")
    );
    if playlists > 0 {
        o.push_str(", ");
        o.push_str(&plural(playlists as u64, "playlist", "playlists"));
    }
    o
}

/// What a rebuild will do with the files. `replaced`: the library itself will change.
pub fn plan_lines(files: &[UserFile], replaced: bool) -> Vec<String> {
    files
        .iter()
        .filter(|f| f.installed)
        .filter_map(|f| match f.state {
            State::Waiting | State::Current
                if f.state == State::Waiting || (replaced && f.has_data()) =>
            {
                Some(format!("Kept in {}: {}", f.core, f.contents()))
            }
            State::Unmatched => Some(format!(
                "! {}: favorites stay as they are, their old library is not known",
                f.core
            )),
            _ => None,
        })
        .collect()
}

pub fn done_lines(all: &[Synced]) -> Vec<String> {
    use crate::report::plural;
    let mut o = Vec::new();
    for s in all {
        match &s.result {
            Ok(m) => {
                if m.favorites + m.played + m.aside + s.playlists > 0 {
                    o.push(format!(
                        "Kept in {}: {}",
                        s.core,
                        what(m.favorites, m.played, s.playlists)
                    ));
                }
                if m.aside > 0 {
                    o.push(format!(
                        "  {} not on the card now: kept for when they come back",
                        plural(m.aside as u64, "track", "tracks")
                    ));
                }
                if m.dropped > 0 {
                    o.push(format!(
                        "! {}: no room to keep {} more that are gone; the backup has them",
                        s.core, m.dropped
                    ));
                }
            }
            Err(why) => o.push(format!("! {}: favorites not carried over: {why}", s.core)),
        }
    }
    o
}

#[cfg(test)]
mod tests;
