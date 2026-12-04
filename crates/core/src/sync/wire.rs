//! Sync wire types (`docs/sync-protocol.md` → Sync endpoints, Projects; `snake_case` JSON).

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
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
    /// Protocol 3: the stamp (`"<hlc>/<device_id>"`) of each key of `data` and of `"deleted"`. A key it does not name
    /// has the record's stamp (see [`super::fields`]). Sent complete for records with `data`; omitted when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<BTreeMap<String, String>>,
    pub version: i64,
    pub hlc: String,
    pub deleted: bool,
    pub device_id: String,
    /// Set by the server (pull, merged, rejected).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_seq: Option<i64>,
    /// Set by the server (pull, merged, rejected): when it stored this version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
    /// Protocol 4, a developer's pull: a record this account may not see (no `data`, no `fields`). The client
    /// removes its copy, if any, without pushing anything (`docs/sync-protocol.md` → Roles).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

impl SyncRecord {
    /// `true` for a purge record (`data: null`, not [`hidden`](Self::hidden)).
    pub fn is_purge(&self) -> bool {
        self.data.is_none() && !self.hidden
    }
}

/// `POST /v1/sync/push` body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushRequest {
    pub records: Vec<SyncRecord>,
}

/// The pushed version won everything it sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushAccepted {
    pub entity: String,
    pub id: String,
    pub server_seq: i64,
}

/// Some or all of the stored version won: the client applies `server_record` like a pulled record (merging it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushMerged {
    pub entity: String,
    pub id: String,
    pub server_record: SyncRecord,
}

/// The change is not allowed (an editor renaming a project, deleting a project's `workspaces` record): the client
/// replaces its row with `server_record` as it is, without merging.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushRejected {
    pub entity: String,
    pub id: String,
    pub server_record: SyncRecord,
}

/// The caller may not write that workspace (`reason: "not_member"`): nothing was stored; the client leaves the row as
/// it is and refreshes its projects.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushRefused {
    pub entity: String,
    pub id: String,
    pub workspace_id: String,
    #[serde(default)]
    pub reason: String,
}

/// `POST /v1/sync/push` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PushResponse {
    #[serde(default)]
    pub accepted: Vec<PushAccepted>,
    #[serde(default)]
    pub merged: Vec<PushMerged>,
    #[serde(default)]
    pub rejected: Vec<PushRejected>,
    #[serde(default)]
    pub refused: Vec<PushRefused>,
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

/// A member's role in a project (`docs/sync-protocol.md` → Projects → Roles).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Registered the project: renames it, changes its code and icon, invites and removes members, gives them their
    /// role and deletes it. Exactly one.
    Owner,
    /// Changes every task and the board itself (columns, types, people, custom fields); may leave. Protocol 3 calls
    /// it `editor`, which still reads as this.
    #[default]
    #[serde(alias = "editor")]
    Manager,
    /// Sees and changes only the tasks assigned to it, creates tasks (assigned to it), never deletes a task or
    /// changes the board; may leave. An unknown role reads as this one: the least a member may do.
    #[serde(other)]
    Developer,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Manager => "manager",
            Role::Developer => "developer",
        }
    }

    /// A stored role: `editor` (before protocol 4) is a manager; anything unknown a developer.
    pub fn parse(s: &str) -> Role {
        match s {
            "owner" => Role::Owner,
            "manager" | "editor" => Role::Manager,
            _ => Role::Developer,
        }
    }
}

fn null_as_empty<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

/// A member of a project, as the server lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerMember {
    pub user_id: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub name: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub email: String,
    pub role: Role,
    #[serde(default)]
    pub joined_at: i64,
}

/// A pending invitation of a project, as its members see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInvite {
    pub email: String,
    #[serde(default)]
    pub invited_at: i64,
    /// The role joining gives (protocol 4; a manager before).
    #[serde(default)]
    pub role: Role,
}

/// A project as the caller sees it (`docs/sync-protocol.md` → Projects → Objects).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerProject {
    /// = the project's `workspace_id`.
    pub id: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub name: String,
    /// The caller's role.
    pub role: Role,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub owner_id: String,
    /// The owner first, then by `joined_at`.
    #[serde(default)]
    pub members: Vec<ServerMember>,
    /// Pending, oldest first.
    #[serde(default)]
    pub invites: Vec<ServerInvite>,
    #[serde(default)]
    pub created_at: i64,
}

