//! The words of the songs: `tau-lyrics.bin` (Tau Alpha's `LYRICS_FILE.md`, version 1), one file next to the library.
//!
//! Lyrics come from the music folder only: `<name>.lrc`, then `<name>.txt`, next to a track, then the track's own tag
//! (MP3 `USLT`, FLAC `LYRICS` / `UNSYNCEDLYRICS`). The bytes are the same as those of the reference writer
//! (`tools/tau_lyrics.py`), which the golden test holds.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use tau_core::{TF_CUE, parse as parse_index, track_path};
use unicode_normalization::{UnicodeNormalization, char::canonical_combining_class};

use crate::rebuild::INDEX_NAME;
use crate::report::plural;
use crate::scan::{LYRICS_FILE, MEDIA_ROOT};

const MAX_WORDS: usize = 16384;
const MAX_LINES: usize = 400;
const MAX_LINE: usize = 120;
const MAX_ENTRIES: usize = 16384;
/// How much of a text file is read.
const MAX_TEXT: u64 = 1 << 17;
/// The largest lyrics tag that is read.
const MAX_TAG: usize = 1 << 20;
const TIMED: u16 = 1;

/// One line of a song and when it starts, in milliseconds (0 when the words are not timed).
type Line = (u32, String);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The file as it should be; empty when no track has words.
    pub file: Vec<u8>,
    pub timed: usize,
    pub plain: usize,
    /// Tracks whose words the player's font cannot show (Japanese, Cyrillic, ...).
    pub unshowable: Vec<String>,
}

impl Found {
    pub fn tracks(&self) -> usize {
        self.timed + self.plain
    }
}

/// What a rebuild would do about the lyrics.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub tracks: usize,
    pub timed: usize,
    pub unshowable: usize,
    /// The file on the card is not what would be written.
    pub to_write: bool,
}

/// What a rebuild did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Done {
    /// Tracks with words, when the file was written.
    pub written: Option<usize>,
    pub failed: Option<String>,
}

