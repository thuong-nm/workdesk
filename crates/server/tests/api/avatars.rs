//! Avatars (docs/sync-protocol.md → Avatars): the Google picture taken at sign-in (from the fake Google), an uploaded
//! one instead (`PUT` / `DELETE /v1/me/avatar`), the user JSON, and the member people of every project.

use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use reqwest::Method;
use serde_json::{json, Value};
use uuid::Uuid;
use workdesk_server::projects::member_person_id;

use crate::common::*;

/// The start of a PNG, enough for the server's type check.
fn png(fill: u8, len: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.resize(len.max(8), fill);
    bytes
}

fn jpeg(fill: u8, len: usize) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0];
    bytes.resize(len.max(4), fill);
    bytes
}

fn data_url(image_type: &str, bytes: &[u8]) -> String {
    format!("data:{image_type};base64,{}", STANDARD.encode(bytes))
}

const PICTURE: &str = "https://lh3.googleusercontent.com/a/ACg8ocAda=s50-c";

/// The fake Google's next account: `picture` as the claim, when given.
fn google_account(api: &Api, subject: &str, picture: Option<&str>) {
    let mut claims = json!({
        "sub": subject, "email": format!("{subject}@example.com"), "email_verified": true, "name": "Ada"
    });
    if let Some(picture) = picture {
        claims["picture"] = json!(picture);
    }
    api.google().set_claims(claims);
}

async fn sign_in(api: &Api) -> Session {
    Session::from_tokens(&api.sign_in_tokens("dev-a").await)
}

async fn me(api: &Api, token: &str) -> Value {
    let resp = api.get_auth("/v1/auth/me", token).await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text);
    resp.body["user"].clone()
}

