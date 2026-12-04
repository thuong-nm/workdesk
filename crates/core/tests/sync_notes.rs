//! Notes through the sync engine (`docs/sync-protocol.md`, protocol version 2): entity `notes`, last writer wins,
//! trash and purges, large bodies in size-limited pushes, and the full re-pull of a cursor built with protocol 1.

mod support;

use support::{assert_same_data, device, device_with, Device, FakeServer};
use workdesk_core::board::{self, NewTask};
use workdesk_core::notes::{self, NewNote, Note, NotePatch, MAX_BODY_BYTES};
use workdesk_core::sync::{self, engine::MAX_BATCH_BYTES, SYNCED_TABLES};
use workdesk_core::Error;

fn note(title: &str, body: &str) -> NewNote {
    NewNote {
        title: Some(title.into()),
        body: Some(body.into()),
        pinned: None,
    }
}

fn body(text: &str) -> NotePatch {
    NotePatch {
        body: Some(text.into()),
        ..Default::default()
    }
}

/// Rows still waiting to be pushed, purges included.
fn dirty(d: &Device) -> i64 {
    SYNCED_TABLES
        .iter()
        .map(|t| d.count(&format!("SELECT count(*) FROM {t} WHERE dirty = 1")))
        .sum::<i64>()
        + d.count("SELECT count(*) FROM sync_purged")
}

/// Leaves the account database as a protocol-1 build would have: the notes it was never sent are missing (written
/// without stamping, as the engine does) and the cursor's protocol is not recorded.
fn as_protocol_1(d: &Device) {
    let raw = rusqlite::Connection::open(&d.path).unwrap();
    let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8;
    raw.create_scalar_function("wd_sync_suppressed", 0, flags, |_| Ok(1))
        .unwrap();
    raw.create_scalar_function("wd_sync_hlc", 1, flags, |_| Ok(String::new()))
        .unwrap();
    raw.execute_batch(
        "DELETE FROM notes;
         DELETE FROM sync_state WHERE key = 'pull_protocol';",
    )
    .unwrap();
}

