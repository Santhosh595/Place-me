//! Project Doctor: what it reads, and the small fixed set of things it may do.
//!
//! Two rules shape this module.
//!
//! 1. **The report is facts, not prose.** Every field here is something the
//!    server measured -- a health check, a verify result, a failing source, a
//!    log line. The model's job is to explain them; it is never asked what is
//!    wrong, so it cannot invent a problem the installation does not have.
//! 2. **Actions are a closed enum.** The agent cannot run a command. It can ask
//!    for one of four operations, each of which is a function the server already
//!    has, and the mutating three require `confirm: true` because a chat message
//!    should not be able to move data on its own.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// How much of the log file is read, from the end. Bounded because the live log
/// here reached 155 MB; reading it whole to show ten lines is not a diagnosis.
pub const LOG_TAIL_MAX_BYTES: u64 = 256 * 1024;

pub const LOG_DEFAULT_LIMIT: u32 = 100;
pub const LOG_MAX_LIMIT: u32 = 500;

/// The report's log section. `warn` by default: an installation that is fine has
/// nothing at `info` worth reading, and the ones that need a doctor are saying so
/// at `warn` or above.
pub const LOG_DEFAULT_LEVEL: &str = "warn";

pub const MAX_CHAT_TURNS: usize = 40;
pub const MAX_TURN_CHARS: usize = 8_000;

/// A log severity, ordered so "warn and above" is a comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "trace" => Some(Self::Trace),
            "debug" => Some(Self::Debug),
            "info" => Some(Self::Info),
            "warn" | "warning" => Some(Self::Warn),
            "error" => Some(Self::Error),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

/// One parsed log line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub at: String,
    pub level: LogLevel,
    pub message: String,
}

/// The tail of the log, with an honest `truncated`.
///
/// `truncated` is true when the file was longer than the read window *or* more
/// matching lines existed than `limit` allowed. A reader who sees `true` knows
/// the list is not the whole story; a reader who sees `false` knows it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogTail {
    pub lines: Vec<LogLine>,
    pub truncated: bool,
}

impl LogTail {
    pub fn empty() -> Self {
        Self {
            lines: Vec::new(),
            truncated: false,
        }
    }
}

/// Parse one line of the `tracing_subscriber` default format:
///
/// ```text
/// 2026-10-20T00:00:00.123456Z  INFO message key=value
/// ```
///
/// `None` for a continuation line or anything that is not that shape. The
/// caller skips those rather than guessing a level, because a guess here would
/// surface as "ERROR" on a debug line.
pub fn parse_log_line(raw: &str) -> Option<LogLine> {
    let mut parts = raw.split_whitespace();
    let at = parts.next()?;
    if !looks_like_instant(at) {
        return None;
    }
    let level = LogLevel::parse(parts.next()?)?;
    let message = parts.collect::<Vec<_>>().join(" ");
    Some(LogLine {
        at: at.to_string(),
        level,
        message,
    })
}

fn looks_like_instant(token: &str) -> bool {
    // Deliberately shape-only: the formatter always emits `...Z` with a `T`
    // separator, and a full RFC3339 parse here would reject a valid line for a
    // reason (a missing offset) the reader does not care about.
    token.len() >= 20
        && token.starts_with(|c: char| c.is_ascii_digit())
        && token.contains('T')
        && token.ends_with('Z')
}

/// Read the last [`LOG_TAIL_MAX_BYTES`] of `path` and return the matching lines.
///
/// A missing file is an empty tail, not an error: a fresh install has no log
/// yet, and "there is no log" is a fact the report should be able to state.
pub fn tail_log_file(path: &Path, min_level: LogLevel, limit: u32) -> std::io::Result<LogTail> {
    if !path.is_file() {
        return Ok(LogTail::empty());
    }
    let limit = limit.clamp(1, LOG_MAX_LIMIT) as usize;

    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut bytes_truncated = false;
    if len > LOG_TAIL_MAX_BYTES {
        file.seek(SeekFrom::Start(len - LOG_TAIL_MAX_BYTES))?;
        bytes_truncated = true;
    }

    let mut raw = Vec::new();
    file.read_to_end(&mut raw)?;
    let text = String::from_utf8_lossy(&raw);

    // When reading from the middle of a file the first line is almost certainly
    // partial. Dropping it is cheaper than proving it is not.
    let mut lines: Vec<LogLine> = text
        .lines()
        .skip(usize::from(bytes_truncated))
        .filter_map(parse_log_line)
        .filter(|line| line.level >= min_level)
        .collect();

    let overflow = lines.len().saturating_sub(limit);
    if overflow > 0 {
        lines.drain(0..overflow);
    }

    Ok(LogTail {
        lines,
        truncated: bytes_truncated || overflow > 0,
    })
}

