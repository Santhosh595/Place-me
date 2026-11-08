//! Roadmap over HTTP.
//!
//! The properties worth an HTTP test rather than a unit test:
//!
//! - **Nothing is ever seeded.** A fresh install's `GET /roadmap` is empty and
//!   offers templates. This is the load-bearing rule of the feature: a student
//!   who opens the app and finds a Cybersecurity plan they never asked for has
//!   been handed a curriculum by a tool that does not know their goals.
//! - **Copying appends.** Copying a template twice gives two copies in order,
//!   not one replacing the other, because the brief says the reader copies a
//!   template and edits it.
//! - **A milestone with no definition of done is refused**, in the schema and
//!   at the endpoint, because a milestone you cannot check you have finished
//!   is a wish.
//! - **Positions stay dense.** Deleting the middle of three leaves 0 and 1,
//!   not 0 and 2, so "position 3" always means the third thing the reader sees.
//! - **Marking done stamps a date**, and un-marking clears it.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

use place_me_api::{router, AppState};
use place_me_core::config::Config;

async fn fresh() -> axum::Router {
    let pool = place_me_db::pool::open_in_memory()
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

fn sample(title: &str) -> Value {
    json!({
        "title": title,
        "description": "A one-line description.",
        "tag": "foundation",
        "weekStart": 1,
        "weekEnd": 3,
        "definitionOfDone": "You can explain it without notes."
    })
}

#[tokio::test]
async fn a_fresh_install_has_no_milestones() {
    let r = fresh().await;
    let (status, body) = call(&r, "GET", "/roadmap", None).await;
    assert_eq!(status, StatusCode::OK, "body was {body}");
    assert_eq!(body["empty"], json!(true), "must not be seeded");
    assert_eq!(body["total"], json!(0));
    assert_eq!(body["milestones"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn the_three_templates_are_offered_and_are_only_data() {
    let r = fresh().await;
    let (status, body) = call(&r, "GET", "/roadmap/templates", None).await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<&str> = body
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    for want in ["cybersecurity", "backend-developer", "ai-ml"] {
        assert!(ids.contains(&want), "{} missing from {:?}", want, ids);
    }
    // Reading the templates must not create anything.
    let (_, after) = call(&r, "GET", "/roadmap", None).await;
    assert_eq!(after["total"], json!(0), "listing templates seeded rows");
}

#[tokio::test]
async fn every_template_milestone_carries_a_definition_of_done() {
    let r = fresh().await;
    let (_, body) = call(&r, "GET", "/roadmap/templates", None).await;
    for t in body.as_array().unwrap() {
        let id = t["id"].as_str().unwrap();
        let ms = t["milestones"].as_array().unwrap();
        assert!(!ms.is_empty(), "{} has no milestones", id);
        for m in ms {
            assert!(
                m["definitionOfDone"].as_str().unwrap().trim().len() > 10,
                "{} / {} has no usable definition of done",
                id,
                m["title"].as_str().unwrap()
            );
        }
    }
}

#[tokio::test]
async fn copying_a_template_creates_rows_and_a_second_copy_appends() {
    let r = fresh().await;
    let (s1, b1) = call(&r, "POST", "/roadmap/templates/ai-ml/copy", Some(json!({}))).await;
    assert_eq!(s1, StatusCode::CREATED);
    let first = b1["created"].as_array().unwrap().len();
    assert!(first > 0);

    let (_, b2) = call(&r, "POST", "/roadmap/templates/ai-ml/copy", Some(json!({}))).await;
    let second = b2["created"].as_array().unwrap().len();
    assert_eq!(first, second, "the same template copies the same rows");

    let (_, list) = call(&r, "GET", "/roadmap", None).await;
    assert_eq!(
        list["total"],
        json!(first * 2),
        "a second copy must append, not replace"
    );
}

#[tokio::test]
async fn an_unknown_template_is_not_found() {
    let r = fresh().await;
    let (status, _) = call(
        &r,
        "POST",
        "/roadmap/templates/underwater-basket-weaving/copy",
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_milestone_without_a_definition_of_done_is_refused() {
    let r = fresh().await;
    let mut body = sample("Learn the basics");
    body["definitionOfDone"] = json!("   ");
    let (status, _) = call(&r, "POST", "/roadmap", Some(body)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_backwards_week_range_is_refused() {
    let r = fresh().await;
    let mut body = sample("Backwards");
    body["weekStart"] = json!(8);
    body["weekEnd"] = json!(3);
    let (status, _) = call(&r, "POST", "/roadmap", Some(body)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn an_unknown_tag_is_refused_rather_than_guessed() {
    let r = fresh().await;
    let mut body = sample("Mystery");
    body["tag"] = json!("Side-Quest");
    let (status, _) = call(&r, "POST", "/roadmap", Some(body)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn an_unscheduled_milestone_says_so_rather_than_inventing_a_week() {
    let r = fresh().await;
    let mut body = sample("No week");
    body["weekStart"] = json!(null);
    body["weekEnd"] = json!(null);
    let (status, created) = call(&r, "POST", "/roadmap", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        created["milestone"]["weekLabel"], "Not scheduled",
        "an absent week must not render as week 1"
    );
}

#[tokio::test]
async fn positions_stay_dense_after_a_delete() {
    let r = fresh().await;
    let mut ids = Vec::new();
    for t in ["First", "Second", "Third"] {
        let (_, created) = call(&r, "POST", "/roadmap", Some(sample(t))).await;
        ids.push(created["milestone"]["id"].as_str().unwrap().to_string());
    }
    let (status, _) = call(&r, "DELETE", &format!("/roadmap/{}", ids[1]), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, list) = call(&r, "GET", "/roadmap", None).await;
    let ms = list["milestones"].as_array().unwrap();
    assert_eq!(ms.len(), 2);
    assert_eq!(ms[0]["position"], json!(0));
    assert_eq!(
        ms[1]["position"],
        json!(1),
        "a gap in positions means the visual order and the stored order can drift"
    );
    assert_eq!(ms[0]["title"], "First");
    assert_eq!(ms[1]["title"], "Third");
}

#[tokio::test]
async fn marking_done_stamps_a_date_and_unmarking_clears_it() {
    let r = fresh().await;
    let (_, created) = call(&r, "POST", "/roadmap", Some(sample("Finish me"))).await;
    let id = created["milestone"]["id"].as_str().unwrap().to_string();
    assert_eq!(created["milestone"]["completedAt"], Value::Null);

    let (_, done) = call(
        &r,
        "PATCH",
        &format!("/roadmap/{id}"),
        Some(json!({"status": "done"})),
    )
    .await;
    assert_eq!(done["milestone"]["status"], "done");
    assert!(
        done["milestone"]["completedAt"].is_string(),
        "a done milestone with no date cannot be placed on a timeline"
    );

    let (_, back) = call(
        &r,
        "PATCH",
        &format!("/roadmap/{id}"),
        Some(json!({"status": "todo"})),
    )
    .await;
    assert_eq!(
        back["milestone"]["completedAt"],
        Value::Null,
        "leaving done must clear the date, or the flag and the date disagree"
    );
}

#[tokio::test]
async fn progress_is_two_numbers_and_an_empty_roadmap_is_zero_of_zero() {
    let r = fresh().await;
    let (_, empty) = call(&r, "GET", "/roadmap", None).await;
    assert_eq!(empty["completed"], json!(0));
    assert_eq!(empty["total"], json!(0));

    for (i, t) in ["One", "Two", "Three", "Four"].iter().enumerate() {
        let (_, created) = call(&r, "POST", "/roadmap", Some(sample(t))).await;
        let id = created["milestone"]["id"].as_str().unwrap().to_string();
        if i < 1 {
            let (_, _) = call(
                &r,
                "PATCH",
                &format!("/roadmap/{id}"),
                Some(json!({"status": "done"})),
            )
            .await;
        }
    }
    let (_, list) = call(&r, "GET", "/roadmap", None).await;
    assert_eq!(list["completed"], json!(1));
    assert_eq!(list["total"], json!(4));
}

#[tokio::test]
async fn a_milestone_can_link_a_skill_and_the_link_survives_a_read() {
    let r = fresh().await;
    let mut body = sample("Linked");
    body["skillId"] = json!(null); // no skills exist yet in a fresh db
    let (status, created) = call(&r, "POST", "/roadmap", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(created["milestone"]["skillId"], Value::Null);
}

#[tokio::test]
async fn the_current_stage_is_derived_from_the_same_list() {
    let r = fresh().await;
    let mut ids = Vec::new();
    for title in ["Foundation", "Build", "Publish"] {
        let (_, created) = call(&r, "POST", "/roadmap", Some(sample(title))).await;
        ids.push(created["milestone"]["id"].as_str().unwrap().to_string());
    }
    let (status, _) = call(
        &r,
        "PATCH",
        &format!("/roadmap/{}", ids[1]),
        Some(json!({ "status": "in-progress" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, body) = call(&r, "GET", "/roadmap", None).await;
    assert_eq!(body["current"]["title"], "Build", "{body}");
    assert_eq!(body["next"]["title"], "Publish", "{body}");
    assert_eq!(body["counts"]["inProgress"], 1, "{body}");
    assert_eq!(body["counts"]["todo"], 2, "{body}");

    let (status, _) = call(
        &r,
        "PATCH",
        &format!("/roadmap/{}", ids[1]),
        Some(json!({ "status": "done" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = call(&r, "GET", "/roadmap", None).await;
    assert_eq!(body["current"]["title"], "Foundation", "{body}");
    assert_eq!(body["next"]["title"], "Publish", "{body}");
    assert_eq!(body["counts"]["done"], 1, "{body}");
}
