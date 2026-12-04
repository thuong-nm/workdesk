use serde_json::json;

use super::*;
use crate::search::{search, ObjectKind, SearchQuery};
use crate::{Error, Result, Store};

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

fn drawing(s: &mut Store, title: &str) -> Drawing {
    create_drawing(
        s,
        NewDrawing {
            title: Some(title.into()),
            pinned: None,
        },
    )
    .unwrap()
}

fn shape(id: &str, key: &str, text: &str) -> ElementInput {
    ElementInput {
        id: id.into(),
        kind: ElementKind::Shape,
        shape: "rect".into(),
        sort_key: key.into(),
        group_id: String::new(),
        geometry: json!({"x": 0, "y": 0, "w": 160, "h": 60}),
        style: json!({"stroke": "ink", "fill": "yellow", "roughness": 1, "seed": 7}),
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
        geometry: json!({"points": [[0, 0], [100, 0]]}),
        style: json!({"stroke": "blue", "end": "arrow"}),
        text: String::new(),
        binding: json!({"from": {"element": from, "side": "auto"}, "to": {"element": to}, "route": "elbow"}),
        deleted: false,
    }
}

fn upsert(elements: Vec<ElementInput>) -> ElementChanges {
    ElementChanges {
        upserts: elements,
        erase: Vec::new(),
    }
}

fn erase(ids: &[&str]) -> ElementChanges {
    ElementChanges {
        upserts: Vec::new(),
        erase: ids.iter().map(|s| s.to_string()).collect(),
    }
}

fn ids(elements: &[Element]) -> Vec<&str> {
    elements.iter().map(|e| e.id.as_str()).collect()
}

fn invalid(r: Result<AppliedChanges>) -> String {
    match r {
        Err(Error::Invalid(m)) => m,
        other => panic!("expected Invalid, got {other:?}"),
    }
}

