//! The object layout under the backend root (design decision 2).

use object_store::path::Path as ObjectPath;
use stube_sdk::{BlobHash, HouseholdId};

/// The layout version segment.
pub const VERSION: &str = "v1";

/// The README's key.
pub const README: &str = "v1/README.txt";

/// The README explaining the layout; the recovery recipe follows with the manifest.
pub const README_TEXT: &str = "\
Stube blob store, layout v1

Every file Stube stores is kept here unmodified: no compression, encryption or
framing. Each object is named by the BLAKE3 hash of its content.

  v1/README.txt                                this file
  v1/<household_id>/household.json             the household's id and name
  v1/<household_id>/manifest.jsonl             one JSON line per blob, with the
                                               paths that refer to it
  v1/<household_id>/<aa>/<bb>/<blake3>         the bytes; aa and bb are the first
                                               two byte pairs of the hash

The file .stube-storage beside v1 tells the server that this is its storage. Keep it:
without it, uploads may wait.

Check an object with `b3sum <file>`: the printed hash equals its file name.
";

/// The key of `hash`'s object in `household`:
/// `v1/<household_uuid>/<aa>/<bb>/<blake3>`, with two levels of 256-way fan-out.
#[must_use]
pub fn object_key(household: HouseholdId, hash: &BlobHash) -> ObjectPath {
    let hex = hash.to_string();
    // Every segment is hex or a hyphenated UUID, so no part needs escaping.
    ObjectPath::from(format!(
        "{VERSION}/{}/{}/{}/{hex}",
        household.uuid(),
        &hex[0..2],
        &hex[2..4]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_key_uses_two_level_fanout_under_household() {
        let household = HouseholdId::new();
        let hash: BlobHash = "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
            .parse()
            .unwrap();

        let key = object_key(household, &hash);

        assert_eq!(
            key.as_ref(),
            format!(
                "v1/{}/af/13/af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
                household.uuid()
            )
        );
        // Another household's copy of the same bytes lives under its own prefix.
        let other = HouseholdId::new();
        assert_ne!(object_key(other, &hash), key);
        assert!(
            object_key(other, &hash)
                .as_ref()
                .starts_with(&format!("v1/{}/", other.uuid()))
        );
    }
}
