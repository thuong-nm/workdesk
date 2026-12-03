//! First sign-ins: a new account gets exactly one default board however its first devices race, and the local
//! profile copied into an account merges with the account's board by name.

use std::sync::Arc;

use workdesk_core::account::ApiClient;
use workdesk_core::board::{self, NewTask, DEFAULT_COLUMNS, DEFAULT_TYPES};
use workdesk_core::sync::{
    seed_id, BoxFuture, Hlc, PullResponse, PushResponse, SyncRecord, SyncTransport, TransportError,
};
use workdesk_core::text::name_key;
use workdesk_core::Store;

use crate::support::{
    assert_converged, default_column_names, live_ids, pull_all, Cloud, Gate, Gated, GoogleUser,
    Import, Machine,
};

/// Exactly the default board, with the deterministic seed ids, on `m`.
fn assert_default_board(m: &Machine) {
    let ws = m.user().workspace_id.clone();
    let columns = m.columns();
    assert_eq!(columns.len(), 5, "{}: {columns:#?}", m.name);
    for (c, (name, color)) in columns.iter().zip(DEFAULT_COLUMNS) {
        assert_eq!((c.name.as_str(), c.color.as_str()), (*name, *color));
        assert_eq!(c.id, seed_id(&ws, "board_columns", name));
    }
    let types = m.types();
    assert_eq!(types.len(), 4, "{}: {types:#?}", m.name);
    for (t, (name, _)) in types.iter().zip(DEFAULT_TYPES) {
        assert_eq!(t.name, *name);
        assert_eq!(t.id, seed_id(&ws, "board_task_types", name));
    }
}

/// What the server holds for the account: one workspace, 5 columns, 4 types.
async fn assert_server_has_one_board(m: &Machine) {
    let records = pull_all(&m.client).await;
    assert_eq!(live_ids(&records, "workspaces").len(), 1);
    assert_eq!(live_ids(&records, "board_columns").len(), 5);
    assert_eq!(live_ids(&records, "board_task_types").len(), 4);
    assert!(records
        .iter()
        .all(|r| r.workspace_id == m.user().workspace_id));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_new_machines_on_an_empty_account_end_with_one_default_board() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let ada = GoogleUser::new("ada");
    let mut a = Machine::new("A", &cloud);
    let mut b = Machine::new("B", &cloud);
    a.sign_in(&cloud, &ada, Import::No).await;
    b.sign_in(&cloud, &ada, Import::No).await;
    // A first, B first, A, B.
    assert!(a.sync().await.seeded);
    assert!(!b.sync().await.seeded);
    a.sync().await;
    b.sync().await;
    assert_default_board(&a);
    assert_default_board(&b);
    assert_converged(&a, &b);
    assert_server_has_one_board(&a).await;
}

/// Both machines finish their first pull of the empty account (so both seed) before either pushes; then one push
/// goes through before the other (`b_pushes_first` picks which). The deterministic seed ids make the two boards
/// merge into one; both seeds carry the lowest HLC, so the device ids settle which copy the server keeps.
async fn racing_first_syncs(b_pushes_first: bool) {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let ada = GoogleUser::new("ada");
    let mut a = Machine::new("A", &cloud);
    let mut b = Machine::new("B", &cloud);
    a.sign_in(&cloud, &ada, Import::No).await;
    b.sign_in(&cloud, &ada, Import::No).await;
    let (gate_a, gate_b) = (Gate::default(), Gate::default());
    a.use_transport(Arc::new(Gated {
        inner: a.client.clone(),
        gate: gate_a.clone(),
    }));
    b.use_transport(Arc::new(Gated {
        inner: b.client.clone(),
        gate: gate_b.clone(),
    }));

    // A's first cycle: empty pull, seed, then its push waits. Same for B, which seeds after A (later HLCs).
    let engine_a = a.engine();
    let cycle_a = tokio::spawn(async move { engine_a.sync_once().await });
    gate_a.arrived(1).await;
    let engine_b = b.engine();
    let cycle_b = tokio::spawn(async move { engine_b.sync_once().await });
    gate_b.arrived(1).await;

    let (first, second) = if b_pushes_first {
        (&gate_b, &gate_a)
    } else {
        (&gate_a, &gate_b)
    };
    first.open();
    first.finished(1).await;
    second.open();
    let report_a = cycle_a.await.unwrap().expect("A's first sync");
    let report_b = cycle_b.await.unwrap().expect("B's first sync");
    assert!(
        report_a.seeded && report_b.seeded,
        "both machines saw an empty account: {report_a:?} {report_b:?}"
    );
    // The two seeds (workspace, 5 columns, 4 types) tie on the HLC: the server keeps the copy of the device with
    // the greater id, whichever pushed first. The first push is stored as it is. The second one wins every field
    // when its device id is the greater (accepted), else none (the server answers with the stored copy: merged).
    let (first, second) = if b_pushes_first {
        ((&b, &report_b), (&a, &report_a))
    } else {
        ((&a, &report_a), (&b, &report_b))
    };
    assert_eq!(
        (first.1.accepted, first.1.merged, first.1.rejected),
        (10, 0, 0),
        "{}: {:?}",
        first.0.name,
        first.1
    );
    let expected = if second.0.device_id() > first.0.device_id() {
        (10, 0)
    } else {
        (0, 10)
    };
    assert_eq!(
        (second.1.accepted, second.1.merged, second.1.rejected),
        (expected.0, expected.1, 0),
        "{}: {:?}",
        second.0.name,
        second.1
    );

    // A, B (then once more each): one board everywhere.
    a.sync().await;
    b.sync().await;
    a.sync().await;
    b.sync().await;
    assert_default_board(&a);
    assert_default_board(&b);
    assert_converged(&a, &b);
    assert_server_has_one_board(&b).await;
    let winner = a.device_id().max(b.device_id());
    let zero = Hlc::ZERO.to_string();
    for r in pull_all(&a.client).await {
        assert_eq!(
            (r.hlc.as_str(), r.device_id.as_str()),
            (zero.as_str(), winner.as_str()),
            "{r:?}"
        );
    }

    // And the board works: a task created on B lands in A's (same) Pending column.
    let t = board::create_task(
        b.store(),
        None,
        NewTask {
            title: "After the race".into(),
            ..Default::default()
        },
    )
    .unwrap();
    b.sync().await;
    a.sync().await;
    assert_eq!(a.task(&t.id).column_name, "Pending");
    assert_converged(&a, &b);
}

