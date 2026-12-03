//! Project roles end to end (protocol 4, `docs/sync-protocol.md` → Projects → Roles): a developer's computer holds
//! only the tasks assigned to it, and its changes stay within them.

use workdesk_core::board::{self, NewTask, TaskPatch};
use workdesk_core::projects;
use workdesk_core::sync::Role;

use crate::support::{share_project, two_people, Cloud};

fn ids(tasks: Vec<board::Task>) -> Vec<String> {
    let mut ids: Vec<String> = tasks.into_iter().map(|t| t.id).collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn a_developer_holds_and_changes_only_its_tasks() {
    let Some(mut cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b, ..) = two_people(&cloud).await;
    let p = share_project(&mut a, &mut b, "Website").await;
    let bo_id = b.user().id.clone();

    // Ada makes Bo a developer and gives him one of two tasks (his member person came with his joining).
    let project = a
        .client
        .set_member_role(&p, &bo_id, Role::Developer)
        .await
        .expect("set Bo's role");
    assert_eq!(project.members[1].role, Role::Developer);
    let bo_person = projects::member_person_id(&p, &bo_id).expect("member person");
    assert!(
        board::list_people(a.store(), Some(&p))
            .unwrap()
            .iter()
            .any(|person| person.id == bo_person),
        "Bo's member person is on Ada's board"
    );
    let mine = board::create_task(
        a.store(),
        Some(&p),
        NewTask {
            title: "For Bo".into(),
            assignees: vec![bo_person.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    let other = board::create_task(
        a.store(),
        Some(&p),
        NewTask {
            title: "Not for Bo".into(),
            ..Default::default()
        },
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    let on_b = b.project(&p).expect("Bo holds the project");
    assert_eq!(
        (on_b.role, on_b.person_id.as_str()),
        (Role::Developer, bo_person.as_str())
    );
    assert_eq!(ids(b.tasks_in(&p)), std::slice::from_ref(&mine.id));

    // Bo's new task is his; he can't delete one.
    let found = board::create_task(
        b.store(),
        Some(&p),
        NewTask {
            title: "Found a bug".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(found.assignees[0].id, bo_person);
    assert!(board::delete_task(b.store(), Some(&p), &mine.id).is_err());
    board::update_task(
        b.store(),
        Some(&p),
        &mine.id,
        TaskPatch {
            title: Some("For Bo, started".into()),
            ..Default::default()
        },
    )
    .unwrap();
    b.sync().await;
    a.sync().await;
    assert_eq!(a.task_in(&p, &mine.id).title, "For Bo, started");
    assert!(a.tasks_in(&p).iter().any(|t| t.id == found.id));

    // Ada takes Bo off his first task: it leaves Bo's computer, and nothing of it is pushed back.
    board::update_task(
        a.store(),
        Some(&p),
        &mine.id,
        TaskPatch {
            assignees: Some(vec![]),
            ..Default::default()
        },
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(ids(b.tasks_in(&p)), std::slice::from_ref(&found.id));
    a.sync().await;
    assert_eq!(
        a.task_in(&p, &mine.id).title,
        "For Bo, started",
        "Ada still has it"
    );

    // A manager again: Bo holds every task.
    a.client
        .set_member_role(&p, &bo_id, Role::Manager)
        .await
        .expect("set Bo's role");
    b.sync().await;
    let mut all = vec![mine.id, other.id, found.id];
    all.sort();
    assert_eq!(ids(b.tasks_in(&p)), all);
    cloud.stop().await;
}
