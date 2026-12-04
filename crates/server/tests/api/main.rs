//! Integration tests of every endpoint against a real PostgreSQL (`TEST_DATABASE_URL` or a Docker container) and
//! the fake Google of `workdesk_server::test_support`. Without PostgreSQL the tests print
//! `SKIPPED: no PostgreSQL (…)` and pass; set `WORKDESK_TEST_REQUIRE_DB=1` to make them fail instead.

mod admin;
mod auth;
mod avatars;
mod common;
mod google;
mod migrations;
mod misc;
mod notifications;
mod numbers;
mod people;
mod projects;
mod roles;
mod sync;