/// Whether a core on the card can show lyrics: TAU 0.9, known by its slot for `tau-user.bin` (a test build's version
/// number does not say it).
fn wanted(card: &Path) -> bool {
    fs::read_dir(card.join("Cores"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|e| fs::read_to_string(e.path().join("data.json")).ok())
        .any(|d| d.contains(crate::user_state::FILE_NAME))
}

/// Looks for lyrics of `tracks` (paths under the music folder, whole files) and compares with the file on the card.
/// Writes nothing.
pub fn plan(card: &Path, tracks: &[String]) -> Plan {
    if !wanted(card) {
        return Plan::default();
    }
    let root = card.join(MEDIA_ROOT);
    let f = find(&root, tracks);
    Plan {
        tracks: f.tracks(),
        timed: f.timed,
        unshowable: f.unshowable.len(),
        to_write: differs(&root, &f),
    }
}

/// A card with no lyrics to find keeps the file it has: it may come from another tool.
fn differs(root: &Path, f: &Found) -> bool {
    f.tracks() > 0 && fs::read(root.join(LYRICS_FILE)).ok().as_deref() != Some(&f.file[..])
}

/// Writes the file for the library on the card when it is not current. A failure here never undoes the library.
pub fn run(card: &Path) -> Done {
    if !wanted(card) {
        return Done::default();
    }
    let root = card.join(MEDIA_ROOT);
    let Some(tracks) = indexed(&root) else {
        return Done {
            written: None,
            failed: Some("the library cannot be read".into()),
        };
    };
    let f = find(&root, &tracks);
    if !differs(&root, &f) {
        return Done::default();
    }
    match put(&root, &f.file) {
        Ok(()) => Done {
            written: Some(f.tracks()),
            failed: None,
        },
        Err(e) => Done {
            written: None,
            failed: Some(e.to_string()),
        },
    }
}

/// The new file goes next to the old one, is read back, and only then takes its place.
fn put(root: &Path, data: &[u8]) -> std::io::Result<()> {
    let (temp, live) = (root.join(".tau-lyrics.bin.tmp"), root.join(LYRICS_FILE));
    let written = fs::write(&temp, data).and_then(|()| {
        if fs::read(&temp)? == data {
            Ok(())
        } else {
            Err(std::io::Error::other("it did not read back the same"))
        }
    });
    if let Err(e) = written {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }
    // An exFAT card cannot rename over a file. The file can be made again at any time, so no copy is kept.
    if live.exists() {
        fs::remove_file(&live)?;
    }
    fs::rename(&temp, &live)
}

/// The whole files of the library on the card (cue tracks get no words).
fn indexed(root: &Path) -> Option<Vec<String>> {
    let ix = parse_index(fs::read(root.join(INDEX_NAME)).ok()?).ok()?;
    let prefix = format!("/{MEDIA_ROOT}/");
    (0..ix.counts.tracks)
        .filter(|&id| ix.track_flags(id) & TF_CUE == 0)
        .map(|id| {
            let path = track_path(&ix, id).ok()?;
            Some(path.strip_prefix(prefix.as_str())?.to_string())
        })
        .collect()
}

/// Builds the file for `tracks`.
pub fn find(root: &Path, tracks: &[String]) -> Found {
    let mut out = Found::default();
    let mut entries: BTreeMap<u64, (u16, Vec<u8>)> = BTreeMap::new();
    // How many tracks have a key: with two, the player could not tell which one is meant.
    let mut seen: BTreeMap<u64, usize> = BTreeMap::new();
    for rel in tracks {
        let Some(key) = crate::track_key::track_key(rel, None) else {
            continue;
        };
        *seen.entry(key).or_default() += 1;
        let text = text_of(&root.join(rel));
        if text.trim().is_empty() {
            continue;
        }
        let (timed, lines) = parse(&text);
        match words(&lines) {
            Some(w) => {
                entries.insert(key, (if timed { TIMED } else { 0 }, w));
            }
            None => out.unshowable.push(rel.clone()),
        }
    }
    let kept: Vec<(u64, u16, Vec<u8>)> = entries
        .into_iter()
        .filter(|(k, _)| seen.get(k) == Some(&1))
        .map(|(k, (flags, w))| (k, flags, w))
        .take(MAX_ENTRIES)
        .collect();
    out.timed = kept.iter().filter(|(_, f, _)| f & TIMED != 0).count();
    out.plain = kept.len() - out.timed;
    if !kept.is_empty() {
        out.file = pack(&kept);
    }
    out
}

/// `entries` are sorted by key.
fn pack(entries: &[(u64, u16, Vec<u8>)]) -> Vec<u8> {
    let start = 16 + 16 * entries.len();
    let size = start + entries.iter().map(|(_, _, w)| w.len()).sum::<usize>();
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"TLYR\x01\0\0\0");
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    let mut at = start;
    for (key, flags, w) in entries {
        out.extend_from_slice(&crate::track_key::to_stored(*key));
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&(at as u32).to_le_bytes());
        out.extend_from_slice(&(w.len() as u32).to_le_bytes());
        at += w.len();
    }
    for (_, _, w) in entries {
        out.extend_from_slice(w);
    }
    out
}

/// Text for the player's Latin-1 font: its bytes, and how many characters could not be shown.
fn fold(s: &str) -> (Vec<u8>, usize) {
    let (mut out, mut lost) = (Vec::new(), 0);
    for ch in s.nfc() {
        let simple = match ch {
            ' '..='~' | '\u{a0}'..='\u{ff}' => {
                out.push(ch as u8);
                continue;
            }
            '\t' | '\u{2009}' | '\u{202f}' | '\u{3000}' => " ",
            '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{2032}' => "'",
            '\u{201c}' | '\u{201d}' | '\u{201e}' => "\"",
            '\u{2013}' | '\u{2014}' | '\u{2212}' | '\u{2022}' => "-",
            '\u{2026}' => "...",
            '\u{152}' => "OE",
            '\u{153}' => "oe",
            '\u{200b}' | '\u{feff}' => "",
            c if c.is_control() || canonical_combining_class(c) != 0 => "",
            c => {
                let base: String = std::iter::once(c)
                    .nfkd()
                    .filter(|&x| canonical_combining_class(x) == 0)
                    .collect();
                if !base.is_empty() && base.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
                    out.extend_from_slice(base.as_bytes());
                } else {
                    out.push(b'?');
                    lost += 1;
                }
                continue;
            }
        };
        out.extend_from_slice(simple.as_bytes());
    }
    (out, lost)
}

