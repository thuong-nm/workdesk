//! The parts of the module written for Claude (D110): [`describe`], [`diagram`], [`draw`], [`edit`], [`erase`].

use serde_json::{json, Value};

use super::*;
use crate::{Error, Result, Store};

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

fn new_drawing(s: &mut Store, title: &str) -> Drawing {
    create_drawing(
        s,
        NewDrawing {
            title: Some(title.into()),
            pinned: None,
        },
    )
    .unwrap()
}

fn node(key: &str, label: &str) -> DiagramNode {
    DiagramNode {
        key: key.into(),
        label: Some(label.into()),
        ..Default::default()
    }
}

fn edge(from: &str, to: &str) -> DiagramEdge {
    DiagramEdge {
        from: from.into(),
        to: to.into(),
        ..Default::default()
    }
}

fn nodes_and_edges(nodes: Vec<DiagramNode>, edges: Vec<DiagramEdge>) -> DiagramInput {
    DiagramInput {
        nodes,
        edges,
        direction: None,
    }
}

fn invalid<T: std::fmt::Debug>(r: Result<T>) -> String {
    match r {
        Err(Error::Invalid(m)) => m,
        other => panic!("expected Invalid, got {other:?}"),
    }
}

fn element(s: &Store, drawing: &str, id: &str) -> Element {
    list_elements(s, drawing)
        .unwrap()
        .into_iter()
        .find(|e| e.id == id)
        .unwrap_or_else(|| panic!("no live element {id}"))
}

fn bounds(e: &Element) -> Bounds {
    element_bounds(e).unwrap()
}

/// An element written as the app writes it.
fn raw(
    id: &str,
    kind: ElementKind,
    shape: &str,
    geometry: Value,
    style: Value,
    text: &str,
) -> ElementInput {
    ElementInput {
        id: id.into(),
        kind,
        shape: shape.into(),
        sort_key: "V".into(),
        group_id: String::new(),
        geometry,
        style,
        text: text.into(),
        binding: json!({}),
        deleted: false,
    }
}

fn upsert(elements: Vec<ElementInput>) -> ElementChanges {
    ElementChanges {
        upserts: elements,
        erase: Vec::new(),
    }
}

