//! Field stamps and the per-field merge of two versions of a record (docs/sync-protocol.md → Fields and conflicts).
//!
//! A **stamp** is `"<hlc>/<device_id>"`. The HLC part has a fixed width, so comparing two stamps as strings
//! (byte-wise) compares their `(hlc, device_id)` pairs. A record has its own stamp, and each key of its `data` (plus
//! `"deleted"` for the envelope's soft-delete flag) has a field stamp, at most the record's.
//!
//! [`merge`] keeps, for every key, the value of the version with the greater stamp for that key; purges stay
//! whole-record. It is commutative, associative and idempotent for versions that agree on equal stamps (equal stamps
//! are the same change), so the server and every client end with the same record whatever the order.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::sync::is_valid_hlc;

/// Field stamps by key: the keys of `data` and [`DELETED`].
pub type Fields = BTreeMap<String, String>;

/// The `fields` key of the envelope's soft-delete flag (no entity has a `data` key of that name).
pub const DELETED: &str = "deleted";
/// Longest device id inside a field stamp, in characters.
pub const MAX_STAMP_DEVICE_CHARS: usize = 64;
/// The device id of what the server writes itself: the records it stores at registration and when a member joins,
/// and its own changes of a record ([`Version::server_set`]).
pub const SERVER_DEVICE: &str = "server";
/// The lowest stamp, `000000000000000-00000/server`: the stamp of the records the server stores at registration, and
/// the one clients give a key they never set. Any real change beats it.
pub const LOWEST_STAMP: &str = "000000000000000-00000/server";
/// The last HLC there is.
const LAST_HLC: &str = "999999999999999-99999";

/// `"<hlc>/<device_id>"`.
pub fn stamp(hlc: &str, device_id: &str) -> String {
    format!("{hlc}/{device_id}")
}

/// The HLC right after `hlc`: its counter plus one, or the next millisecond at counter 0 after counter 99999. The
/// last HLC (and anything that is not an HLC) stays as it is.
pub fn next_hlc(hlc: &str) -> String {
    if !is_valid_hlc(hlc) || hlc == LAST_HLC {
        return hlc.to_string();
    }
    let (wall, counter) = (&hlc[..15], &hlc[16..]);
    let (Ok(wall), Ok(counter)) = (wall.parse::<u64>(), counter.parse::<u32>()) else {
        return hlc.to_string();
    };
    let (wall, counter) = if counter < 99_999 {
        (wall, counter + 1)
    } else {
        (wall + 1, 0)
    };
    format!("{wall:015}-{counter:05}")
}

/// `^\d{15}-\d{5}/` followed by 1–64 characters without NUL.
pub fn is_valid_field_stamp(s: &str) -> bool {
    let Some(hlc) = s.get(..21) else { return false };
    if !is_valid_hlc(hlc) || s.as_bytes().get(21) != Some(&b'/') {
        return false;
    }
    let device = &s[22..];
    let chars = device.chars().count();
    (1..=MAX_STAMP_DEVICE_CHARS).contains(&chars) && !device.contains('\0')
}

/// One version of a record: what a client pushed, or what the server stores.
#[derive(Debug, Clone, PartialEq)]
pub struct Version {
    /// The `data` object, or `None` for a purge (`data: null`).
    pub data: Option<Map<String, Value>>,
    /// Field stamps. After [`Version::complete`]: exactly the keys of `data` and [`DELETED`].
    pub fields: Fields,
    pub deleted: bool,
    /// Informational edit counter.
    pub version: i64,
    pub hlc: String,
    pub device_id: String,
}

impl Version {
    /// The record's stamp `"<hlc>/<device_id>"`.
    pub fn stamp(&self) -> String {
        stamp(&self.hlc, &self.device_id)
    }

    pub fn is_purge(&self) -> bool {
        self.data.is_none()
    }

    /// Writes the field stamps out: every key of `data` and [`DELETED`] that has none gets the record's stamp, and
    /// stamps of other keys are dropped.
    pub fn complete(mut self) -> Self {
        let record = self.stamp();
        let fields = std::mem::take(&mut self.fields);
        let mut complete = Fields::new();
        let keys = self
            .data
            .iter()
            .flat_map(|d| d.keys().map(String::as_str))
            .chain(std::iter::once(DELETED));
        for key in keys {
            let s = fields.get(key).cloned().unwrap_or_else(|| record.clone());
            complete.insert(key.to_string(), s);
        }
        self.fields = complete;
        self
    }

