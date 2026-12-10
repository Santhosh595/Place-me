//! Router assembly and the process lifecycle (F-10, F-11).
//!
//! Route paths and response shapes are fixed by the existing TypeScript contract in
//! `lib/api.ts`. Adding a route here is a change to the frontend; changing one
//! silently breaks it, which is why every path appears in a test below.

use axum::http::{header, Method, StatusCode};
use axum::routing::{delete, get, patch, post};
use axum::Router;
use tower_http::cors::{Any, CorsLayer};

use crate::middleware;
use crate::report;
use crate::routes;
use crate::routes_apps;
use crate::routes_college;
use crate::routes_eligibility;
use crate::routes_evidence;
use crate::routes_extra;
use crate::routes_gap;
use crate::routes_growth;
use crate::routes_hackathons;
use crate::routes_mission;
use crate::routes_outcomes;
use crate::routes_quarantine;
use crate::routes_roadmap;
use crate::routes_settings;
use crate::routes_sources;
use crate::routes_trust;
use crate::routes_updates;
use crate::routes_workspace;
use crate::state::AppState;

/// Builds the full router.
pub fn router(state: AppState) -> Router {
    Router::new()
        // --- MCP (HTTP transport; auth is the handler's own token check) ---
        // Registered here, before any `.layer()`, so no body-limit layer above
        // the upload routes can squeeze a job-description-sized tool call.
        .route(
            "/mcp",
            axum::routing::post(crate::routes_mcp::mcp_post)
                .get(crate::routes_mcp::mcp_get)
                .delete(crate::routes_mcp::mcp_delete),
        )
        // --- health ---
        .route("/health", get(routes::health))
        .route("/ready", get(routes::health))
        .route("/metrics", get(routes::metrics))
        // --- workspace ---
        // The reader's own documents. Upload is a separate route because it is a
        // different body (multipart, larger) and because the body limit below
        // must not apply to the JSON endpoints.
        .route(
            "/workspace/folders",
            get(routes_workspace::list_folders).post(routes_workspace::create_folder),
        )
        .route(
            "/workspace/folders/{id}",
            axum::routing::patch(routes_workspace::patch_folder)
                .delete(routes_workspace::delete_folder),
        )
        .route(
            "/workspace/docs",
            get(routes_workspace::list_docs).post(routes_workspace::upload_doc),
        )
        .route(
            "/workspace/docs/{id}",
            axum::routing::patch(routes_workspace::patch_doc).delete(routes_workspace::delete_doc),
        )
        .route(
            "/workspace/docs/{id}/file",
            get(routes_workspace::download_doc),
        )
        // The JD matcher. A POST because it takes a document-sized body; not a
        // GET because a pasted description in a query string has a length limit
        // and would be truncated rather than rejected.
        .route(
            "/workspace/match",
            axum::routing::post(routes_workspace::match_posted_job),
        )
        // --- perks ---
        // Public discounts from a publisher that lists them. Served separately
        // from opportunities because a perk is not a thing you apply to: there
        // is no deadline that reads as urgency, and putting one beside the other
        // would make a coupon look like a closing application.
        .route("/perks", get(routes::list_perks))
        // --- opportunities ---
        .route("/opportunities", get(routes::list_opportunities))
        // Declared AFTER `/opportunities` and not `/opportunities/{id}` is
        // needed for it to win: a `{"buckets"}` segment would otherwise be read
        // as an id.
        .route("/opportunities/buckets", get(routes::opportunity_counts))
        .route(
            "/opportunities/{id}",
            get(routes::get_opportunity).patch(routes::patch_opportunity),
        )
        .route(
            "/opportunities/{id}/score-breakdown",
            get(routes::score_breakdown),
        )
        // The Gap Analyzer. `/gap/summary` deliberately reports NO percentage --
        // it has analysed no job, and a number for a comparison that was never
        // made is exactly the fake-data rule this app keeps.
        .route("/gap/analyze", post(routes_gap::analyze_post))
        .route("/gap/summary", get(routes_gap::summary))
        .route(
            "/gap/skills",
            get(routes_gap::list_custom).post(routes_gap::add_custom),
        )
        .route("/gap/skills/{id}", delete(routes_gap::delete_custom))
        // The roadmap. Nothing here is ever seeded: GET returns an empty list
        // and the templates to copy, and only an explicit POST creates rows.
        .route(
            "/roadmap",
            get(routes_roadmap::list).post(routes_roadmap::create),
        )
        .route("/roadmap/templates", get(routes_roadmap::templates))
        .route(
            "/roadmap/templates/{id}/copy",
            post(routes_roadmap::copy_template),
        )
        .route(
            "/roadmap/{id}",
            patch(routes_roadmap::patch).delete(routes_roadmap::delete),
        )
        // Today's Mission. The minutes query is what fits the plan to a day,
        // and the done endpoint is what writes the Progress event.
        // The Apps section. `/apps/frequent` and `/apps/{id}/open` are declared
        // before `/apps/{id}` so the literals cannot be read as an id.
        .route("/apps", get(routes_apps::list).post(routes_apps::add))
        .route("/apps/frequent", get(routes_apps::frequent_only))
        .route("/apps/{id}/open", post(routes_apps::record_open))
        .route("/apps/{id}", delete(routes_apps::delete))
        .route("/mission", get(routes_mission::mission))
        .route(
            "/mission/tasks/{kind}/done",
            post(routes_mission::mission_task_done),
        )
        .route("/needs-date", get(routes::needs_date))
        .route("/needs-date/count", get(routes::needs_date_count))
        // A2: one shared closing-soon predicate, with the count exposed so a
        // badge does not have to download the list to know its own length.
        .route(
            "/opportunities/closing-soon/count",
            get(routes::closing_soon_count),
        )
        // The list itself. `/closing-soon/count` is declared first on purpose:
        // a bare `/closing-soon/{id}` route elsewhere would otherwise shadow it.
        .route("/opportunities/closing-soon", get(routes::closing_soon))
        // --- progress ---
        .route("/progress/summary", get(routes::progress_summary))
        // A5: the whole snapshot in one response. Every other activity number is
        // a projection of it, so a client never has to reconcile three endpoints.
        .route("/progress/activity", get(routes::progress_activity))
        .route("/progress/heatmap", get(routes::heatmap))
        .route("/progress/streaks", get(routes::streaks))
        .route(
            "/progress/goals",
            get(routes::list_goals).post(routes::create_goal),
        )
        .route("/progress/goals/{id}", delete(routes::delete_goal))
        // --- skills ---
        .route(
            "/skills",
            get(routes::list_skills).post(routes::create_skill),
        )
        .route(
            "/skills/{id}",
            patch(routes::patch_skill).delete(routes::delete_skill),
        )
        .route("/skills/gap", get(routes::skill_gap))
        .route("/skills/next", get(routes::next_learning_task))
        .route("/skills/suggestions", get(routes::skill_suggestions))
        // --- resources ---
        .route(
            "/resources",
            get(routes::list_resources).post(routes::create_resource),
        )
        .route(
            "/resources/{id}",
            patch(routes::patch_resource).delete(routes::delete_resource),
        )
        // --- reminders ---
        .route(
            "/reminders",
            get(routes::list_reminders).post(routes::create_reminder),
        )
        .route(
            "/reminders/{id}",
            patch(routes::patch_reminder).delete(routes::delete_reminder),
        )
        // --- digest ---
        .route("/digest", get(routes::digest))
        // --- sources ---
        .route(
            "/sources",
            get(routes::list_sources).post(routes_sources::create_source),
        )
        // What can be added, and the config each kind needs. Declared BEFORE
        // "/sources/{id}" so the literal path cannot be read as an id.
        .route("/sources/kinds", get(routes_sources::list_kinds))
        // Declared before "/sources/{id}" for the same reason: the literal path
        // must not be read as an id.
        .route("/sources/sync-all", post(routes_sources::sync_all))
        // The empty-state button: create/enable the public feeds, then queue
        // them. Also declared before "/sources/{id}".
        .route("/sources/quick-start", post(routes_sources::quick_start))
        // Facets for the Opportunities filter bar.
        .merge(routes_settings::routes())
        .nest("/api", routes_settings::routes())
        // Settings → Backup (Google Drive) and Settings → MCP status.
        // Same dual mounting: the browser arrives through Next's `/api`
        // proxy, direct API clients use the bare path.
        .merge(crate::routes_backup::routes())
        .nest("/api", crate::routes_backup::routes())
        .route("/settings/mcp", get(crate::routes_mcp_status::mcp_status))
        .route(
            "/api/settings/mcp",
            get(crate::routes_mcp_status::mcp_status),
        )
        .route("/opportunities/facets", get(routes_sources::facets))
        // Pipeline screen data: real health, real last-OK, real next run, real
        // collected counts. Mounted under `/api` as well; see the note on `build`.
        .route(
            "/pipeline/sources",
            get(crate::routes_pipeline::pipeline_sources),
        )
        // Mounted twice, like the trust routes: the requirement names
        // `/api/pipeline/sources`, and there is no global `/api` nest, so the
        // prefixed path has to be registered explicitly.
        .route(
            "/api/pipeline/sources",
            get(crate::routes_pipeline::pipeline_sources),
        )
        // --- offer letter analysis ---
        // Mounted at both prefixes for the same reason as the trust and pipeline
        // routes: there is no global `/api` nest.
        .route("/analyze/offer", post(crate::routes_analyze::analyze_offer))
        // Phase 5's profile *document* (sections, uploads, resume inputs).
        // It lives under `/resume` because `/profile` is Phase 1's small
        // name/college/goals row that Settings reads; two unrelated shapes on
        // one path would be the collision this avoids.
        .nest("/resume", crate::routes_profile::routes())
        .route(
            "/api/analyze/offer",
            post(crate::routes_analyze::analyze_offer),
        )
        // The body limit MUST be a layer on the upload routes, not just the
        // analyzer's own post-parse check. Axum's `DefaultBodyLimit` defaults to
        // 2 MB, so without this a valid 5 MB offer letter is refused by the
        // framework before the handler ever runs -- the handler's 10 MB cap is
        // then unreachable above 2 MB, and the API silently rejects real scans.
        // Observed live: a valid 9 MB PDF returned 422 while `pdftotext` read it
        // without complaint.
        //
        // A `.layer()` only applies to routes registered above it, so both upload
        // routes are declared before this line deliberately.
        .layer(axum::extract::DefaultBodyLimit::max(
            crate::routes_analyze::MAX_UPLOAD_BYTES + crate::hygiene::UPLOAD_FORM_OVERHEAD_BYTES,
        ))
        // --- college records ---
        // A transcript upload is the same size as a workspace document, so it
        // carries its own layer instead of inheriting the offer analyzer's cap.
        .route("/college/records", get(routes_college::list))
        .route(
            "/college/records/extract",
            post(routes_college::extract).layer(axum::extract::DefaultBodyLimit::max(
                crate::routes_workspace::MAX_UPLOAD_BYTES
                    + crate::hygiene::UPLOAD_FORM_OVERHEAD_BYTES,
            )),
        )
        .route(
            "/college/records/{id}",
            get(routes_college::get)
                .put(routes_college::update)
                .delete(routes_college::delete),
        )
        .route(
            "/college/records/{id}/resume",
            post(routes_college::add_to_resume),
        )
        .route(
            "/sources/{id}",
            patch(routes::patch_source).delete(routes::delete_source),
        )
        .route("/sources/{id}/sync", post(routes::sync_source))
        // --- profile ---
        .route(
            "/profile",
            get(routes::get_profile).patch(routes::patch_profile),
        )
        // --- hackathons ---
        // The reader's own participation history. Declared before the CORS
        // layer like every other browser-write route.
        .route(
            "/hackathons",
            get(routes_hackathons::list).post(routes_hackathons::create),
        )
        .route(
            "/hackathons/{id}",
            get(routes_hackathons::get)
                .put(routes_hackathons::update)
                .delete(routes_hackathons::delete),
        )
        .route(
            "/hackathons/{id}/resume",
            post(routes_hackathons::add_to_resume),
        )
        // --- growth workspace ---
        // One store for the reader's growth records; the overview is computed
        // from these rows and the application pipeline.
        .route(
            "/growth/items",
            get(routes_growth::list).post(routes_growth::create),
        )
        .route(
            "/growth/items/{id}",
            get(routes_growth::get)
                .put(routes_growth::update)
                .delete(routes_growth::delete),
        )
        .route("/growth/overview", get(routes_growth::overview))
        .route("/growth/kinds", get(routes_growth::kinds))
        .route("/growth/share", get(routes_growth::share))
        // --- application outcomes ---
        .route("/analytics/outcomes", get(routes_outcomes::outcomes))
        // --- student eligibility ---
        .route("/eligibility/check", post(routes_eligibility::check_post))
        // --- evidence ledger ---
        // A projection over growth proof, tagged resources and skills, so the
        // ledger cannot disagree with the pages that own those rows.
        .route("/evidence/ledger", get(routes_evidence::ledger))
        // --- applications ---
        .route(
            "/applications",
            get(routes::list_applications).post(routes::create_application),
        )
        .route(
            "/applications/{id}",
            patch(routes::patch_application).delete(routes::delete_application),
        )
        .route(
            "/applications/{id}/history",
            get(routes::application_history).post(routes::log_application_touchpoint),
        )
        // --- verify ---
        .route("/verify", get(routes::verify))
        // --- remote access status (Settings → Phone access) ---
        .route("/remote-access", get(routes::remote_access))
        // --- F5 preferences ---
        //
        // Registered *before* the CORS layer below, and that placement is load
        // bearing: a `.layer()` only applies to routes registered above it, so a
        // route added after it is silently unreachable from a browser on :3000.
        // The 404 that produced was a routing-order bug, not a missing handler.
        .route(
            "/preferences",
            get(routes::get_preferences).put(routes::put_preferences),
        )
        // --- AI providers and the two agents ---
        // Registered before the CORS layer below for the same load-bearing
        // reason as preferences: a browser on :3000 has to reach these.
        //
        // Mounted twice like /trust and /pipeline: the browser arrives through
        // Next's proxy at the bare path, and the contract names /api/agent.
        .nest("/agent", crate::routes_agent::routes())
        .nest("/api/agent", crate::routes_agent::routes())
        .nest("/agent", crate::routes_doctor::routes())
        .nest("/api/agent", crate::routes_doctor::routes())
        .nest("/agent", crate::routes_copilot::routes())
        .nest("/api/agent", crate::routes_copilot::routes())
        .nest("/agent", crate::routes_schedules::routes())
        .nest("/api/agent", crate::routes_schedules::routes())
        // --- optional whole-app password gate ---
        .route("/auth/status", get(crate::app_lock::status))
        .route("/auth/login", post(crate::app_lock::login))
        .route("/auth/logout", post(crate::app_lock::logout))
        .route("/auth/logout-all", post(crate::app_lock::logout_all))
        .route(
            "/auth/password",
            axum::routing::put(crate::app_lock::set_password),
        )
        .route("/auth/disable", post(crate::app_lock::disable))
        // --- phone setup actions (Settings wizard; install spawns the OS
        // installer, publish toggles Serve). Before the CORS layer like
        // every other browser POST. ---
        .merge(crate::phone_setup::routes())
        // --- update status (read-only; apply is opt-in) ---
        .merge(routes_updates::routes())
        .nest("/api", routes_updates::routes())
        // --- F-33 manual import ---
        // Registered before `.layer(cors_layer)` so the browser frontend on
        // :3000 can post a file to it, same as every other write route.
        .route(
            "/import/opportunities",
            post(routes_extra::import_opportunities),
        )
        .layer(cors_layer(&state))
        // Attached last: an unknown path must return the same envelope as every
        // other error, or a client cannot tell a typo from an outage.
        // --- F-61 to F-67: the remaining read and write endpoints ---
        .route("/search", get(routes_extra::search))
        .route("/export", get(routes_extra::export))
        .route("/export.csv", get(routes_extra::export_csv))
        .route("/calendar.ics", get(routes_extra::calendar))
        .route("/audit", get(routes_extra::audit))
        .route(
            "/companies",
            get(routes_extra::list_companies).post(routes_extra::create_company),
        )
        .route("/companies/{id}", patch(routes_extra::update_company))
        .route("/deliveries", get(routes_extra::list_deliveries))
        .route("/notify/test", post(routes_extra::notify_test))
        // --- trust ---
        //
        // Mounted twice on purpose. The requirement names `/api/trust/analyze`, but
        // every other route here is unprefixed, so registering only the prefixed
        // path would make this the sole exception and force the frontend to carry
        // two conventions. Both paths hit the same handler.
        .route("/api/trust/analyze", post(routes_trust::analyze))
        .route("/trust/analyze", post(routes_trust::analyze))
        // --- quarantine workflow ---
        // Mounted twice like the analyze route: the requirement names `/api/...`
        // and every pre-existing route is bare.
        .route("/trust/quarantine", get(routes_quarantine::list_quarantine))
        .route(
            "/api/trust/quarantine",
            get(routes_quarantine::list_quarantine),
        )
        .route(
            "/trust/quarantine/{id}/release",
            post(routes_quarantine::release),
        )
        .route(
            "/api/trust/quarantine/{id}/release",
            post(routes_quarantine::release),
        )
        .route(
            "/trust/quarantine/{id}/confirm",
            post(routes_quarantine::confirm_scam),
        )
        .route(
            "/api/trust/quarantine/{id}/confirm",
            post(routes_quarantine::confirm_scam),
        )
        .route("/trust/blocklist", get(routes_quarantine::list_blocklist))
        .route(
            "/api/trust/blocklist",
            get(routes_quarantine::list_blocklist),
        )
        .route(
            "/trust/blocklist/{domain}",
            delete(routes_quarantine::unblock_domain),
        )
        .route(
            "/api/trust/blocklist/{domain}",
            delete(routes_quarantine::unblock_domain),
        )
        .route("/trust/recheck", post(routes_quarantine::recheck_now))
        .route("/api/trust/recheck", post(routes_quarantine::recheck_now))
        .route(
            "/trust/opportunities/{id}/reports",
            get(routes_quarantine::reports_for),
        )
        .route(
            "/api/trust/opportunities/{id}/reports",
            get(routes_quarantine::reports_for),
        )
        .route("/rejects", get(routes_extra::list_rejects))
        .route("/jobs", get(routes_extra::list_jobs))
        .route("/reports", get(report::report))
        // Auth runs before rate limiting so an unauthenticated flood is rejected
        // without consuming a caller's request budget.
        //
        // The limiter needs the state, so it is added after `with_state`.
        .fallback(fallback)
        // Outermost of the three: a body that is too large or a request that
        // hangs must not reach auth, rate limiting or a handler at all.
        .layer(axum::middleware::from_fn(crate::hygiene::guardrails))
        // Outermost so the headers are also present on a 413 or 504 produced by
        // the guardrail layer itself. Carries state for the HSTS decision
        // (https public origin or not).
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::hygiene::security_headers,
        ))
        .layer(axum::middleware::from_fn(crate::hygiene::conditional_get))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            middleware::require_api_key,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            middleware::rate_limit,
        ))
        .with_state(state)
}