#[test]
fn diagram_lays_out_nodes_in_layers_beside_what_is_there() {
    let mut s = store();
    let d = new_drawing(&mut s, "Flow");
    let mut old = raw(
        "old",
        ElementKind::Shape,
        "rect",
        json!({"x": -40, "y": 20, "w": 200, "h": 100}),
        json!({}),
        "Old",
    );
    old.sort_key = "z".into();
    apply_elements(&mut s, &d.id, upsert(vec![old])).unwrap();

    let drawn = diagram(
        &mut s,
        "flow",
        nodes_and_edges(
            vec![
                node("start", "Start"),
                DiagramNode {
                    shape: Some(" Decision ".into()),
                    fill: Some("Yellow".into()),
                    ..node("check", "Valid?")
                },
                node("save", "Save to the database"),
                node("fail", "Show the error"),
            ],
            vec![
                edge("start", "check"),
                DiagramEdge {
                    label: Some("yes".into()),
                    ..edge("check", "save")
                },
                DiagramEdge {
                    label: Some("no".into()),
                    route: Some("straight".into()),
                    ..edge("check", "fail")
                },
                // A cycle back to the start.
                edge("fail", "start"),
            ],
        ),
    )
    .unwrap();
    assert_eq!(drawn.ids.len(), 8);
    assert_eq!(drawn.drawing.element_count, 9);
    let [start, check, save, fail] = [0, 1, 2, 3].map(|i| element(&s, &d.id, &drawn.ids[i]));
    let [to_check, yes, no, back] = [4, 5, 6, 7].map(|i| element(&s, &d.id, &drawn.ids[i]));

    // To the right of the old shape (which ends at x = 160), level with its top.
    let b = drawn.bounds.unwrap();
    assert_eq!((b.x, b.y), (320.0, 20.0));
    for n in [&start, &check, &save, &fail] {
        assert!(bounds(n).x >= 320.0 && bounds(n).y >= 20.0, "{n:?}");
    }
    assert_eq!(bounds(&start).y, 20.0);
    // Layers top to bottom, the cycle broken; save and fail side by side without touching.
    let (sb, cb, vb, fb) = (bounds(&start), bounds(&check), bounds(&save), bounds(&fail));
    assert!(
        sb.bottom() < cb.y && cb.bottom() < vb.y,
        "{sb:?} {cb:?} {vb:?}"
    );
    assert_eq!(vb.y, fb.y);
    assert!(vb.right() + 60.0 <= fb.x || fb.right() + 60.0 <= vb.x);
    // Sized to their labels.
    assert_eq!((sb.w, sb.h), (140.0, 56.0));
    assert_eq!(vb.w, 200.0);
    assert_eq!(check.shape, "diamond");
    assert_eq!(check.style["fill"], "yellow");
    assert_eq!(check.style["stroke"], "ink");
    assert!(check.style["seed"].as_u64().unwrap() > 0);
    assert_eq!(check.text, "Valid?");

    // Connectors bound to their nodes, elbow unless asked otherwise, their stored ends on the borders.
    assert_eq!(to_check.binding["from"]["element"], start.id.as_str());
    assert_eq!(to_check.binding["to"]["element"], check.id.as_str());
    assert_eq!(to_check.binding["from"]["side"], "auto");
    assert_eq!(to_check.binding["route"], "elbow");
    assert_eq!(to_check.style["end"], "arrow");
    assert_eq!(
        to_check.geometry["points"][0][1].as_f64(),
        Some(sb.bottom())
    );
    assert_eq!(to_check.geometry["points"][1][1].as_f64(), Some(cb.y));
    assert_eq!(yes.text, "yes");
    assert_eq!(no.binding["route"], "straight");
    assert_eq!(back.binding["to"]["element"], start.id.as_str());

    // On top of what was there, in the order given.
    let keys: Vec<String> = drawn
        .ids
        .iter()
        .map(|id| element(&s, &d.id, id).sort_key)
        .collect();
    assert!(keys[0].as_str() > "z", "{keys:?}");
    assert!(keys.windows(2).all(|w| w[0] < w[1]), "{keys:?}");

    // Left to right, on an empty drawing: from (0, 0).
    let e = new_drawing(&mut s, "Pipeline");
    let drawn = diagram(
        &mut s,
        &e.id,
        DiagramInput {
            direction: Some("lr".into()),
            ..nodes_and_edges(
                vec![node("a", "Fetch"), node("b", "Build")],
                vec![edge("a", "b")],
            )
        },
    )
    .unwrap();
    let (a, b) = (
        bounds(&element(&s, &e.id, &drawn.ids[0])),
        bounds(&element(&s, &e.id, &drawn.ids[1])),
    );
    assert_eq!((a.x, a.y), (0.0, 0.0));
    assert_eq!(b.y, a.y);
    assert!(b.x >= a.right() + 100.0, "{a:?} {b:?}");
}