/// Who sent an invitation.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct InvitedBy {
    #[serde(default, deserialize_with = "null_as_empty")]
    pub name: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub email: String,
}

/// An invitation addressed to the caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInvitation {
    pub project_id: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub project_name: String,
    #[serde(default)]
    pub invited_by: InvitedBy,
    #[serde(default)]
    pub invited_at: i64,
    /// The role joining gives (protocol 4; a manager before).
    #[serde(default)]
    pub role: Role,
}

/// `GET /v1/projects` response.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProjectList {
    #[serde(default)]
    pub projects: Vec<ServerProject>,
    #[serde(default)]
    pub invitations: Vec<ServerInvitation>,
}

/// One event of `GET /v1/notifications`: something another member did that concerns this account. Fields a kind does
/// not use are `null` on the wire (empty here).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerNotification {
    pub seq: i64,
    /// `task_assigned`, `role_changed` or `removed_from_project`; a client ignores a kind it does not know.
    pub kind: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub project_id: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub project_name: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub task_id: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub task_title: String,
    /// `role_changed`: the new role (`owner`, `manager`, `developer`).
    #[serde(default, deserialize_with = "null_as_empty")]
    pub role: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub actor_name: String,
    /// Milliseconds since the Unix epoch.
    #[serde(default)]
    pub created_at: i64,
}

/// `GET /v1/notifications` response: events after the requested `seq`, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NotificationPage {
    #[serde(default)]
    pub notifications: Vec<ServerNotification>,
    /// More events follow this page.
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
        assert_eq!(r.fields, None);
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
        assert!(out.get("fields").is_none(), "omitted when there are none");
        assert_eq!(out["workspace_id"], "w");
    }

    #[test]
    fn push_outcomes_and_projects_read_the_wire_names() {
        let resp: PushResponse = serde_json::from_str(
            r#"{"accepted":[],"merged":[{"entity":"board_tasks","id":"t","server_record":{"entity":"board_tasks",
            "id":"t","workspace_id":"w","data":{"title":"x"},"fields":{"title":"001731340800000-00007/d",
            "deleted":"001731340800000-00007/d"},"version":3,"hlc":"001731340800000-00007","deleted":false,
            "device_id":"d","server_seq":4,"updated_at":1}}],
            "refused":[{"entity":"notes","id":"n","workspace_id":"p","reason":"not_member"}]}"#,
        )
        .unwrap();
        assert!(resp.rejected.is_empty());
        assert_eq!(
            resp.merged[0].server_record.fields.as_ref().unwrap().len(),
            2
        );
        assert_eq!(resp.refused[0].reason, "not_member");
        let list: ProjectList = serde_json::from_str(
            r#"{"projects":[{"id":"p","name":"Website","role":"editor","owner_id":"u1",
            "members":[{"user_id":"u1","name":null,"email":"a@x.com","role":"owner","joined_at":1},
                       {"user_id":"u2","name":"Bo","email":"b@x.com","role":"admin","joined_at":2}],
            "invites":[{"email":"c@x.com","invited_at":3}],"created_at":1}],
            "invitations":[{"project_id":"q","project_name":"Shop","invited_by":{"name":"Ada","email":"a@x.com"},
            "invited_at":5}]}"#,
        )
        .unwrap();
        let p = &list.projects[0];
        assert_eq!(p.role, Role::Manager, "editor is the old name of manager");
        assert_eq!(p.members[0].name, "");
        assert_eq!(
            p.members[1].role,
            Role::Developer,
            "unknown roles read as developer"
        );
        assert_eq!(p.invites[0].role, Role::Manager);
        assert_eq!(list.invitations[0].role, Role::Manager);
        for (wire, role) in [
            ("owner", Role::Owner),
            ("manager", Role::Manager),
            ("developer", Role::Developer),
        ] {
            assert_eq!(Role::parse(wire), role);
            assert_eq!(role.as_str(), wire);
        }
        assert_eq!(Role::parse("editor"), Role::Manager);
        assert_eq!(list.invitations[0].invited_by.name, "Ada");
    }
}