    /// Makes the next change of this record the server's own: the record's stamp becomes `<the HLC after its
    /// own>/server`, newer than the record's stamp and so than every field stamp it holds (none is newer than the
    /// record's). Returns that stamp, for the keys the change sets: they win over every version merged into this
    /// one, so a client that pushed one of them takes the server's value, and keeps the record clean afterwards (its
    /// merge ends with the server's record stamp). Only one HLC later, so a purge made after this version still wins.
    fn server_stamp(&mut self) -> String {
        self.hlc = next_hlc(&self.hlc);
        self.device_id = SERVER_DEVICE.to_string();
        self.stamp()
    }

    /// The server sets `key` of `data` to `value`, as a change of its own ([`Version::server_stamp`]). A purge stays
    /// as it is.
    pub fn server_set(&mut self, key: &str, value: Value) {
        if self.data.is_none() {
            return;
        }
        let s = self.server_stamp();
        if let Some(data) = self.data.as_mut() {
            data.insert(key.to_string(), value);
        }
        self.fields.insert(key.to_string(), s);
    }

    /// The server soft-deletes the record (the envelope's `deleted`), as a change of its own
    /// ([`Version::server_stamp`]).
    pub fn server_delete(&mut self) {
        let s = self.server_stamp();
        self.deleted = true;
        self.fields.insert(DELETED.to_string(), s);
    }

    /// The server adds `key`, which this version lacks, at the record's own stamp: a key the version's writer does not
    /// know, so the record's stamp is left alone (and a push of that version still won everything it sent). A record
    /// at or below [`LOWEST_STAMP`] gets the key with a server stamp instead ([`Version::server_set`]), so that it
    /// beats a client's value at the lowest stamp. A purge stays as it is.
    pub fn server_add(&mut self, key: &str, value: Value) {
        if self.stamp().as_str() <= LOWEST_STAMP {
            return self.server_set(key, value);
        }
        let s = self.stamp();
        if let Some(data) = self.data.as_mut() {
            data.insert(key.to_string(), value);
            self.fields.insert(key.to_string(), s);
        }
    }

    /// The stamp of `key`, when this version has the key (`data` holds it, or it is [`DELETED`]).
    fn stamp_of(&self, key: &str) -> Option<String> {
        let has = key == DELETED || self.data.as_ref().is_some_and(|d| d.contains_key(key));
        has.then(|| {
            self.fields
                .get(key)
                .cloned()
                .unwrap_or_else(|| self.stamp())
        })
    }
}

/// Merges two versions of one record. Both should be [complete](Version::complete). Where they tie (equal stamps,
/// i.e. the same change) `a` is kept, so pass the stored version as `a`: an idempotent retry then changes nothing.
///
/// - Both have `data`: for every key of either `data`, and for `deleted`, the version with the greater stamp for
///   that key wins its value and stamp (a version whose `data` lacks the key loses it). The result's record stamp
///   is the greater of the two, its `version` the greater of the two.
/// - A purge is whole-record: the version with the greater record stamp wins as it is.
pub fn merge(a: &Version, b: &Version) -> Version {
    let (Some(a_data), Some(b_data)) = (&a.data, &b.data) else {
        return if b.stamp() > a.stamp() {
            b.clone()
        } else {
            a.clone()
        };
    };
    let mut data = Map::new();
    let mut fields = Fields::new();
    let mut keys: Vec<&String> = a_data.keys().chain(b_data.keys()).collect();
    keys.sort();
    keys.dedup();
    for key in keys {
        let (winner, s) = pick(a, b, key);
        if let Some(value) = winner.data.as_ref().and_then(|d| d.get(key)) {
            data.insert(key.clone(), value.clone());
            fields.insert(key.clone(), s);
        }
    }
    let (winner, s) = pick(a, b, DELETED);
    let deleted = winner.deleted;
    fields.insert(DELETED.to_string(), s);
    let newer = if b.stamp() > a.stamp() { b } else { a };
    Version {
        data: Some(data),
        fields,
        deleted,
        version: a.version.max(b.version),
        hlc: newer.hlc.clone(),
        device_id: newer.device_id.clone(),
    }
}