#[test]
fn diagram_refuses_what_it_cannot_draw_and_writes_nothing() {
    let mut s = store();
    let d = new_drawing(&mut s, "Flow");
    let two = || vec![node("a", "A"), node("b", "B")];
    let m = invalid(diagram(&mut s, &d.id, DiagramInput::default()));
    assert!(m.contains("at least one node"), "{m}");
    let m = invalid(diagram(
        &mut s,
        &d.id,
        nodes_and_edges(vec![node("a", "A"), node(" a ", "Again")], vec![]),
    ));
    assert!(m.contains("Two nodes have the key \"a\""), "{m}");
    let m = invalid(diagram(
        &mut s,
        &d.id,
        nodes_and_edges(two(), vec![edge("a", "b"), edge("b", "c")]),
    ));
    assert!(m.contains("Edge 2"), "{m}");
    assert!(m.contains("no node has the key \"c\""), "{m}");
    assert!(m.contains("The node keys are: a, b."), "{m}");
    let m = invalid(diagram(
        &mut s,
        &d.id,
        DiagramInput {
            direction: Some("up".into()),
            ..nodes_and_edges(two(), vec![])
        },
    ));
    assert!(m.contains("\"TB\""), "{m}");
    let star = DiagramNode {
        shape: Some("star".into()),
        ..node("a", "A")
    };
    let m = invalid(diagram(&mut s, &d.id, nodes_and_edges(vec![star], vec![])));
    assert!(m.contains("Node \"a\""), "{m}");
    assert!(m.contains("rect, diamond, ellipse"), "{m}");
    let hex = DiagramNode {
        stroke: Some("#ff0000".into()),
        ..node("a", "A")
    };
    let m = invalid(diagram(&mut s, &d.id, nodes_and_edges(vec![hex], vec![])));
    assert!(m.contains("ink, pencil, blue"), "{m}");
    let curvy = DiagramEdge {
        route: Some("curvy".into()),
        ..edge("a", "b")
    };
    let m = invalid(diagram(&mut s, &d.id, nodes_and_edges(two(), vec![curvy])));
    assert!(m.contains("straight, elbow"), "{m}");
    assert_eq!(resolve_drawing(&s, &d.id).unwrap().element_count, 0);

    delete_drawing(&mut s, &d.id).unwrap();
    let m = invalid(diagram(&mut s, &d.id, nodes_and_edges(two(), vec![])));
    assert!(m.contains("in the trash"), "{m}");
}

