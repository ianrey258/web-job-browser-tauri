use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Profile {
    pub id: i64,
    pub name: String,
    pub is_active: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct ProfileSource {
    pub id: i64,
    pub profile_id: i64,
    pub kind: String,
    pub label: String,
    pub location: Option<String>,
    pub extracted_text: Option<String>,
    pub extracted_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewProfileSource {
    pub kind: String,
    pub label: String,
    pub location: Option<String>,
    pub extracted_text: Option<String>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Document {
    pub id: i64,
    pub label: String,
    pub path: String,
    pub mime: Option<String>,
    pub size_bytes: Option<i64>,
    pub is_default_resume: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Job {
    pub id: i64,
    pub site: String,
    pub external_id: String,
    pub title: String,
    pub url: String,
    pub employer: Option<String>,
    pub posted_at: Option<String>,
    pub salary_text: Option<String>,
    pub job_type: Option<String>,
    pub snippet: Option<String>,
    pub tags_json: String,
    pub first_seen: String,
    pub last_seen: String,
    /// The full posting, once its own page has been read.
    pub description: Option<String>,
    /// NULL means never fetched, which differs from fetched-and-empty.
    pub detail_fetched_at: Option<String>,
}

/// A job joined with its score for the active profile. The score columns
/// are optional because an unranked job still has to be listable.
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct ScoredJob {
    pub id: i64,
    pub site: String,
    pub external_id: String,
    pub title: String,
    pub url: String,
    pub employer: Option<String>,
    pub posted_at: Option<String>,
    pub salary_text: Option<String>,
    pub job_type: Option<String>,
    pub snippet: Option<String>,
    pub tags_json: String,
    pub first_seen: String,
    pub last_seen: String,
    pub score: Option<i64>,
    pub reasons: Option<String>,
    pub concerns: Option<String>,
    pub scored_by: Option<String>,
    /// True when this score came from a different portfolio than the one
    /// loaded now — e.g. it was scored before a CV became readable.
    pub stale: bool,
    /// "applied", "skipped", or None when nothing has been decided.
    pub app_status: Option<String>,
    pub applied_at: Option<String>,
    /// "site" when the board reported it, "manual" when the user did.
    pub mark_source: Option<String>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct TemplateQuestion {
    pub id: i64,
    pub key: String,
    pub question_text: String,
    pub answer: String,
    pub field_type: String,
    pub site_scope: Option<String>,
    pub use_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewTemplateQuestion {
    pub question_text: String,
    pub answer: String,
    #[serde(default = "default_field_type")]
    pub field_type: String,
    pub site_scope: Option<String>,
}

fn default_field_type() -> String {
    "text".into()
}

/// Lookup key for a question: case- and punctuation-insensitive, so
/// "Why are you a good fit?" and "why are you a good fit" are one entry.
pub fn question_key(text: &str) -> String {
    let mut key = String::with_capacity(text.len());
    let mut last_was_space = true;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            key.extend(ch.to_lowercase());
            last_was_space = false;
        } else if !last_was_space {
            key.push(' ');
            last_was_space = true;
        }
    }
    key.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::question_key;

    #[test]
    fn normalises_case_and_punctuation() {
        assert_eq!(
            question_key("Why are you a good fit?"),
            question_key("why are   you a good fit")
        );
    }

    #[test]
    fn collapses_runs_and_trims() {
        assert_eq!(question_key("  Expected   rate / hour?  "), "expected rate hour");
    }

    #[test]
    fn keeps_distinct_questions_distinct() {
        assert_ne!(question_key("Expected rate?"), question_key("Desired rate?"));
    }

    #[test]
    fn empty_and_punctuation_only_collapse_to_empty() {
        assert_eq!(question_key("???"), "");
        assert_eq!(question_key(""), "");
    }
}
