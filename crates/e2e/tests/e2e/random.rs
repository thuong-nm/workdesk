//! Many rounds of random offline changes on two machines (tasks, assignees, trash, columns, types), synced in
//! alternating orders: after every round both machines show exactly the same board. Deterministic (fixed seed).

use std::collections::BTreeMap;

use workdesk_core::board::{self, NewTask, Position, Task, TaskPatch};

use crate::support::{
    assert_converged, live_ids, pull_all, sync_round, two_machines, Cloud, GoogleUser, Machine,
};

/// A small deterministic random generator (SplitMix64; the test must be reproducible).
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }

    /// `n` distinct items in random order.
    fn some<T: Clone>(&mut self, items: &[T], n: usize) -> Vec<T> {
        let mut out = items.to_vec();
        for i in (1..out.len()).rev() {
            out.swap(i, self.below(i + 1));
        }
        out.truncate(n);
        out
    }

    fn position(&mut self) -> Position {
        match self.below(3) {
            0 => Position::Top,
            1 => Position::Bottom,
            _ => Position::Index(self.below(4)),
        }
    }
}

const PEOPLE: &[&str] = &["An", "Bao", "Chi", "Dung"];
const COLUMN_NAMES: &[&str] = &["Review", "QA", "Later", "Ideas", "Pending", "Done"];
const COLORS: &[&str] = &["pencil", "blue", "green", "red", "orange"];

/// `true` when the change was made; a refused one (a name already taken, a column still in use…) is skipped.
fn made<T>(r: workdesk_core::Result<T>) -> bool {
    match r {
        Ok(_) => true,
        Err(workdesk_core::Error::Invalid(_) | workdesk_core::Error::ColumnNotEmpty { .. }) => {
            false
        }
        Err(e) => panic!("unexpected error: {e}"),
    }
}

fn names(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// One random change on `m`, as a user (or Claude) would make it. Returns what it did, `None` when the chosen
/// change did not apply.
fn random_change(m: &mut Machine, rng: &mut Rng, label: &str) -> Option<&'static str> {
    let tasks: Vec<Task> = m.tasks().into_iter().chain(m.trash()).collect();
    let columns: Vec<String> = m.columns().into_iter().map(|c| c.id).collect();
    let types: Vec<String> = m
        .types()
        .into_iter()
        .map(|t| t.id)
        .chain([String::new()])
        .collect();
    let trashed: Vec<Task> = tasks.iter().filter(|t| t.deleted).cloned().collect();
    let task = (!tasks.is_empty()).then(|| rng.pick(&tasks));
    let in_trash = (!trashed.is_empty()).then(|| rng.pick(&trashed));
    let s = m.store();
    let edit = |s: &mut workdesk_core::Store, t: &Task, patch: TaskPatch| {
        made(board::update_task(s, None, &t.id, patch))
    };
    match rng.below(18) {
        0 | 1 => {
            let n = rng.below(3);
            made(board::create_task(
                s,
                None,
                NewTask {
                    title: format!("Task {label}"),
                    column: Some(rng.pick(&columns)),
                    task_type: Some(rng.pick(&types)),
                    assignees: names(&rng.some(PEOPLE, n)),
                    position: rng.position(),
                    ..Default::default()
                },
            ))
            .then_some("create task")
        }
        2 => {
            let patch = TaskPatch {
                title: Some(format!("Title {label}")),
                ..Default::default()
            };
            edit(s, &task?, patch).then_some("edit title")
        }
        3 => {
            let patch = TaskPatch {
                description: Some(format!("Notes {label}")),
                ..Default::default()
            };
            edit(s, &task?, patch).then_some("edit description")
        }
        4 => {
            let patch = TaskPatch {
                task_type: Some(rng.pick(&types)),
                ..Default::default()
            };
            edit(s, &task?, patch).then_some("set type")
        }
        5 | 6 => {
            let n = 2 + rng.below(3);
            let patch = TaskPatch {
                assignees: Some(names(&rng.some(PEOPLE, n))),
                ..Default::default()
            };
            edit(s, &task?, patch).then_some("set assignees")
        }
        7 => {
            let t = task.filter(|t| !t.deleted)?;
            let column = rng.pick(&columns);
            made(board::move_task(
                s,
                None,
                &t.id,
                Some(&column),
                rng.position(),
            ))
            .then_some("move task")
        }
        8 => {
            let t = task.filter(|t| !t.deleted)?;
            made(board::delete_task(s, None, &t.id)).then_some("trash task")
        }
        9 => made(board::restore_task(s, None, &in_trash?.id)).then_some("restore task"),
        10 => made(board::purge_task(s, None, &in_trash?.id)).then_some("purge task"),
        11 => {
            let (name, color) = (rng.pick(COLUMN_NAMES), rng.pick(COLORS));
            made(board::create_column(
                s,
                None,
                name,
                Some(color),
                Some(rng.position()),
            ))
            .then_some("create column")
        }
        12 => {
            let (column, name) = (rng.pick(&columns), rng.pick(COLUMN_NAMES));
            made(board::rename_column(s, None, &column, name)).then_some("rename column")
        }
        13 => {
            let column = rng.pick(&columns);
            made(board::move_column(s, None, &column, rng.position())).then_some("move column")
        }
        14 => {
            let (gone, target) = (rng.pick(&columns), rng.pick(&columns));
            (gone != target && made(board::delete_column(s, None, &gone, Some(&target))))
                .then_some("delete column")
        }
        15 => {
            let (column, color) = (rng.pick(&columns), rng.pick(COLORS));
            made(board::set_column_color(s, None, &column, color)).then_some("recolour column")
        }
        16 => {
            let name = format!("Kind {}", rng.below(3));
            made(board::create_type(s, None, &name, Some(rng.pick(COLORS))))
                .then_some("create type")
        }
        _ => {
            let ty = rng.pick(&types);
            if ty.is_empty() {
                None
            } else if rng.below(2) == 0 {
                made(board::delete_type(s, None, &ty)).then_some("delete type")
            } else {
                let name = format!("Kind {label}");
                made(board::update_type(s, None, &ty, Some(&name), None)).then_some("rename type")
            }
        }
    }
}

