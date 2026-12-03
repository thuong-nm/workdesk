//! Field stamps and the per-field merge (`docs/sync-protocol.md` → Fields and conflicts).
//!
//! A record's **stamp** is `(hlc, device_id)`; a **field stamp** is the string `"<hlc>/<device_id>"` of the change
//! that last set one key of `data` (or the envelope's `deleted`). The HLC has a fixed width, so comparing two field
//! stamps as strings compares their `(hlc, device_id)` pairs. A key that a record's `fields` does not name has the
//! record's stamp.
//!
//! [`merge_records`] is the one merge of the protocol: two versions that both have `data` are merged key by key (the
//! greater stamp wins each key: last writer wins, per field); a purge and anything else are compared whole, by record
//! stamp. On equal stamps the server's version stands (the server keeps its stored value; a client takes the server's).
//! The server and every client merge with the same rule, so they all end with the same record whatever the order in
//! which versions meet.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::hlc::Hlc;
use super::wire::SyncRecord;

/// The `fields` key of the envelope's soft-delete flag (no entity has a `data` key of that name).
pub const DELETED: &str = "deleted";

/// The lowest field stamp: the stamp of a key whose value this device never set (migration 0006 gives it to the keys
/// it added, on the rows it found) and the server's registration stamp. Any real change beats it. Holding its
/// column default at this stamp is the same as not holding the key at all (see `merge::differs`).
pub const UNSET_STAMP: &str = "000000000000000-00000/server";

/// The field stamp `"<hlc>/<device_id>"`.
pub fn stamp(hlc: &str, device_id: &str) -> String {
    format!("{hlc}/{device_id}")
}

/// Whether `s` is a well-formed field stamp: an HLC, `/`, then 1–64 characters without NUL (the server's check).
pub fn is_valid_stamp(s: &str) -> bool {
    let (Some(hlc), Some(rest)) = (s.get(..21), s.get(21..)) else {
        return false;
    };
    let Some(device) = rest.strip_prefix('/') else {
        return false;
    };
    Hlc::is_valid(hlc) && (1..=64).contains(&device.chars().count()) && !device.contains('\0')
}

impl SyncRecord {
    /// The record's stamp as a field stamp (`"<hlc>/<device_id>"`).
    pub fn stamp(&self) -> String {
        stamp(&self.hlc, &self.device_id)
    }

    /// The `data` object (`None` for a purge or a malformed `data`).
    pub fn data_object(&self) -> Option<&Map<String, Value>> {
        self.data.as_ref().and_then(Value::as_object)
    }

    /// The stamp of `key` (a key of `data`, or [`DELETED`]): its entry in `fields`, else the record's stamp. `None`
    /// when `data` lacks the key (a version without a key has no stamp for it) and for a purge.
    pub fn field_stamp(&self, key: &str) -> Option<String> {
        let data = self.data_object()?;
        if key != DELETED && !data.contains_key(key) {
            return None;
        }
        Some(
            self.fields
                .as_ref()
                .and_then(|f| f.get(key))
                .cloned()
                .unwrap_or_else(|| self.stamp()),
        )
    }

    /// `fields` written out completely: every key of `data` and [`DELETED`] with its stamp. `None` for a purge.
    pub fn complete_fields(&self) -> Option<BTreeMap<String, String>> {
        let data = self.data_object()?;
        let mut out = BTreeMap::new();
        for key in data.keys().map(String::as_str).chain([DELETED]) {
            if let Some(s) = self.field_stamp(key) {
                out.insert(key.to_string(), s);
            }
        }
        Some(out)
    }

    /// This record with [`SyncRecord::complete_fields`] (a purge loses any `fields`).
    pub fn with_complete_fields(mut self) -> SyncRecord {
        self.fields = self.complete_fields();
        self
    }
}

/// Whether `mine` wins over `theirs` (a key, or a whole record): only with a greater stamp. On equal stamps — the same
/// change, so normally the same value — `theirs` stands, like the server's stored value does against a push
/// (`crates/server/src/merge.rs`). A value this client could not store as it is (a task's assignees naming a person
/// it lacks) thus never replaces the server's at the same stamp.
fn wins(mine: &str, theirs: &str) -> bool {
    mine > theirs
}