#[test]
fn draw_places_shapes_texts_and_arrows_by_coordinates() {
    let mut s = store();
    let d = new_drawing(&mut s, "Sketch");
    let base = diagram(
        &mut s,
        &d.id,
        nodes_and_edges(vec![node("db", "PostgreSQL")], vec![]),
    )
    .unwrap();
    let db = base.ids[0].clone();
    let db_key = element(&s, &d.id, &db).sort_key;

    let drawn = draw(
        &mut s,
        &d.id,
        vec![
            DrawSpec {
                kind: "Rectangle".into(),
                key: Some("api".into()),
                x: Some(400.0),
                y: Some(0.0),
                text: Some("API".into()),
                fill: Some("blue".into()),
                ..Default::default()
            },
            DrawSpec {
                kind: "text".into(),
                x: Some(0.0),
                y: Some(-80.0),
                text: Some("Architecture".into()),
                font_size: Some("XL".into()),
                ..Default::default()
            },
            // To an existing element by its text.
            DrawSpec {
                kind: "arrow".into(),
                from: Some(DrawEnd::Element("api".into())),
                to: Some(DrawEnd::Element("postgresql".into())),
                text: Some("SQL".into()),
                dash: Some("dashed".into()),
                ..Default::default()
            },
            DrawSpec {
                kind: "line".into(),
                from: Some(DrawEnd::Point([0.0, 300.0])),
                to: Some(DrawEnd::Point([200.5, 300.0])),
                ..Default::default()
            },
            // An arrow may name an element drawn after it in the same call, and an existing one by id.
            DrawSpec {
                kind: "arrow".into(),
                from: Some(DrawEnd::Element("note".into())),
                to: Some(DrawEnd::Element(db.clone())),
                route: Some("elbow".into()),
                ..Default::default()
            },
            DrawSpec {
                kind: "note".into(),
                key: Some("note".into()),
                x: Some(0.0),
                y: Some(400.0),
                w: Some(200.0),
                h: Some(100.0),
                text: Some("Backups nightly".into()),
                ..Default::default()
            },
        ],
    )
    .unwrap();
    assert_eq!(drawn.ids.len(), 6);
    assert_eq!(drawn.drawing.element_count, 7);
    let [api, title, sql, line, from_note, note] =
        [0, 1, 2, 3, 4, 5].map(|i| element(&s, &d.id, &drawn.ids[i]));
    assert_eq!(api.kind, ElementKind::Shape);
    assert_eq!(api.shape, "rect");
    assert_eq!(
        api.geometry,
        json!({"x": 400, "y": 0, "w": 140, "h": 56, "angle": 0})
    );
    assert_eq!(api.style["fill"], "blue");
    assert_eq!(api.style["align"], "center");
    assert_eq!(title.kind, ElementKind::Text);
    assert_eq!(title.style["fontSize"], "xl");
    assert_eq!(title.style["align"], "left");
    // 12 characters at twice the size of "m", and a little room; two lines' worth of height.
    assert_eq!(
        (title.geometry["w"].clone(), title.geometry["h"].clone()),
        (json!(200), json!(48))
    );

    // Bound at both ends; its stored ends face each other on the two borders (both boxes are 56 high at y = 0).
    assert_eq!(sql.kind, ElementKind::Connector);
    assert_eq!(sql.binding["from"]["element"], api.id.as_str());
    assert_eq!(sql.binding["to"]["element"], db.as_str());
    assert_eq!(sql.binding["route"], "straight");
    assert_eq!(sql.geometry["points"], json!([[400, 28], [140, 28]]));
    assert_eq!(
        (
            sql.style["start"].clone(),
            sql.style["end"].clone(),
            sql.style["dash"].clone()
        ),
        (json!("none"), json!("arrow"), json!("dashed"))
    );
    assert_eq!(sql.text, "SQL");
    assert_eq!(
        line.binding,
        json!({"from": {"point": [0, 300]}, "to": {"point": [200.5, 300]}, "route": "straight"})
    );
    assert_eq!(line.style["end"], "none");
    assert_eq!(from_note.binding["from"]["element"], note.id.as_str());
    assert_eq!(from_note.binding["route"], "elbow");
    assert_eq!(note.shape, "note");
    // The box around the new elements: the line's free ends count, bound ends don't.
    assert_eq!(
        drawn.bounds,
        Some(Bounds {
            x: 0.0,
            y: -80.0,
            w: 540.0,
            h: 580.0
        })
    );
    let keys: Vec<String> = [api, title, sql, line, from_note, note]
        .into_iter()
        .map(|e| e.sort_key)
        .collect();
    assert!(keys[0] > db_key);
    assert!(keys.windows(2).all(|w| w[0] < w[1]), "{keys:?}");

    // Mistakes say which element and how to fix it; nothing of a refused call is written.
    let rect = |x: Option<f64>| DrawSpec {
        kind: "rect".into(),
        x,
        y: Some(0.0),
        ..Default::default()
    };
    let m = invalid(draw(&mut s, &d.id, vec![rect(Some(0.0)), rect(None)]));
    assert!(
        m.starts_with("Element 2: a rect needs \"x\" and \"y\""),
        "{m}"
    );
    let half = DrawSpec {
        kind: "arrow".into(),
        from: Some(DrawEnd::Point([0.0, 0.0])),
        ..Default::default()
    };
    let m = invalid(draw(&mut s, &d.id, vec![half]));
    assert!(m.contains("needs \"from\" and \"to\""), "{m}");
    let star = DrawSpec {
        kind: "star".into(),
        ..rect(Some(0.0))
    };
    let m = invalid(draw(&mut s, &d.id, vec![star]));
    assert!(m.contains("\"text\", \"arrow\" or \"line\""), "{m}");
    let filled_text = DrawSpec {
        kind: "text".into(),
        text: Some("Hi".into()),
        fill: Some("yellow".into()),
        ..rect(Some(0.0))
    };
    let m = invalid(draw(&mut s, &d.id, vec![filled_text]));
    assert!(m.contains("only shapes have a fill"), "{m}");
    let arrows = vec![
        DrawSpec {
            key: Some("first".into()),
            ..DrawSpec {
                kind: "arrow".into(),
                from: Some(DrawEnd::Point([0.0, 0.0])),
                to: Some(DrawEnd::Point([10.0, 0.0])),
                ..Default::default()
            }
        },
        DrawSpec {
            kind: "arrow".into(),
            from: Some(DrawEnd::Element("first".into())),
            to: Some(DrawEnd::Point([10.0, 0.0])),
            ..Default::default()
        },
    ];
    let m = invalid(draw(&mut s, &d.id, arrows));
    assert!(m.contains("not other arrows"), "{m}");
    let lost = DrawSpec {
        kind: "arrow".into(),
        from: Some(DrawEnd::Element("nowhere".into())),
        to: Some(DrawEnd::Point([10.0, 0.0])),
        ..Default::default()
    };
    match draw(&mut s, &d.id, vec![rect(Some(0.0)), lost]) {
        Err(Error::NotFound {
            kind: "element",
            available,
            ..
        }) => assert!(available.iter().any(|a| a.contains("\"PostgreSQL\""))),
        other => panic!("{other:?}"),
    }
    let twice = vec![
        DrawSpec {
            key: Some("k".into()),
            ..rect(Some(0.0))
        },
        DrawSpec {
            key: Some("k".into()),
            ..rect(Some(0.0))
        },
    ];
    assert!(invalid(draw(&mut s, &d.id, twice)).contains("key \"k\""));
    assert!(invalid(draw(&mut s, &d.id, vec![])).contains("Nothing to draw"));
    assert_eq!(resolve_drawing(&s, &d.id).unwrap().element_count, 7);
}