/// 30 rounds from `seed`: both machines change things offline, then sync (alternating who goes first); after every
/// round the boards are identical. Counts each kind of change made in `done`.
async fn rounds(a: &mut Machine, b: &mut Machine, seed: u64, done: &mut BTreeMap<&str, usize>) {
    let mut rng = Rng(seed);
    for round in 0..30 {
        for (name, m) in [("A", &mut *a), ("B", &mut *b)] {
            for k in 0..1 + rng.below(4) {
                let label = format!("{name} s{seed} r{round} c{k}");
                if let Some(what) = random_change(m, &mut rng, &label) {
                    *done.entry(what).or_default() += 1;
                }
            }
        }
        if round % 2 == 0 {
            sync_round(a, b).await;
        } else {
            sync_round(b, a).await;
        }
        assert_converged(a, b);
        // Nothing is hidden: the board has a column, and every live task the account holds is on it.
        assert!(
            !a.columns().is_empty(),
            "seed {seed} round {round}: no column left"
        );
        let mut visible: Vec<String> = a.tasks().into_iter().map(|t| t.id).collect();
        visible.sort();
        let server = pull_all(&a.client).await;
        assert_eq!(
            visible,
            live_ids(&server, "board_tasks"),
            "seed {seed} round {round}: live tasks missing from the board"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn random_offline_changes_on_both_machines_converge_every_round() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b) = two_machines(&cloud, &GoogleUser::new("ada")).await;
    for i in 0..4 {
        board::create_task(
            a.store(),
            None,
            NewTask {
                title: format!("Seed task {i}"),
                assignees: names(&["An", "Bao"]),
                ..Default::default()
            },
        )
        .unwrap();
    }
    a.sync().await;
    b.sync().await;
    assert_converged(&a, &b);

    // WORKDESK_E2E_SEEDS=<n> runs seeds 0..n instead (a longer search for divergence).
    let seeds: Vec<u64> = match std::env::var("WORKDESK_E2E_SEEDS") {
        Ok(n) => (0..n.trim().parse().expect("WORKDESK_E2E_SEEDS is a number")).collect(),
        Err(_) => vec![0x00e2_e5ee_d000_0001, 7, 42],
    };
    let mut done: BTreeMap<&str, usize> = BTreeMap::new();
    for seed in seeds {
        rounds(&mut a, &mut b, seed, &mut done).await;
    }
    assert_eq!(done.len(), 17, "every kind of change happened: {done:?}");
}