/// The lines as they are stored, or `None` when there is nothing to show: no text, or mostly letters the font lacks.
fn words(lines: &[Line]) -> Option<Vec<u8>> {
    let (mut out, mut lost, mut total, mut n) = (Vec::new(), 0, 0, 0);
    for (ms, s) in lines {
        let (folded, missing) = fold(s);
        lost += missing;
        total += folded.len();
        let mut rest = &folded[..];
        loop {
            let mut len = rest.len();
            if len > MAX_LINE {
                len = (1..=MAX_LINE)
                    .rev()
                    .find(|&i| rest[i] == b' ')
                    .unwrap_or(MAX_LINE);
            }
            if n >= MAX_LINES || out.len() + 5 + len > MAX_WORDS {
                break;
            }
            out.extend_from_slice(&ms.to_le_bytes());
            out.push(len as u8);
            out.extend_from_slice(&rest[..len]);
            n += 1;
            rest = &rest[len..];
            while let [b' ', tail @ ..] = rest {
                rest = tail;
            }
            if rest.is_empty() {
                break;
            }
        }
    }
    (total > 0 && lost * 10 <= total * 3).then_some(out)
}

/// `1` to `max` digits at the start of `s`, and what follows them.
fn digits(s: &str, max: usize) -> Option<(&str, &str)> {
    let n = s.bytes().take(max).take_while(u8::is_ascii_digit).count();
    (n > 0).then(|| s.split_at(n))
}

/// A time stamp between `open` and `close` at the start of `s`: its milliseconds and what follows it.
fn stamp(s: &str, open: char, close: char) -> Option<(i64, &str)> {
    let (min, s) = digits(s.strip_prefix(open)?, 3)?;
    let (sec, s) = digits(s.strip_prefix(':')?, 2)?;
    let (frac, s) = match s.strip_prefix(['.', ':']) {
        Some(f) => digits(f, 3)?,
        None => ("0", s),
    };
    let number = |t: &str| t.parse::<i64>().unwrap_or(0);
    let ms = number(min) * 60000 + number(sec) * 1000 + number(&format!("{frac:0<3}"));
    Some((ms, s.strip_prefix(close)?))
}

/// Takes the word stamps (`<mm:ss.xx>`) out of a line.
fn without_word_stamps(s: &str) -> String {
    let (mut out, mut rest) = (String::new(), s);
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = match stamp(&rest[at..], '<', '>') {
            Some((_, after)) => after,
            None => {
                out.push('<');
                &rest[at + 1..]
            }
        };
    }
    out + rest
}

/// The value of an `[offset:N]` line.
fn offset(line: &str) -> Option<i64> {
    let s = line.trim_start().strip_prefix('[')?;
    let word = s.get(..7).filter(|w| w.eq_ignore_ascii_case("offset:"))?;
    let s = s[word.len()..].trim_start();
    let (sign, s) = match s.as_bytes().first()? {
        b'-' => (-1, &s[1..]),
        b'+' => (1, &s[1..]),
        _ => (1, s),
    };
    let (n, after) = digits(s, 9)?;
    after.trim_start().starts_with(']').then_some(())?;
    Some(sign * n.parse::<i64>().ok()?)
}

/// A line such as `[ar:Someone]`, which is not part of the song.
fn is_tag(line: &str) -> bool {
    let inner = line
        .trim()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'));
    inner.and_then(|s| s.split_once(':')).is_some_and(|(k, _)| {
        !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphabetic() || b == b'#')
    })
}

