//! Prompt construction for job matching.
//!
//! The system message is the *stable* half — profile plus rubric — and is
//! marked cacheable on the Anthropic path. Everything that changes between
//! calls (the job list) goes in the user message, so the cached prefix
//! survives across a whole ranking run.

use crate::store::models::{Job, ProfileSource};

/// Hard cap on portfolio text per source. A long portfolio otherwise
/// dominates the prompt and the cost without adding matching signal.
const MAX_SOURCE_CHARS: usize = 12_000;
/// Job descriptions are summaries already; this keeps a 20-job batch sane.
const MAX_SNIPPET_CHARS: usize = 1_200;
/// A full posting earns more room than a teaser, but still a cap: a batch
/// of twenty must stay inside the request.
const MAX_DESCRIPTION_CHARS: usize = 3_000;

pub const RANK_SYSTEM_RUBRIC: &str = "\
You match job postings to one candidate.

Score each job 0-100 for how well THIS candidate fits:
  80-100  Strong match: core skills line up, seniority fits, nothing blocking.
  60-79   Worth applying: most requirements met, gaps are learnable.
  40-59   Marginal: some overlap, but real gaps in skills or seniority.
  0-39    Poor match: different field, wrong seniority, or a blocking requirement.

Rules:
- Judge only against the candidate profile below. Do not assume skills it \
does not claim.
- A vague or near-empty posting is not a good match; score it low and say so.
- `reasons` names the concrete overlaps. `concerns` names real gaps or \
risks, and must not be empty for anything you score under 80.
- Be terse: one or two sentences per field.";

pub fn rank_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "rankings": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "external_id": { "type": "string" },
                        "score": { "type": "integer", "minimum": 0, "maximum": 100 },
                        "reasons": { "type": "string" },
                        "concerns": { "type": "string" }
                    },
                    "required": ["external_id", "score", "reasons", "concerns"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["rankings"],
        "additionalProperties": false
    })
}