/// Merges two versions of one record (`docs/sync-protocol.md` → Fields and conflicts): `mine` (this device's, or
/// the pushed version on a server) and `theirs` (the server's).
///
/// - Both have `data`: for every key of either `data`, and for `deleted`, the version with the greater stamp for
///   that key wins it (its value and its stamp); a version whose `data` lacks the key loses it; on equal stamps
///   `theirs` stands. The result's `data`, `deleted` and `fields` (complete) are the winners'; its record stamp is
///   the greater of the two (`theirs` on a tie), its `version` the greater of the two.
/// - Otherwise (a purge is involved) the greater record stamp wins whole, `theirs` on a tie.
///
/// Idempotent; commutative and associative (for versions with `data`) whenever equal stamps carry equal values, as
/// they do when every change has one value. `entity`, `id` and `workspace_id` are taken from `mine`; `server_seq`
/// and `updated_at` from the version whose record stamp wins.
pub fn merge_records(mine: &SyncRecord, theirs: &SyncRecord) -> SyncRecord {
    let (a, b) = (mine, theirs);
    let (Some(da), Some(db)) = (a.data_object(), b.data_object()) else {
        let w = if wins(&a.stamp(), &b.stamp()) { a } else { b };
        return SyncRecord {
            entity: a.entity.clone(),
            id: a.id.clone(),
            workspace_id: a.workspace_id.clone(),
            ..w.clone().with_complete_fields()
        };
    };
    let mut data = Map::new();
    let mut fields = BTreeMap::new();
    let keys: BTreeSet<&str> = da
        .keys()
        .chain(db.keys())
        .map(String::as_str)
        .filter(|k| *k != DELETED)
        .collect();
    for key in keys {
        let pa = da.get(key).zip(a.field_stamp(key));
        let pb = db.get(key).zip(b.field_stamp(key));
        let (value, stamp) = match (pa, pb) {
            (Some((va, sa)), Some((vb, sb))) => {
                if wins(&sa, &sb) {
                    (va, sa)
                } else {
                    (vb, sb)
                }
            }
            (Some((v, s)), None) | (None, Some((v, s))) => (v, s),
            (None, None) => continue,
        };
        data.insert(key.to_string(), value.clone());
        fields.insert(key.to_string(), stamp);
    }
    let del_a = a.field_stamp(DELETED).unwrap_or_default();
    let del_b = b.field_stamp(DELETED).unwrap_or_default();
    let (deleted, deleted_stamp) = if wins(&del_a, &del_b) {
        (a.deleted, del_a)
    } else {
        (b.deleted, del_b)
    };
    fields.insert(DELETED.to_string(), deleted_stamp);
    let newer = if wins(&a.stamp(), &b.stamp()) { a } else { b };
    SyncRecord {
        entity: a.entity.clone(),
        id: a.id.clone(),
        workspace_id: a.workspace_id.clone(),
        data: Some(Value::Object(data)),
        fields: Some(fields),
        version: a.version.max(b.version),
        hlc: newer.hlc.clone(),
        deleted,
        device_id: newer.device_id.clone(),
        server_seq: newer.server_seq,
        updated_at: newer.updated_at,
        hidden: false,
    }
}

