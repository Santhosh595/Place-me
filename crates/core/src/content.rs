//! The Content Studio's closed vocabulary and the rules that keep a generated
//! batch publishable.
//!
//! Nothing in this module talks to a platform. It defines what a platform is,
//! which posts are structurally acceptable, and how a model's JSON is parsed.
//! The API owns credentials and the network; the database owns persistence.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

pub const MAX_TITLE_CHARS: usize = 160;
pub const MAX_BODY_CHARS: usize = 8_000;
pub const MAX_MEDIA_NOTE_CHARS: usize = 500;
pub const MAX_LINK_CHARS: usize = 500;
pub const MAX_POSTS_PER_BATCH: usize = 40;
pub const MANUAL_BRIEF: &str = "Manual post queued from Content Studio.";

#[derive(Debug, Clone, Copy)]
pub struct ContentPlatform {
    pub id: &'static str,
    pub label: &'static str,
    /// `api` publishes with a token, `manual` prepares a copy-and-open handoff.
    pub mode: &'static str,
    pub compose_url: &'static str,
    pub audience: &'static str,
    /// Environment variables an API adapter needs. Empty for manual platforms.
    pub env: &'static [&'static str],
}

pub const PLATFORMS: &[ContentPlatform] = &[
    ContentPlatform {
        id: "linkedin",
        label: "LinkedIn",
        mode: "api",
        compose_url: "https://www.linkedin.com/feed/?shareActive=true",
        audience: "Recruiters and internships in India",
        env: &["LINKEDIN_ACCESS_TOKEN", "LINKEDIN_AUTHOR_URN"],
    },
    ContentPlatform {
        id: "x",
        label: "X",
        mode: "api",
        compose_url: "https://x.com/compose/post",
        audience: "AI and security builders",
        env: &["X_ACCESS_TOKEN"],
    },
    ContentPlatform {
        id: "devto",
        label: "Dev.to",
        mode: "api",
        compose_url: "https://dev.to/new",
        audience: "Developers searching for build write-ups",
        env: &["DEVTO_API_KEY"],
    },
    ContentPlatform {
        id: "hashnode",
        label: "Hashnode",
        mode: "api",
        compose_url: "https://hashnode.com/",
        audience: "Developers and technical writers",
        env: &["HASHNODE_TOKEN", "HASHNODE_PUBLICATION_ID"],
    },
    ContentPlatform {
        id: "reddit",
        label: "Reddit",
        mode: "manual",
        compose_url: "https://www.reddit.com/submit",
        audience: "r/netsec, r/LocalLLaMA, r/MachineLearning, r/SideProject",
        env: &[],
    },
    ContentPlatform {
        id: "hn",
        label: "Hacker News",
        mode: "manual",
        compose_url: "https://news.ycombinator.com/submit",
        audience: "Show HN technical feedback",
        env: &[],
    },
    ContentPlatform {
        id: "devpost",
        label: "Devpost",
        mode: "manual",
        compose_url: "https://devpost.com/",
        audience: "Hackathon judges and project portfolio readers",
        env: &[],
    },
    ContentPlatform {
        id: "producthunt",
        label: "Product Hunt",
        mode: "manual",
        compose_url: "https://www.producthunt.com/posts/new",
        audience: "People looking for polished tools",
        env: &[],
    },
    ContentPlatform {
        id: "medium",
        label: "Medium",
        mode: "manual",
        compose_url: "https://medium.com/new-story",
        audience: "Long-form readers",
        env: &[],
    },
];

pub fn platform(id: &str) -> Option<&'static ContentPlatform> {
    PLATFORMS.iter().find(|p| p.id == id)
}

