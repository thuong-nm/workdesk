//! Notes (protocol version 2) between two machines on one account: created, edited, pinned, trashed, restored and
//! purged on one shows the same on the other; a big note syncs whole; offline edits of one note converge field by
//! field (the later edit of each field wins, the trash flag included); Claude's edits through the MCP server reach
//! the other machine; and a database whose pull cursor was built by a protocol-1 client (which the server served
//! without notes) gets the notes it never received.

use serde_json::json;
use workdesk_core::notes::{self, NewNote, NotePatch};
use workdesk_core::sync;

use crate::support::{
    assert_converged, live_ids, pull_all, sync_round, two_machines, Cloud, GoogleUser, Mcp,
};

fn titles(ns: &[notes::Note]) -> Vec<&str> {
    ns.iter().map(|n| n.title.as_str()).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_note_created_edited_pinned_and_trashed_on_a_shows_the_same_on_b() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b) = two_machines(&cloud, &GoogleUser::new("ada")).await;

    // Created on A.
    let n = notes::create_note(
        a.store(),
        NewNote {
            title: Some("Họp tuần — 2/12".into()),
            body: Some("# Đã chốt\n\n- [x] Bản 0.1.1 có **Notes**\n- [ ] Gửi biên bản\n".into()),
            pinned: None,
        },
    )
    .unwrap();
    assert!(a.pending() > 0);
    a.sync().await;
    assert_eq!(a.pending(), 0);
    assert!(b.find_note(&n.id).is_none(), "B has not synced yet");
    b.sync().await;
    assert_eq!(b.note(&n.id), a.note(&n.id));
    assert_converged(&a, &b);

    // Edited on B (title and body), pinned on A afterwards: both changes arrive.
    notes::update_note(
        b.store(),
        &n.id,
        NotePatch {
            title: Some("Họp tuần — 3/12".into()),
            body: Some("Biên bản đã gửi.".into()),
            pinned: None,
        },
    )
    .unwrap();
    sync_round(&b, &a).await;
    assert_eq!(a.note(&n.id).title, "Họp tuần — 3/12");
    assert_eq!(a.note(&n.id).body, "Biên bản đã gửi.");
    let second = notes::create_note(
        a.store(),
        NewNote {
            title: Some("Ideas".into()),
            ..Default::default()
        },
    )
    .unwrap();
    notes::update_note(
        a.store(),
        &n.id,
        NotePatch {
            pinned: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    sync_round(&a, &b).await;
    assert_converged(&a, &b);
    assert_eq!(
        titles(&b.notes()),
        ["Họp tuần — 3/12", "Ideas"],
        "the pinned note comes first, also on B"
    );
    assert!(b.note(&n.id).pinned);

    // Trashed on B, restored on A, trashed again and purged on A.
    notes::delete_note(b.store(), &second.id).unwrap();
    sync_round(&b, &a).await;
    assert!(a.note(&second.id).deleted);
    assert_eq!(titles(&a.note_trash()), ["Ideas"]);
    notes::restore_note(a.store(), &second.id).unwrap();
    sync_round(&a, &b).await;
    assert!(!b.note(&second.id).deleted);
    assert_converged(&a, &b);
    notes::delete_note(a.store(), &second.id).unwrap();
    notes::purge_note(a.store(), &second.id).unwrap();
    sync_round(&a, &b).await;
    assert!(b.find_note(&second.id).is_none(), "purged everywhere");
    assert_converged(&a, &b);
    assert_eq!(
        live_ids(&pull_all(&a.client).await, "notes"),
        std::slice::from_ref(&n.id),
        "the server keeps only the live note"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_note_of_almost_1_mib_syncs_whole() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, b) = two_machines(&cloud, &GoogleUser::new("ada")).await;
    // Several big notes in one push: the client splits the push under the request limit, the server splits the pull
    // under its page budget.
    let line = "- [ ] một dòng tiếng Việt với \"dấu ngoặc\", a \\ backslash and a tab\t\n";
    let body = line.repeat((notes::MAX_BODY_BYTES - 100) / line.len());
    assert!(body.len() > 1_000_000 && body.len() <= notes::MAX_BODY_BYTES);
    let mut ids = Vec::new();
    for i in 0..6 {
        let n = notes::create_note(
            a.store(),
            NewNote {
                title: Some(format!("Big {i}")),
                body: Some(body.clone()),
                pinned: None,
            },
        )
        .unwrap();
        ids.push(n.id);
    }
    let pushed = a.sync().await;
    assert_eq!(a.pending(), 0);
    assert!(
        pushed.push_batches >= 2,
        "kept under the request limit: {pushed:?}"
    );
    let pulled = b.sync().await;
    assert!(
        pulled.pull_pages >= 2,
        "the server's page budget: {pulled:?}"
    );
    for id in &ids {
        assert_eq!(b.note(id).body, body);
    }
    assert_converged(&a, &b);

    // Over the limit: refused before it is stored, so it can never block a push.
    let too_big = "x".repeat(notes::MAX_BODY_BYTES + 1);
    let err = notes::update_note(
        a.store(),
        &ids[0],
        NotePatch {
            body: Some(too_big),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "invalid", "{err}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn offline_edits_of_one_note_converge_field_by_field() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b) = two_machines(&cloud, &GoogleUser::new("ada")).await;
    let id = notes::create_note(
        a.store(),
        NewNote {
            title: Some("Shared".into()),
            body: Some("original".into()),
            pinned: None,
        },
    )
    .unwrap()
    .id;
    a.sync().await;
    b.sync().await;

    // Both edit offline; B's edit is later. A syncs first, then B, then A.
    notes::update_note(
        a.store(),
        &id,
        NotePatch {
            body: Some("from A".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let later = notes::update_note(
        b.store(),
        &id,
        NotePatch {
            body: Some("from B".into()),
            ..Default::default()
        },
    )
    .unwrap();
    sync_round(&a, &b).await;
    assert_converged(&a, &b);
    assert_eq!(a.note(&id), later, "B's later version wins");

    // A trash on one side against a later edit of the title on the other: different fields, so both are kept. The
    // note stays in the trash, with B's title (and B's later `updated_at`).
    notes::delete_note(a.store(), &id).unwrap();
    let edited = notes::update_note(
        b.store(),
        &id,
        NotePatch {
            title: Some("Edited after the trash".into()),
            ..Default::default()
        },
    )
    .unwrap();
    sync_round(&a, &b).await;
    assert_converged(&a, &b);
    let note = a.note(&id);
    assert_eq!(
        note,
        notes::Note {
            deleted: true,
            ..edited
        }
    );
    assert!(note.deleted);
    assert_eq!(note.title, "Edited after the trash");
    assert!(a.notes().is_empty() && b.notes().is_empty());
    assert_eq!(b.note_trash(), vec![note]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn notes_written_by_claude_through_mcp_reach_the_other_machine() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (a, mut b) = two_machines(&cloud, &GoogleUser::new("ada")).await;

    let mut mcp = Mcp::start(&a);
    let created = mcp.call(
        "notes_create",
        json!({ "title": "Meeting notes", "body": "## Decisions\n\n- Ship notes", "pinned": true }),
    );
    let id = created["id"].as_str().expect("id").to_string();
    mcp.call(
        "notes_update",
        json!({ "note": id, "append": "- Write the release notes" }),
    );
    assert!(
        a.pending() > 0,
        "the MCP server's writes are stamped for sync"
    );
    a.sync().await;
    b.sync().await;
    let on_b = b.note(&id);
    assert_eq!(on_b.title, "Meeting notes");
    assert_eq!(
        on_b.body,
        "## Decisions\n\n- Ship notes\n\n- Write the release notes"
    );
    assert!(on_b.pinned);

    // B edits it; Claude on A reads B's text after A syncs.
    notes::update_note(
        b.store(),
        &id,
        NotePatch {
            body: Some("Rewritten on B".into()),
            ..Default::default()
        },
    )
    .unwrap();
    b.sync().await;
    a.sync().await;
    let got = mcp.call("notes_get", json!({ "note": "meeting notes" }));
    assert_eq!(got["body"], "Rewritten on B");
    mcp.finish();
    assert_converged(&a, &b);
}

/// A machine that ran a protocol-1 Workdesk while another machine already wrote notes: the server served it without
/// notes and its pull cursor moved past them. Once it runs a newer protocol (now 3), its first cycle pulls again from 0
/// and gets every note, without conflicts or anything to push.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cursor_left_by_a_protocol_1_client_is_pulled_again_and_gets_the_notes() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, b) = two_machines(&cloud, &GoogleUser::new("ada")).await;
    for title in ["First", "Second"] {
        notes::create_note(
            a.store(),
            NewNote {
                title: Some(title.into()),
                body: Some(format!("{title} body")),
                pinned: None,
            },
        )
        .unwrap();
    }
    a.sync().await;
    let latest = pull_all(&a.client)
        .await
        .iter()
        .filter_map(|r| r.server_seq)
        .max()
        .expect("records on the server");

    // What a protocol-1 Workdesk on B leaves behind: a cursor past the notes (the server never sent them) and no
    // `pull_protocol` (version 1 did not write it).
    assert!(b.notes().is_empty());
    {
        let conn = rusqlite::Connection::open(b.account_db()).unwrap();
        conn.execute(
            "UPDATE sync_state SET value = ?1 WHERE key = ?2",
            rusqlite::params![latest.to_string(), sync::state::LAST_PULLED_SEQ],
        )
        .unwrap();
        conn.execute(
            "DELETE FROM sync_state WHERE key = ?1",
            [sync::state::PULL_PROTOCOL],
        )
        .unwrap();
    }
    assert_eq!(sync::state::pull_protocol(&b_store(&b)).unwrap(), 1);

    let report = b.sync().await;
    // Sorted: both notes can be created in the same millisecond, and the list's order then depends on their ids.
    let notes_on_b = b.notes();
    let mut got = titles(&notes_on_b);
    got.sort_unstable();
    assert_eq!(got, ["First", "Second"]);
    assert_eq!(
        (report.pushed, report.merged, report.rejected),
        (0, 0, 0),
        "{report:?}"
    );
    assert_eq!(
        b.pending(),
        0,
        "re-pulling known records leaves nothing to push"
    );
    assert_eq!(
        sync::state::pull_protocol(&b_store(&b)).unwrap(),
        sync::PROTOCOL_VERSION
    );
    assert_converged(&a, &b);

    // The next cycle continues from the cursor (no second full pull).
    let again = b.sync().await;
    assert_eq!(again.applied, 0, "{again:?}");
}

/// A second connection to B's active database (the machine's own one is behind `&mut`).
fn b_store(b: &crate::support::Machine) -> workdesk_core::Store {
    workdesk_core::Store::open(&b.account_db()).unwrap()
}