#[test]
fn edit_changes_one_element_through_the_same_checks() {
    let mut s = store();
    let d = new_drawing(&mut s, "Edit");
    let drawn = diagram(
        &mut s,
        &d.id,
        nodes_and_edges(
            vec![node("a", "Client"), node("b", "Server")],
            vec![edge("a", "b")],
        ),
    )
    .unwrap();
    let (server, arrow) = (drawn.ids[1].clone(), drawn.ids[2].clone());
    let before = element(&s, &d.id, &server);

    // By its text, case-insensitive: only what is given changes.
    let edited = edit(
        &mut s,
        &d.id,
        "  SERVER ",
        ElementEdit {
            text: Some("Sync server".into()),
            stroke: Some("blue".into()),
            fill: Some("green".into()),
            x: Some(500.0),
            w: Some(300.0),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(edited.id, server);
    assert_eq!(edited.text, "Sync server");
    assert_eq!(edited.style["stroke"], "blue");
    assert_eq!(edited.style["fill"], "green");
    assert_eq!(edited.style["seed"], before.style["seed"]);
    assert_eq!(edited.geometry["x"], 500);
    assert_eq!(edited.geometry["w"], 300);
    assert_eq!(edited.geometry["y"], before.geometry["y"]);
    assert_eq!(edited.geometry["h"], before.geometry["h"]);
    assert_eq!(edited.sort_key, before.sort_key);

    // A connector: its route, not its place.
    let routed = edit(
        &mut s,
        &d.id,
        &arrow,
        ElementEdit {
            route: Some("straight".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(routed.binding["route"], "straight");
    assert_eq!(routed.binding["to"]["element"], server.as_str());
    let m = invalid(edit(
        &mut s,
        &d.id,
        &arrow,
        ElementEdit {
            x: Some(1.0),
            ..Default::default()
        },
    ));
    assert!(m.contains("no place of its own"), "{m}");
    let m = invalid(edit(
        &mut s,
        &d.id,
        &arrow,
        ElementEdit {
            fill: Some("yellow".into()),
            ..Default::default()
        },
    ));
    assert!(m.contains("only be changed on shapes"), "{m}");

    // A text is fitted to new words; a stroke moves and stretches as a whole.
    apply_elements(
        &mut s,
        &d.id,
        upsert(vec![
            raw(
                "note",
                ElementKind::Text,
                "",
                json!({"x": 10, "y": 10, "w": 30, "h": 24}),
                json!({"stroke": "ink"}),
                "Hi",
            ),
            raw(
                "pen",
                ElementKind::Stroke,
                "pen",
                json!({"points": [[0, 0, 0.5], [10, 20, 0.5]]}),
                json!({"stroke": "red"}),
                "",
            ),
        ]),
    )
    .unwrap();
    let note = edit(
        &mut s,
        &d.id,
        "note",
        ElementEdit {
            text: Some("A longer note".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        (note.geometry["x"].clone(), note.geometry["w"].clone()),
        (json!(10), json!(13 * 8 + 8))
    );
    let pen = edit(
        &mut s,
        &d.id,
        "pen",
        ElementEdit {
            x: Some(100.0),
            y: Some(100.0),
            w: Some(20.0),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        pen.geometry["points"],
        json!([[100, 100, 0.5], [120, 120, 0.5]])
    );
    let m = invalid(edit(
        &mut s,
        &d.id,
        "pen",
        ElementEdit {
            text: Some("x".into()),
            ..Default::default()
        },
    ));
    assert!(m.contains("no text"), "{m}");

    // What can't be done is refused with the way to do it.
    let m = invalid(edit(&mut s, &d.id, "pen", ElementEdit::default()));
    assert!(m.contains("Nothing to change"), "{m}");
    let m = invalid(edit(
        &mut s,
        &d.id,
        "client",
        ElementEdit {
            stroke: Some("#000".into()),
            ..Default::default()
        },
    ));
    assert!(m.contains("ink, pencil, blue"), "{m}");
    draw(
        &mut s,
        &d.id,
        vec![DrawSpec {
            kind: "rect".into(),
            x: Some(0.0),
            y: Some(900.0),
            text: Some("client".into()),
            ..Default::default()
        }],
    )
    .unwrap();
    let recolour = || ElementEdit {
        stroke: Some("red".into()),
        ..Default::default()
    };
    assert!(matches!(
        edit(&mut s, &d.id, "Client", recolour()),
        Err(Error::Ambiguous {
            kind: "element",
            ..
        })
    ));
    assert!(matches!(
        edit(&mut s, &d.id, "Nobody", recolour()),
        Err(Error::NotFound {
            kind: "element",
            ..
        })
    ));
}

#[test]
fn erase_takes_the_attached_connectors_and_can_be_repeated() {
    let mut s = store();
    let d = new_drawing(&mut s, "Erase");
    let drawn = diagram(
        &mut s,
        &d.id,
        nodes_and_edges(
            vec![node("a", "A"), node("b", "B"), node("c", "C")],
            vec![edge("a", "b"), edge("b", "c")],
        ),
    )
    .unwrap();
    let erased = erase(&mut s, &d.id, &["b".into()]).unwrap();
    let mut expected = vec![
        drawn.ids[1].clone(),
        drawn.ids[3].clone(),
        drawn.ids[4].clone(),
    ];
    expected.sort();
    let mut got = erased.erased.clone();
    got.sort();
    assert_eq!(got, expected);
    assert_eq!(erased.drawing.element_count, 2);
    // Erasing what is erased already does nothing.
    let again = erase(&mut s, &d.id, &[drawn.ids[3].clone()]).unwrap();
    assert!(again.erased.is_empty());
    assert!(matches!(
        erase(&mut s, &d.id, &["Z".into()]),
        Err(Error::NotFound {
            kind: "element",
            ..
        })
    ));
    assert!(invalid(erase(&mut s, &d.id, &[])).contains("Nothing to erase"));
}

#[test]
fn describe_reads_a_drawing_as_text() {
    let mut s = store();
    let d = new_drawing(&mut s, "Arch");
    let box_at =
        |x: i64, y: i64, w: i64, h: i64| json!({"x": x, "y": y, "w": w, "h": h, "angle": 0});
    let connector = |id: &str, binding: Value, style: Value, text: &str| ElementInput {
        binding,
        ..raw(
            id,
            ElementKind::Connector,
            "",
            json!({"points": [[0, 0], [1, 1]]}),
            style,
            text,
        )
    };
    apply_elements(
        &mut s,
        &d.id,
        upsert(vec![
            raw(
                "a",
                ElementKind::Shape,
                "rect",
                box_at(0, 0, 160, 60),
                json!({"stroke": "ink", "fill": "yellow"}),
                "Client",
            ),
            raw(
                "b",
                ElementKind::Shape,
                "cylinder",
                box_at(300, 0, 140, 80),
                json!({"fill": "none"}),
                "PostgreSQL",
            ),
            raw(
                "c",
                ElementKind::Shape,
                "rect",
                box_at(0, 200, 100, 50),
                json!({}),
                "",
            ),
            raw(
                "d",
                ElementKind::Shape,
                "rect",
                box_at(300, 200, 160, 60),
                json!({}),
                "client",
            ),
            connector(
                "c1",
                json!({"from": {"element": "a", "side": "auto"}, "to": {"element": "b"}, "route": "elbow"}),
                json!({"stroke": "blue", "end": "arrow"}),
                "SQL",
            ),
            connector(
                "c2",
                json!({"from": {"element": "c"}, "to": {"point": [500, 300]}, "route": "straight"}),
                json!({"dash": "dashed"}),
                "",
            ),
            connector(
                "c3",
                json!({"from": {"element": "a"}, "to": {"element": "b"}}),
                json!({"start": "arrow", "end": "none"}),
                "",
            ),
            raw(
                "t1",
                ElementKind::Text,
                "",
                box_at(0, 400, 200, 48),
                json!({"fontSize": "l"}),
                "Notes: check\nbackups",
            ),
            raw(
                "s1",
                ElementKind::Stroke,
                "pen",
                json!({"points": [[10, 500, 0.5], [60, 520, 0.5]]}),
                json!({}),
                "",
            ),
            raw(
                "s2",
                ElementKind::Stroke,
                "highlighter",
                json!({"points": [[0, 510], [100, 560]]}),
                json!({}),
                "",
            ),
        ]),
    )
    .unwrap();
    // An end erased by another device: the connector is hidden in the app.
    s.conn()
        .execute(
            r#"UPDATE drawing_elements SET binding = '{"from":{"element":"a"},"to":{"element":"gone"}}' WHERE id = 'c3'"#,
            [],
        )
        .unwrap();

    let text = describe(&s, "arch").unwrap();
    let expected = [
        format!(
            "Drawing \"Arch\" (id {}): 4 shapes, 3 connectors, 1 text, 2 freehand strokes.\n",
            d.id
        ),
        "y grows downward".into(),
        "Content: x 0 to 500, y 0 to 560 (500 × 560).\n".into(),
        "- [a] rect \"Client\" x=0 y=0 w=160 h=60 fill=yellow\n".into(),
        "- [b] cylinder \"PostgreSQL\" x=300 y=0 w=140 h=80\n".into(),
        "- [c] rect x=0 y=200 w=100 h=50\n".into(),
        // "Client" names two shapes: the ids tell them apart.
        "- [c1] \"Client\" [a] → \"PostgreSQL\": \"SQL\" (elbow stroke=blue)\n".into(),
        "- [c2] rect [c] — (500, 300) (straight dashed)\n".into(),
        "- [c3] \"Client\" [a] ← [missing gone] — hidden: an element it joins is gone\n".into(),
        "- [t1] \"Notes: check backups\" x=0 y=400 w=200 h=48 font_size=l\n".into(),
        "Freehand strokes: 2 (1 pen, 1 highlighter), within x 0 to 100, y 500 to 560.\n".into(),
    ];
    for line in &expected {
        assert!(
            text.contains(line.as_str()),
            "{line:?} missing from:\n{text}"
        );
    }
    // Reading order: c (middle at y 225) before d (230); points are never listed.
    assert!(text.find("- [c]").unwrap() < text.find("- [d]").unwrap());
    assert!(!text.contains("[["), "{text}");

    // An empty drawing; one in the trash, read by id.
    let e = new_drawing(&mut s, "Blank");
    let blank = describe(&s, &e.id).unwrap();
    assert!(blank.contains(": empty."), "{blank}");
    assert!(!blank.contains("Content:"), "{blank}");
    delete_drawing(&mut s, &d.id).unwrap();
    assert!(describe(&s, &d.id).unwrap().contains("In the trash"));
}