/// Monday of the week containing `date`, used to group a batch.
pub fn week_start(date: chrono::NaiveDate) -> chrono::NaiveDate {
    use chrono::Datelike;
    date - chrono::Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

pub const KINDS: &[&str] = &[
    "post",
    "thread",
    "article",
    "launch",
    "submission",
    "feedback",
    "comment_plan",
];

pub const BATCH_STATUSES: &[&str] = &["draft", "approved", "archived"];
pub const POST_STATUSES: &[&str] = &["draft", "approved", "published", "skipped", "failed"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentChannel {
    pub platform: String,
    pub enabled: bool,
    pub handle: Option<String>,
    pub notes: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentBatch {
    pub id: String,
    pub week_start: String,
    pub status: String,
    pub brief: String,
    pub model: Option<String>,
    pub manual: bool,
    pub created_at: String,
    pub approved_at: Option<String>,
    pub posts: Vec<ContentPost>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentPost {
    pub id: String,
    pub batch_id: String,
    pub platform: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub media_note: Option<String>,
    pub media_url: Option<String>,
    pub media_path: Option<String>,
    pub media_kind: Option<String>,
    pub media_name: Option<String>,
    pub link: Option<String>,
    pub scheduled_for: Option<String>,
    pub status: String,
    pub external_url: Option<String>,
    pub error: Option<String>,
    pub publish_attempts: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct NewContentPost {
    pub platform: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub media_note: Option<String>,
    pub media_url: Option<String>,
    pub media_path: Option<String>,
    pub media_kind: Option<String>,
    pub media_name: Option<String>,
    pub link: Option<String>,
    pub scheduled_for: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentSchedule {
    pub id: String,
    pub name: String,
    pub brief: String,
    pub cron: String,
    pub enabled: bool,
    pub next_run_at: Option<String>,
    pub last_run_at: Option<String>,
    pub last_batch_id: Option<String>,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedPost {
    pub platform: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub media_note: Option<String>,
    pub link: Option<String>,
    pub scheduled_for: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedBatch {
    pub week_theme: String,
    pub posts: Vec<GeneratedPost>,
}

fn clean(value: &str) -> &str {
    value.trim()
}

fn bounded(field: &'static str, value: &str, max: usize) -> Result<String> {
    let value = clean(value);
    if value.is_empty() {
        return Err(Error::validation(
            "content",
            field,
            "this field cannot be empty",
        ));
    }
    if value.chars().count() > max {
        return Err(Error::validation(
            "content",
            field,
            format!("this field is limited to {max} characters"),
        ));
    }
    Ok(value.to_string())
}

pub fn validate_post(post: &GeneratedPost) -> Result<()> {
    if platform(&post.platform).is_none() {
        return Err(Error::validation(
            "content",
            "platform",
            format!("`{}` is not a supported platform", post.platform),
        ));
    }
    if !KINDS.contains(&post.kind.as_str()) {
        return Err(Error::validation(
            "content",
            "kind",
            format!("`{}` is not a supported post kind", post.kind),
        ));
    }
    bounded("title", &post.title, MAX_TITLE_CHARS)?;
    bounded("body", &post.body, MAX_BODY_CHARS)?;
    if let Some(note) = &post.media_note {
        if note.chars().count() > MAX_MEDIA_NOTE_CHARS {
            return Err(Error::validation(
                "content",
                "mediaNote",
                format!("this field is limited to {MAX_MEDIA_NOTE_CHARS} characters"),
            ));
        }
    }
    if let Some(link) = &post.link {
        if link.chars().count() > MAX_LINK_CHARS {
            return Err(Error::validation(
                "content",
                "link",
                format!("this field is limited to {MAX_LINK_CHARS} characters"),
            ));
        }
    }
    if let Some(scheduled) = &post.scheduled_for {
        normalize_scheduled(scheduled)?;
    }
    Ok(())
}

/// Accept an RFC3339 instant and return the canonical wire form.
pub fn normalize_scheduled(raw: &str) -> Result<Option<String>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let parsed = chrono::DateTime::parse_from_rfc3339(raw).map_err(|_| {
        Error::validation(
            "content",
            "scheduledFor",
            "use an ISO-8601 instant with a timezone, for example 2026-10-26T09:00:00Z",
        )
    })?;
    Ok(Some(crate::dates::to_wire(
        parsed.with_timezone(&chrono::Utc),
    )))
}

fn text(value: &serde_json::Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Parse the model's reply without trusting its formatting.
///
/// Providers wrap JSON in fences, add a sentence before it, or answer with an
/// object when the prompt asked for an array. The parser finds the outermost
/// object and rejects anything that cannot be validated. A failed parse is an
/// error the caller records, never an empty batch that looks successful.
pub fn parse_generation(raw: &str) -> Result<GeneratedBatch> {
    let start = raw.find('{');
    let end = raw.rfind('}');
    let (Some(start), Some(end)) = (start, end) else {
        return Err(Error::validation(
            "content",
            "generation",
            "the model did not return a JSON object",
        ));
    };
    if end <= start {
        return Err(Error::validation(
            "content",
            "generation",
            "the model returned malformed JSON",
        ));
    }
    let value: serde_json::Value = serde_json::from_str(&raw[start..=end]).map_err(|e| {
        Error::validation(
            "content",
            "generation",
            format!("the model's JSON could not be read: {e}"),
        )
    })?;
    let week_theme = text(&value, "weekTheme").unwrap_or_else(|| "Build in public".to_string());
    let rows = value
        .get("posts")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            Error::validation(
                "content",
                "generation",
                "the model returned no `posts` array",
            )
        })?;
    if rows.is_empty() {
        return Err(Error::validation(
            "content",
            "generation",
            "the model returned an empty batch",
        ));
    }
    if rows.len() > MAX_POSTS_PER_BATCH {
        return Err(Error::validation(
            "content",
            "generation",
            format!("a batch is limited to {MAX_POSTS_PER_BATCH} posts"),
        ));
    }
    let mut posts = Vec::with_capacity(rows.len());
    for row in rows {
        let post = GeneratedPost {
            platform: text(row, "platform").unwrap_or_default(),
            kind: text(row, "kind").unwrap_or_else(|| "post".to_string()),
            title: text(row, "title").unwrap_or_default(),
            body: text(row, "body").unwrap_or_default(),
            media_note: text(row, "mediaNote"),
            link: text(row, "link"),
            scheduled_for: text(row, "scheduledFor"),
        };
        validate_post(&post)?;
        posts.push(post);
    }
    Ok(GeneratedBatch { week_theme, posts })
}

/// Split a body into X-sized pieces for display; it does not post anything.
pub fn thread_parts(body: &str, limit: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    for word in body.split_whitespace() {
        let extra = if current.is_empty() { 0 } else { 1 };
        if current.chars().count() + word.chars().count() + extra > limit && !current.is_empty() {
            parts.push(current.trim().to_string());
            current = String::new();
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_string());
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fenced_json_and_keeps_optional_fields() {
        let raw = r#"Here you go:
```json
{"weekTheme":"Security week","posts":[
 {"platform":"linkedin","kind":"post","title":"What broke","body":"A real lesson.","mediaNote":"demo clip","scheduledFor":"2026-10-26T09:00:00Z"},
 {"platform":"x","kind":"thread","title":"Thread","body":"One\\n\\n---\\n\\nTwo"}
]}
```"#;
        let batch = parse_generation(raw).unwrap();
        assert_eq!(batch.week_theme, "Security week");
        assert_eq!(batch.posts.len(), 2);
        assert_eq!(batch.posts[0].platform, "linkedin");
        assert_eq!(batch.posts[1].kind, "thread");
        assert_eq!(batch.posts[1].media_note, None);
    }

    #[test]
    fn rejects_an_unknown_platform_instead_of_dropping_it() {
        let raw = r#"{"posts":[{"platform":"myspace","title":"x","body":"y"}]}"#;
        let error = parse_generation(raw).unwrap_err();
        assert!(error.to_string().contains("myspace"));
    }

    #[test]
    fn rejects_an_empty_batch() {
        let raw = r#"{"posts":[]}"#;
        assert!(parse_generation(raw).is_err());
    }

    #[test]
    fn scheduled_instants_are_normalized_or_rejected() {
        assert_eq!(
            normalize_scheduled("2026-10-26T09:00:00+05:30")
                .unwrap()
                .as_deref(),
            Some("2026-10-26T03:30:00Z")
        );
        assert_eq!(normalize_scheduled("").unwrap(), None);
        assert!(normalize_scheduled("tomorrow").is_err());
    }

    #[test]
    fn a_scheduled_post_without_a_timezone_is_rejected() {
        let post = GeneratedPost {
            platform: "linkedin".into(),
            kind: "post".into(),
            title: "Title".into(),
            body: "Body".into(),
            media_note: None,
            link: None,
            scheduled_for: Some("2026-10-26T09:00".into()),
        };
        assert!(validate_post(&post).is_err());
    }

    #[test]
    fn thread_parts_respect_the_limit() {
        let parts = thread_parts("one two three four five six", 9);
        assert!(parts.iter().all(|p| p.chars().count() <= 9));
        assert_eq!(parts.join(" ").split_whitespace().count(), 6);
    }
}