/// A source the reader may need to act on. Only non-`ok` sources are listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorSource {
    pub id: String,
    pub name: String,
    pub health: String,
    pub last_error: Option<String>,
    pub consecutive_failures: i64,
}

/// A job that is not finished. `failed` and `running` are the two that mean
/// something is stuck or wrong.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorJob {
    pub id: String,
    pub kind: String,
    pub state: String,
    pub attempts: i64,
    pub last_error: Option<String>,
}

/// What the doctor found, measured.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub generated_at: String,
    pub database_ok: bool,
    pub migrations_current: bool,
    pub verify_ok: bool,
    pub verify_problems: Vec<String>,
    /// The verify counts, passed through as the database reports them rather than
    /// re-modelled here, so a new count appears without a change in two places.
    pub counts: serde_json::Value,
    pub source_issues: Vec<DoctorSource>,
    pub job_issues: Vec<DoctorJob>,
    /// External OCR binaries not found on PATH (`tesseract`, `pdftotext`,
    /// `pdftoppm`). Empty means scanned-document OCR is fully available.
    /// Measured by probing each binary; never assumed.
    pub missing_ocr_tools: Vec<String>,
    pub log: LogTail,
}

/// `GET /agent/doctor/logs` query.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LogQuery {
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

impl LogQuery {
    pub fn resolved(&self) -> Result<(LogLevel, u32)> {
        let level = match self.level.as_deref().map(str::trim) {
            None | Some("") => LogLevel::parse(LOG_DEFAULT_LEVEL).expect("a valid default"),
            Some(raw) => LogLevel::parse(raw).ok_or_else(|| {
                Error::validation(
                    "agent_log_query",
                    "level",
                    "must be one of trace, debug, info, warn, error",
                )
            })?,
        };
        Ok((level, self.limit.unwrap_or(LOG_DEFAULT_LIMIT)))
    }
}

/// The operations the doctor may ask for. A closed set: there is no "run this".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoctorAction {
    Backup,
    Verify,
    SyncSource,
    RetryFailedJobs,
}

impl DoctorAction {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "backup" => Some(Self::Backup),
            "verify" => Some(Self::Verify),
            "sync_source" | "sync-source" => Some(Self::SyncSource),
            "retry_failed_jobs" | "retry-failed-jobs" => Some(Self::RetryFailedJobs),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Backup => "backup",
            Self::Verify => "verify",
            Self::SyncSource => "sync_source",
            Self::RetryFailedJobs => "retry_failed_jobs",
        }
    }

    /// Whether the action changes anything. Read-only actions do not need the
    /// confirmation flag; the rest do.
    pub fn mutates(self) -> bool {
        !matches!(self, Self::Verify)
    }
}

/// `POST /agent/doctor/actions`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActionInput {
    pub action: String,
    #[serde(default)]
    pub confirm: bool,
    /// `sync_source` only.
    #[serde(default)]
    pub source_id: Option<String>,
    /// `retry_failed_jobs` only.
    #[serde(default)]
    pub limit: Option<u32>,
}

impl ActionInput {
    pub fn resolved(&self) -> Result<DoctorAction> {
        let action = DoctorAction::parse(&self.action).ok_or_else(|| {
            Error::validation(
                "agent_action",
                "action",
                "must be one of backup, verify, sync_source, retry_failed_jobs",
            )
        })?;
        if action.mutates() && !self.confirm {
            return Err(Error::validation(
                "agent_action",
                "confirm",
                "this action changes data; send confirm: true to proceed",
            ));
        }
        Ok(action)
    }
}

