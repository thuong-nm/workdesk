//! Drawings through the sync engine (`docs/sync-protocol.md`, protocol version 5): entities `drawings` and
//! `drawing_elements`, the per-field merge of one element edited on two devices, erasing, purges that take the
//! elements along, and the copy of the local profile's drawings at the first sign-in.

mod support;

use serde_json::json;
use support::{assert_same_data, device, device_with, local_db, Device, FakeServer};
use workdesk_core::drawings::{self, ElementChanges, ElementInput, ElementKind, NewDrawing};
use workdesk_core::sync::{self, copy_local_into_account, set_pending_import, SYNCED_TABLES};
use workdesk_core::Store;

fn box_(id: &str, key: &str, x: i64, text: &str) -> ElementInput {
    ElementInput {
        id: id.into(),
        kind: ElementKind::Shape,
        shape: "rect".into(),
        sort_key: key.into(),
        group_id: String::new(),
        geometry: json!({"x": x, "y": 0, "w": 160, "h": 60}),
        style: json!({"stroke": "ink", "fill": "blue", "seed": 3}),
        text: text.into(),
        binding: json!({}),
        deleted: false,
    }
}

fn arrow(id: &str, from: &str, to: &str) -> ElementInput {
    ElementInput {
        id: id.into(),
        kind: ElementKind::Connector,
        shape: String::new(),
        sort_key: "z".into(),
        group_id: String::new(),
        geometry: json!({"points": [[160, 30], [300, 30]]}),
        style: json!({"stroke": "ink", "end": "arrow"}),
        text: String::new(),
        binding: json!({"from": {"element": from}, "to": {"element": to}, "route": "straight"}),
        deleted: false,
    }
}

fn upsert(elements: Vec<ElementInput>) -> ElementChanges {
    ElementChanges {
        upserts: elements,
        erase: Vec::new(),
    }
}