/// LRC or plain text: whether it is timed, and its lines. A text with any stamp is timed; its lines without one go.
fn parse(text: &str) -> (bool, Vec<Line>) {
    let text = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let (mut shift, mut timed, mut plain) = (0, Vec::new(), Vec::new());
    for line in text.split('\n') {
        if let Some(n) = offset(line) {
            shift = n;
            continue;
        }
        let (mut stamps, mut rest) = (Vec::new(), line);
        while let Some((ms, after)) = stamp(rest.trim_start(), '[', ']') {
            stamps.push(ms);
            rest = after;
        }
        if !stamps.is_empty() {
            let words = without_word_stamps(rest).trim().to_string();
            timed.extend(stamps.into_iter().map(|t| (t, words.clone())));
        } else if !is_tag(line) {
            plain.push(line.trim());
        }
    }
    if !timed.is_empty() {
        // A positive offset shows the words sooner.
        let mut lines: Vec<Line> = timed
            .into_iter()
            .map(|(t, w)| ((t - shift).clamp(0, i64::from(u32::MAX)) as u32, w))
            .collect();
        lines.sort_by_key(|l| l.0);
        return (true, lines);
    }
    let first = plain.iter().position(|l| !l.is_empty());
    let last = plain.iter().rposition(|l| !l.is_empty());
    let kept = match (first, last) {
        (Some(a), Some(b)) => &plain[a..=b],
        _ => &[],
    };
    (false, kept.iter().map(|l| (0, l.to_string())).collect())
}

/// The lyrics that belong to a track, as text; empty when it has none.
fn text_of(audio: &Path) -> String {
    for ext in ["lrc", "LRC", "txt"] {
        let Ok(f) = fs::File::open(audio.with_extension(ext)) else {
            continue;
        };
        let mut b = Vec::new();
        if f.take(MAX_TEXT).read_to_end(&mut b).is_ok() {
            return decode_file(&b);
        }
    }
    let ext = audio.extension().map(|e| e.to_ascii_lowercase());
    let tag = match ext.as_ref().and_then(|e| e.to_str()) {
        Some("mp3") => mp3_words(audio),
        Some("flac") => flac_words(audio),
        _ => None,
    };
    tag.unwrap_or_default()
}

fn decode_file(b: &[u8]) -> String {
    if b.starts_with(&[0xff, 0xfe]) || b.starts_with(&[0xfe, 0xff]) {
        return utf16(b);
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.trim_start_matches('\u{feff}').to_string(),
        Err(_) => b.iter().map(|&c| cp1252(c)).collect(),
    }
}

/// UTF-16 with its byte order mark; little-endian without one.
fn utf16(b: &[u8]) -> String {
    let (big, b) = match b {
        [0xfe, 0xff, rest @ ..] => (true, rest),
        [0xff, 0xfe, rest @ ..] => (false, rest),
        _ => (false, b),
    };
    units(b, big)
}

fn units(b: &[u8], big: bool) -> String {
    let (pairs, _) = b.as_chunks::<2>();
    let u: Vec<u16> = pairs
        .iter()
        .map(|&p| {
            if big {
                u16::from_be_bytes(p)
            } else {
                u16::from_le_bytes(p)
            }
        })
        .collect();
    String::from_utf16_lossy(&u)
}

fn cp1252(b: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20ac, 0xfffd, 0x201a, 0x0192, 0x201e, 0x2026, 0x2020, 0x2021, 0x02c6, 0x2030, 0x0160,
        0x2039, 0x0152, 0xfffd, 0x017d, 0xfffd, 0xfffd, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022,
        0x2013, 0x2014, 0x02dc, 0x2122, 0x0161, 0x203a, 0x0153, 0xfffd, 0x017e, 0x0178,
    ];
    match b {
        0x80..=0x9f => char::from_u32(u32::from(HIGH[usize::from(b - 0x80)])).unwrap_or('\u{fffd}'),
        _ => char::from(b),
    }
}

fn syncsafe(b: &[u8]) -> u64 {
    b.iter().fold(0, |n, &x| n << 7 | u64::from(x))
}

fn big(b: &[u8]) -> u64 {
    b.iter().fold(0, |n, &x| n << 8 | u64::from(x))
}