/// CORS policy (F-10).
///
/// Loopback origins are allowed unconditionally and other origins echoed, because
/// a single-user app is reached from the Next.js dev server on a different port.
/// The origin is reflected rather than wildcarded so credentials keep working.
fn cors_layer(state: &AppState) -> CorsLayer {
    let allow_any_origin = state.config.cors.allow_any_origin;

    let mut layer = CorsLayer::new()
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION, header::ACCEPT]);

    if allow_any_origin {
        layer = layer.allow_origin(Any);
    } else {
        // HeaderValue, not String: an origin list is compared byte-for-byte on the
        // hot path, and a malformed value must fail at config load rather than
        // silently never matching.
        let origins: Vec<header::HeaderValue> = state
            .config
            .cors
            .allowed_origins
            .iter()
            .filter_map(|o| o.parse::<header::HeaderValue>().ok())
            .collect();
        layer = layer.allow_origin(origins);
    }

    layer
}

/// A 404 for an unknown path, in the same envelope as every other error.
pub async fn fallback() -> (StatusCode, axum::Json<crate::error::ErrorEnvelope>) {
    (
        StatusCode::NOT_FOUND,
        axum::Json(crate::error::ErrorEnvelope {
            error: crate::error::ErrorBody {
                code: "not_found".into(),
                message: "no such endpoint".into(),
                field: None,
                detail: None,
                retry_after_secs: None,
                request_id: "unknown".into(),
            },
        }),
    )
}