fn new(title: &str) -> NewDrawing {
    NewDrawing {
        title: Some(title.into()),
        pinned: None,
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

#[tokio::test]
async fn drawings_travel_and_one_element_edited_on_two_devices_keeps_both_edits() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let mut b = device(&server);
    a.sync().await;
    b.sync().await;

    let d = drawings::create_drawing(&mut a.app, new("Kiến trúc")).unwrap();
    drawings::apply_elements(
        &mut a.app,
        &d.id,
        upsert(vec![
            box_("api", "V", 0, "API"),
            box_("db", "W", 300, "Postgres"),
            arrow("link", "api", "db"),
        ]),
    )
    .unwrap();
    let rep = a.sync().await;
    assert_eq!(rep.accepted, 4, "{rep:?}");
    let rec = server.record("drawing_elements", "api").unwrap();
    assert_eq!(rec.workspace_id, server.workspace_id);
    let data = rec.data.unwrap();
    assert_eq!(data["drawing_id"], d.id.as_str());
    // JSON properties travel as JSON, not as strings.
    assert_eq!(data["geometry"]["w"], 160);
    assert_eq!(data["binding"], json!({}));

    b.sync().await;
    assert_eq!(
        drawings::get_drawing(&b.app, &d.id).unwrap(),
        drawings::get_drawing(&a.app, &d.id).unwrap()
    );

    // Offline: A moves "api", B renames it. Both edits survive (separate fields).
    drawings::apply_elements(&mut a.app, &d.id, upsert(vec![box_("api", "V", 40, "API")])).unwrap();
    drawings::apply_elements(
        &mut b.app,
        &d.id,
        upsert(vec![box_("api", "V", 0, "API gateway")]),
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    a.sync().await;
    for dev in [&a, &b] {
        let api = drawings::list_elements(&dev.app, &d.id)
            .unwrap()
            .into_iter()
            .find(|e| e.id == "api")
            .unwrap();
        assert_eq!(api.geometry["x"], 40);
        assert_eq!(api.text, "API gateway");
    }
    assert_eq!(dirty(&a), 0);
    assert_eq!(dirty(&b), 0);
    assert_same_data(&a, &b);

    // Erasing "db" on B erases its arrow too, on A as well.
    let erased = drawings::apply_elements(
        &mut b.app,
        &d.id,
        ElementChanges {
            upserts: Vec::new(),
            erase: vec!["db".into()],
        },
    )
    .unwrap()
    .erased;
    assert_eq!(erased, ["db", "link"]);
    b.sync().await;
    a.sync().await;
    let ids: Vec<String> = drawings::list_elements(&a.app, &d.id)
        .unwrap()
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, ["api"]);

    // A purge on A deletes the drawing and its elements on B, and B pushes nothing back.
    drawings::delete_drawing(&mut a.app, &d.id).unwrap();
    drawings::purge_drawing(&mut a.app, &d.id).unwrap();
    a.sync().await;
    assert!(server.record("drawings", &d.id).unwrap().is_purge());
    assert!(server.record("drawing_elements", "api").unwrap().is_purge());
    b.sync().await;
    assert!(drawings::get_drawing(&b.app, &d.id).is_err());
    assert_eq!(b.count("SELECT count(*) FROM drawing_elements"), 0);
    assert_eq!(dirty(&b), 0);
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn an_element_pulled_before_its_drawing_is_applied_after_it() {
    let server = FakeServer::new();
    let mut a = device(&server);
    // One record per pull page: the element's page comes before the drawing's newer version.
    let b = device_with(&server, 1);
    a.sync().await;
    b.sync().await;
    let d = drawings::create_drawing(&mut a.app, new("Sketch")).unwrap();
    drawings::apply_elements(&mut a.app, &d.id, upsert(vec![box_("x", "V", 0, "")])).unwrap();
    a.sync().await;
    drawings::update_drawing(
        &mut a.app,
        &d.id,
        drawings::DrawingPatch {
            title: Some("Sketch 2".into()),
            ..Default::default()
        },
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(b.inbox(), 0);
    assert_eq!(
        drawings::get_drawing(&b.app, &d.id).unwrap().elements.len(),
        1
    );
    assert_eq!(
        drawings::get_drawing(&b.app, &d.id).unwrap().drawing.title,
        "Sketch 2"
    );
}

#[tokio::test]
async fn local_drawings_are_copied_at_the_first_sign_in_once() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let mut local = Store::open(&local_db(a.dir.path())).unwrap();
    let d = drawings::create_drawing(&mut local, new("Ý tưởng")).unwrap();
    drawings::apply_elements(
        &mut local,
        &d.id,
        upsert(vec![box_("p", "V", 0, "Một"), box_("q", "W", 200, "Hai")]),
    )
    .unwrap();
    drawings::apply_elements(
        &mut local,
        &d.id,
        ElementChanges {
            upserts: Vec::new(),
            erase: vec!["q".into()],
        },
    )
    .unwrap();
    let summary = sync::local_summary(&local).unwrap();
    assert_eq!(summary.drawings, 1);
    assert!(summary.has_data());

    set_pending_import(&mut a.app, true).unwrap();
    let rep = a.sync().await;
    let imported = rep.imported.expect("the import ran after the first pull");
    assert_eq!((imported.drawings_copied, imported.elements_copied), (1, 2));
    assert_eq!(sync::pending_changes(&a.app).unwrap(), 0, "pushed");
    assert_eq!(
        drawings::get_drawing(&a.app, &d.id).unwrap(),
        drawings::get_drawing(&local, &d.id).unwrap()
    );
    // The erased element came along, still erased (an undo can bring it back).
    assert_eq!(
        a.count("SELECT count(*) FROM drawing_elements WHERE id = 'q' AND deleted = 1"),
        1
    );
    let again = copy_local_into_account(&local, &mut a.app).unwrap();
    assert_eq!((again.drawings_copied, again.drawings_skipped), (0, 1));
    assert_eq!(again.elements_copied, 0);
}