/// The version that wins `key`, and its stamp for it (`a` on a tie).
fn pick<'v>(a: &'v Version, b: &'v Version, key: &str) -> (&'v Version, String) {
    match (a.stamp_of(key), b.stamp_of(key)) {
        (Some(sa), Some(sb)) if sb > sa => (b, sb),
        (Some(sa), _) => (a, sa),
        (None, Some(sb)) => (b, sb),
        // Not reached: every key comes from one of the two.
        (None, None) => (a, a.stamp()),
    }
}

/// Whether `result` holds everything `pushed` sent: the pushed record stamp and, for every key the push names (in
/// `data`, and `deleted`), the pushed value and stamp. A purge must have stayed the stored purge. Both complete.
pub fn won_everything(pushed: &Version, result: &Version) -> bool {
    if pushed.hlc != result.hlc || pushed.device_id != result.device_id {
        return false;
    }
    match (&pushed.data, &result.data) {
        (None, None) => true,
        (Some(p), Some(r)) => {
            p.iter().all(|(key, value)| {
                r.get(key) == Some(value) && pushed.fields.get(key) == result.fields.get(key)
            }) && pushed.deleted == result.deleted
                && pushed.fields.get(DELETED) == result.fields.get(DELETED)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn h(wall: u64) -> String {
        format!("{wall:015}-00000")
    }

    /// A version at `(wall, dev)` with `data` (`null` = purge) and explicit field stamps `(key, wall, dev)`.
    fn v(
        wall: u64,
        dev: &str,
        data: Value,
        deleted: bool,
        fields: &[(&str, u64, &str)],
    ) -> Version {
        Version {
            data: data.as_object().cloned(),
            fields: fields
                .iter()
                .map(|(k, w, d)| (k.to_string(), stamp(&h(*w), d)))
                .collect(),
            deleted,
            version: wall as i64,
            hlc: h(wall),
            device_id: dev.to_string(),
        }
        .complete()
    }

    #[test]
    fn field_stamp_format() {
        assert!(is_valid_field_stamp("001731340800000-00007/0190a5d0-1"));
        assert!(is_valid_field_stamp(&format!(
            "{}/{}",
            h(1),
            "d".repeat(64)
        )));
        assert!(is_valid_field_stamp(&format!(
            "{}/{}",
            h(1),
            "é".repeat(64)
        )));
        assert!(is_valid_field_stamp(&format!("{}/a/b", h(1))));
        for bad in [
            String::new(),
            h(1),
            format!("{}/", h(1)),
            format!("{}-x", h(1)),
            format!("{}/{}", h(1), "d".repeat(65)),
            format!("{}/d\u{0}", h(1)),
            "1731340800000-00007/dev".to_string(),
            "00173134080000a-00007/dev".to_string(),
            "001731340800000-00007dev".to_string(),
            "é01731340800000-00007/dev".to_string(),
        ] {
            assert!(!is_valid_field_stamp(&bad), "{bad:?}");
        }
        // String order is (hlc, device_id) order, the device id compared byte-wise.
        assert!(stamp(&h(1), "z") < stamp(&h(2), "a"));
        assert!(stamp(&h(1), "dev") < stamp(&h(1), "dev-a"));
        assert!(stamp(&h(1), "dev-D") < stamp(&h(1), "dev-b"));
    }

    #[test]
    fn complete_writes_out_missing_stamps_and_drops_strays() {
        let mut version = Version {
            data: Some(json!({ "a": 1, "b": 2 }).as_object().cloned().unwrap()),
            fields: Fields::new(),
            deleted: false,
            version: 1,
            hlc: h(5),
            device_id: "d".into(),
        };
        version.fields.insert("a".into(), stamp(&h(3), "x"));
        version.fields.insert("gone".into(), stamp(&h(3), "x"));
        let c = version.complete();
        let expected: Fields = [
            ("a", stamp(&h(3), "x")),
            ("b", stamp(&h(5), "d")),
            (DELETED, stamp(&h(5), "d")),
        ]
        .into_iter()
        .map(|(k, s)| (k.to_string(), s))
        .collect();
        assert_eq!(c.fields, expected);
        // A purge has the deleted stamp only.
        let purge = v(5, "d", Value::Null, true, &[]);
        assert_eq!(purge.fields.keys().collect::<Vec<_>>(), [DELETED]);
    }

    #[test]
    fn different_fields_are_both_kept_and_the_same_field_goes_to_the_later_change() {
        let base = v(
            10,
            "a",
            json!({ "title": "T", "desc": "D", "col": "c1" }),
            false,
            &[],
        );
        // Device a edits the description at 20; device b moves the task at 30. Each keeps the base's other stamps.
        let edit = v(
            20,
            "a",
            json!({ "title": "T", "desc": "D2", "col": "c1" }),
            false,
            &[("title", 10, "a"), ("col", 10, "a"), (DELETED, 10, "a")],
        );
        let moved = v(
            30,
            "b",
            json!({ "title": "T", "desc": "D", "col": "c2" }),
            false,
            &[("title", 10, "a"), ("desc", 10, "a"), (DELETED, 10, "a")],
        );
        let m = merge(&merge(&base, &edit), &moved);
        assert_eq!(
            m.data,
            json!({ "title": "T", "desc": "D2", "col": "c2" })
                .as_object()
                .cloned()
        );
        assert_eq!(m.fields["desc"], stamp(&h(20), "a"));
        assert_eq!(m.fields["col"], stamp(&h(30), "b"));
        assert_eq!(m.fields["title"], stamp(&h(10), "a"));
        assert_eq!(
            (m.hlc.as_str(), m.device_id.as_str()),
            (h(30).as_str(), "b")
        );
        assert_eq!(m.version, 30);
        assert!(
            !won_everything(&moved, &m),
            "the description did not come from the move"
        );
        assert!(won_everything(&edit, &merge(&base, &edit)));

        // Both change the title: the later change wins, whichever arrives first.
        let t1 = v(
            40,
            "a",
            json!({ "title": "A" }),
            false,
            &[(DELETED, 10, "a")],
        );
        let t2 = v(
            41,
            "b",
            json!({ "title": "B" }),
            false,
            &[(DELETED, 10, "a")],
        );
        assert_eq!(merge(&merge(&m, &t1), &t2).data.unwrap()["title"], "B");
        assert_eq!(merge(&merge(&m, &t2), &t1).data.unwrap()["title"], "B");
        // Equal HLC: the device id decides.
        let t3 = v(
            41,
            "B",
            json!({ "title": "upper" }),
            false,
            &[(DELETED, 10, "a")],
        );
        assert_eq!(merge(&t2, &t3).data.unwrap()["title"], "B");
    }

    #[test]
    fn a_key_the_version_lacks_loses() {
        let newer_client = v(10, "a", json!({ "a": 1, "b": 2 }), false, &[]);
        let older_client = v(20, "z", json!({ "a": 3 }), false, &[]);
        let m = merge(&newer_client, &older_client);
        assert_eq!(m.data, json!({ "a": 3, "b": 2 }).as_object().cloned());
        assert_eq!(m.fields["b"], stamp(&h(10), "a"));
        assert!(won_everything(&older_client, &m));
        // An older version adds a key the stored one lacks: it gets that key, and only that.
        let stale = v(5, "z", json!({ "a": 0, "c": 9 }), false, &[]);
        let m2 = merge(&m, &stale);
        assert_eq!(
            m2.data,
            json!({ "a": 3, "b": 2, "c": 9 }).as_object().cloned()
        );
        assert_eq!(
            (m2.hlc.as_str(), m2.device_id.as_str()),
            (h(20).as_str(), "z")
        );
        assert!(!won_everything(&stale, &m2));
    }

    #[test]
    fn deleted_is_a_field_of_its_own() {
        let base = v(10, "a", json!({ "title": "T" }), false, &[]);
        let trashed = v(
            20,
            "a",
            json!({ "title": "T" }),
            true,
            &[("title", 10, "a")],
        );
        let renamed = v(
            30,
            "b",
            json!({ "title": "R" }),
            false,
            &[(DELETED, 10, "a")],
        );
        for m in [
            merge(&merge(&base, &trashed), &renamed),
            merge(&merge(&base, &renamed), &trashed),
        ] {
            assert!(m.deleted);
            assert_eq!(m.data.as_ref().unwrap()["title"], "R");
            assert_eq!(m.fields[DELETED], stamp(&h(20), "a"));
        }
    }

    #[test]
    fn purges_are_whole_record() {
        let live = v(10, "a", json!({ "title": "T", "x": 1 }), false, &[]);
        let purge = v(20, "b", Value::Null, true, &[]);
        assert_eq!(merge(&live, &purge), purge);
        assert_eq!(merge(&purge, &live), purge);
        // A version with data that beats the purge is kept as it is: nothing of before comes back.
        let again = v(
            30,
            "a",
            json!({ "title": "new" }),
            false,
            &[("title", 25, "a")],
        );
        assert_eq!(merge(&purge, &again), again);
        assert_eq!(merge(&again, &purge), again);
        // Of two purges the greater stamp wins.
        let later = v(40, "a", Value::Null, true, &[]);
        assert_eq!(merge(&purge, &later), later);
        assert_eq!(merge(&later, &purge), later);
        assert!(won_everything(&later, &merge(&purge, &later)));
        assert!(!won_everything(&purge, &merge(&later, &purge)));
    }

    #[test]
    fn the_next_hlc() {
        assert_eq!(next_hlc(&h(5)), "000000000000005-00001");
        assert_eq!(next_hlc("000000000000005-00041"), "000000000000005-00042");
        assert_eq!(next_hlc("000000000000005-99999"), "000000000000006-00000");
        assert_eq!(next_hlc("000000000000000-00000"), "000000000000000-00001");
        // Nothing after the last one; not an HLC: unchanged.
        assert_eq!(next_hlc(LAST_HLC), LAST_HLC);
        assert_eq!(next_hlc("nope"), "nope");
        for wall in [0_u64, 5, 1_731_340_800_000] {
            for counter in [0, 1, 99_998, 99_999] {
                let hlc = format!("{wall:015}-{counter:05}");
                let next = next_hlc(&hlc);
                assert!(is_valid_hlc(&next) && next > hlc, "{hlc} → {next}");
            }
        }
        assert_eq!(LOWEST_STAMP, stamp("000000000000000-00000", SERVER_DEVICE));
    }

    /// What the server changes itself wins: over the pushed version (its field stamp is newer), as the record stamp
    /// (no field is newer than its record), and on the client, which merges the result into the version it pushed.
    #[test]
    fn a_change_of_the_server_wins_over_the_pushed_version() {
        let pushed = v(
            20,
            "dev-z",
            json!({ "title": "T", "number": 7 }),
            false,
            &[("title", 10, "a")],
        );
        let mut result = pushed.clone();
        result.server_set("number", json!(8));
        let server = stamp(&next_hlc(&h(20)), SERVER_DEVICE);
        assert_eq!(result.stamp(), server);
        assert_eq!(result.fields["number"], server);
        assert_eq!(result.fields["title"], stamp(&h(10), "a"));
        assert!(result.fields.values().all(|s| *s <= result.stamp()));
        assert!(!won_everything(&pushed, &result));
        // Either way round, the merge of the two is the server's result (the pushed version adds nothing).
        assert_eq!(merge(&result, &pushed), result);
        assert_eq!(merge(&pushed, &result).data, result.data);
        assert_eq!(merge(&pushed, &result).stamp(), server);
        // A later change of the client wins again.
        let later = v(30, "dev-z", json!({ "number": 9 }), false, &[]);
        assert_eq!(merge(&result, &later).data.unwrap()["number"], 9);

        // Deleting is a change of `deleted` like any other.
        let mut gone = pushed.clone();
        gone.server_delete();
        assert!(gone.deleted);
        assert_eq!(gone.fields[DELETED], server);
        assert!(merge(&gone, &pushed).deleted && merge(&pushed, &gone).deleted);
        // A purge stays a purge.
        let mut purge = v(20, "a", Value::Null, true, &[]);
        purge.server_set("number", json!(1));
        assert_eq!(purge, v(20, "a", Value::Null, true, &[]));
    }

    /// A key the server adds to a version that lacks it takes the record's stamp: the push still won everything it
    /// sent. At the lowest stamp it gets a server stamp, so it beats a client's value at that stamp.
    #[test]
    fn a_key_the_server_adds() {
        let pushed = v(20, "dev-z", json!({ "title": "T" }), false, &[]);
        let mut result = pushed.clone();
        result.server_add("number", json!(3));
        assert_eq!(result.data.as_ref().unwrap()["number"], 3);
        assert_eq!(result.stamp(), pushed.stamp());
        assert_eq!(result.fields["number"], pushed.stamp());
        assert!(won_everything(&pushed, &result));

        let lowest = Version {
            data: Some(Map::new()),
            fields: Fields::new(),
            deleted: false,
            version: 0,
            hlc: "000000000000000-00000".into(),
            device_id: SERVER_DEVICE.into(),
        }
        .complete();
        let mut numbered = lowest.clone();
        numbered.server_add("number", json!(1));
        assert!(numbered.fields["number"].as_str() > LOWEST_STAMP);
        assert_eq!(numbered.stamp(), numbered.fields["number"]);
    }

    /// Hand-picked versions of one record (with `data`): merging them in any order, any grouping, and again, gives
    /// one result.
    fn hand_picked() -> Vec<Version> {
        vec![
            v(
                10,
                "a",
                json!({ "title": "T", "desc": "D", "n": { "x": 1 } }),
                false,
                &[],
            ),
            v(
                20,
                "b",
                json!({ "title": "T2", "desc": "D" }),
                false,
                &[("desc", 10, "a"), (DELETED, 10, "a")],
            ),
            v(
                25,
                "c",
                json!({ "desc": "D3", "extra": [1, 2] }),
                true,
                &[("extra", 12, "c")],
            ),
            v(
                20,
                "a",
                json!({ "title": "T2a", "n": null }),
                false,
                &[(DELETED, 10, "a")],
            ),
            v(5, "a", json!({ "zzz": true }), false, &[]),
        ]
    }

    #[test]
    fn merge_is_associative_and_the_order_does_not_matter() {
        let versions = hand_picked();
        for (i, a) in versions.iter().enumerate() {
            for (j, b) in versions.iter().enumerate() {
                let ab = merge(a, b);
                for (k, c) in versions.iter().enumerate() {
                    assert_eq!(
                        merge(&ab, c),
                        merge(a, &merge(b, c)),
                        "associative: {i} {j} {k}"
                    );
                }
            }
        }
        // Every order of all of them ends with the same record.
        let fold = |order: &[usize]| {
            order
                .iter()
                .skip(1)
                .fold(versions[order[0]].clone(), |acc, &x| {
                    merge(&acc, &versions[x])
                })
        };
        let expected = fold(&[0, 1, 2, 3, 4]);
        for order in [[4, 3, 2, 1, 0], [2, 0, 4, 1, 3], [3, 4, 0, 2, 1]] {
            assert_eq!(fold(&order), expected, "{order:?}");
        }
        assert_eq!(
            expected.data,
            // Two titles at the same HLC: device "b" > "a".
            json!({ "title": "T2", "desc": "D3", "n": null, "extra": [1, 2], "zzz": true })
                .as_object()
                .cloned()
        );
        assert!(expected.deleted);
        assert_eq!(expected.stamp(), stamp(&h(25), "c"));
    }

    /// Commutative and idempotent with purges too. (Associativity needs every party to see a purge before a
    /// recreation that beats it: a version with `data` that beats a purge replaces it whole, while merging it straight
    /// into an older version keeps that version's other keys.)
    #[test]
    fn merge_is_commutative_and_idempotent_with_purges() {
        let mut versions = hand_picked();
        versions.push(v(15, "z", Value::Null, true, &[]));
        versions.push(v(30, "z", Value::Null, true, &[]));
        for (i, a) in versions.iter().enumerate() {
            assert_eq!(&merge(a, a), a, "idempotent: {i}");
            for (j, b) in versions.iter().enumerate() {
                let ab = merge(a, b);
                assert_eq!(ab, merge(b, a), "commutative: {i} {j}");
                assert_eq!(merge(&ab, b), ab, "re-merging a merged version: {i} {j}");
                assert_eq!(merge(&ab, a), ab, "re-merging a merged version: {i} {j}");
            }
        }
    }
}
