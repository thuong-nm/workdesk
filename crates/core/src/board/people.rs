use rusqlite::{params, Connection};

use super::Person;
use crate::projects::scope;
use crate::text::{collapse_spaces, name_key};
use crate::{now_ms, Error, Result, Store};

pub(crate) fn list(conn: &Connection, ws: &str) -> Result<Vec<Person>> {
    let members = crate::projects::member_people(conn, ws)?.unwrap_or_default();
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, avatar FROM people WHERE workspace_id = ?1 AND deleted = 0 ORDER BY name COLLATE NOCASE, id",
    )?;
    let rows = stmt.query_map([ws], |r| {
        let id: String = r.get(0)?;
        Ok(Person {
            member: members.contains(&id),
            id,
            name: r.get(1)?,
            avatar: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Everyone known to the workspace (people are created by assigning them on the personal board; a project's members
/// each have one, `member` set, D107), with their pictures.
pub fn list_people(store: &Store, project: Option<&str>) -> Result<Vec<Person>> {
    let ws = scope(store.conn(), store.workspace_id(), project)?;
    list(store.conn(), &ws)
}

/// Finds a person by id or case-insensitive name; `None` if nobody matches.
pub(crate) fn find(conn: &Connection, ws: &str, key: &str) -> Result<Option<Person>> {
    let all = list(conn, ws)?;
    let k = name_key(key);
    Ok(all
        .iter()
        .find(|p| p.id == key.trim())
        .or_else(|| all.iter().find(|p| name_key(&p.name) == k))
        .cloned())
}

pub(crate) fn resolve_existing(conn: &Connection, ws: &str, key: &str) -> Result<Person> {
    find(conn, ws, key)?.ok_or_else(|| {
        Error::not_found(
            "person",
            key,
            list(conn, ws)
                .unwrap_or_default()
                .into_iter()
                .map(|p| p.name)
                .collect(),
        )
    })
}

/// Resolves names (or ids) to people, creating a person for every unknown name. Duplicates are dropped and
/// the order is kept. On a project (D107) only its members can be named, plus the people in `keep` (a task's
/// current assignees, so a former member stays on the tasks they had); nobody is created.
pub(crate) fn resolve_or_create(
    conn: &Connection,
    ws: &str,
    keys: &[String],
    keep: &[String],
) -> Result<Vec<Person>> {
    let members = crate::projects::member_people(conn, ws)?;
    let mut out: Vec<Person> = Vec::new();
    for key in keys {
        let name = collapse_spaces(key);
        if name.is_empty() {
            continue;
        }
        let person = match &members {
            Some(members) => {
                let allowed: Vec<Person> = list(conn, ws)?
                    .into_iter()
                    .filter(|p| members.contains(&p.id) || keep.contains(&p.id))
                    .collect();
                let k = name_key(&name);
                match allowed
                    .iter()
                    .find(|p| p.id == name)
                    .or_else(|| allowed.iter().find(|p| name_key(&p.name) == k))
                {
                    Some(p) => p.clone(),
                    None => return Err(not_a_member(conn, ws, &name, members)?),
                }
            }
            None => match find(conn, ws, &name)? {
                Some(p) => p,
                None => {
                    crate::projects::require_manager(conn, ws, "add people to it")?;
                    if name.chars().count() > 60 {
                        return Err(Error::Invalid(format!(
                            "\"{name}\" is too long for a name (60 characters at most)."
                        )));
                    }
                    let id = crate::new_id();
                    conn.execute(
                        "INSERT INTO people (id, workspace_id, created_at, updated_at, name) VALUES (?1, ?2, ?3, ?3, ?4)",
                        params![id, ws, now_ms(), name],
                    )?;
                    Person {
                        id,
                        name,
                        avatar: String::new(),
                        member: false,
                    }
                }
            },
        };
        if !out.iter().any(|p| p.id == person.id) {
            out.push(person);
        }
    }
    Ok(out)
}

/// The error for naming someone who isn't a member of the project `ws` (D107), listing its members.
fn not_a_member(conn: &Connection, ws: &str, name: &str, members: &[String]) -> Result<Error> {
    let names: Vec<String> = list(conn, ws)?
        .into_iter()
        .filter(|p| members.contains(&p.id))
        .map(|p| p.name)
        .collect();
    let board = crate::projects::board_name(conn, ws)?;
    let members = if names.is_empty() {
        "It has no other members yet.".to_string()
    } else {
        format!("Its members: {}.", names.join(", "))
    };
    Ok(Error::Invalid(format!(
        "Tasks on \u{201c}{board}\u{201d} go to its members, and \u{201c}{name}\u{201d} isn't one. {members} To add someone, \
         invite them in the project's Settings\u{2026} first."
    )))
}

/// Public wrapper of [`resolve_or_create`] in its own transaction.
pub fn resolve_or_create_people(
    store: &mut Store,
    project: Option<&str>,
    names: &[String],
) -> Result<Vec<Person>> {
    let personal = store.workspace_id().to_string();
    store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        resolve_or_create(tx, &ws, names, &[])
    })
}
