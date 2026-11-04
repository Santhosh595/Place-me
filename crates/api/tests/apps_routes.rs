//! Apps over HTTP.
//!
//! The properties worth an HTTP test rather than a unit test:
//!
//! - **A fresh install is never empty.** The catalogue ships with the build, so
//!   the first thing a reader sees is a working Apps page rather than an empty
//!   state they have to know how to fill. Nothing is *seeded into the database*
//!   -- the distinction matters, and `builtin_apps_are_not_stored_in_the_database`
//!   pins it.
//! - **`/apps/frequent` is not an app id.** Both paths match `/apps/{id}`, and
//!   the literal has to be declared first or a reader with frequent apps gets a
//!   404 telling them their ranking does not exist.
//! - **Ranking is by real opens.** "Frequently used" has to be built from what
//!   the reader clicked. A static order would be a popularity list wearing a
//!   personal label.
//! - **A duplicate name is a 409, not a 500.** The reader's mistake is renaming
//!   it; an internal error pages someone on call and tells them nothing.
//! - **An icon nobody drew is refused**, because storing it renders a globe
//!   forever with nothing pointing at the typo.
//! - **Built-ins cannot be deleted.** They are a file, not a row; a delete that
//!   quietly succeeded would mean the next upgrade brought the app back.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

async fn fresh() -> axum::Router {
    let pool = career_os_db::pool::open_in_memory()
        .await
        .expect("in-memory db");
    router(AppState::new(Arc::new(Config::default()), pool))
}

fn from_loopback<B>(req: Request<B>) -> Request<B> {
    let mut req = req;
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            4000,
        ))));
    req
}

async fn call(
    r: &axum::Router,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let b = match body {
        Some(v) => Body::from(serde_json::to_vec(&v).unwrap()),
        None => Body::empty(),
    };
    let req = from_loopback(
        Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(b)
            .unwrap(),
    );
    let res = r.clone().oneshot(req).await.expect("router responds");
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap_or_default();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

fn add(name: &str) -> Value {
    json!({
        "name": name,
        "category": "developer",
        "webUrl": "https://example.com",
        "icon": "globe"
    })
}

#[tokio::test]
async fn a_fresh_install_already_has_apps() {
    let r = fresh().await;
    let (status, body) = call(&r, "GET", "/apps", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let builtin = body["builtin"].as_array().expect("builtin is an array");
    assert!(
        builtin.len() >= 40,
        "expected a shipped catalogue, got {}",
        builtin.len()
    );
    assert!(
        body["custom"].as_array().expect("custom").is_empty(),
        "a new reader has added nothing"
    );
    assert_eq!(body["frequent"], json!([]));
    assert_eq!(body["totalOpens"], 0);
}

#[tokio::test]
async fn builtin_apps_are_not_stored_in_the_database() {
    let r = fresh().await;
    call(&r, "POST", "/apps", Some(add("Anything"))).await;

    // The catalogue is a build artefact, so it must not have created rows just
    // by being listed. If this ever fails, the catalogue is being copied into
    // the database and there is now a second copy to keep in step.
    let (_, body) = call(&r, "GET", "/apps", None).await;
    let custom = body["custom"].as_array().expect("custom");
    assert_eq!(custom.len(), 1, "only the reader's own app is stored");
    assert_eq!(custom[0]["name"], "Anything");
    assert_eq!(custom[0]["builtin"], false);
}

#[tokio::test]
async fn every_builtin_has_both_a_web_url_and_a_scheme() {
    let r = fresh().await;
    let (_, body) = call(&r, "GET", "/apps", None).await;
    for app in body["builtin"].as_array().unwrap() {
        let id = app["id"].as_str().unwrap();
        assert!(
            app["webUrl"].as_str().unwrap().starts_with("https://"),
            "{id} has no https web url"
        );
        assert!(
            app["appScheme"].as_str().is_some_and(|s| s.contains(':')),
            "{id} has no scheme, so the native launch could never be tried"
        );
        assert!(
            app["icon"].as_str().is_some_and(|i| !i.is_empty()),
            "{id} has no icon"
        );
    }
}

#[tokio::test]
async fn ids_are_unique_across_the_whole_catalogue() {
    let r = fresh().await;
    let (_, body) = call(&r, "GET", "/apps", None).await;
    let mut ids: Vec<String> = body["builtin"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap().to_string())
        .collect();
    let count = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), count, "two apps share an id");
}