/// The result of an action. A refusal is `ok: false` with a reason, not an
/// error status: "cannot back up an in-memory database" is a result to show,
/// while an unknown action name is a `422`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionOutcome {
    pub ok: bool,
    pub detail: String,
}

impl ActionOutcome {
    pub fn ok(detail: impl Into<String>) -> Self {
        Self {
            ok: true,
            detail: detail.into(),
        }
    }

    pub fn refused(detail: impl Into<String>) -> Self {
        Self {
            ok: false,
            detail: detail.into(),
        }
    }
}

/// One turn of the doctor conversation, as the client sends it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChatTurn {
    pub role: String,
    pub content: String,
}

/// `POST /agent/doctor/chat`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChatInput {
    pub messages: Vec<ChatTurn>,
}

impl ChatInput {
    pub fn validate(&self) -> Result<()> {
        if self.messages.is_empty() {
            return Err(Error::validation(
                "agent_chat",
                "messages",
                "at least one message is required",
            ));
        }
        if self.messages.len() > MAX_CHAT_TURNS {
            return Err(Error::validation(
                "agent_chat",
                "messages",
                format!("a conversation is limited to {MAX_CHAT_TURNS} turns"),
            ));
        }
        for (i, turn) in self.messages.iter().enumerate() {
            let role = turn.role.trim().to_ascii_lowercase();
            if role != "user" && role != "assistant" {
                return Err(Error::validation(
                    "agent_chat",
                    "messages",
                    format!("turn {i} has an unknown role; use user or assistant"),
                ));
            }
            if turn.content.trim().is_empty() {
                return Err(Error::validation(
                    "agent_chat",
                    "messages",
                    format!("turn {i} is empty"),
                ));
            }
            if turn.content.chars().count() > MAX_TURN_CHARS {
                return Err(Error::validation(
                    "agent_chat",
                    "messages",
                    format!("turn {i} is limited to {MAX_TURN_CHARS} characters"),
                ));
            }
        }
        Ok(())
    }

    /// The last thing the reader said. Rejected when the conversation ends on an
    /// assistant turn, because a request with nothing to answer is a client bug.
    pub fn last_user_message(&self) -> Result<&str> {
        let last = self
            .messages
            .iter()
            .rev()
            .find(|turn| turn.role.trim().eq_ignore_ascii_case("user"))
            .ok_or_else(|| {
                Error::validation("agent_chat", "messages", "no user message to answer")
            })?;
        Ok(last.content.trim())
    }

