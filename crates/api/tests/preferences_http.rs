//! Phase 4: appearance preferences, persisted.
//!
//! The defect these tests cover was measured, not theorised: the client has
//! been PUTting `motion`, `color_mode` and `accent` since the appearance panel
//! shipped, while `PreferencesPatch` had no fields for the last two and used
//! `deny_unknown_fields`. So every save that included a mode or an accent was
//! answered with **422**, and the client's own comment -- "a failed fetch is not
//! an error state -- the cache is better than resetting someone's motion
//! setting because the backend was down" -- turned that 422 into silence. The
//! choice survived in localStorage and nowhere else, which is exactly the
//! "unverified DB-backed persistence" the phase brief named.
//!
//! What is asserted here:
//!
//! - a PUT carrying mode and accent is accepted, and both come back on GET;
//! - `Some(None)` clears a stored choice while `None` leaves it alone, so the
//!   client's "absent means keep my value" rule survives a round trip;
//! - an accent that is not `#rrggbb` is refused with the field named, because
//!   the value lands in a style attribute and a bad one is worse than a refusal;
//! - a reader who has never chosen still gets `null`, not an invented default.

use std::sync::Arc;

use axum::body::Body;
use axum::http::StatusCode;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

/// A fresh in-memory database per test: these assertions are about what is
/// stored, so a shared store would make the order of the tests matter.
async fn app() -> axum::Router {
    let state = AppState::new(
        Arc::new(Config::default()),
        career_os_db::pool::open_in_memory()
            .await
            .expect("in-memory db"),
    );
    router(state)
}

/// Loopback, the same way `http.rs` does it: with no API key configured the auth
/// middleware allows loopback only, and `oneshot` has no real socket.
fn from_loopback<B>(req: axum::http::Request<B>) -> axum::http::Request<B> {
    let mut req = req;
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            4000,
        ))));
    req
}

struct Res {
    status: axum::http::StatusCode,
    body: serde_json::Value,
}

async fn send(app: &axum::Router, req: axum::http::Request<Body>) -> Res {
    let res = app.clone().oneshot(from_loopback(req)).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    Res { status, body }
}

async fn get(app: &axum::Router, path: &str) -> Res {
    send(
        app,
        axum::http::Request::get(path).body(Body::empty()).unwrap(),
    )
    .await
}

async fn put(app: &axum::Router, path: &str, patch: serde_json::Value) -> Res {
    send(
        app,
        axum::http::Request::builder()
            .method("PUT")
            .uri(path)
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&patch).unwrap()))
            .unwrap(),
    )
    .await
}

#[tokio::test]
async fn a_save_carrying_mode_and_accent_is_accepted_and_comes_back() {
    let app = app().await;
    let res = put(
        &app,
        "/preferences",
        json!({ "motion": "reduced", "colorMode": "dark", "accent": "#3ba55d" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["motion"], "reduced");
    // The two fields the client had been sending all along.
    assert_eq!(res.body["colorMode"], "dark");
    assert_eq!(res.body["accent"], "#3ba55d");

    // And they survive a read from the same database.
    let res = get(&app, "/preferences").await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.body["colorMode"], "dark", "{}", res.body);
    assert_eq!(res.body["accent"], "#3ba55d");
    assert_eq!(res.body["motion"], "reduced");
}

#[tokio::test]
async fn a_reader_who_has_never_chosen_gets_null_not_a_default() {
    let app = app().await;
    let res = get(&app, "/preferences").await;
    assert_eq!(res.body["colorMode"], serde_json::Value::Null);
    assert_eq!(res.body["accent"], serde_json::Value::Null);
}

#[tokio::test]
async fn a_null_clears_a_stored_choice_and_an_absent_keeps_it() {
    let app = app().await;
    put(
        &app,
        "/preferences",
        json!({ "accent": "#3ba55d", "colorMode": "dark" }),
    )
    .await;

    // `Some(None)` is a deliberate clear.
    let res = put(&app, "/preferences", json!({ "accent": null })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["accent"], serde_json::Value::Null);
    // The mode is untouched, because the patch did not mention it.
    assert_eq!(res.body["colorMode"], "dark");

    // Absent is the same as null here, but the distinction is what lets a
    // client say "I have never chosen" without the server inventing one.
    let res = put(&app, "/preferences", json!({ "motion": "none" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["accent"], serde_json::Value::Null);
    assert_eq!(res.body["motion"], "none");
}

#[tokio::test]
async fn an_accent_that_is_not_a_hex_colour_is_refused_and_named() {
    let app = app().await;
    let res = put(&app, "/preferences", json!({ "accent": "chartreuse" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    // The field is named, which is what lets a form point at one input.
    assert_eq!(res.body["error"]["field"], "accent");

    // A short or long hex, a missing `#`, and a non-hex digit all refuse.
    for bad in ["#fff", "#gggggg", "3ba55d", "#3ba55dff"] {
        let res = put(&app, "/preferences", json!({ "accent": bad })).await;
        assert_eq!(
            res.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "`{bad}` must be refused"
        );
    }
}

#[tokio::test]
async fn a_partial_put_still_returns_the_full_stored_object() {
    let app = app().await;
    put(
        &app,
        "/preferences",
        json!({ "colorMode": "dark", "accent": "#3ba55d" }),
    )
    .await;
    let res = put(&app, "/preferences", json!({ "motion": "reduced" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body["colorMode"], "dark",
        "a partial put must not lose it"
    );
    assert_eq!(res.body["accent"], "#3ba55d");
    assert_eq!(res.body["motion"], "reduced");
    assert_eq!(res.body["themeId"], "ember");
}

#[tokio::test]
async fn the_mode_axis_accepts_each_of_its_three_values() {
    let app = app().await;
    for mode in ["light", "dark", "system"] {
        let res = put(&app, "/preferences", json!({ "colorMode": mode })).await;
        assert_eq!(res.status, StatusCode::OK, "{mode}: {}", res.body);
        assert_eq!(res.body["colorMode"], mode);
    }
    // `bright` is not a mode, and refusing it here is what keeps a style block
    // from being asked to resolve it later.
    let res = put(&app, "/preferences", json!({ "colorMode": "bright" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn the_spelling_a_shipped_client_sends_is_accepted() {
    // The regression test for the actual defect: the client sent `color_mode`
    // while the patch struct declared camelCase, and `deny_unknown_fields`
    // answered 422 for every save that carried it. Accepting both spellings is
    // what makes an existing client work without waiting for a release of it.
    let app = app().await;
    let res = put(
        &app,
        "/preferences",
        json!({ "motion": "reduced", "color_mode": "dark", "accent": "#3ba55d" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["colorMode"], "dark");
    assert_eq!(res.body["accent"], "#3ba55d");

    // And the contract's own spelling still works, so a new client is not
    // broken by the compatibility.
    let res = put(&app, "/preferences", json!({ "colorMode": "system" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["colorMode"], "system");
}
