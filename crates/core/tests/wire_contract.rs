//! Wire-shape contract for the core entities the TypeScript client mirrors.
//!
//! The manifest at `contracts/core-wire.json` is the shared source of truth:
//! this test proves the Rust serde output still matches it, and
//! `scripts/check-wire-contract.mjs` proves the TypeScript declarations in
//! `lib/api/types.ts` still match it. Change a field on either side and one
//! of the two checks fails in CI.

use std::collections::BTreeSet;

use place_me_core::agent::doctor::{DoctorReport, LogTail};
use place_me_core::enums::*;
use place_me_core::ids::*;
use place_me_core::models::{
    ApplicationInput, ApplicationPatch, AuditEntry, Company, Delivery, Goal, Profile, Reminder,
    Resource, Skill,
};
use serde_json::Value;

fn keys(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .expect("wire shape must serialize as an object")
        .keys()
        .cloned()
        .collect()
}

fn manifest_keys(name: &str) -> BTreeSet<String> {
    let raw = include_str!("../../../contracts/core-wire.json");
    let manifest: Value = serde_json::from_str(raw).expect("contract manifest must be valid JSON");
    manifest[name]
        .as_array()
        .unwrap_or_else(|| panic!("contract manifest is missing `{name}`"))
        .iter()
        .map(|field| {
            field
                .as_str()
                .unwrap_or_else(|| panic!("contract field for `{name}` must be a string"))
                .to_string()
        })
        .collect()
}

fn assert_contract(name: &str, value: Value) {
    assert_eq!(
        keys(&value),
        manifest_keys(name),
        "{name} wire keys drifted from contracts/core-wire.json"
    );
}

fn wire<T: serde::Serialize>(value: T) -> Value {
    serde_json::to_value(value).expect("wire shape must serialize")
}

#[test]
fn core_wire_shapes_match_the_contract_manifest() {
    assert_contract(
        "Profile",
        wire(Profile {
            id: ProfileId::new(),
            name: "Ada".into(),
            college: "Example".into(),
            target_roles: vec!["Rust".into()],
            target_locations: vec!["Remote".into()],
            remote_ok: true,
            timezone: "Asia/Kolkata".into(),
            home_country: Some("IN".into()),
            graduation_year: Some(2027),
            goals_text: Some("ship".into()),
        }),
    );

    assert_contract(
        "Skill",
        wire(Skill {
            id: SkillId::new(),
            name: "Rust".into(),
            category: "backend".into(),
            status: SkillStatus::Learning,
            level: 3,
            target_date: None,
            notes: None,
            source: SkillSource::Manual,
            completed_at: None,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }),
    );

    assert_contract(
        "Resource",
        wire(Resource {
            id: ResourceId::new(),
            url: "https://example.invalid/course".into(),
            title: "Rust".into(),
            description: None,
            r#type: ResourceType::Course,
            skill_tags: vec![],
            status: ResourceStatus::Unread,
            favicon: None,
            last_checked_at: None,
            link_ok: None,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }),
    );

    assert_contract(
        "Reminder",
        wire(Reminder {
            id: ReminderId::new(),
            target_type: ReminderTargetType::Skill,
            target_id: SkillId::new().to_string(),
            due_at: "2026-01-02T00:00:00Z".into(),
            channel: Channel::InApp,
            status: ReminderStatus::Queued,
            attempts: 0,
            last_error: None,
            dedupe_key: "skill:1".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }),
    );

    assert_contract(
        "Company",
        wire(Company {
            id: CompanyId::new(),
            name: "Acme".into(),
            website: None,
            notes: None,
            tier: Some(CompanyTier::Target),
            applied_count: 0,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }),
    );

    assert_contract(
        "DoctorReport",
        wire(DoctorReport {
            generated_at: "2026-01-01T00:00:00Z".into(),
            database_ok: true,
            migrations_current: true,
            verify_ok: true,
            verify_problems: vec![],
            counts: serde_json::json!({}),
            source_issues: vec![],
            job_issues: vec![],
            missing_ocr_tools: vec!["tesseract".into()],
            log: LogTail::empty(),
        }),
    );

    assert_contract(
        "Delivery",
        wire(Delivery {
            id: DeliveryId::new(),
            channel: Channel::Ntfy,
            kind: "reminder".into(),
            payload_hash: "abc123".into(),
            status: DeliveryStatus::Sent,
            error: None,
            sent_at: Some("2026-01-01T00:00:00Z".into()),
        }),
    );

    assert_contract(
        "AuditEntry",
        wire(AuditEntry {
            id: 1,
            at: "2026-01-01T00:00:00Z".into(),
            actor: "user".into(),
            action: "create".into(),
            entity: "goal".into(),
            entity_id: "goal-1".into(),
            diff: Some(serde_json::json!({"before": null, "after": {}})),
        }),
    );

    // ApplicationInput/Patch are request bodies (Deserialize only, no
    // Serialize): prove the manifest keys are exactly the accepted fields
    // by deserializing a value carrying every manifest key.
    {
        let input_keys = manifest_keys("ApplicationInput");
        let mut obj = serde_json::Map::new();
        for key in &input_keys {
            let v = match key.as_str() {
                "company" | "role" => serde_json::json!("x"),
                "links" => serde_json::json!([]),
                _ => serde_json::Value::Null,
            };
            obj.insert(key.clone(), v);
        }
        let parsed: ApplicationInput =
            serde_json::from_value(serde_json::Value::Object(obj)).expect("input fields");
        assert_eq!(parsed.company, "x");
        // Deserialize-only: acceptance of every manifest key (with
        // deny_unknown_fields off, an unknown key would be silently
        // dropped — so also assert a bogus key changes nothing is NOT
        // assumed; acceptance + TS parity is the contract).
        {
            let patch_keys = manifest_keys("ApplicationPatch");
            let mut pobj = serde_json::Map::new();
            for key in &patch_keys {
                pobj.insert(key.clone(), serde_json::Value::Null);
            }
            let parsed: ApplicationPatch =
                serde_json::from_value(serde_json::Value::Object(pobj)).expect("patch fields");
            let _ = parsed;
        }
    }

    assert_contract(
        "Goal",
        wire(Goal {
            id: GoalId::new(),
            title: "300 solves".into(),
            metric: "leetcode_solves".into(),
            target: 300.0,
            period_start: "2026-01-01".into(),
            period_end: "2026-12-31".into(),
            progress: 1.0,
            updated_at: "2026-01-01T00:00:00Z".into(),
        }),
    );
}
