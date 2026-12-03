use super::*;
use crate::{Error, Store};

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

fn titled(title: &str, body: &str) -> NewNote {
    NewNote {
        title: Some(title.into()),
        body: Some(body.into()),
        pinned: None,
    }
}

fn titles(notes: &[Note]) -> Vec<&str> {
    notes.iter().map(|n| n.title.as_str()).collect()
}

fn listed(s: &Store, text: Option<&str>) -> Vec<String> {
    list_notes(
        s,
        &NoteFilter {
            text: text.map(str::to_string),
            limit: None,
        },
    )
    .unwrap()
    .into_iter()
    .map(|n| n.title)
    .collect()
}

/// `(hlc, version)` of a note's row.
fn stamp(s: &Store, id: &str) -> (String, i64) {
    s.conn()
        .query_row("SELECT hlc, version FROM notes WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap()
}

/// Gives a note an older `updated_at` (tests run within one millisecond).
fn age(s: &Store, id: &str, updated_at: i64) {
    s.conn()
        .execute(
            "UPDATE notes SET updated_at = ?2 WHERE id = ?1",
            rusqlite::params![id, updated_at],
        )
        .unwrap();
}

fn patch() -> NotePatch {
    NotePatch::default()
}

#[test]
fn create_cleans_the_title_and_the_body() {
    let mut s = store();
    let n = create_note(
        &mut s,
        titled(
            "  Meeting\nnotes \t with\r\nAn  ",
            "# Agenda\r\n- one\r\n- two\rthree\u{0}\u{7}\tend",
        ),
    )
    .unwrap();
    assert_eq!(n.title, "Meeting notes with An");
    assert_eq!(n.body, "# Agenda\n- one\n- two\nthree\tend");
    assert!(!n.pinned && !n.deleted);
    assert_eq!(n.created_at, n.updated_at);
    assert_eq!(get_note(&s, &n.id).unwrap(), n);

    // NFC: a decomposed "Trâm" is stored composed, so search and title lookups see one form.
    let n = create_note(&mut s, titled("Tra\u{0302}m", "Hu\u{0065}\u{0301}")).unwrap();
    assert_eq!(n.title, "Trâm");
    assert_eq!(n.body, "Hué");
    assert_eq!(resolve_note(&s, "TRÂM").unwrap().id, n.id);

    // No title (or only spaces): "Untitled"; nothing at all: an empty note.
    let n = create_note(&mut s, NewNote::default()).unwrap();
    assert_eq!((n.title.as_str(), n.body.as_str()), (UNTITLED, ""));
    let n = create_note(&mut s, titled(" \n ", "x")).unwrap();
    assert_eq!(n.title, UNTITLED);
    let n = create_note(
        &mut s,
        NewNote {
            pinned: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(n.pinned);
}

#[test]
fn title_and_body_limits() {
    let mut s = store();
    let ok = "ệ".repeat(MAX_TITLE_CHARS);
    assert_eq!(
        create_note(&mut s, titled(&ok, "")).unwrap().title,
        ok,
        "the limit counts characters, not bytes"
    );
    let e = create_note(&mut s, titled(&format!("{ok}x"), "")).unwrap_err();
    assert_eq!(e.code(), "invalid");
    assert!(e.to_string().contains("500 characters"), "{e}");

    let body = "a".repeat(MAX_BODY_BYTES);
    let n = create_note(&mut s, titled("Big", &body)).unwrap();
    assert_eq!(n.body.len(), MAX_BODY_BYTES);
    // CRLF counts once it is LF.
    let crlf = "a\r\n".repeat(MAX_BODY_BYTES / 2);
    assert!(create_note(&mut s, titled("Windows", &crlf)).is_ok());
    let e = create_note(&mut s, titled("Too big", &format!("{body}!"))).unwrap_err();
    assert_eq!(e.code(), "invalid");
    assert_eq!(
        e.to_string(),
        "This note is too long to save (over 1 MB). Split it into smaller notes."
    );
    let e = update_note(
        &mut s,
        &n.id,
        NotePatch {
            body: Some("é".repeat(MAX_BODY_BYTES / 2 + 1)),
            ..patch()
        },
    )
    .unwrap_err();
    assert_eq!(e.code(), "invalid");
    assert_eq!(get_note(&s, &n.id).unwrap().body.len(), MAX_BODY_BYTES);
}

#[test]
fn update_changes_only_what_it_is_given() {
    let mut s = store();
    let n = create_note(&mut s, titled("Plan", "v1")).unwrap();
    age(&s, &n.id, 1000);
    let n = get_note(&s, &n.id).unwrap();

    let u = update_note(
        &mut s,
        &n.id,
        NotePatch {
            body: Some("v2\r\n".into()),
            ..patch()
        },
    )
    .unwrap();
    assert_eq!((u.title.as_str(), u.body.as_str()), ("Plan", "v2\n"));
    assert!(u.updated_at > 1000, "the body changed");
    assert_eq!(u.created_at, n.created_at);

    let u = update_note(
        &mut s,
        "plan",
        NotePatch {
            title: Some("  Plan\nB ".into()),
            ..patch()
        },
    )
    .unwrap();
    assert_eq!(u.title, "Plan B");

    // An empty title is refused; the note is unchanged.
    for empty in ["", "  \n "] {
        let e = update_note(
            &mut s,
            &n.id,
            NotePatch {
                title: Some(empty.into()),
                ..patch()
            },
        )
        .unwrap_err();
        assert_eq!(e.code(), "invalid");
        assert_eq!(e.to_string(), "A note needs a title.");
    }
    assert_eq!(get_note(&s, &n.id).unwrap().title, "Plan B");
    // An empty body is fine.
    let u = update_note(
        &mut s,
        &n.id,
        NotePatch {
            body: Some(String::new()),
            ..patch()
        },
    )
    .unwrap();
    assert_eq!(u.body, "");
}

#[test]
fn a_patch_that_changes_nothing_writes_nothing() {
    let mut s = store();
    let n = create_note(&mut s, titled("Same", "body\n")).unwrap();
    let before = stamp(&s, &n.id);
    for p in [
        patch(),
        NotePatch {
            title: Some(" Same ".into()),
            body: Some("body\r\n".into()),
            pinned: Some(false),
        },
    ] {
        let u = update_note(&mut s, &n.id, p).unwrap();
        assert_eq!(u, n);
        assert_eq!(stamp(&s, &n.id), before, "no new HLC, no new version");
    }
    // A real change does stamp it.
    update_note(
        &mut s,
        &n.id,
        NotePatch {
            body: Some("other".into()),
            ..patch()
        },
    )
    .unwrap();
    let after = stamp(&s, &n.id);
    assert!(after.0 > before.0);
    assert_eq!(after.1, before.1 + 1);
}

#[test]
fn pinned_notes_come_first_and_pinning_keeps_the_date() {
    let mut s = store();
    let a = create_note(&mut s, titled("A", "")).unwrap();
    let b = create_note(&mut s, titled("B", "")).unwrap();
    let c = create_note(&mut s, titled("C", "")).unwrap();
    age(&s, &a.id, 3000);
    age(&s, &b.id, 2000);
    age(&s, &c.id, 1000);
    assert_eq!(listed(&s, None), ["A", "B", "C"], "most recent first");

    let before = stamp(&s, &c.id);
    let pinned = update_note(
        &mut s,
        &c.id,
        NotePatch {
            pinned: Some(true),
            ..patch()
        },
    )
    .unwrap();
    assert!(pinned.pinned);
    assert_eq!(pinned.updated_at, 1000, "pinning doesn't change updated_at");
    assert!(stamp(&s, &c.id).0 > before.0, "but it is a change to sync");
    assert_eq!(listed(&s, None), ["C", "A", "B"]);

    update_note(
        &mut s,
        &b.id,
        NotePatch {
            pinned: Some(true),
            ..patch()
        },
    )
    .unwrap();
    assert_eq!(listed(&s, None), ["B", "C", "A"], "pinned ones by date too");

    // Editing an unpinned note moves it to the top of the unpinned ones.
    let a2 = create_note(&mut s, titled("D", "")).unwrap();
    age(&s, &a2.id, 500);
    update_note(
        &mut s,
        "D",
        NotePatch {
            body: Some("edited".into()),
            ..patch()
        },
    )
    .unwrap();
    assert_eq!(listed(&s, None), ["B", "C", "D", "A"]);

    let unpinned = update_note(
        &mut s,
        &b.id,
        NotePatch {
            pinned: Some(false),
            ..patch()
        },
    )
    .unwrap();
    assert_eq!(unpinned.updated_at, 2000);
    assert_eq!(listed(&s, None), ["C", "D", "A", "B"]);

    let limited = list_notes(
        &s,
        &NoteFilter {
            text: None,
            limit: Some(2),
        },
    )
    .unwrap();
    assert_eq!(titles(&limited), ["C", "D"]);
}

#[test]
fn list_text_matches_every_word_ignoring_case_and_accents() {
    let mut s = store();
    create_note(&mut s, titled("Gặp chị Thuỳ Trâm", "Hỏi về hợp đồng ở Huế")).unwrap();
    create_note(&mut s, titled("Shopping", "Eggs, milk, cà phê")).unwrap();
    let trashed = create_note(&mut s, titled("Old Huế trip", "")).unwrap();
    delete_note(&mut s, &trashed.id).unwrap();

    assert_eq!(listed(&s, Some("thuy tram")), ["Gặp chị Thuỳ Trâm"]);
    assert_eq!(listed(&s, Some("HUE hop dong")), ["Gặp chị Thuỳ Trâm"]);
    assert_eq!(listed(&s, Some("ca phe")), ["Shopping"]);
    assert_eq!(listed(&s, Some("  ")).len(), 2, "blank = no filter");
    assert!(
        listed(&s, Some("hue milk")).is_empty(),
        "every word must match"
    );
    assert!(
        listed(&s, Some("trip")).is_empty(),
        "the trash is not listed"
    );
}

#[test]
fn resolve_by_id_or_exact_title() {
    let mut s = store();
    let a = create_note(&mut s, titled("Ideas", "")).unwrap();
    assert_eq!(resolve_note(&s, "  ideas ").unwrap().id, a.id);
    assert_eq!(resolve_note(&s, &a.id).unwrap().id, a.id);

    let e = resolve_note(&s, "Idea").unwrap_err();
    assert!(matches!(e, Error::NotFound { kind: "note", .. }));
    assert_eq!(
        e.to_string(),
        "Note \"Idea\" not found. Use the note's id from a list or search result."
    );

    let b = create_note(&mut s, titled("IDEAS", "")).unwrap();
    let e = resolve_note(&s, "ideas").unwrap_err();
    assert_eq!(e.code(), "ambiguous");
    let msg = e.to_string();
    assert!(msg.contains(&a.id) && msg.contains(&b.id), "{msg}");
    assert!(msg.ends_with("Use the id instead."), "{msg}");

    // Titles of trashed notes don't count; ids still work.
    delete_note(&mut s, &b.id).unwrap();
    assert_eq!(resolve_note(&s, "ideas").unwrap().id, a.id);
    let got = get_note(&s, &b.id).unwrap();
    assert!(got.deleted);
}

#[test]
fn trash_restore_and_purge() {
    let mut s = store();
    let a = create_note(&mut s, titled("A", "")).unwrap();
    let b = create_note(&mut s, titled("B", "")).unwrap();
    create_note(&mut s, titled("C", "")).unwrap();
    age(&s, &a.id, 1000);

    let gone = delete_note(&mut s, &a.id).unwrap();
    assert!(gone.deleted);
    assert!(
        gone.updated_at > 1000,
        "the trash is ordered by deletion time"
    );
    let again = delete_note(&mut s, &a.id).unwrap();
    assert_eq!(again, gone, "deleting twice changes nothing");
    age(&s, &a.id, 1000);
    delete_note(&mut s, "B").unwrap();
    assert_eq!(listed(&s, None), ["C"]);
    assert_eq!(titles(&list_note_trash(&s).unwrap()), ["B", "A"]);

    // Purging needs the trash.
    let c = resolve_note(&s, "C").unwrap();
    let e = purge_note(&mut s, &c.id).unwrap_err();
    assert_eq!(e.code(), "invalid");
    assert!(e.to_string().contains("not in the trash"), "{e}");

    let back = restore_note(&mut s, &b.id).unwrap();
    assert!(!back.deleted);
    assert_eq!(restore_note(&mut s, &b.id).unwrap(), back, "already back");
    assert_eq!(listed(&s, None).len(), 2);

    purge_note(&mut s, &a.id).unwrap();
    assert!(matches!(get_note(&s, &a.id), Err(Error::NotFound { .. })));
    let purged: i64 = s
        .conn()
        .query_row(
            "SELECT count(*) FROM sync_purged WHERE entity = 'notes' AND id = ?1",
            [&a.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(purged, 1, "the purge waits to be pushed");

    delete_note(&mut s, &b.id).unwrap();
    delete_note(&mut s, "C").unwrap();
    assert_eq!(empty_note_trash(&mut s).unwrap(), 2);
    assert!(list_note_trash(&s).unwrap().is_empty());
    assert_eq!(empty_note_trash(&mut s).unwrap(), 0);
}

#[test]
fn notes_serialize_in_camel_case_and_inputs_take_partial_json() {
    let mut s = store();
    let n = create_note(&mut s, titled("T", "b")).unwrap();
    let v = serde_json::to_value(&n).unwrap();
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "body",
            "createdAt",
            "deleted",
            "id",
            "pinned",
            "title",
            "updatedAt"
        ]
    );
    let input: NewNote = serde_json::from_str(r#"{"title":"x"}"#).unwrap();
    assert_eq!(input.body, None);
    let p: NotePatch = serde_json::from_str(r#"{"pinned":true}"#).unwrap();
    assert_eq!((p.title, p.body, p.pinned), (None, None, Some(true)));
    let f: NoteFilter = serde_json::from_str("{}").unwrap();
    assert_eq!((f.text, f.limit), (None, None));
}

#[test]
fn create_notes_is_all_or_nothing() {
    let mut s = store();
    let e = create_notes(
        &mut s,
        vec![
            titled("One", ""),
            titled(&"x".repeat(MAX_TITLE_CHARS + 1), ""),
        ],
    )
    .unwrap_err();
    assert_eq!(e.code(), "invalid");
    assert!(listed(&s, None).is_empty());
    let made = create_notes(&mut s, vec![titled("One", "1"), titled("Two", "2")]).unwrap();
    assert_eq!(titles(&made), ["One", "Two"]);
    assert_eq!(
        listed(&s, None),
        ["One", "Two"],
        "same time: creation order"
    );
}

#[test]
fn file_names_are_safe_everywhere() {
    let cases = [
        ("Meeting notes", "Meeting notes.md"),
        ("Q&A: what/why?", "Q&A whatwhy.md"),
        ("<a> \"b\" c\\d|e*f", "a b cdef.md"),
        ("  ..hidden.. ", "hidden.md"),
        ("...", "Untitled.md"),
        ("", "Untitled.md"),
        ("?*", "Untitled.md"),
        ("tab\there\u{7}", "tabhere.md"),
        ("CON", "_CON.md"),
        ("con", "_con.md"),
        ("lpt1", "_lpt1.md"),
        ("Com¹", "_Com¹.md"),
        ("nul.txt", "_nul.txt.md"),
        ("Console", "Console.md"),
        ("README.md", "README.md"),
        ("notes.MD", "notes.md"),
        ("Đặng Thuỳ Trâm", "Đặng Thuỳ Trâm.md"),
        ("a  /  b", "a b.md"),
    ];
    for (title, want) in cases {
        assert_eq!(note_file_name(title), want, "{title:?}");
    }
    // Long titles are cut at 120 characters …
    let long = "word ".repeat(60);
    let name = note_file_name(&long);
    let stem = name.strip_suffix(".md").unwrap();
    assert!(stem.chars().count() <= MAX_FILE_NAME_CHARS);
    assert!(!stem.ends_with(' '), "{name:?}");
    // … and at 200 bytes, on a character boundary.
    let viet = "ệ".repeat(150);
    let name = note_file_name(&viet);
    let stem = name.strip_suffix(".md").unwrap();
    assert!(stem.len() <= MAX_FILE_NAME_BYTES);
    assert_eq!(stem, "ệ".repeat(MAX_FILE_NAME_BYTES / "ệ".len()));
    // A cut that ends in a dot loses it (Windows drops trailing dots).
    let dotted = format!("{}.{}", "a".repeat(MAX_FILE_NAME_CHARS - 1), "b".repeat(10));
    assert_eq!(
        note_file_name(&dotted),
        format!("{}.md", "a".repeat(MAX_FILE_NAME_CHARS - 1))
    );
}

#[test]
fn markdown_files_become_notes() {
    let n = note_from_markdown("Trip plan", "\u{feff}# Day 1\r\n- Huế\r\n\r\nbye\n");
    assert_eq!(n.title.as_deref(), Some("Trip plan"));
    assert_eq!(n.body.as_deref(), Some("# Day 1\n- Huế\n\nbye\n"));
    assert_eq!(n.pinned, None);
    // Only a leading BOM is removed; everything else is kept as it is.
    let n = note_from_markdown("x", "  a\u{feff}b  ");
    assert_eq!(n.body.as_deref(), Some("  a\u{feff}b  "));
    let n = note_from_markdown("", "");
    assert_eq!(n.body.as_deref(), Some(""));
    let mut s = store();
    assert_eq!(create_note(&mut s, n).unwrap().title, UNTITLED);
}

#[test]
fn import_and_export_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = store();
    let a = dir.path().join("Plan A.md");
    let b = dir.path().join("b.markdown");
    std::fs::write(&a, "\u{feff}# A\r\nline\r\n").unwrap();
    std::fs::write(&b, "B body").unwrap();
    let made = import_notes(&mut s, &[&a, &b]).unwrap();
    assert_eq!(titles(&made), ["Plan A", "b"]);
    assert_eq!(made[0].body, "# A\nline\n");
    assert_eq!(made[1].body, "B body");
    assert!(import_notes(&mut s, &[] as &[&std::path::Path])
        .unwrap()
        .is_empty());

    // Export writes the body only, replacing the file.
    let out = dir.path().join(note_file_name(&made[0].title));
    std::fs::write(&out, "old content that is longer").unwrap();
    export_note(&s, &made[0].id, &out).unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "# A\nline\n");
    let e = export_note(&s, &made[0].id, &dir.path().join("no/such/dir/x.md")).unwrap_err();
    assert_eq!(e.code(), "invalid");
    assert!(e.to_string().starts_with("Can't save the note"), "{e}");

    // A bad file anywhere in the list: nothing is imported, and the error names it.
    let before = listed(&s, None).len();
    let binary = dir.path().join("photo.md");
    std::fs::write(&binary, [0xff, 0xfe, 0x00, 0x80]).unwrap();
    let e = import_notes(&mut s, &[&a, &binary]).unwrap_err();
    assert_eq!(e.code(), "invalid");
    assert_eq!(
        e.to_string(),
        "\"photo.md\" is not a UTF-8 text file, so it can't be imported as a note. Nothing was imported."
    );
    let big = dir.path().join("huge.md");
    std::fs::write(&big, "a".repeat(MAX_BODY_BYTES + 1)).unwrap();
    let e = import_notes(&mut s, &[&a, &big]).unwrap_err();
    assert_eq!(e.code(), "invalid");
    assert!(e.to_string().starts_with("\"huge.md\" is too large"), "{e}");
    let e = import_notes(&mut s, &[a.clone(), dir.path().join("missing.md")]).unwrap_err();
    assert_eq!(e.code(), "invalid");
    assert!(
        e.to_string().starts_with("Can't read \"missing.md\""),
        "{e}"
    );
    assert_eq!(listed(&s, None).len(), before);

    // Exactly 1 MiB is fine.
    std::fs::write(&big, "a".repeat(MAX_BODY_BYTES)).unwrap();
    assert_eq!(
        import_notes(&mut s, &[&big]).unwrap()[0].body.len(),
        MAX_BODY_BYTES
    );
}

#[test]
fn search_finds_notes() {
    use crate::search::{search, ObjectKind, SearchQuery};
    let mut s = store();
    let n = create_note(
        &mut s,
        titled("Hợp đồng Huế", "Gọi chị Thuỳ Trâm về giá thuê"),
    )
    .unwrap();
    crate::board::create_task(
        &mut s,
        None,
        crate::board::NewTask {
            title: "Call about the Huế contract".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let q = |s: &Store, text: &str, kinds: Vec<ObjectKind>| {
        search(
            s,
            &SearchQuery {
                text: text.into(),
                kinds,
                limit: None,
                project: None,
            },
        )
        .unwrap()
    };
    let hits = q(&s, "thuy tram", vec![ObjectKind::Note]);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].kind, ObjectKind::Note);
    assert_eq!(hits[0].id, n.id);
    assert_eq!(hits[0].container, None);
    assert_eq!(
        hits[0].snippet.as_deref(),
        Some("Gọi chị Thuỳ Trâm về giá thuê")
    );
    // Default kinds include notes; tasks are found too.
    let hits = q(&s, "hue", vec![]);
    let kinds: Vec<ObjectKind> = hits.iter().map(|h| h.kind).collect();
    assert!(kinds.contains(&ObjectKind::Note) && kinds.contains(&ObjectKind::Task));
    assert_eq!(q(&s, "hue", vec![ObjectKind::Task]).len(), 1);
    // "note" is the kind's name on the wire.
    let query: SearchQuery = serde_json::from_str(r#"{"text":"hue","kinds":["note"]}"#).unwrap();
    assert_eq!(query.kinds, [ObjectKind::Note]);
    assert_eq!(serde_json::to_value(ObjectKind::Note).unwrap(), "note");
    // Trashed notes are not found.
    delete_note(&mut s, &n.id).unwrap();
    assert!(q(&s, "thuy", vec![ObjectKind::Note]).is_empty());
}