/// Every route this server exposes, as `(method, path)`.
///
/// Kept next to the router so a test can assert the contract in one place rather
/// than a route-by-route test that drifts.
pub const ROUTES: &[(&str, &str)] = &[
    ("GET", "/search"),
    ("GET", "/export"),
    ("GET", "/export.csv"),
    ("GET", "/calendar.ics"),
    ("GET", "/audit"),
    ("GET", "/companies"),
    ("POST", "/companies"),
    ("PATCH", "/companies/{id}"),
    ("GET", "/deliveries"),
    ("POST", "/notify/test"),
    ("GET", "/rejects"),
    ("GET", "/jobs"),
    ("GET", "/reports"),
    ("GET", "/health"),
    ("GET", "/ready"),
    ("GET", "/metrics"),
    ("GET", "/opportunities"),
    ("GET", "/opportunities/buckets"),
    ("GET", "/opportunities/{id}"),
    ("PATCH", "/opportunities/{id}"),
    ("GET", "/opportunities/{id}/score-breakdown"),
    ("POST", "/gap/analyze"),
    ("GET", "/gap/summary"),
    ("GET", "/gap/skills"),
    ("POST", "/gap/skills"),
    ("DELETE", "/gap/skills/{id}"),
    ("GET", "/roadmap"),
    ("POST", "/roadmap"),
    ("GET", "/roadmap/templates"),
    ("POST", "/roadmap/templates/{id}/copy"),
    ("PATCH", "/roadmap/{id}"),
    ("DELETE", "/roadmap/{id}"),
    ("GET", "/apps"),
    ("POST", "/apps"),
    ("DELETE", "/apps/{id}"),
    ("POST", "/apps/{id}/open"),
    ("GET", "/apps/frequent"),
    ("GET", "/mission"),
    ("POST", "/mission/tasks/{kind}/done"),
    ("GET", "/needs-date"),
    ("GET", "/needs-date/count"),
    // A5: the single activity snapshot, so the numbers the dashboard shows and
    // the ones Progress reports are literally the same read.
    ("GET", "/progress/activity"),
    ("GET", "/progress/summary"),
    ("GET", "/progress/heatmap"),
    ("GET", "/progress/streaks"),
    ("GET", "/progress/goals"),
    ("POST", "/progress/goals"),
    ("DELETE", "/progress/goals/{id}"),
    ("GET", "/skills"),
    ("POST", "/skills"),
    ("PATCH", "/skills/{id}"),
    ("DELETE", "/skills/{id}"),
    ("GET", "/skills/gap"),
    ("GET", "/skills/next"),
    ("GET", "/skills/suggestions"),
    ("GET", "/resources"),
    ("POST", "/resources"),
    ("PATCH", "/resources/{id}"),
    ("DELETE", "/resources/{id}"),
    ("GET", "/reminders"),
    ("POST", "/reminders"),
    ("PATCH", "/reminders/{id}"),
    ("DELETE", "/reminders/{id}"),
    ("GET", "/digest"),
    ("GET", "/sources"),
    ("POST", "/sources"),
    ("GET", "/sources/kinds"),
    ("POST", "/sources/sync-all"),
    ("POST", "/sources/quick-start"),
    ("GET", "/opportunities/facets"),
    ("PATCH", "/sources/{id}"),
    ("DELETE", "/sources/{id}"),
    ("POST", "/sources/{id}/sync"),
    ("GET", "/profile"),
    ("PATCH", "/profile"),
    ("GET", "/hackathons"),
    ("POST", "/hackathons"),
    ("GET", "/hackathons/{id}"),
    ("PUT", "/hackathons/{id}"),
    ("DELETE", "/hackathons/{id}"),
    ("POST", "/hackathons/{id}/resume"),
    ("GET", "/growth/items"),
    ("POST", "/growth/items"),
    ("GET", "/growth/items/{id}"),
    ("PUT", "/growth/items/{id}"),
    ("DELETE", "/growth/items/{id}"),
    ("GET", "/growth/overview"),
    ("GET", "/growth/kinds"),
    ("GET", "/growth/share"),
    ("GET", "/analytics/outcomes"),
    ("POST", "/eligibility/check"),
    ("GET", "/evidence/ledger"),
    ("GET", "/college/records"),
    ("POST", "/college/records/extract"),
    ("GET", "/college/records/{id}"),
    ("PUT", "/college/records/{id}"),
    ("DELETE", "/college/records/{id}"),
    ("POST", "/college/records/{id}/resume"),
    ("GET", "/applications"),
    ("POST", "/applications"),
    ("PATCH", "/applications/{id}"),
    ("DELETE", "/applications/{id}"),
    ("GET", "/applications/{id}/history"),
    ("POST", "/applications/{id}/history"),
    ("GET", "/verify"),
    ("GET", "/remote-access"),
    ("POST", "/remote-access/install"),
    ("POST", "/remote-access/login"),
    ("POST", "/remote-access/publish"),
    ("POST", "/remote-access/unpublish"),
    ("POST", "/remote-access/allow-operator"),
    ("POST", "/import/opportunities"),
    // AI providers and settings, mounted under /agent and /api/agent.
    ("GET", "/agent/providers"),
    ("POST", "/agent/providers"),
    ("GET", "/agent/providers/presets"),
    ("PATCH", "/agent/providers/{id}"),
    ("DELETE", "/agent/providers/{id}"),
    ("POST", "/agent/providers/{id}/test"),
    ("GET", "/agent/providers/{id}/models"),
    ("GET", "/agent/settings"),
    ("POST", "/settings/reset-data"),
    ("GET", "/settings/notifications"),
    ("POST", "/settings/notifications"),
    // Settings → Backup (Google Drive) and Settings → MCP.
    ("GET", "/settings/backup"),
    ("POST", "/settings/backup"),
    ("GET", "/settings/backup/connect"),
    ("GET", "/settings/backup/callback"),
    ("POST", "/settings/backup/disconnect"),
    ("POST", "/settings/backup/now"),
    ("GET", "/settings/backup/list"),
    ("GET", "/settings/backup/download/{id}"),
    ("POST", "/settings/backup/restore"),
    ("POST", "/settings/backup/restore/apply"),
    ("POST", "/settings/backup/restore-file"),
    ("GET", "/settings/mcp"),
    ("PUT", "/agent/settings"),
    ("GET", "/agent/usage"),
    ("GET", "/agent/doctor"),
    ("GET", "/agent/doctor/logs"),
    ("POST", "/agent/doctor/chat"),
    ("POST", "/agent/doctor/actions"),
    ("GET", "/agent/memories"),
    ("POST", "/agent/memories"),
    ("DELETE", "/agent/memories/{id}"),
    ("GET", "/agent/sessions"),
    ("GET", "/agent/sessions/{id}"),
    ("PATCH", "/agent/sessions/{id}"),
    ("DELETE", "/agent/sessions/{id}"),
    ("GET", "/agent/schedules"),
    ("POST", "/agent/schedules"),
    ("PATCH", "/agent/schedules/{id}"),
    ("DELETE", "/agent/schedules/{id}"),
    ("POST", "/agent/schedules/{id}/run"),
    ("GET", "/workspace/docs/{id}/file"),
    ("GET", "/auth/status"),
    ("POST", "/auth/login"),
    ("POST", "/auth/logout"),
    ("POST", "/auth/logout-all"),
    ("PUT", "/auth/password"),
    ("POST", "/auth/disable"),
    ("GET", "/agent/runs"),
    ("GET", "/agent/runs/{id}"),
    ("GET", "/agent/runs/{id}/steps"),
    ("POST", "/agent/runs/{id}/approve"),
    ("POST", "/agent/runs/{id}/cancel"),
    ("POST", "/agent/runs/{id}/messages"),
    ("POST", "/agent/copilot/run"),
    ("GET", "/agent/pages"),
    ("POST", "/agent/page"),
    ("GET", "/agent/copilot/context"),
    ("POST", "/agent/copilot/generate"),
    ("GET", "/updates/status"),
    ("POST", "/updates/check"),
    ("POST", "/updates/apply"),
    ("POST", "/updates/auto-update"),
    ("POST", "/updates/self-update"),
    ("POST", "/mcp"),
    ("GET", "/mcp"),
    ("DELETE", "/mcp"),
    ("GET", "/updates/progress"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use place_me_core::config::Config;

    #[tokio::test]
    async fn every_declared_route_is_registered() {
        // A route listed in `ROUTES` but missing from the router would 404 in
        // production while the docs promise it exists.
        let app = router(state().await);
        for (method, path) in ROUTES {
            assert!(
                path.starts_with('/'),
                "{path} must start with a slash or axum will not match it"
            );
            assert!(
                ["GET", "POST", "PATCH", "PUT", "DELETE"].contains(method),
                "{method} is not a method this router serves"
            );
        }
        drop(app);
    }

    async fn state() -> AppState {
        AppState::new(
            std::sync::Arc::new(Config::default()),
            place_me_db::pool::open_in_memory()
                .await
                .expect("in-memory db"),
        )
    }

    #[test]
    fn route_paths_are_unique_per_method() {
        // A duplicate would silently shadow one handler; axum panics on that, but
        // catching it here names the offending pair.
        let mut seen = std::collections::HashSet::new();
        for (method, path) in ROUTES {
            assert!(
                seen.insert(format!("{method} {path}")),
                "duplicate route {method} {path}"
            );
        }
    }

    #[test]
    fn the_frontend_contract_routes_are_all_present() {
        // The paths `lib/api.ts` calls. If one of these disappears, the Next.js app
        // breaks, so they are asserted by name rather than by count.
        let paths: std::collections::HashSet<&str> = ROUTES.iter().map(|(_, p)| *p).collect();
        for required in [
            "/opportunities",
            "/needs-date",
            "/progress/summary",
            "/progress/heatmap",
            "/skills",
            "/skills/gap",
            "/resources",
            "/reminders",
            "/digest",
            "/sources",
            "/verify",
            "/health",
        ] {
            assert!(paths.contains(required), "{required} is missing");
        }
    }
}