/// `(hlc, version, dirty)` of an element's row.
fn stamp(s: &Store, id: &str) -> (String, i64, i64) {
    s.conn()
        .query_row(
            "SELECT hlc, version, dirty FROM drawing_elements WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
}

/// `(hlc, version, updated_at)` of a drawing's row.
fn drawing_stamp(s: &Store, id: &str) -> (String, i64, i64) {
    s.conn()
        .query_row(
            "SELECT hlc, version, updated_at FROM drawings WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
}

#[test]
fn create_list_rename_pin_and_find_by_title() {
    let mut s = store();
    let a = drawing(&mut s, "  Kiến   trúc\nsync ");
    assert_eq!(a.title, "Kiến trúc sync");
    assert_eq!(a.element_count, 0);
    let b = create_drawing(&mut s, NewDrawing::default()).unwrap();
    assert_eq!(b.title, UNTITLED);
    // By exact title, case-insensitive; by id.
    assert_eq!(resolve_drawing(&s, "kiến trúc SYNC").unwrap().id, a.id);
    assert_eq!(get_drawing(&s, &b.id).unwrap().drawing.id, b.id);
    match resolve_drawing(&s, "Kien truc") {
        Err(Error::NotFound { available, .. }) => assert!(available.contains(&a.title)),
        other => panic!("{other:?}"),
    }
    let pinned = update_drawing(
        &mut s,
        &b.id,
        DrawingPatch {
            pinned: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    // Pinning alone keeps the date.
    assert_eq!(pinned.updated_at, b.updated_at);
    let listed = list_drawings(&s, &DrawingFilter::default()).unwrap();
    assert_eq!(listed[0].id, b.id);
    assert!(matches!(
        update_drawing(
            &mut s,
            &a.id,
            DrawingPatch {
                title: Some("  ".into()),
                ..Default::default()
            }
        ),
        Err(Error::Invalid(_))
    ));
    let long = "x".repeat(MAX_TITLE_CHARS + 1);
    assert!(matches!(
        create_drawing(
            &mut s,
            NewDrawing {
                title: Some(long),
                pinned: None
            }
        ),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn apply_writes_whole_elements_and_reads_them_back_in_stacking_order() {
    let mut s = store();
    let d = drawing(&mut s, "Flow");
    let applied = apply_elements(
        &mut s,
        &d.id,
        upsert(vec![
            shape("b", "W", "Second"),
            shape("a", "V", "Đầu\r\ntiên\u{0}"),
            arrow("c", "a", "b"),
        ]),
    )
    .unwrap();
    assert_eq!(applied.drawing.element_count, 3);
    assert!(applied.drawing.updated_at >= d.updated_at);
    let content = get_drawing(&s, "flow").unwrap();
    assert_eq!(ids(&content.elements), ["a", "b", "c"]);
    let a = &content.elements[0];
    assert_eq!(a.text, "Đầu\ntiên");
    assert_eq!(a.kind, ElementKind::Shape);
    assert_eq!(a.geometry["w"], 160);
    assert_eq!(a.style["fill"], "yellow");
    assert_eq!(content.elements[2].binding["route"], "elbow");

    // Re-sending an element unchanged writes nothing (no new stamp, nothing to sync), and the drawing does not look
    // edited either.
    let before = stamp(&s, "a");
    let drawing_before = drawing_stamp(&s, &d.id);
    std::thread::sleep(std::time::Duration::from_millis(2));
    apply_elements(&mut s, &d.id, upsert(vec![shape("a", "V", "Đầu\ntiên")])).unwrap();
    assert_eq!(stamp(&s, "a"), before);
    assert_eq!(drawing_stamp(&s, &d.id), drawing_before);

    // A change rewrites that element only.
    let mut moved = shape("a", "V", "Đầu\ntiên");
    moved.geometry = json!({"x": 40, "y": 10, "w": 160, "h": 60});
    apply_elements(&mut s, &d.id, upsert(vec![moved])).unwrap();
    let after = stamp(&s, "a");
    assert_eq!(after.1, before.1 + 1);
    assert_eq!(after.2, 1);
    let moved = &list_elements(&s, &d.id).unwrap()[0];
    assert_eq!(moved.geometry["x"], 40);
}

#[test]
fn erasing_a_shape_erases_its_connectors_and_undo_brings_them_back() {
    let mut s = store();
    let d = drawing(&mut s, "Flow");
    apply_elements(
        &mut s,
        &d.id,
        upsert(vec![
            shape("a", "V", "A"),
            shape("b", "W", "B"),
            arrow("c", "a", "b"),
        ]),
    )
    .unwrap();
    let applied = apply_elements(&mut s, &d.id, erase(&["b"])).unwrap();
    assert_eq!(applied.erased, ["b", "c"]);
    assert_eq!(applied.drawing.element_count, 1);
    assert_eq!(ids(&list_elements(&s, &d.id).unwrap()), ["a"]);
    // Undo: write them back as they were.
    apply_elements(
        &mut s,
        &d.id,
        upsert(vec![shape("b", "W", "B"), arrow("c", "a", "b")]),
    )
    .unwrap();
    assert_eq!(ids(&list_elements(&s, &d.id).unwrap()), ["a", "b", "c"]);
}

#[test]
fn apply_refuses_invalid_elements_and_writes_nothing() {
    let mut s = store();
    let d = drawing(&mut s, "Flow");
    let mut bad_colour = shape("a", "V", "");
    bad_colour.style = json!({"stroke": "#ff0000"});
    let m = invalid(apply_elements(&mut s, &d.id, upsert(vec![bad_colour])));
    assert!(m.contains("ink, pencil, blue"), "{m}");

    let mut bad_shape = shape("a", "V", "");
    bad_shape.shape = "star".into();
    let m = invalid(apply_elements(&mut s, &d.id, upsert(vec![bad_shape])));
    assert!(m.contains("rect, diamond, ellipse"), "{m}");

    let mut no_size = shape("a", "V", "");
    no_size.geometry = json!({"x": 1, "y": 2});
    invalid(apply_elements(&mut s, &d.id, upsert(vec![no_size])));

    let mut bad_key = shape("a", "V", "");
    bad_key.sort_key = "V0".into();
    invalid(apply_elements(&mut s, &d.id, upsert(vec![bad_key])));

    let mut bad_id = shape("a b", "V", "");
    bad_id.id = "a b".into();
    invalid(apply_elements(&mut s, &d.id, upsert(vec![bad_id])));

    // A connector bound to an element of no drawing; in one batch with a valid element, nothing is written.
    let m = invalid(apply_elements(
        &mut s,
        &d.id,
        upsert(vec![shape("a", "V", ""), arrow("c", "a", "nowhere")]),
    ));
    assert!(m.contains("nowhere"), "{m}");
    assert!(list_elements(&s, &d.id).unwrap().is_empty());

    // Too many points in a stroke.
    let stroke = ElementInput {
        id: "s".into(),
        kind: ElementKind::Stroke,
        shape: "pen".into(),
        sort_key: "V".into(),
        group_id: String::new(),
        geometry: json!({ "points": vec![[1.5, 2.5, 0.5]; MAX_POINTS + 1] }),
        style: json!({"stroke": "red"}),
        text: String::new(),
        binding: json!({}),
        deleted: false,
    };
    invalid(apply_elements(&mut s, &d.id, upsert(vec![stroke])));

    // An element's kind never changes, and an id belongs to one drawing.
    apply_elements(&mut s, &d.id, upsert(vec![shape("a", "V", "")])).unwrap();
    let mut as_text = shape("a", "V", "");
    as_text.kind = ElementKind::Text;
    as_text.shape = String::new();
    let m = invalid(apply_elements(&mut s, &d.id, upsert(vec![as_text])));
    assert!(m.contains("never changes"), "{m}");
    let other = drawing(&mut s, "Other");
    invalid(apply_elements(
        &mut s,
        &other.id,
        upsert(vec![shape("a", "V", "")]),
    ));
}

#[test]
fn trash_purge_and_the_erased_elements_kept_for_a_week() {
    let mut s = store();
    let d = drawing(&mut s, "Old");
    apply_elements(
        &mut s,
        &d.id,
        upsert(vec![shape("a", "V", "A"), shape("b", "W", "B")]),
    )
    .unwrap();
    apply_elements(&mut s, &d.id, erase(&["a"])).unwrap();
    // Erased a day ago: kept; erased 8 days ago: purged when the drawing is opened.
    open_drawing(&mut s, &d.id).unwrap();
    assert_eq!(count(&s, "drawing_elements"), 2);
    s.conn()
        .execute(
            "UPDATE drawing_elements SET updated_at = updated_at - ?1 WHERE id = 'a'",
            [ERASED_KEPT_MS + 1],
        )
        .unwrap();
    let opened = open_drawing(&mut s, &d.id).unwrap();
    assert_eq!(ids(&opened.elements), ["b"]);
    assert_eq!(count(&s, "drawing_elements"), 1);
    assert_eq!(purges(&s, "drawing_elements"), 1);

    // The trash: no drawing on a trashed drawing; purge only from the trash, with its elements.
    assert!(matches!(
        purge_drawing(&mut s, &d.id),
        Err(Error::Invalid(_))
    ));
    let trashed = delete_drawing(&mut s, &d.id).unwrap();
    assert!(trashed.deleted);
    assert!(list_drawings(&s, &DrawingFilter::default())
        .unwrap()
        .is_empty());
    assert_eq!(list_drawing_trash(&s).unwrap().len(), 1);
    invalid(apply_elements(
        &mut s,
        &d.id,
        upsert(vec![shape("c", "X", "")]),
    ));
    restore_drawing(&mut s, &d.id).unwrap();
    delete_drawing(&mut s, &d.id).unwrap();
    assert_eq!(empty_drawing_trash(&mut s).unwrap(), 1);
    assert_eq!(count(&s, "drawings"), 0);
    assert_eq!(count(&s, "drawing_elements"), 0);
    // Each purge is recorded for sync: the drawing and its last element.
    assert_eq!(purges(&s, "drawings"), 1);
    assert_eq!(purges(&s, "drawing_elements"), 2);
}

#[test]
fn search_finds_drawings_by_title_and_by_the_text_on_them() {
    let mut s = store();
    let d = drawing(&mut s, "Kiến trúc");
    apply_elements(
        &mut s,
        &d.id,
        upsert(vec![
            shape("a", "V", "Máy chủ đồng bộ"),
            shape("b", "W", "PostgreSQL"),
        ]),
    )
    .unwrap();
    drawing(&mut s, "Empty");
    let q = |s: &Store, text: &str| {
        search(
            s,
            &SearchQuery {
                text: text.into(),
                kinds: vec![ObjectKind::Drawing],
                limit: None,
                project: None,
            },
        )
        .unwrap()
    };
    let hits = q(&s, "kien truc");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].kind, ObjectKind::Drawing);
    let hits = q(&s, "dong bo");
    assert_eq!(
        hits[0].snippet.as_deref(),
        Some("Máy chủ đồng bộ PostgreSQL")
    );
    // Erased text no longer matches.
    apply_elements(&mut s, &d.id, erase(&["b"])).unwrap();
    assert!(q(&s, "postgresql").is_empty());
    assert_eq!(
        list_drawings(
            &s,
            &DrawingFilter {
                text: Some("may chu".into()),
                limit: None
            }
        )
        .unwrap()
        .len(),
        1
    );
}

fn count(s: &Store, table: &str) -> i64 {
    s.conn()
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

fn purges(s: &Store, entity: &str) -> i64 {
    s.conn()
        .query_row(
            "SELECT count(*) FROM sync_purged WHERE entity = ?1",
            [entity],
            |r| r.get(0),
        )
        .unwrap()
}
