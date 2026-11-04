//! The four learning rules, end to end through HTTP.
//!
//! The rules themselves are pure functions in `core::learning_rules` and are
//! unit-tested there. What these tests prove is that the wired path actually
//! applies them: that a PATCH stamps the date, that a toggle does not inflate
//! the event history, that a delete leaves the history standing, and that a
//! status jump is refused at the API boundary with the reason shown.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

struct Ctx {
    router: axum::Router,
    pool: sqlx::SqlitePool,
}

async fn fresh_db() -> Ctx {
    let pool = career_os_db::pool::open_in_memory()
        .await
        .expect("in-memory db");
    let state = AppState::new(Arc::new(Config::default()), pool.clone());
    Ctx {
        router: router(state),
        pool,
    }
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

async fn call(c: &Ctx, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let req = from_loopback(
        Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap(),
    );
    let res = c.router.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let json = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    (status, json)
}

async fn create_skill(c: &Ctx, name: &str, status: &str) -> String {
    let (status_code, body) = call(
        c,
        "POST",
        "/skills",
        json!({ "name": name, "category": "test", "status": status }),
    )
    .await;
    assert!(
        status_code == StatusCode::OK || status_code == StatusCode::CREATED,
        "create skill: {status_code} {body}"
    );
    body["id"].as_str().unwrap().to_string()
}

async fn patch_skill(c: &Ctx, id: &str, status: &str) -> (StatusCode, Value) {
    call(
        c,
        "PATCH",
        &format!("/skills/{id}"),
        json!({ "status": status }),
    )
    .await
}

async fn events_of(c: &Ctx, kind: &str, ref_id: &str) -> Vec<Value> {
    sqlx::query_as::<_, (String, String)>(
        "SELECT id, ref_id FROM events WHERE kind = ? AND ref_id = ?",
    )
    .bind(kind)
    .bind(ref_id)
    .fetch_all(&c.pool)
    .await
    .unwrap()
    .into_iter()
    .map(|(id, ref_id)| json!({ "id": id, "refId": ref_id }))
    .collect()
}

// ---- rule 1: completed_at is a fact, not a counter ----

#[tokio::test]
async fn first_transition_to_done_stamps_the_date() {
    let c = fresh_db().await;
    let id = create_skill(&c, "SQL", "to_learn").await;

    let (status, body) = patch_skill(&c, &id, "done").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stamped = body["completedAt"].as_str().expect("completedAt set");
    assert!(!stamped.is_empty());

    // Re-saving a done skill must not move the date. This is the regression
    // the rule exists for: a "set on every save" stamp silently rewrites when
    // a skill was finished.
    let (status, again) = patch_skill(&c, &id, "done").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["completedAt"].as_str(), Some(stamped));
}

#[tokio::test]
async fn un_marking_clears_the_date() {
    let c = fresh_db().await;
    let id = create_skill(&c, "SQL", "done").await;
    let (_, body) = patch_skill(&c, &id, "done").await;
    assert!(body["completedAt"].is_string());

    let (status, cleared) = patch_skill(&c, &id, "to_learn").await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert_eq!(cleared["completedAt"], Value::Null);
}

// ---- rule 2: one stable event history ----

#[tokio::test]
async fn done_undone_done_yields_one_stable_event_history() {
    let c = fresh_db().await;
    let id = create_skill(&c, "SQL", "to_learn").await;

    patch_skill(&c, &id, "done").await;
    patch_skill(&c, &id, "to_learn").await;
    patch_skill(&c, &id, "done").await;

    let done = events_of(&c, "skill_done", &id).await;
    let undone = events_of(&c, "skill_undone", &id).await;
    assert_eq!(
        done.len(),
        1,
        "the toggle must not inflate the history: {done:?}"
    );
    assert_eq!(undone.len(), 1, "the un-mark is still visible: {undone:?}");
}

#[tokio::test]
async fn re_saving_done_records_no_second_event() {
    let c = fresh_db().await;
    let id = create_skill(&c, "SQL", "done").await;
    patch_skill(&c, &id, "done").await;
    patch_skill(&c, &id, "done").await;
    assert_eq!(events_of(&c, "skill_done", &id).await.len(), 1);
}

// ---- rule 3: events survive the row ----

#[tokio::test]
async fn deleting_a_skill_keeps_its_events() {
    let c = fresh_db().await;
    let id = create_skill(&c, "SQL", "done").await;
    assert_eq!(events_of(&c, "skill_done", &id).await.len(), 1);

    let req = from_loopback(
        Request::builder()
            .method("DELETE")
            .uri(format!("/skills/{id}"))
            .body(Body::empty())
            .unwrap(),
    );
    let res = c.router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // The row is gone; the history is not.
    assert_eq!(events_of(&c, "skill_done", &id).await.len(), 1);
}