/// Whether `result` equals `version` on every key `version` names (`data` keys and `deleted`: value and stamp) and on
/// the record stamp — i.e. `version` won everything it carries. For purges: both are purges with the same stamp.
pub fn covers(result: &SyncRecord, version: &SyncRecord) -> bool {
    if (result.hlc.as_str(), result.device_id.as_str())
        != (version.hlc.as_str(), version.device_id.as_str())
    {
        return false;
    }
    let (Some(rd), Some(vd)) = (result.data_object(), version.data_object()) else {
        return result.is_purge() == version.is_purge();
    };
    if result.deleted != version.deleted
        || result.field_stamp(DELETED) != version.field_stamp(DELETED)
    {
        return false;
    }
    vd.iter()
        .filter(|(k, _)| k.as_str() != DELETED)
        .all(|(k, v)| rd.get(k) == Some(v) && result.field_stamp(k) == version.field_stamp(k))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rec(hlc: &str, device: &str, data: Value, fields: &[(&str, &str)]) -> SyncRecord {
        SyncRecord {
            entity: "board_tasks".into(),
            id: "t".into(),
            workspace_id: "w".into(),
            data: Some(data),
            fields: (!fields.is_empty()).then(|| {
                fields
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect()
            }),
            version: 1,
            hlc: hlc.into(),
            deleted: false,
            device_id: device.into(),
            server_seq: None,
            updated_at: None,
            hidden: false,
        }
    }

    const T1: &str = "000000000000001-00000";
    const T2: &str = "000000000000002-00000";
    const T3: &str = "000000000000003-00000";

    #[test]
    fn stamps_are_checked_like_the_server_does() {
        assert!(is_valid_stamp("001731340800000-00007/0190a5d0"));
        assert!(is_valid_stamp(&format!("{T1}/server")));
        assert!(!is_valid_stamp(&format!("{T1}/")));
        assert!(!is_valid_stamp(T1));
        assert!(!is_valid_stamp("/device"));
        assert!(!is_valid_stamp(&format!("{T1}/{}", "d".repeat(65))));
        assert!(!is_valid_stamp(&format!("{T1}-d")));
        assert!(!is_valid_stamp("ü0000000000001-00000/d"));
    }

    #[test]
    fn different_fields_both_survive() {
        // A edits the description at T2; B drags the task to another column at T3.
        let base = json!({"title": "x", "description": "old", "column_id": "c1"});
        let mut a = rec(
            T2,
            "a",
            base.clone(),
            &[
                ("title", "000000000000001-00000/o"),
                ("column_id", "000000000000001-00000/o"),
                ("deleted", "000000000000001-00000/o"),
            ],
        );
        a.data.as_mut().unwrap()["description"] = json!("new");
        let mut b = rec(
            T3,
            "b",
            base,
            &[
                ("title", "000000000000001-00000/o"),
                ("description", "000000000000001-00000/o"),
                ("deleted", "000000000000001-00000/o"),
            ],
        );
        b.data.as_mut().unwrap()["column_id"] = json!("c2");
        let m = merge_records(&a, &b);
        assert_eq!(m.data.as_ref().unwrap()["description"], "new");
        assert_eq!(m.data.as_ref().unwrap()["column_id"], "c2");
        assert_eq!((m.hlc.as_str(), m.device_id.as_str()), (T3, "b"));
        assert_eq!(m, merge_records(&b, &a));
        let f = m.fields.as_ref().unwrap();
        assert_eq!(f["description"], format!("{T2}/a"));
        assert_eq!(f["column_id"], format!("{T3}/b"));
        assert_eq!(f["title"], "000000000000001-00000/o");
        assert!(!covers(&m, &b) && !covers(&m, &a));
    }

    #[test]
    fn a_missing_key_loses_and_purges_compare_whole() {
        let a = rec(T1, "a", json!({"title": "a", "priority": "high"}), &[]);
        let b = rec(T2, "b", json!({"title": "b"}), &[]);
        let m = merge_records(&a, &b);
        assert_eq!(m.data.as_ref().unwrap()["title"], "b");
        assert_eq!(
            m.data.as_ref().unwrap()["priority"],
            "high",
            "only A has it"
        );
        assert!(covers(&m, &b));
        let mut purge = rec(T3, "c", Value::Null, &[]);
        purge.data = None;
        assert!(merge_records(&m, &purge).is_purge());
        assert!(merge_records(&purge, &m).is_purge());
        let mut old_purge = purge.clone();
        old_purge.hlc = T1.into();
        assert_eq!(merge_records(&old_purge, &b).data, b.data);
    }

    #[test]
    fn on_equal_stamps_theirs_stands() {
        // The same stamp with two values: a task whose assignee this device could not store.
        let stamp = format!("{T1}/b");
        let theirs = rec(
            T2,
            "s",
            json!({"assignees": ["ghost"], "title": "t"}),
            &[("assignees", &stamp)],
        );
        let mine = rec(
            T2,
            "s",
            json!({"assignees": [], "title": "t"}),
            &[("assignees", &stamp)],
        );
        let m = merge_records(&mine, &theirs);
        assert_eq!(m.data.as_ref().unwrap()["assignees"], json!(["ghost"]));
        assert_eq!(
            merge_records(&theirs, &mine).data.as_ref().unwrap()["assignees"],
            json!([])
        );
        // A newer stamp still wins whichever side it is on.
        let newer = rec(T3, "a", json!({"assignees": [], "title": "t"}), &[]);
        assert_eq!(
            merge_records(&newer, &theirs).data.as_ref().unwrap()["assignees"],
            json!([])
        );
        // Whole records (a purge involved): theirs on a tie.
        let mut purge = rec(T2, "s", Value::Null, &[]);
        purge.data = None;
        assert!(!merge_records(&purge, &theirs).is_purge());
        assert!(merge_records(&theirs, &purge).is_purge());
    }

    /// A tiny deterministic generator (no extra dependency).
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    fn permutations(items: &[SyncRecord]) -> Vec<Vec<SyncRecord>> {
        if items.len() <= 1 {
            return vec![items.to_vec()];
        }
        let mut out = Vec::new();
        for i in 0..items.len() {
            let mut rest = items.to_vec();
            let first = rest.remove(i);
            for mut p in permutations(&rest) {
                p.insert(0, first.clone());
                out.push(p);
            }
        }
        out
    }

    /// Random versions of one record as devices would make them: every change is a (key, stamp) whose value only
    /// depends on both (one change has one value), every field stamp is at most its record's stamp, and keys may be
    /// missing (an older or newer client).
    fn random_versions(rng: &mut Rng, n: usize) -> Vec<SyncRecord> {
        const KEYS: [&str; 5] = ["title", "description", "column_id", "assignees", "due_date"];
        let value = |key: &str, stamp: &str| -> Value {
            match key {
                "assignees" => json!([format!("p-{stamp}")]),
                "due_date" if stamp.ends_with('0') => Value::Null,
                _ => json!(format!("{key}@{stamp}")),
            }
        };
        let stamp_at = |t: u64, d: u64| format!("{:015}-{:05}/d{d}", t, 0);
        (0..n)
            .map(|i| {
                // Distinct record stamps (a record stamp names one version).
                let t = 10 + rng.below(20) * 10 + i as u64;
                let device = i as u64;
                let own = stamp_at(t, device);
                let mut data = Map::new();
                let mut fields = BTreeMap::new();
                for key in KEYS {
                    if rng.below(5) == 0 {
                        continue;
                    }
                    let s = if rng.below(3) == 0 {
                        own.clone()
                    } else {
                        // An older change, maybe made by another device and shared by several versions.
                        stamp_at(rng.below(t), rng.below(3))
                    };
                    data.insert(key.to_string(), value(key, &s));
                    fields.insert(key.to_string(), s);
                }
                let del = if rng.below(2) == 0 {
                    own.clone()
                } else {
                    stamp_at(rng.below(t), rng.below(3))
                };
                let deleted = del.len() % 2 == 0 && del.as_bytes()[14] % 2 == 0;
                fields.insert(DELETED.to_string(), del);
                SyncRecord {
                    entity: "board_tasks".into(),
                    id: "t".into(),
                    workspace_id: "w".into(),
                    data: Some(Value::Object(data)),
                    fields: Some(fields),
                    version: rng.below(9) as i64,
                    hlc: own[..21].to_string(),
                    deleted,
                    device_id: format!("d{device}"),
                    server_seq: None,
                    updated_at: None,
                    hidden: false,
                }
            })
            .collect()
    }

    #[test]
    fn merging_in_any_order_gives_the_same_record() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for round in 0..300 {
            let n = 3 + round % 2;
            let versions = random_versions(&mut rng, n);
            let mut results = permutations(&versions).into_iter().map(|order| {
                let mut it = order.into_iter();
                let first = it.next().unwrap().with_complete_fields();
                it.fold(first, |acc, v| merge_records(&acc, &v))
            });
            let first = results.next().unwrap();
            for other in results {
                assert_eq!(first, other, "round {round}: {versions:#?}");
            }
            // Idempotent: merging any input again changes nothing, and the result covers the winner of every key.
            for v in &versions {
                assert_eq!(merge_records(&first, v), first, "round {round}");
                assert_eq!(merge_records(v, &first), first, "round {round}");
            }
            assert_eq!(merge_records(&first, &first), first);
            // Associative on pairs, too: (a·b)·c = a·(b·c).
            let (a, b, c) = (&versions[0], &versions[1], &versions[2]);
            assert_eq!(
                merge_records(&merge_records(a, b), c),
                merge_records(a, &merge_records(b, c)),
                "round {round}"
            );
            // Every field of the result is the newest change any version had of it.
            for (k, s) in first.fields.as_ref().unwrap() {
                let newest = versions
                    .iter()
                    .filter_map(|v| v.field_stamp(k))
                    .max()
                    .unwrap();
                assert_eq!(*s, newest, "round {round}: {k}");
                assert!(s.as_str() <= first.stamp().as_str());
            }
        }
    }
}