    /// The conversation as one prompt. `Client::chat` takes a system string and a
    /// user string, so the prior turns are folded into the user half with their
    /// roles kept visible.
    pub fn transcript(&self) -> String {
        self.messages
            .iter()
            .map(|turn| {
                let who = if turn.role.trim().eq_ignore_ascii_case("user") {
                    "User"
                } else {
                    "Assistant"
                };
                format!("{who}: {}", turn.content.trim())
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// The instruction and the measured facts the doctor is given.
///
/// The report is embedded as JSON rather than prose so the model reads the same
/// values the screen shows, and is told outright not to add problems of its own.
pub fn system_prompt(report: &DoctorReport) -> String {
    let facts = serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".to_string());
    format!(
        "You are the Project Doctor inside PLACE_ME, a local single-user app. \
You explain this installation to its owner. Answer only from the facts below; \
if the facts do not cover the question, say so and name what is missing. Never \
invent a problem, a log line or a metric. You cannot run commands; to change \
anything you may only suggest one of these actions: backup, verify, \
sync_source, retry_failed_jobs. Keep answers short and concrete.\n\n\
MEASURED FACTS (JSON):\n{facts}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> DoctorReport {
        DoctorReport {
            generated_at: "2026-10-20T00:00:00Z".into(),
            database_ok: true,
            migrations_current: true,
            verify_ok: false,
            verify_problems: vec!["1 source is failing".into()],
            counts: serde_json::json!({"opportunities": 10}),
            source_issues: vec![],
            job_issues: vec![],
            missing_ocr_tools: vec!["tesseract".into()],
            log: LogTail::empty(),
        }
    }

    #[test]
    fn a_tracing_line_parses_and_a_continuation_does_not() {
        let line = parse_log_line("2026-10-20T00:00:00.123456Z  WARN source X failed")
            .expect("a real line parses");
        assert_eq!(line.level, LogLevel::Warn);
        assert_eq!(line.at, "2026-10-20T00:00:00.123456Z");
        assert_eq!(line.message, "source X failed");

        assert!(parse_log_line("  caused by: timeout").is_none());
        assert!(parse_log_line("INFO no timestamp").is_none());
    }

    #[test]
    fn levels_are_ordered_so_warn_and_above_is_a_comparison() {
        assert!(LogLevel::Error > LogLevel::Warn);
        assert!(LogLevel::Warn > LogLevel::Info);
        assert!(LogLevel::Info > LogLevel::Debug);
    }

    #[test]
    fn a_missing_log_is_an_empty_tail_not_an_error() {
        let tail = tail_log_file(Path::new("/nonexistent/place-me.log"), LogLevel::Warn, 10)
            .expect("a missing file is not an error");
        assert!(tail.lines.is_empty());
        assert!(!tail.truncated);
    }

    #[test]
    fn the_tail_is_bounded_and_says_so_when_it_drops_lines() {
        let dir = std::env::temp_dir().join(format!("place-me-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.log");
        let mut body = String::new();
        for i in 0..50 {
            body.push_str(&format!(
                "2026-10-20T00:00:{:02}.000000Z ERROR problem {i}\n",
                i % 60
            ));
        }
        body.push_str("2026-10-20T00:01:00.000000Z  INFO ignored\n");
        std::fs::write(&path, &body).unwrap();

        let tail = tail_log_file(&path, LogLevel::Warn, 10).expect("reads");
        assert_eq!(tail.lines.len(), 10);
        assert!(tail.truncated, "40 matching lines were dropped");
        assert_eq!(tail.lines.last().unwrap().message, "problem 49");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn an_unknown_action_or_level_is_a_validation_error() {
        let bad_action = ActionInput {
            action: "rm-rf".into(),
            confirm: true,
            source_id: None,
            limit: None,
        };
        assert!(bad_action.resolved().is_err());

        let bad_level = LogQuery {
            level: Some("loud".into()),
            limit: None,
        };
        assert!(bad_level.resolved().is_err());

        let defaulted = LogQuery::default().resolved().unwrap();
        assert_eq!(defaulted.0, LogLevel::Warn);
        assert_eq!(defaulted.1, LOG_DEFAULT_LIMIT);
    }

    #[test]
    fn a_mutating_action_needs_confirmation() {
        let unconfirmed = ActionInput {
            action: "backup".into(),
            confirm: false,
            source_id: None,
            limit: None,
        };
        assert!(unconfirmed.resolved().is_err());

        let read_only = ActionInput {
            action: "verify".into(),
            confirm: false,
            source_id: None,
            limit: None,
        };
        assert!(read_only.resolved().is_ok());
    }

    #[test]
    fn chat_validation_names_the_problem() {
        let empty = ChatInput { messages: vec![] };
        assert!(empty.validate().is_err());

        let bad_role = ChatInput {
            messages: vec![ChatTurn {
                role: "system".into(),
                content: "hi".into(),
            }],
        };
        assert!(bad_role.validate().is_err());

        let no_user = ChatInput {
            messages: vec![ChatTurn {
                role: "assistant".into(),
                content: "hi".into(),
            }],
        };
        assert!(no_user.validate().is_ok());
        assert!(no_user.last_user_message().is_err());
    }

    #[test]
    fn the_system_prompt_carries_the_measured_facts_not_an_opinion() {
        let prompt = system_prompt(&report());
        assert!(prompt.contains("MEASURED FACTS"));
        assert!(prompt.contains("1 source is failing"));
        assert!(prompt.contains("retry_failed_jobs"));
    }
}