/// The first `USLT` frame of an ID3v2.3 or 2.4 tag. Other frames (a cover may be megabytes) are stepped over.
fn mp3_words(path: &Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let mut h = [0u8; 10];
    f.read_exact(&mut h).ok()?;
    let v3 = h[3] == 3;
    if &h[..3] != b"ID3" || !(v3 || h[3] == 4) || h[5] & 0x80 != 0 {
        return None;
    }
    let size = |b: &[u8]| if v3 { big(b) } else { syncsafe(b) };
    let end = 10 + syncsafe(&h[6..10]);
    let mut at = 10;
    if h[5] & 0x40 != 0 {
        let mut e = [0u8; 4];
        f.read_exact(&mut e).ok()?;
        at += size(&e) + if v3 { 4 } else { 0 };
    }
    while at + 10 <= end {
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut h).ok()?;
        if h[0] == 0 {
            return None;
        }
        let n = size(&h[4..8]);
        at += 10 + n;
        if &h[..4] != b"USLT" || n < 5 || n > MAX_TAG as u64 || h[9] != 0 {
            continue;
        }
        let mut body = Vec::new();
        f.by_ref().take(n).read_to_end(&mut body).ok()?;
        return body.get(4..).map(|rest| {
            let text = uslt_text(body[0], rest);
            text.trim_end_matches('\0').to_string()
        });
    }
    None
}

/// The text of a `USLT` frame after its language: the description is left out.
fn uslt_text(encoding: u8, rest: &[u8]) -> String {
    if matches!(encoding, 1 | 2) {
        let (pairs, _) = rest.as_chunks::<2>();
        let at = pairs.iter().position(|p| p == &[0, 0]);
        let text = at.map_or(&[][..], |i| &rest[i * 2 + 2..]);
        return if encoding == 1 {
            utf16(text)
        } else {
            units(text, true)
        };
    }
    let at = rest.iter().position(|&b| b == 0);
    let text = at.map_or(&[][..], |i| &rest[i + 1..]);
    if encoding == 3 {
        String::from_utf8_lossy(text).into_owned()
    } else {
        text.iter().map(|&b| char::from(b)).collect()
    }
}

/// The lyrics comment of a FLAC file.
fn flac_words(path: &Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let mut h = [0u8; 4];
    f.read_exact(&mut h).ok()?;
    if &h != b"fLaC" {
        return None;
    }
    loop {
        f.read_exact(&mut h).ok()?;
        let n = big(&h[1..]);
        if h[0] & 0x7f == 4 {
            let mut d = Vec::new();
            f.take(n).read_to_end(&mut d).ok()?;
            return comment(&d);
        }
        if h[0] & 0x80 != 0 {
            return None;
        }
        f.seek(SeekFrom::Current(n as i64)).ok()?;
    }
}

fn comment(d: &[u8]) -> Option<String> {
    fn field<'a>(d: &mut &'a [u8]) -> Option<&'a [u8]> {
        let (n, rest) = d.split_first_chunk::<4>()?;
        let n = u32::from_le_bytes(*n) as usize;
        let text = &rest[..n.min(rest.len())];
        *d = &rest[text.len()..];
        Some(text)
    }
    let mut d = d;
    field(&mut d)?;
    let (count, rest) = d.split_first_chunk::<4>()?;
    d = rest;
    for _ in 0..u32::from_le_bytes(*count) {
        let text = String::from_utf8_lossy(field(&mut d)?);
        if let Some((k, v)) = text.split_once('=')
            && ["LYRICS", "UNSYNCEDLYRICS"].contains(&k.to_uppercase().as_str())
            && !v.trim().is_empty()
        {
            return Some(v.to_string());
        }
    }
    None
}

/// The plan as short lines.
pub fn plan_lines(p: &Plan) -> Vec<String> {
    let mut o = Vec::new();
    if p.to_write {
        o.push(format!(
            "Lyrics    {}, {} timed",
            plural(p.tracks as u64, "track", "tracks"),
            p.timed
        ));
    }
    if p.unshowable > 0 {
        o.push(format!(
            "Lyrics    {} left out: letters TAU can't show",
            plural(p.unshowable as u64, "track", "tracks")
        ));
    }
    o
}

pub fn done_lines(d: &Done) -> Vec<String> {
    let mut o = Vec::new();
    if let Some(n) = d.written {
        o.push(format!("Lyrics    {}", plural(n as u64, "track", "tracks")));
    }
    if let Some(e) = &d.failed {
        o.push(format!("! Lyrics not written: {e}"));
    }
    o
}

#[cfg(test)]
mod tests;
