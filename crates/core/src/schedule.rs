use chrono::{DateTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

use crate::cron::Cron;
use crate::error::{Error, Result};
use crate::ids::AgentScheduleId;

pub const MAX_SCHEDULE_NAME_CHARS: usize = 80;
pub const MAX_SCHEDULE_PROMPT_CHARS: usize = 4_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSchedule {
    pub id: AgentScheduleId,
    pub name: String,
    pub prompt: String,
    pub cron: String,
    pub enabled: bool,
    pub exclude: Vec<String>,
    pub next_run_at: Option<String>,
    pub last_run_at: Option<String>,
    pub last_run_id: Option<String>,
    pub last_run_status: Option<String>,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleDraft {
    pub name: String,
    pub prompt: String,
    pub cron: String,
}

pub fn validate_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(Error::validation("schedule", "name", "a name is required"));
    }
    if name.chars().count() > MAX_SCHEDULE_NAME_CHARS {
        return Err(Error::validation(
            "schedule",
            "name",
            format!("a name is limited to {MAX_SCHEDULE_NAME_CHARS} characters"),
        ));
    }
    Ok(name.to_string())
}

pub fn validate_prompt(raw: &str) -> Result<String> {
    let prompt = raw.trim();
    if prompt.is_empty() {
        return Err(Error::validation(
            "schedule",
            "prompt",
            "an instruction is required",
        ));
    }
    if prompt.chars().count() > MAX_SCHEDULE_PROMPT_CHARS {
        return Err(Error::validation(
            "schedule",
            "prompt",
            format!("an instruction is limited to {MAX_SCHEDULE_PROMPT_CHARS} characters"),
        ));
    }
    Ok(prompt.to_string())
}

pub fn validate_cron(raw: &str) -> Result<String> {
    let cron = raw.trim();
    if cron.is_empty() {
        return Err(Error::validation(
            "schedule",
            "cron",
            "a cron expression is required",
        ));
    }
    Cron::parse(cron).map_err(|message| Error::validation("schedule", "cron", message))?;
    Ok(cron.to_string())
}

pub fn resolve(name: &str, prompt: &str, cron: &str) -> Result<ScheduleDraft> {
    Ok(ScheduleDraft {
        name: validate_name(name)?,
        prompt: validate_prompt(prompt)?,
        cron: validate_cron(cron)?,
    })
}

pub fn next_run(expr: &str, after: DateTime<Utc>, tz: Tz) -> Option<DateTime<Utc>> {
    let local = after.with_timezone(&tz).naive_local();
    let as_utc = Utc.from_utc_datetime(&local);
    let next = Cron::parse(expr).ok()?.next_after(as_utc)?;
    Some(crate::dates::localize(next.naive_utc(), tz))
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn ist() -> Tz {
        "Asia/Kolkata".parse().expect("timezone")
    }

    #[test]
    fn next_run_reads_the_expression_in_the_readers_zone() {
        let after = Utc.with_ymd_and_hms(2026, 10, 23, 0, 0, 0).unwrap();
        let next = next_run("0 9 * * *", after, ist()).expect("next run");
        assert_eq!(next, Utc.with_ymd_and_hms(2026, 10, 23, 3, 30, 0).unwrap());
    }

    #[test]
    fn next_run_is_strictly_after_the_supplied_instant() {
        let nine_ist = Utc.with_ymd_and_hms(2026, 10, 23, 3, 30, 0).unwrap();
        let next = next_run("0 9 * * *", nine_ist, ist()).expect("next run");
        assert_eq!(next, Utc.with_ymd_and_hms(2026, 10, 24, 3, 30, 0).unwrap());
    }

    #[test]
    fn invalid_expressions_are_rejected_with_the_field_named() {
        let error = validate_cron("every morning").expect_err("must fail");
        assert!(error.to_string().contains("cron"));
    }

    #[test]
    fn an_expression_that_can_never_fire_has_no_next_run() {
        let after = Utc.with_ymd_and_hms(2026, 10, 23, 0, 0, 0).unwrap();
        assert!(next_run("0 0 31 2 *", after, ist()).is_none());
    }
}
