//! Sync wire types (`docs/sync-protocol.md` → Sync endpoints; `snake_case` JSON).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One record as pushed by a client or returned by the server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncRecord {
    /// A table name from [`super::SYNCED_TABLES`].
    pub entity: String,
    pub id: String,
    pub workspace_id: String,
    /// The row's fields (see the protocol's entity table). `None` (`null`) = purged (deleted for good).
    pub data: Option<Value>,
    pub version: i64,
    pub hlc: String,
    pub deleted: bool,
    pub device_id: String,
    /// Set by the server (pull, rejected).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_seq: Option<i64>,
    /// Set by the server (pull, rejected): when it stored this version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
}

impl SyncRecord {
    /// `true` for a purge record (`data: null`).
    pub fn is_purge(&self) -> bool {
        self.data.is_none()
    }
}

/// `POST /v1/sync/push` body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushRequest {
    pub records: Vec<SyncRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushAccepted {
    pub entity: String,
    pub id: String,
    pub server_seq: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushRejected {
    pub entity: String,
    pub id: String,
    pub server_record: SyncRecord,
}

/// `POST /v1/sync/push` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PushResponse {
    #[serde(default)]
    pub accepted: Vec<PushAccepted>,
    #[serde(default)]
    pub rejected: Vec<PushRejected>,
}

/// `GET /v1/sync/pull` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PullResponse {
    #[serde(default)]
    pub records: Vec<SyncRecord>,
    pub next_seq: i64,
    #[serde(default)]
    pub has_more: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_use_the_wire_field_names() {
        let json = r#"{"entity":"board_tasks","id":"t","workspace_id":"w","data":null,"version":2,
            "hlc":"001731340800000-00000","deleted":true,"device_id":"d","server_seq":7,"updated_at":1}"#;
        let r: SyncRecord = serde_json::from_str(json).unwrap();
        assert!(r.is_purge());
        assert_eq!(r.server_seq, Some(7));
        let out = serde_json::to_value(SyncRecord {
            server_seq: None,
            updated_at: None,
            ..r
        })
        .unwrap();
        assert!(
            out.get("server_seq").is_none(),
            "clients don't send server fields"
        );
        assert_eq!(out["workspace_id"], "w");
    }
}