/// System message: rubric, the candidate profile, and the output contract.
///
/// The schema is restated in words because the OpenAI-compatible path asks
/// only for `json_object`, not a typed schema — many compatible servers
/// reject the typed form.
pub fn rank_system(sources: &[ProfileSource]) -> String {
    let mut s = String::from(RANK_SYSTEM_RUBRIC);
    s.push_str("\n\n=== CANDIDATE PROFILE ===\n");

    let mut any = false;
    for src in sources {
        let Some(text) = src.extracted_text.as_deref() else {
            continue;
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        any = true;
        s.push_str(&format!("\n--- {} ---\n", src.label));
        s.push_str(&truncate(text, MAX_SOURCE_CHARS));
        s.push('\n');
    }
    if !any {
        s.push_str("\n(No profile text available.)\n");
    }

    s.push_str(
        "\n=== OUTPUT ===\n\
         Reply with JSON only, no prose and no code fence:\n\
         {\"rankings\":[{\"external_id\":\"<id>\",\"score\":<0-100>,\
         \"reasons\":\"...\",\"concerns\":\"...\"}]}\n\
         Include exactly one entry per job you were given, using its id verbatim.",
    );
    s
}

/// User message: just the jobs, so the cached system prefix stays identical.
pub fn rank_user(jobs: &[Job]) -> String {
    let mut s = format!("Score these {} job postings.\n", jobs.len());
    for job in jobs {
        s.push_str(&format!("\n--- id: {} ---\n", job.external_id));
        s.push_str(&format!("Title: {}\n", job.title));
        if let Some(t) = &job.job_type {
            s.push_str(&format!("Type: {t}\n"));
        }
        if let Some(p) = &job.salary_text {
            s.push_str(&format!("Pay: {p}\n"));
        }
        let tags: Vec<String> = serde_json::from_str(&job.tags_json).unwrap_or_default();
        if !tags.is_empty() {
            s.push_str(&format!("Tags: {}\n", tags.join(", ")));
        }
        // The full posting when its page has been read, otherwise the
        // card's teaser. Scoring against a teaser is guesswork, so prefer
        // the real thing whenever it is already cached.
        match job.description.as_deref().filter(|d| !d.trim().is_empty()) {
            Some(full) => {
                s.push_str(&format!("Description: {}\n", truncate(full, MAX_DESCRIPTION_CHARS)))
            }
            None => {
                if let Some(d) = &job.snippet {
                    s.push_str(&format!(
                        "Description (teaser only): {}\n",
                        truncate(d, MAX_SNIPPET_CHARS)
                    ));
                }
            }
        }
    }
    s
}

/// Cut on a character boundary and say so, so the model knows the text ended
/// early rather than treating a mid-sentence stop as the whole story.
fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    format!("{cut}\n[... truncated ...]")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(label: &str, text: Option<&str>) -> ProfileSource {
        ProfileSource {
            id: 1,
            profile_id: 1,
            kind: "text".into(),
            label: label.into(),
            location: None,
            extracted_text: text.map(str::to_string),
            extracted_at: None,
            created_at: String::new(),
        }
    }

    fn job(id: &str) -> Job {
        Job {
            id: 1,
            site: "onlinejobs_ph".into(),
            external_id: id.into(),
            title: "React Developer".into(),
            url: String::new(),
            employer: None,
            posted_at: None,
            description: None,
            detail_fetched_at: None,
            salary_text: Some("5/hr".into()),
            job_type: Some("full-time".into()),
            snippet: Some("Build dashboards".into()),
            tags_json: r#"["React","TypeScript"]"#.into(),
            first_seen: String::new(),
            last_seen: String::new(),
        }
    }

    #[test]
    fn system_prompt_includes_profile_text() {
        let s = rank_system(&[source("Bio", Some("6 years of Rust"))]);
        assert!(s.contains("6 years of Rust"));
        assert!(s.contains("--- Bio ---"));
    }

    #[test]
    fn unextracted_sources_are_skipped_not_rendered_as_null() {
        let s = rank_system(&[source("Portfolio", None), source("Bio", Some("hi"))]);
        assert!(!s.contains("Portfolio"));
        assert!(s.contains("hi"));
    }

    #[test]
    fn an_empty_profile_says_so_rather_than_pretending() {
        let s = rank_system(&[source("Portfolio", None)]);
        assert!(s.contains("(No profile text available.)"));
    }

    #[test]
    fn long_sources_are_truncated_with_a_marker() {
        let long = "x".repeat(MAX_SOURCE_CHARS + 500);
        let s = rank_system(&[source("Bio", Some(&long))]);
        assert!(s.contains("[... truncated ...]"));
        assert!(s.len() < MAX_SOURCE_CHARS + 3_000);
    }

    #[test]
    fn user_message_carries_ids_and_tags() {
        let u = rank_user(&[job("1782777")]);
        assert!(u.contains("id: 1782777"));
        assert!(u.contains("React, TypeScript"));
        assert!(u.contains("5/hr"));
    }

    #[test]
    fn the_full_posting_is_preferred_over_the_teaser() {
        let mut j = job("1");
        j.snippet = Some("We need a dev...".into());
        j.description = Some("Full posting: five years of React, remote, PHP 80k.".into());
        let msg = rank_user(&[j]);
        assert!(msg.contains("Full posting: five years"), "{msg}");
        assert!(!msg.contains("We need a dev"), "the teaser should be dropped: {msg}");
    }

    #[test]
    fn a_teaser_is_labelled_as_one() {
        // The model should know it is scoring against a fragment, not the
        // posting, so a cautious score is the right response.
        let mut j = job("1");
        j.snippet = Some("We need a dev...".into());
        let msg = rank_user(&[j]);
        assert!(msg.contains("Description (teaser only):"), "{msg}");
    }

    #[test]
    fn an_empty_description_falls_back_to_the_teaser() {
        let mut j = job("1");
        j.snippet = Some("We need a dev...".into());
        j.description = Some("   ".into());
        let msg = rank_user(&[j]);
        assert!(msg.contains("We need a dev"), "{msg}");
    }

    #[test]
    fn user_message_excludes_profile_so_the_prefix_stays_cacheable() {
        let u = rank_user(&[job("1")]);
        assert!(!u.contains("CANDIDATE PROFILE"));
        assert!(!u.contains("Score each job"));
    }

    #[test]
    fn truncate_keeps_short_text_untouched() {
        assert_eq!(truncate("abc", 10), "abc");
    }
}
