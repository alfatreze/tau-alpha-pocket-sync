//! Tau track key, format 1: the 48-bit ID a user playlist uses to name a track, so that it survives a rebuild of the
//! library index. Tau Alpha defines it (`docs/specs/reference/TRACK_KEY.md`); nothing is added to the index, every
//! side computes it from data it already has.

use tau_core::card_name::path_bytes;

const MASK_48: u64 = 0xFFFF_FFFF_FFFF;

/// The key of a track, always 1 ..= 2^48 - 1.
///
/// `rel_path` is the path under `Assets/tau/common/`, `/`-separated with no leading `/`, in either Unicode form.
/// `cue_start` is the first sample of a cue track, at the file's own rate; `None` for a whole file, which includes a
/// file that has chapters but no cue. `None` is returned for a name outside code page 437: it is in no index.
pub fn track_key(rel_path: &str, cue_start: Option<u32>) -> Option<u64> {
    let mut bytes = path_bytes(rel_path)?;
    bytes.make_ascii_lowercase();
    if let Some(sample) = cue_start {
        bytes.push(0);
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    // FNV-1a 64, folded to 48 bits; 0 means "no key".
    let h = bytes.iter().fold(0xCBF2_9CE4_8422_2325_u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01B3)
    });
    Some(((h ^ (h >> 48)) & MASK_48).max(1))
}

/// A key as it is stored: 6 bytes, little-endian.
pub fn to_stored(key: u64) -> [u8; 6] {
    let [a, b, c, d, e, f, ..] = key.to_le_bytes();
    [a, b, c, d, e, f]
}

/// What a stored key names in the current index. In the last two cases the entry is kept, never deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolved {
    /// The position of the one track with this key.
    Track(usize),
    Missing,
    /// Two or more tracks have this key: none of them is chosen.
    Unclear,
}

/// Finds `key` among the keys of every track of the index, in index order.
pub fn resolve(key: u64, track_keys: impl IntoIterator<Item = u64>) -> Resolved {
    let mut hits = track_keys
        .into_iter()
        .enumerate()
        .filter(|&(_, k)| k == key);
    match (hits.next(), hits.next()) {
        (None, _) => Resolved::Missing,
        (Some((i, _)), None) => Resolved::Track(i),
        (Some(_), Some(_)) => Resolved::Unclear,
    }
}