#[tokio::test]
async fn notes_travel_between_devices() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let mut b = device(&server);
    a.sync().await;
    b.sync().await;
    assert_eq!(
        a.state("pull_protocol").as_deref(),
        Some(workdesk_core::sync::PROTOCOL_VERSION.to_string().as_str())
    );

    // Create on A, with a pinned one.
    let n = notes::create_note(&mut a.app, note("Trip to Huế", "# Day 1\n- train\n")).unwrap();
    let pinned = notes::create_note(
        &mut a.app,
        NewNote {
            pinned: Some(true),
            ..note("Inbox", "")
        },
    )
    .unwrap();
    assert_eq!(sync::pending_changes(&a.app).unwrap(), 2);
    let rep = a.sync().await;
    assert_eq!(rep.accepted, 2);
    let rec = server.record("notes", &n.id).unwrap();
    assert_eq!(rec.workspace_id, server.workspace_id);
    assert_eq!(rec.data.as_ref().unwrap()["body"], "# Day 1\n- train\n");
    assert_eq!(
        server.record("notes", &pinned.id).unwrap().data.unwrap()["pinned"],
        1
    );
    b.sync().await;
    assert_eq!(notes::get_note(&b.app, &n.id).unwrap(), n);
    assert_eq!(notes::get_note(&b.app, &pinned.id).unwrap(), pinned);

    // Edit and unpin on B.
    let edited = notes::update_note(
        &mut b.app,
        &n.id,
        NotePatch {
            title: Some("Trip to Huế (May)".into()),
            body: Some("# Day 1\n- train\n- hotel\n".into()),
            pinned: None,
        },
    )
    .unwrap();
    let unpinned = notes::update_note(
        &mut b.app,
        "Inbox",
        NotePatch {
            pinned: Some(false),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(unpinned.updated_at, pinned.updated_at);
    b.sync().await;
    a.sync().await;
    assert_eq!(notes::get_note(&a.app, &n.id).unwrap(), edited);
    assert_eq!(notes::get_note(&a.app, &pinned.id).unwrap(), unpinned);

    // Trash on A reaches B, restore on B reaches A.
    notes::delete_note(&mut a.app, &n.id).unwrap();
    a.sync().await;
    b.sync().await;
    assert!(notes::get_note(&b.app, &n.id).unwrap().deleted);
    assert_eq!(notes::list_note_trash(&b.app).unwrap().len(), 1);
    notes::restore_note(&mut b.app, &n.id).unwrap();
    b.sync().await;
    a.sync().await;
    assert!(!notes::get_note(&a.app, &n.id).unwrap().deleted);

    // A purge on B deletes it on A too.
    notes::delete_note(&mut b.app, &n.id).unwrap();
    notes::purge_note(&mut b.app, &n.id).unwrap();
    assert_eq!(sync::pending_changes(&b.app).unwrap(), 1);
    b.sync().await;
    assert!(server.record("notes", &n.id).unwrap().is_purge());
    let rep = a.sync().await;
    assert_eq!(rep.purged, 1);
    assert!(matches!(
        notes::get_note(&a.app, &n.id),
        Err(Error::NotFound { .. })
    ));
    assert_same_data(&a, &b);
    for d in [&a, &b] {
        assert_eq!(sync::pending_changes(&d.app).unwrap(), 0);
    }
}

#[tokio::test]
async fn the_last_edit_of_a_note_wins_in_either_order() {
    for a_first in [true, false] {
        let server = FakeServer::new();
        let mut a = device(&server);
        let mut b = device(&server);
        a.sync().await;
        let n = notes::create_note(&mut a.app, note("Shared", "v1")).unwrap();
        a.sync().await;
        b.sync().await;

        // Both edit offline; B's edit is the later one.
        notes::update_note(&mut a.app, &n.id, body("from A")).unwrap();
        let from_b = notes::update_note(&mut b.app, &n.id, body("from B")).unwrap();
        let (first, second) = if a_first { (&a, &b) } else { (&b, &a) };
        first.sync().await;
        let rep = second.sync().await;
        if !a_first {
            // A's body is older than B's: the server keeps B's and sends its result back to merge.
            assert_eq!((rep.merged, rep.rejected), (1, 0), "{rep:?}");
        }
        first.sync().await;
        second.sync().await;
        assert_same_data(&a, &b);
        for d in [&a, &b] {
            assert_eq!(notes::get_note(&d.app, &n.id).unwrap(), from_b);
            assert_eq!(sync::pending_changes(&d.app).unwrap(), 0);
        }
    }
}

#[tokio::test]
async fn a_purge_loses_to_a_later_edit_in_the_trash() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let mut b = device(&server);
    a.sync().await;
    let n = notes::create_note(&mut a.app, note("Maybe", "")).unwrap();
    notes::delete_note(&mut a.app, &n.id).unwrap();
    a.sync().await;
    b.sync().await;
    notes::purge_note(&mut a.app, &n.id).unwrap();
    notes::restore_note(&mut b.app, &n.id).unwrap(); // later: wins
    a.sync().await;
    b.sync().await;
    a.sync().await;
    for d in [&a, &b] {
        assert!(!notes::get_note(&d.app, &n.id).unwrap().deleted);
        assert_eq!(d.count("SELECT count(*) FROM sync_purged"), 0);
    }
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn large_notes_are_pushed_in_requests_under_four_mib() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    // Bodies at the limit; quotes and newlines take two bytes each in JSON.
    let mut made: Vec<Note> = Vec::new();
    for i in 0..7 {
        let text = if i % 2 == 0 {
            "x".repeat(MAX_BODY_BYTES)
        } else {
            "\"\n".repeat(MAX_BODY_BYTES / 2)
        };
        made.push(notes::create_note(&mut a.app, note(&format!("Big {i}"), &text)).unwrap());
    }
    server.state().push_bytes.clear();
    let rep = a.sync().await;
    assert_eq!(rep.accepted, 7, "{rep:?}");
    assert_eq!(rep.skipped, 0);
    assert!(rep.push_batches >= 4, "{rep:?}");
    let sizes = server.state().push_bytes.clone();
    assert_eq!(sizes.len(), rep.push_batches);
    assert!(sizes.iter().all(|&b| b <= MAX_BATCH_BYTES), "{sizes:?}");
    assert_eq!(sync::pending_changes(&a.app).unwrap(), 0);

    let b = device(&server);
    b.sync().await;
    for n in &made {
        assert_eq!(&notes::get_note(&b.app, &n.id).unwrap(), n);
    }
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn a_cursor_from_protocol_1_is_pulled_again_without_conflicts() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    board::create_task(
        &mut a.app,
        None,
        NewTask {
            title: "A task".into(),
            assignees: vec!["An".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let kept = notes::create_note(&mut a.app, note("Kept", "body")).unwrap();
    let trashed = notes::create_note(&mut a.app, note("Trashed", "")).unwrap();
    notes::delete_note(&mut a.app, &trashed.id).unwrap();
    let purged = notes::create_note(&mut a.app, note("Purged", "")).unwrap();
    a.sync().await;
    notes::delete_note(&mut a.app, &purged.id).unwrap();
    notes::purge_note(&mut a.app, &purged.id).unwrap();
    a.sync().await;

    // B was a protocol-1 client: its cursor is past every record, but it was never sent the notes.
    let b = device(&server);
    b.sync().await;
    as_protocol_1(&b);
    assert_eq!(b.count("SELECT count(*) FROM notes"), 0);
    let cursor = server.seq();
    assert_eq!(
        b.state("last_pulled_seq").as_deref(),
        Some(cursor.to_string().as_str())
    );
    assert_eq!(dirty(&b), 0);

    // The upgraded client pulls everything again.
    let calls = server.state().pull_log.len();
    let rep = b.sync().await;
    assert_eq!(server.state().pull_log[calls], 0, "pulled from the start");
    assert_eq!(rep.pushed, 0);
    assert_eq!(rep.rejected, 0);
    assert_eq!(rep.applied, 2, "the two notes it never had: {rep:?}");
    assert_eq!(rep.skipped, 0);
    assert_eq!(rep.parked, 0);
    assert!(rep.clean > 0, "known records only marked clean: {rep:?}");
    assert_eq!(dirty(&b), 0, "nothing to push");
    assert_eq!(sync::pending_changes(&b.app).unwrap(), 0);
    assert_eq!(b.inbox(), 0);
    assert_eq!(
        b.state("pull_protocol").as_deref(),
        Some(workdesk_core::sync::PROTOCOL_VERSION.to_string().as_str())
    );
    assert_eq!(notes::get_note(&b.app, &kept.id).unwrap(), kept);
    assert!(notes::get_note(&b.app, &trashed.id).unwrap().deleted);
    assert!(notes::get_note(&b.app, &purged.id).is_err());
    assert_same_data(&a, &b);

    // Once is enough: the next cycle pulls from the cursor.
    let calls = server.state().pull_log.len();
    let rep = b.sync().await;
    let seq = server.seq();
    assert_eq!(server.state().pull_log[calls], seq);
    assert!(!rep.changed_anything(), "{rep:?}");
}

#[tokio::test]
async fn an_interrupted_re_pull_resumes_from_its_new_cursor() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    for i in 0..4 {
        notes::create_note(&mut a.app, note(&format!("Note {i}"), "")).unwrap();
    }
    a.sync().await;

    let b = device_with(&server, 3);
    b.sync().await;
    as_protocol_1(&b);
    // One page arrives, then the connection drops.
    server.state().fail_pulls_after = Some(1);
    let err = b.engine.sync_once().await.unwrap_err();
    assert_eq!(err.code(), "offline");
    let cursor: i64 = b.state("last_pulled_seq").unwrap().parse().unwrap();
    assert!(cursor > 0 && cursor < server.seq(), "{cursor}");
    assert_eq!(
        b.state("pull_protocol").as_deref(),
        Some(workdesk_core::sync::PROTOCOL_VERSION.to_string().as_str())
    );
    assert_eq!(b.inbox(), 3, "the first page is staged");

    server.state().fail_pulls_after = None;
    let calls = server.state().pull_log.len();
    b.sync().await;
    assert_eq!(
        server.state().pull_log[calls],
        cursor,
        "resumes, no restart"
    );
    assert_eq!(b.count("SELECT count(*) FROM notes"), 4);
    assert_eq!(dirty(&b), 0);
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn notes_written_by_another_connection_are_pushed() {
    // The MCP server writes through its own connection to the active account database.
    let server = FakeServer::new();
    let a = device(&server);
    a.sync().await;
    let mut mcp = workdesk_core::Store::open(&a.path).unwrap();
    let n = notes::create_note(&mut mcp, note("From Claude", "Summary of the call")).unwrap();
    let rep = a.sync().await;
    assert_eq!(rep.accepted, 1);
    assert_eq!(
        server.record("notes", &n.id).unwrap().data.unwrap()["title"],
        "From Claude"
    );
}
