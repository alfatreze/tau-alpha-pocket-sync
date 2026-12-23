//! Tau Alpha's example vectors (`golden/track_key_vectors.json`, copied unchanged) and the rules around them.

use tau_core::card_name::path_bytes;
use tps_core::track_key::{Resolved, resolve, to_stored, track_key};

#[test]
fn every_example_vector_of_the_specification() {
    let doc: serde_json::Value =
        serde_json::from_str(include_str!("golden/track_key_vectors.json")).unwrap();
    assert_eq!(doc["format"], 1);
    let vectors = doc["vectors"].as_array().unwrap();
    assert_eq!(vectors.len(), 9);
    for v in vectors {
        let path = v["path"].as_str().unwrap();
        let cue = v["cue_start"].as_u64().map(|s| u32::try_from(s).unwrap());
        let hex: String = path_bytes(path)
            .unwrap()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(hex, v["bytes_hex"].as_str().unwrap(), "bytes of {path}");
        let key = track_key(path, cue).unwrap();
        assert_eq!(
            format!("{key:012x}"),
            v["key"].as_str().unwrap(),
            "key of {path} {cue:?}"
        );
    }
}

#[test]
fn both_unicode_forms_give_one_key_and_only_ascii_case_is_ignored() {
    assert_eq!(
        track_key("Beyonce\u{301}/a.mp3", None),
        track_key("Beyonc\u{e9}/a.mp3", None)
    );
    assert_ne!(track_key("\u{c9}.mp3", None), track_key("\u{e9}.mp3", None));
}

#[test]
fn a_name_outside_code_page_437_has_no_key() {
    assert_eq!(track_key("\u{141}\u{f3}d\u{17a}.mp3", None), None);
}

#[test]
fn stored_as_six_bytes_little_endian() {
    assert_eq!(
        to_stored(0x7c31_2202_8711),
        [0x11, 0x87, 0x02, 0x22, 0x31, 0x7c]
    );
}

#[test]
fn a_key_two_tracks_share_is_given_to_neither() {
    assert_eq!(resolve(5, [4, 5, 6]), Resolved::Track(1));
    assert_eq!(resolve(7, [4, 5, 6]), Resolved::Missing);
    assert_eq!(resolve(5, [5, 4, 5]), Resolved::Unclear);
}
