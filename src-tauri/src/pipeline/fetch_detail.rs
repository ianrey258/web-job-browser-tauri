//! Read a single job's own page.
//!
//! A search card carries a teaser at best, and on Indeed nothing at all.
//! Writing a cover letter from that produces a letter that reads like it was
//! written from a teaser, so the posting is fetched before drafting — once
//! per job, then cached.

use crate::browser::cdp::BrowserManager;
use crate::error::{AppError, Result};
use crate::sites::{adapter_with, JobDetail};
use crate::store::{jobs, selectors};
use serde::Serialize;
use sqlx::SqlitePool;

#[derive(Debug, Serialize)]
pub struct DetailReport {
    pub title: String,
    /// False when this adapter has no verified parser for the job page, so
    /// the caller says "not supported" rather than "the posting is empty".
    pub supported: bool,
    /// True when the text came from cache instead of a fresh page load.
    pub cached: bool,
    pub detail: Option<JobDetail>,
}

pub async fn run(
    browser: &BrowserManager,
    pool: &SqlitePool,
    job_id: i64,
    refresh: bool,
) -> Result<DetailReport> {
    let job = jobs::by_id(pool, job_id)
        .await?
        .ok_or_else(|| AppError::Other(format!("no job {job_id}")))?;

    let title = job.title.clone();
    let adapter = adapter_with(&job.site, selectors::for_site(pool, &job.site).await?)
        .ok_or_else(|| AppError::Other(format!("no adapter for site {:?}", job.site)))?;

    if adapter.detail_ready_selector().is_none() {
        return Ok(DetailReport {
            title: title.clone(),
            supported: false,
            cached: false,
            detail: None,
        });
    }

    // detail_fetched_at, not description: a posting that genuinely has no
    // body would otherwise be re-fetched on every draft.
    if !refresh && job.detail_fetched_at.is_some() {
        return Ok(DetailReport {
            title: title.clone(),
            supported: true,
            cached: true,
            detail: Some(JobDetail {
                description: job.description.unwrap_or_default(),
                skills: serde_json::from_str(&job.tags_json).unwrap_or_default(),
            }),
        });
    }

    let html = browser
        .load_html_when(&job.url, adapter.detail_ready_selector(), adapter.ready_timeout_ms())
        .await?;

    if let Some(kind) = crate::sites::challenge_kind(&html) {
        return Err(AppError::Other(format!(
            "the site answered with {kind} instead of the job page"
        )));
    }

    let Some(detail) = adapter.parse_detail(&html)? else {
        return Err(AppError::Other(
            "could not find the posting on that page — it may have been taken down".into(),
        ));
    };

    jobs::set_detail(pool, job_id, &detail.description, &detail.skills).await?;
    Ok(DetailReport { title: title.clone(), supported: true, cached: false, detail: Some(detail) })
}