/// Waits (up to 10 s) until the account shows `avatar`: the Google picture is fetched after the sign-in.
async fn avatar_becomes(api: &Api, token: &str, avatar: &str) -> Value {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let user = me(api, token).await;
        if user["avatar"] == avatar {
            return user;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "avatar never became {}…: {}",
            avatar.chars().take(40).collect::<String>(),
            user["avatar"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(40)
                .collect::<String>()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Waits (up to 10 s) until the fake Google got `n` picture requests, then a moment for the server to store what it
/// got.
async fn picture_requests_reach(api: &Api, n: usize) -> Vec<String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while api.google().picture_requests().len() < n {
        assert!(tokio::time::Instant::now() < deadline, "no picture request");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    api.google().picture_requests()
}

/// The account's member person in the project, as the member pulls it.
async fn member_person(api: &Api, s: &Session, p: &str) -> Value {
    let id = member_person_id(Uuid::parse_str(p).expect("project id"), s.user_id()).to_string();
    let pulled = api.pull_ws(&s.access, p, 0, None).await;
    pulled["records"]
        .as_array()
        .expect("records")
        .iter()
        .find(|r| r["id"] == id.as_str())
        .cloned()
        .unwrap_or_else(|| panic!("no member person: {pulled}"))
}

/// Waits (up to 10 s) until the account's member person in `p` shows `avatar`: after a sign-in, the member people
/// follow the account a moment later.
async fn person_avatar_becomes(api: &Api, s: &Session, p: &str, avatar: &str) -> Value {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let person = member_person(api, s, p).await;
        if person["data"]["avatar"] == avatar {
            return person;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the member person never followed the account's avatar"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn put_avatar(api: &Api, token: &str, body: Value) -> Resp {
    api.request(Method::PUT, "/v1/me/avatar", Some(token), Some(body), &[])
        .await
}

#[tokio::test]
async fn the_google_picture_is_taken_at_sign_in() {
    let Some(api) = setup().await else { return };
    let first = png(1, 300);
    api.google().set_picture("image/png", first.clone());
    google_account(&api, "sub-ada", Some(PICTURE));
    let s = sign_in(&api).await;
    let first_url = data_url("image/png", &first);
    let user = avatar_becomes(&api, &s.access, &first_url).await;
    assert_eq!(user["avatar_custom"], false);
    // Only Google's picture host, asked for a 96 px square.
    assert_eq!(
        api.google().picture_requests(),
        ["/pictures/a/ACg8ocAda=s96-c"]
    );

    // A project shows it on the member person, from its registration on.
    let p = api.new_project(&s, "Board").await;
    assert_eq!(
        member_person(&api, &s, &p).await["data"]["avatar"],
        first_url.as_str()
    );

    // A new picture at the next sign-in: the account and its member people follow, with a server stamp.
    let second = jpeg(2, 500);
    api.google().set_picture("image/jpeg", second.clone());
    let s = sign_in(&api).await;
    let second_url = data_url("image/jpeg", &second);
    avatar_becomes(&api, &s.access, &second_url).await;
    let person = person_avatar_becomes(&api, &s, &p, &second_url).await;
    assert_eq!(person["device_id"], "server");
    assert_eq!(
        person["fields"]["avatar"],
        fstamp(person["hlc"].as_str().unwrap(), "server")
    );
    assert!(person["fields"]["avatar"].as_str().unwrap() > "000000000000000-00000/server");
    // The refresh answer carries it too.
    let refreshed = api
        .post("/v1/auth/refresh", json!({ "refresh_token": &s.refresh }))
        .await;
    assert_eq!(refreshed.body["user"]["avatar"], second_url.as_str());

    // What the server does not take, the sign-in going through each time: a picture elsewhere (never fetched), too
    // large, or not a picture. The avatar stays.
    let requests = api.google().picture_requests().len();
    google_account(
        &api,
        "sub-ada",
        Some("https://evil.example/a/ACg8ocAda=s96-c"),
    );
    let s = sign_in(&api).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(api.google().picture_requests().len(), requests);
    assert_eq!(me(&api, &s.access).await["avatar"], second_url.as_str());
    google_account(&api, "sub-ada", Some(PICTURE));
    api.google().set_picture("image/png", png(3, 64 * 1024 + 1));
    let s = sign_in(&api).await;
    picture_requests_reach(&api, requests + 1).await;
    assert_eq!(me(&api, &s.access).await["avatar"], second_url.as_str());
    api.google()
        .set_picture("text/html", b"<html></html>".to_vec());
    let s = sign_in(&api).await;
    picture_requests_reach(&api, requests + 2).await;
    assert_eq!(me(&api, &s.access).await["avatar"], second_url.as_str());
    api.google()
        .set_picture("image/png", b"not a png at all".to_vec());
    let s = sign_in(&api).await;
    picture_requests_reach(&api, requests + 3).await;
    assert_eq!(me(&api, &s.access).await["avatar"], second_url.as_str());
    // Exactly 64 KB is fine.
    let largest = png(4, 64 * 1024);
    api.google()
        .set_picture("image/png; charset=binary", largest.clone());
    let s = sign_in(&api).await;
    avatar_becomes(&api, &s.access, &data_url("image/png", &largest)).await;

    // A Google account without a picture: no avatar.
    google_account(&api, "sub-ada", None);
    let s = sign_in(&api).await;
    avatar_becomes(&api, &s.access, "").await;
    person_avatar_becomes(&api, &s, &p, "").await;
}

#[tokio::test]
async fn an_uploaded_avatar_replaces_the_google_picture() {
    let Some(api) = setup().await else { return };
    let google = png(1, 200);
    api.google().set_picture("image/png", google.clone());
    google_account(&api, "sub-bo", Some(PICTURE));
    let s = sign_in(&api).await;
    let google_url = data_url("image/png", &google);
    avatar_becomes(&api, &s.access, &google_url).await;
    // A project it owns, and one it joined.
    let other = api.new_user().await;
    let own = api.new_project(&s, "Mine").await;
    let joined = api.new_project(&other, "Theirs").await;
    api.add_member(&other, &joined, &s).await;
    for p in [&own, &joined] {
        assert_eq!(
            member_person(&api, &s, p).await["data"]["avatar"],
            google_url.as_str()
        );
    }

    // Upload: the answer, /me and every member person show it.
    let custom = jpeg(9, 1_000);
    let custom_url = data_url("image/jpeg", &custom);
    let put = put_avatar(&api, &s.access, json!({ "avatar": &custom_url })).await;
    assert_eq!(put.status.as_u16(), 200, "{}", put.text);
    assert_eq!(put.body["user"]["avatar"], custom_url.as_str());
    assert_eq!(put.body["user"]["avatar_custom"], true);
    assert_eq!(put.body["user"]["id"], s.user["id"]);
    assert_eq!(me(&api, &s.access).await, put.body["user"]);
    let mut seqs = Vec::new();
    for p in [&own, &joined] {
        let person = member_person(&api, &s, p).await;
        assert_eq!(person["data"]["avatar"], custom_url.as_str());
        assert_eq!(
            person["fields"]["avatar"],
            fstamp(person["hlc"].as_str().unwrap(), "server")
        );
        seqs.push(person["server_seq"].clone());
    }
    // The same again changes nothing.
    let again = put_avatar(&api, &s.access, json!({ "avatar": &custom_url })).await;
    assert_eq!(again.body, put.body);
    for (p, seq) in [&own, &joined].into_iter().zip(&seqs) {
        assert_eq!(&member_person(&api, &s, p).await["server_seq"], seq);
    }
    // The next sign-in keeps the uploaded one (as this account: `new_user` signed another one in on the fake Google).
    google_account(&api, "sub-bo", Some(PICTURE));
    let s = sign_in(&api).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(me(&api, &s.access).await["avatar"], custom_url.as_str());

    // Removed: back to the Google picture, everywhere.
    let deleted = api.delete_auth("/v1/me/avatar", &s.access).await;
    assert_eq!(deleted.status.as_u16(), 200, "{}", deleted.text);
    assert_eq!(deleted.body["user"]["avatar"], google_url.as_str());
    assert_eq!(deleted.body["user"]["avatar_custom"], false);
    for p in [&own, &joined] {
        assert_eq!(
            member_person(&api, &s, p).await["data"]["avatar"],
            google_url.as_str()
        );
    }
    // An account without a Google picture: no avatar at all once removed.
    let plain = api.new_user().await;
    let png_url = data_url("image/png", &png(5, 100));
    let put = put_avatar(&api, &plain.access, json!({ "avatar": &png_url })).await;
    assert_eq!(put.body["user"]["avatar"], png_url.as_str());
    let deleted = api.delete_auth("/v1/me/avatar", &plain.access).await;
    assert_eq!(deleted.body["user"]["avatar"], "");
    assert_eq!(deleted.body["user"]["avatar_custom"], false);
}

#[tokio::test]
async fn uploads_are_checked() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let webp = {
        let mut bytes = b"RIFF\0\0\0\0WEBPVP8 ".to_vec();
        bytes.resize(64, 0);
        bytes
    };
    let ok = data_url("image/webp", &webp);
    assert_eq!(
        put_avatar(&api, &s.access, json!({ "avatar": &ok }))
            .await
            .status
            .as_u16(),
        200
    );

    let too_large = data_url("image/png", &png(0, 32 * 1024 + 1));
    let largest = data_url("image/png", &png(0, 32 * 1024));
    for bad in [
        json!({ "avatar": "" }),
        json!({ "avatar": "https://example.com/me.png" }),
        json!({ "avatar": data_url("image/gif", b"GIF89a") }),
        json!({ "avatar": data_url("image/svg+xml", b"<svg/>") }),
        json!({ "avatar": too_large }),
        json!({ "avatar": "data:image/png;base64,***" }),
        json!({ "avatar": data_url("image/jpeg", &png(0, 100)) }),
        json!({ "avatar": data_url("image/png", b"plain text") }),
    ] {
        let resp = put_avatar(&api, &s.access, bad.clone()).await;
        assert_field_error(&resp, "avatar");
    }
    for bad in [json!({}), json!({ "avatar": 5 })] {
        assert_error(&put_avatar(&api, &s.access, bad).await, 400, "validation");
    }
    // Nothing changed; 32 KB is fine.
    assert_eq!(me(&api, &s.access).await["avatar"], ok.as_str());
    let put = put_avatar(&api, &s.access, json!({ "avatar": largest })).await;
    assert_eq!(put.status.as_u16(), 200, "{}", put.text);

    // Signed in only.
    assert_error(
        &api.request(
            Method::PUT,
            "/v1/me/avatar",
            None,
            Some(json!({ "avatar": &ok })),
            &[],
        )
        .await,
        401,
        "unauthorized",
    );
    assert_error(
        &api.request(Method::DELETE, "/v1/me/avatar", None, None, &[])
            .await,
        401,
        "unauthorized",
    );
}

/// At start, every member person shows its account's avatar (written by a binary without avatars, or missed).
#[tokio::test]
async fn member_people_follow_their_account_at_start() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let member = api.new_user().await;
    let p = api.new_project(&owner, "Board").await;
    api.add_member(&owner, &p, &member).await;
    let avatar = data_url("image/png", &png(7, 50));
    sqlx::query("UPDATE users SET custom_avatar = $2 WHERE id = $1")
        .bind(member.user_id())
        .bind(&avatar)
        .execute(api.server.pool())
        .await
        .expect("an avatar the member people missed");
    assert_eq!(member_person(&api, &member, &p).await["data"]["avatar"], "");

    workdesk_server::prepare_data(api.server.pool()).await;
    let person = member_person(&api, &member, &p).await;
    assert_eq!(person["data"]["avatar"], avatar.as_str());
    let seq = person["server_seq"].clone();
    workdesk_server::prepare_data(api.server.pool()).await;
    assert_eq!(member_person(&api, &member, &p).await["server_seq"], seq);
    // The owner's, without an avatar, was left alone.
    assert_eq!(
        member_person(&api, &owner, &p).await["hlc"],
        "000000000000000-00000"
    );
}