/// The real client as the sync transport, except that every push fails as if the network dropped (pulls work).
struct PushesFail(Arc<ApiClient>);

impl SyncTransport for PushesFail {
    fn push<'a>(
        &'a self,
        _records: &'a [SyncRecord],
    ) -> BoxFuture<'a, Result<PushResponse, TransportError>> {
        Box::pin(async { Err(TransportError::Offline("the network dropped".into())) })
    }

    fn pull<'a>(
        &'a self,
        workspace: Option<&'a str>,
        since: i64,
        limit: usize,
    ) -> BoxFuture<'a, Result<PullResponse, TransportError>> {
        self.0.pull(workspace, since, limit)
    }

    fn projects(&self) -> BoxFuture<'_, Result<workdesk_core::sync::ProjectList, TransportError>> {
        self.0.projects()
    }

    fn register_project<'a>(
        &'a self,
        id: &'a str,
        name: &'a str,
    ) -> BoxFuture<'a, Result<workdesk_core::sync::ServerProject, TransportError>> {
        self.0.register_project(id, name)
    }

    fn user(&self) -> Option<workdesk_core::account::User> {
        self.0.user()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_default_seeded_later_never_beats_an_edit_made_earlier() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let ada = GoogleUser::new("ada");
    let mut a = Machine::new("A", &cloud);
    let mut b = Machine::new("B", &cloud);
    a.sign_in(&cloud, &ada, Import::No).await;
    // A finds the account empty and seeds the default board, but its push never gets through.
    a.use_transport(Arc::new(PushesFail(a.client.clone())));
    let err = a.try_sync().await.unwrap_err();
    assert_eq!(err.code(), "offline", "{err}");
    assert_default_board(&a);
    // Still offline, A renames a default column.
    board::rename_column(a.store(), None, "Pending", "Inbox").unwrap();

    // Later, B signs in to the still empty account and seeds it too: its defaults reach the server first.
    b.sign_in(&cloud, &ada, Import::No).await;
    assert!(b.sync().await.seeded);
    assert_eq!(b.column_names(), default_column_names());

    // A is back online: its rename beats B's default "Pending", everywhere.
    a.use_transport(a.client.clone());
    a.sync().await;
    b.sync().await;
    a.sync().await;
    let mut expected = default_column_names();
    expected[0] = "Inbox".into();
    assert_eq!(a.column_names(), expected);
    assert_eq!(b.column_names(), expected);
    let ws = a.user().workspace_id.clone();
    assert_eq!(b.columns()[0].id, seed_id(&ws, "board_columns", "Pending"));
    assert_converged(&a, &b);
    assert_server_has_one_board(&b).await;
    let server = pull_all(&b.client).await;
    let pending = server
        .iter()
        .find(|r| r.id == seed_id(&ws, "board_columns", "Pending"))
        .expect("the Pending column on the server");
    assert_eq!(pending.data.as_ref().unwrap()["name"], "Inbox");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn racing_first_syncs_seed_one_board_when_the_first_seeder_pushes_first() {
    racing_first_syncs(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn racing_first_syncs_seed_one_board_when_the_second_seeder_pushes_first() {
    racing_first_syncs(true).await;
}

/// Unique, case-insensitive names: no "Pending" next to "pending".
fn assert_unique_names(names: &[String]) {
    let mut keys: Vec<String> = names.iter().map(|n| name_key(n)).collect();
    keys.sort();
    let before = keys.len();
    keys.dedup();
    assert_eq!(keys.len(), before, "duplicate names: {names:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn first_sign_in_copies_local_tasks_and_merges_columns_by_name() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let ada = GoogleUser::new("ada");

    // B already uses the account: default board plus a "review" column with a task.
    let mut b = Machine::new("B", &cloud);
    b.sign_in(&cloud, &ada, Import::No).await;
    assert!(b.sync().await.seeded);
    let review = board::create_column(b.store(), None, "review", Some("orange"), None).unwrap();
    let from_b = board::create_task(
        b.store(),
        None,
        NewTask {
            title: "From B".into(),
            column: Some("review".into()),
            ..Default::default()
        },
    )
    .unwrap();
    b.sync().await;

    // A has used Workdesk without an account: "PENDING" (renamed), a "Review" column, a "Chore" type, people,
    // tasks (one in the trash).
    let mut a = Machine::new("A", &cloud);
    board::rename_column(a.store(), None, "Pending", "PENDING").unwrap();
    board::create_column(a.store(), None, "Review", None, None).unwrap();
    board::create_type(a.store(), None, "Chore", Some("orange")).unwrap();
    let l1 = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Local one".into(),
            column: Some("PENDING".into()),
            task_type: Some("Bug".into()),
            assignees: vec!["An".into(), "Bao".into()],
            description: "From the local profile".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let l2 = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Local two".into(),
            column: Some("Review".into()),
            task_type: Some("Chore".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let l3 = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Local trash".into(),
            column: Some("Done".into()),
            ..Default::default()
        },
    )
    .unwrap();
    board::delete_task(a.store(), None, &l3.id).unwrap();
    let local_before = a.board();

    let signed_in = a.sign_in(&cloud, &ada, Import::Yes).await;
    assert!(signed_in.asked_to_import, "{:?}", signed_in.local);
    assert_eq!(signed_in.local.tasks, 3);
    let report = a.sync().await;
    assert!(!report.seeded, "the account had data: {report:?}");
    let imported = report.imported.expect("the copy ran after the first pull");
    assert_eq!(imported.tasks_copied, 3);
    assert_eq!(
        imported.columns_copied, 0,
        "every local column matched by name"
    );
    assert_eq!(imported.types_copied, 1, "Chore");
    assert_eq!(imported.people_copied, 2);

    // The account's names win; nothing doubled.
    let mut expected = default_column_names();
    expected.push("review".into());
    assert_eq!(a.column_names(), expected);
    assert_unique_names(&a.column_names());
    let type_names: Vec<String> = a.types().into_iter().map(|t| t.name).collect();
    assert_eq!(type_names, ["Bug", "Feature", "Task", "Question", "Chore"]);
    let ws = a.user().workspace_id.clone();
    let on_a = a.task(&l1.id);
    assert_eq!(on_a.column_id, seed_id(&ws, "board_columns", "Pending"));
    assert_eq!(on_a.type_name.as_deref(), Some("Bug"));
    assert_eq!(
        on_a.assignees
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["An", "Bao"]
    );
    assert_eq!(on_a.description, "From the local profile");
    let on_a = a.task(&l2.id);
    assert_eq!(on_a.column_id, review.id, "merged into B's \"review\"");
    assert_eq!(on_a.type_name.as_deref(), Some("Chore"));
    assert_eq!(a.task(&from_b.id).column_id, review.id);
    assert_eq!(a.trash().len(), 1);
    assert!(a.task(&l3.id).deleted);

    // B gets the copy; both boards are identical.
    b.sync().await;
    assert_converged(&a, &b);
    let mut ids = vec![l1.id.clone(), l2.id.clone(), from_b.id.clone()];
    ids.sort();
    assert_eq!(live_ids(&pull_all(&b.client).await, "board_tasks"), ids);

    // The local profile itself is untouched.
    let local = Store::open(&a.local_db()).unwrap();
    assert_eq!(
        board::list_tasks(&local, None, &Default::default()).unwrap(),
        local_before.tasks
    );
    assert_eq!(board::list_trash(&local, None).unwrap(), local_before.trash);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn importing_into_a_new_account_merges_with_the_seeded_board() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let ada = GoogleUser::new("ada");
    let mut a = Machine::new("A", &cloud);
    let local_pending = board::resolve_column(a.store(), None, "Pending").unwrap();
    board::create_column(a.store(), None, "Later", None, None).unwrap();
    let t = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Before the account".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(t.column_id, local_pending.id);

    assert!(a.sign_in(&cloud, &ada, Import::Yes).await.asked_to_import);
    let report = a.sync().await;
    assert!(report.seeded, "{report:?}");
    let imported = report.imported.expect("copied");
    assert_eq!((imported.tasks_copied, imported.columns_copied), (1, 1));
    let mut expected = default_column_names();
    expected.push("Later".into());
    assert_eq!(a.column_names(), expected);
    assert_unique_names(&a.column_names());
    let ws = a.user().workspace_id.clone();
    assert_eq!(
        a.task(&t.id).column_id,
        seed_id(&ws, "board_columns", "Pending"),
        "the local Pending merged into the seeded one"
    );

    let mut b = Machine::new("B", &cloud);
    let signed_in = b.sign_in(&cloud, &ada, Import::Yes).await;
    assert!(!signed_in.asked_to_import, "B has no local data");
    assert!(!b.sync().await.seeded);
    assert_converged(&a, &b);
}