#[tokio::test]
async fn a_reader_can_add_and_remove_their_own_app() {
    let r = fresh().await;
    let (status, body) = call(
        &r,
        "POST",
        "/apps",
        Some(json!({
            "name": "University Portal",
            "category": "student",
            "webUrl": "https://portal.example.edu",
            "appScheme": "university://home",
            "icon": "graduation-cap"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = body["id"].as_str().expect("id").to_string();
    assert_eq!(body["category"], "student");
    assert_eq!(body["appScheme"], "university://home");

    let (_, list) = call(&r, "GET", "/apps", None).await;
    assert_eq!(list["custom"].as_array().unwrap().len(), 1);

    let (status, _) = call(&r, "DELETE", &format!("/apps/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, list) = call(&r, "GET", "/apps", None).await;
    assert!(list["custom"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn a_duplicate_name_is_a_conflict_not_an_internal_error() {
    let r = fresh().await;
    assert_eq!(call(&r, "POST", "/apps", Some(add("Portal"))).await.0, 201);

    // Two entries called "Portal" cannot be told apart or deleted one at a time.
    let (status, body) = call(&r, "POST", "/apps", Some(add("Portal"))).await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "a duplicate must be a 409, not an internal error: {body}"
    );
    assert_eq!(body["error"]["code"], "conflict");
}

#[tokio::test]
async fn a_builtin_app_cannot_be_deleted() {
    let r = fresh().await;
    let (status, _) = call(&r, "DELETE", "/apps/github", None).await;
    assert!(
        status.is_client_error(),
        "expected a client error, got {status}"
    );
    // And it is still there afterwards.
    let (_, body) = call(&r, "GET", "/apps", None).await;
    assert!(body["builtin"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["id"] == "github"));
}

#[tokio::test]
async fn frequent_is_not_read_as_an_app_id() {
    let r = fresh().await;
    // Declare the literal before `/apps/{id}` or this returns a 404 for an app
    // called "frequent" that does not exist.
    let (status, body) = call(&r, "GET", "/apps/frequent", None).await;
    assert_eq!(status, StatusCode::OK, "got {body}");
    assert!(body.is_array());
}

#[tokio::test]
async fn frequently_used_is_ordered_by_real_opens() {
    let r = fresh().await;
    // Counts differ so an implementation that echoes insertion order fails.
    for (id, times) in [("github", 5), ("notion", 1), ("figma", 3)] {
        for _ in 0..times {
            assert_eq!(
                call(&r, "POST", &format!("/apps/{id}/open"), None).await.0,
                200
            );
        }
    }

    let (status, body) = call(&r, "GET", "/apps/frequent", None).await;
    assert_eq!(status, StatusCode::OK);
    let order: Vec<&str> = body
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["appId"].as_str().unwrap())
        .collect();
    assert_eq!(order, vec!["github", "figma", "notion"]);

    let (_, view) = call(&r, "GET", "/apps", None).await;
    assert_eq!(view["totalOpens"], 9);
}

#[tokio::test]
async fn an_unknown_icon_is_refused() {
    let r = fresh().await;
    let (status, body) = call(
        &r,
        "POST",
        "/apps",
        Some(json!({
            "name": "Typo App",
            "category": "developer",
            "webUrl": "https://example.com",
            "icon": "not-a-real-icon"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["field"], "icon");
}

#[tokio::test]
async fn a_known_icon_is_kept_verbatim() {
    let r = fresh().await;
    let (_, body) = call(
        &r,
        "POST",
        "/apps",
        Some(json!({
            "name": "Icon App",
            "category": "developer",
            "webUrl": "https://example.com",
            "icon": "database-zap"
        })),
    )
    .await;
    assert_eq!(body["icon"], "database-zap");
}

#[tokio::test]
async fn a_url_that_is_not_a_web_page_is_refused() {
    let r = fresh().await;
    // The web url is opened with `window.open`, but it is also stored and shown,
    // so a `javascript:` value has to be rejected at the edge rather than
    // trusted to the client.
    for url in [
        "javascript:alert(1)",
        "not-a-url",
        "ftp://files.example.com",
    ] {
        let (status, _) = call(
            &r,
            "POST",
            "/apps",
            Some(json!({
                "name": format!("App for {url}"),
                "category": "developer",
                "webUrl": url
            })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{url}");
    }
}

#[tokio::test]
async fn an_app_scheme_that_is_actually_a_url_is_refused() {
    let r = fresh().await;
    let (status, body) = call(
        &r,
        "POST",
        "/apps",
        Some(json!({
            "name": "Confused",
            "category": "developer",
            "webUrl": "https://example.com",
            "appScheme": "https://example.com"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["field"], "appScheme");
}

#[tokio::test]
async fn an_unknown_category_is_refused() {
    let r = fresh().await;
    let (status, _) = call(
        &r,
        "POST",
        "/apps",
        Some(json!({
            "name": "Mystery",
            "category": "hacker",
            "webUrl": "https://example.com"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn opening_an_app_that_does_not_exist_is_a_404() {
    let r = fresh().await;
    let (status, _) = call(&r, "POST", "/apps/not-a-real-app/open", None).await;
    assert!(status.is_client_error(), "got {status}");
}

#[tokio::test]
async fn the_handover_grace_period_comes_from_the_server() {
    let r = fresh().await;
    let (_, body) = call(&r, "GET", "/apps", None).await;
    let ms = body["handoverGraceMs"].as_u64().expect("grace period");
    // Too short to be a real launch on a slow machine, too long to feel broken.
    assert!(
        (500..=5_000).contains(&ms),
        "grace period of {ms}ms would mis-detect handoffs"
    );
}
#[tokio::test]
async fn a_deleted_app_leaves_no_ghost_in_frequently_used() {
    let r = fresh().await;
    let (_, body) = call(
        &r,
        "POST",
        "/apps",
        Some(json!({
            "name": "Ghost",
            "category": "developer",
            "webUrl": "https://ghost.example"
        })),
    )
    .await;
    let id = body["id"].as_str().unwrap();

    for _ in 0..4 {
        call(&r, "POST", &format!("/apps/{id}/open"), None).await;
    }
    let (_, ranked) = call(&r, "GET", "/apps/frequent", None).await;
    assert_eq!(ranked[0]["name"], "Ghost");

    assert_eq!(
        call(&r, "DELETE", &format!("/apps/{id}"), None).await.0,
        204
    );

    // Both halves matter. The write must remove the rows so the table does not
    // grow forever; the read must not show the app either way, or a reader is
    // shown a favourite they have deleted and cannot get rid of.
    let (_, ranked) = call(&r, "GET", "/apps/frequent", None).await;
    assert!(
        ranked.as_array().unwrap().is_empty(),
        "a deleted app is still ranked: {ranked}"
    );
    let (_, view) = call(&r, "GET", "/apps", None).await;
    assert_eq!(view["totalOpens"], 0, "its opens were not removed");
}

#[tokio::test]
async fn a_deleted_apps_opens_do_not_reach_a_new_app_that_reuses_the_name() {
    let r = fresh().await;
    let (_, first) = call(
        &r,
        "POST",
        "/apps",
        Some(json!({
            "name": "Reused",
            "category": "developer",
            "webUrl": "https://first.example"
        })),
    )
    .await;
    let first_id = first["id"].as_str().unwrap().to_string();
    for _ in 0..3 {
        call(&r, "POST", &format!("/apps/{first_id}/open"), None).await;
    }
    call(&r, "DELETE", &format!("/apps/{first_id}"), None).await;

    // Re-adding the same NAME gives a new id. If the opens were keyed by name
    // rather than id, the new app would inherit the old one's history and look
    // like a reader's favourite on the strength of someone else's clicks.
    let (_, second) = call(
        &r,
        "POST",
        "/apps",
        Some(json!({
            "name": "Reused",
            "category": "developer",
            "webUrl": "https://second.example"
        })),
    )
    .await;
    assert_ne!(second["id"].as_str().unwrap(), first_id);
    let (_, ranked) = call(&r, "GET", "/apps/frequent", None).await;
    assert!(
        ranked.as_array().unwrap().is_empty(),
        "the new app inherited history from a deleted one: {ranked}"
    );
}