#[tokio::test]
async fn deleting_an_application_keeps_its_events() {
    let c = fresh_db().await;
    let (status, created) = call(
        &c,
        "POST",
        "/applications",
        json!({ "company": "Acme", "role": "Backend Intern", "status": "wishlist" }),
    )
    .await;
    assert!(
        status == StatusCode::OK || status == StatusCode::CREATED,
        "{status} {created}"
    );
    let id = created["id"].as_str().unwrap().to_string();

    let (status, _) = call(
        &c,
        "PATCH",
        &format!("/applications/{id}"),
        json!({ "status": "applied" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let req = from_loopback(
        Request::builder()
            .method("DELETE")
            .uri(format!("/applications/{id}"))
            .body(Body::empty())
            .unwrap(),
    );
    let res = c.router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    let events =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM events WHERE kind = ? AND ref_id = ?")
            .bind("application_status")
            .bind(&id)
            .fetch_one(&c.pool)
            .await
            .unwrap();
    assert_eq!(events, 1, "the application's history survives its row");
}

// ---- rule 4: the transition table ----

#[tokio::test]
async fn a_status_jump_is_refused_with_the_reason() {
    let c = fresh_db().await;
    let (status, created) = call(
        &c,
        "POST",
        "/applications",
        json!({ "company": "Acme", "role": "Backend Intern", "status": "wishlist" }),
    )
    .await;
    assert!(
        status == StatusCode::OK || status == StatusCode::CREATED,
        "{status}"
    );
    let id = created["id"].as_str().unwrap().to_string();

    let (status, body) = call(
        &c,
        "PATCH",
        &format!("/applications/{id}"),
        json!({ "status": "offer" }),
    )
    .await;
    assert!(
        status == StatusCode::BAD_REQUEST || status == StatusCode::UNPROCESSABLE_ENTITY,
        "a jump must be refused: {status} {body}"
    );
    let message = body["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("allowed next"), "reason shown: {message}");

    // The row did not move.
    let stored = sqlx::query_scalar::<_, String>("SELECT status FROM applications WHERE id = ?")
        .bind(&id)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(stored, "wishlist");
}

#[tokio::test]
async fn a_forced_jump_is_recorded_as_forced() {
    let c = fresh_db().await;
    let (status, created) = call(
        &c,
        "POST",
        "/applications",
        json!({ "company": "Acme", "role": "Backend Intern", "status": "wishlist" }),
    )
    .await;
    assert!(
        status == StatusCode::OK || status == StatusCode::CREATED,
        "{status}"
    );
    let id = created["id"].as_str().unwrap().to_string();

    let (status, _) = call(
        &c,
        "PATCH",
        &format!("/applications/{id}"),
        json!({ "status": "offer", "force": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let forced = sqlx::query_scalar::<_, i64>("SELECT forced FROM applications WHERE id = ?")
        .bind(&id)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(forced, 1, "a forced move is marked on the row");

    let summary =
        sqlx::query_scalar::<_, String>("SELECT summary FROM events WHERE kind = ? AND ref_id = ?")
            .bind("application_status")
            .bind(&id)
            .fetch_one(&c.pool)
            .await
            .unwrap();
    assert!(summary.contains("(forced)"), "and in the event: {summary}");
}

#[tokio::test]
async fn a_forward_move_is_not_forced() {
    let c = fresh_db().await;
    let (_, created) = call(
        &c,
        "POST",
        "/applications",
        json!({ "company": "Acme", "role": "Backend Intern", "status": "wishlist" }),
    )
    .await;
    let id = created["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &c,
        "PATCH",
        &format!("/applications/{id}"),
        json!({ "status": "applied" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let forced = sqlx::query_scalar::<_, i64>("SELECT forced FROM applications WHERE id = ?")
        .bind(&id)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(forced, 0);
}

#[tokio::test]
async fn a_same_status_patch_records_no_event() {
    let c = fresh_db().await;
    let (_, created) = call(
        &c,
        "POST",
        "/applications",
        json!({ "company": "Acme", "role": "Backend Intern", "status": "wishlist" }),
    )
    .await;
    let id = created["id"].as_str().unwrap().to_string();
    call(
        &c,
        "PATCH",
        &format!("/applications/{id}"),
        json!({ "status": "wishlist" }),
    )
    .await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM events WHERE kind = ? AND ref_id = ?")
            .bind("application_status")
            .bind(&id)
            .fetch_one(&c.pool)
            .await
            .unwrap(),
        0,
        "a no-op patch must not pad the history"
    );
}
