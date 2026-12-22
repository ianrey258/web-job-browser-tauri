use crate::error::Result;
use crate::pipeline::fetch_detail::{self, DetailReport};
use crate::pipeline::repair_selectors::{self, RepairReport};
use crate::pipeline::find_jobs::{self, FindJobsReport};
use crate::sites::{all_sites, SearchFilter, SiteInfo};
use crate::pipeline::rank_jobs::{self, RankReport};
use crate::store::selectors as store_selectors;
use crate::store::{activity, ai_log, ai_log::AiSpend, jobs, models::Job, models::ScoredJob, profile, scores};
use crate::AppState;
use tauri::State;

/// Single source of truth for site metadata; the frontend renders whatever
/// this returns rather than keeping its own copy.
#[tauri::command]
pub async fn sites_list() -> Result<Vec<SiteInfo>> {
    Ok(all_sites())
}

#[tauri::command]
pub async fn jobs_find(
    site: String,
    filter: SearchFilter,
    state: State<'_, AppState>,
) -> Result<FindJobsReport> {
    let outcome = find_jobs::run(&state.browser, state.db.pool(), &site, &filter).await;

    // Logged here rather than inside the pipeline so a run that failed or
    // was blocked is recorded too — those are the entries worth keeping.
    match &outcome {
        Ok(r) => {
            let mut line = format!(
                "Searched {:?}: {} new, {} kept, {} seen across {} page{}",
                filter.keywords.trim(),
                r.new_jobs,
                r.stored,
                r.cards_seen,
                r.pages_fetched,
                if r.pages_fetched == 1 { "" } else { "s" }
            );
            if let Some(kind) = &r.challenge {
                line = format!("Search stopped: the site answered with {kind}");
            } else if let Some(n) = r.applied_tagged.filter(|n| *n > 0) {
                line.push_str(&format!(" · {n} already applied to"));
            }
            activity::record(
                state.db.pool(),
                "search",
                Some(&site),
                &line,
                Some(r),
                r.challenge.is_none(),
            )
            .await;
        }
        Err(e) => {
            activity::record::<FindJobsReport>(
                state.db.pool(),
                "search",
                Some(&site),
                &format!("Search failed: {e}"),
                None,
                false,
            )
            .await;
        }
    }
    outcome
}

#[tauri::command]
pub async fn jobs_list(
    site: String,
    limit: Option<i64>,
    state: State<'_, AppState>,
) -> Result<Vec<Job>> {
    jobs::list(state.db.pool(), &site, limit.unwrap_or(200)).await
}

#[tauri::command]
pub async fn jobs_count(site: String, state: State<'_, AppState>) -> Result<i64> {
    jobs::count(state.db.pool(), &site).await
}

/// Score the unranked jobs for this site against the active profile.
#[tauri::command]
pub async fn jobs_rank(
    site: String,
    limit: Option<i64>,
    state: State<'_, AppState>,
) -> Result<RankReport> {
    let outcome = async {
    let (client, model) = crate::commands::settings::ai_client(&state).await?;
    rank_jobs::run(
        &client,
        &model,
        &state.browser,
        state.db.pool(),
        &site,
        limit.unwrap_or(60),
    )
    .await
    }
    .await;

    match &outcome {
        Ok(r) if r.skipped_no_profile_text => {
            activity::record(
                state.db.pool(),
                "rank",
                Some(&site),
                "Ranking skipped: no readable portfolio text yet",
                Some(r),
                false,
            )
            .await;
        }
        Ok(r) => {
            let cost = match (r.cost_unknown, r.cost_usd) {
                (true, _) => "cost unknown for this endpoint".to_string(),
                (false, Some(c)) => format!("~${c:.4}"),
                (false, None) => "no cost recorded".to_string(),
            };
            activity::record(
                state.db.pool(),
                "rank",
                Some(&site),
                &format!(
                    "Scored {} job{} in {} request{} · {} in / {} out · {cost}",
                    r.scored,
                    if r.scored == 1 { "" } else { "s" },
                    r.batches,
                    if r.batches == 1 { "" } else { "s" },
                    r.input_tokens,
                    r.output_tokens,
                ),
                Some(r),
                true,
            )
            .await;
        }
        Err(e) => {
            activity::record::<RankReport>(
                state.db.pool(),
                "rank",
                Some(&site),
                &format!("Ranking failed: {e}"),
                None,
                false,
            )
            .await;
        }
    }
    outcome
}

/// Jobs with their score for the active profile, best first.
#[tauri::command]
pub async fn jobs_ranked(
    site: String,
    limit: Option<i64>,
    state: State<'_, AppState>,
) -> Result<Vec<ScoredJob>> {
    let pool = state.db.pool();
    let Some(active) = profile::active(pool).await? else {
        return Ok(Vec::new());
    };
    let fingerprint = rank_jobs::current_fingerprint(pool, active.id).await?;
    scores::ranked(pool, &site, active.id, &fingerprint, limit.unwrap_or(200)).await
}

#[tauri::command]
pub async fn ai_spend(state: State<'_, AppState>) -> Result<AiSpend> {
    ai_log::total(state.db.pool()).await
}

/// Ask the model for replacement selectors, measured against the page the
/// browser is showing now.
///
/// Nothing is stored: the proposals come back with their match counts and
/// the user decides.
#[tauri::command]
pub async fn selectors_diagnose(
    site: String,
    state: State<'_, AppState>,
) -> Result<RepairReport> {
    let (client, model) = crate::commands::settings::ai_client(&state).await?;
    let (html, url) = state.browser.current_html(None).await?;

    if let Some(expected) = all_sites().into_iter().find(|s| s.id == site).map(|s| s.home_url) {
        if let (Some(a), Some(b)) =
            (crate::sites::base_host(&expected), crate::sites::base_host(&url))
        {
            if a != b {
                return Err(crate::error::AppError::Other(format!(
                    "the browser is showing {b}, not {a}. Open the page that \
                     stopped working first."
                )));
            }
        }
    }

    let overrides = store_selectors::for_site(state.db.pool(), &site).await?;
    let report = repair_selectors::run(&client, &model, &site, &html, overrides).await?;

    let accepted = report.proposals.iter().filter(|p| p.proposed_matches > 0).count();
    activity::record(
        state.db.pool(),
        "repair",
        Some(&site),
        &format!(
            "Checked {} selector{} against {url}: {accepted} replacement{} worth considering",
            report.proposals.len(),
            if report.proposals.len() == 1 { "" } else { "s" },
            if accepted == 1 { "" } else { "s" },
        ),
        Some(&report),
        report.supported,
    )
    .await;

    Ok(report)
}

/// Store a repair. Only reachable from a proposal the user has seen.
#[tauri::command]
pub async fn selectors_apply(
    site: String,
    field: String,
    selector: String,
    replaced: String,
    verified_matches: i64,
    state: State<'_, AppState>,
) -> Result<()> {
    store_selectors::save(
        state.db.pool(),
        &site,
        &field,
        &selector,
        &replaced,
        verified_matches,
    )
    .await?;
    activity::record::<()>(
        state.db.pool(),
        "repair",
        Some(&site),
        &format!("Applied a repair to {field:?}: {selector} (matched {verified_matches})"),
        None,
        true,
    )
    .await;
    Ok(())
}

/// Drop a repair and go back to the selector the app shipped with.
#[tauri::command]
pub async fn selectors_revert(
    site: String,
    field: String,
    state: State<'_, AppState>,
) -> Result<bool> {
    let removed = store_selectors::revert(state.db.pool(), &site, &field).await?;
    if removed {
        activity::record::<()>(
            state.db.pool(),
            "repair",
            Some(&site),
            &format!("Reverted {field:?} to the selector the app ships with"),
            None,
            true,
        )
        .await;
    }
    Ok(removed)
}

#[tauri::command]
pub async fn selectors_list(
    site: String,
    state: State<'_, AppState>,
) -> Result<Vec<store_selectors::Override>> {
    store_selectors::list(state.db.pool(), &site).await
}

/// Everything the app has done, newest first.
#[tauri::command]
pub async fn activity_recent(
    limit: Option<i64>,
    state: State<'_, AppState>,
) -> Result<Vec<activity::Activity>> {
    activity::recent(state.db.pool(), limit.unwrap_or(200).clamp(1, 1000)).await
}

/// Erase the log. It is the user's own record, so clearing is their call.
#[tauri::command]
pub async fn activity_clear(state: State<'_, AppState>) -> Result<u64> {
    activity::clear(state.db.pool()).await
}

/// Read a job's own page for the full posting text.
#[tauri::command]
pub async fn job_detail(
    job_id: i64,
    refresh: Option<bool>,
    state: State<'_, AppState>,
) -> Result<DetailReport> {
    let outcome = async {
    fetch_detail::run(
        &state.browser,
        state.db.pool(),
        job_id,
        refresh.unwrap_or(false),
    )
    .await
    }
    .await;

    // A cached read is not activity — nothing happened and nothing was
    // fetched, so logging it would bury the real entries.
    match &outcome {
        Ok(r) if r.cached => {}
        Ok(r) if !r.supported => {
            activity::record(
                state.db.pool(),
                "posting",
                None,
                &format!("No job-page reader for this site yet: {}", r.title),
                Some(r),
                false,
            )
            .await;
        }
        Ok(r) => {
            let chars = r.detail.as_ref().map(|d| d.description.chars().count()).unwrap_or(0);
            activity::record(
                state.db.pool(),
                "posting",
                None,
                &format!("Read the posting for {} ({chars} characters)", r.title),
                Some(r),
                true,
            )
            .await;
        }
        Err(e) => {
            activity::record::<DetailReport>(
                state.db.pool(),
                "posting",
                None,
                &format!("Could not read a job page: {e}"),
                None,
                false,
            )
            .await;
        }
    }
    outcome
}

/// Save the *rendered* DOM of a page to disk.
///
/// Cloudflare blocks plain HTTP fetches of JobStreet and Indeed, and both
/// render their results client-side, so the only way to see the markup an
/// adapter must target is through the signed-in browser. This is also how a
/// broken adapter gets re-grounded when a site changes its HTML.
#[tauri::command]
pub async fn sites_capture(
    site: String,
    url: Option<String>,
    state: State<'_, AppState>,
) -> Result<String> {
    let target = match url.filter(|u| !u.trim().is_empty()) {
        Some(u) => u,
        None => all_sites()
            .into_iter()
            .find(|s| s.id == site)
            .map(|s| s.home_url)
            .ok_or_else(|| crate::error::AppError::Other(format!("unknown site {site:?}")))?,
    };

    let html = state.browser.load_html(&target).await?;

    let dir = state.capture_dir.clone();
    tokio::fs::create_dir_all(&dir).await?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let path = dir.join(format!("{site}-{stamp}.html"));
    tokio::fs::write(&path, html.as_bytes()).await?;

    Ok(path.display().to_string())
}

/// Save whatever page the browser is already showing.
///
/// Unlike `sites_capture` this never navigates, which is what makes it
/// usable on sites that block automated page loads: the user browses to the
/// results themselves and the app only reads the DOM.
#[tauri::command]
pub async fn sites_capture_current(
    site: String,
    tab_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<String> {
    let (html, url) = state.browser.current_html(tab_id.as_deref()).await?;

    // Capturing reads whichever tab is in front, so pressing Capture on the
    // wrong row quietly files a page under a site it did not come from —
    // and a fixture built from it would be wrong in a way that is very hard
    // to spot later.
    let expected = all_sites()
        .into_iter()
        .find(|s| s.id == site)
        .map(|s| s.home_url)
        .and_then(|u| crate::sites::base_host(&u));
    if let (Some(expected), Some(actual)) = (expected, crate::sites::base_host(&url)) {
        if expected != actual {
            return Err(crate::error::AppError::Other(format!(
                "the browser is showing {actual} ({url}), not {expected}. \
                 Browse to the {expected} page you want first, then capture."
            )));
        }
    }

    let dir = state.capture_dir.clone();
    tokio::fs::create_dir_all(&dir).await?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let path = dir.join(format!("{site}-{stamp}.html"));
    tokio::fs::write(&path, html.as_bytes()).await?;

    tracing::info!(%url, path = %path.display(), "captured current page");
    activity::record::<()>(
        state.db.pool(),
        "capture",
        Some(&site),
        &format!("Captured the page at {url}"),
        None,
        true,
    )
    .await;
    Ok(format!("{}  (from {url})", path.display()))
}

/// Open a job in the browser so the user can read it in full.
#[tauri::command]
pub async fn jobs_open(url: String, state: State<'_, AppState>) -> Result<()> {
    state.browser.open_tab(&url).await?;
    state.browser.focus_work_tab().await.ok();
    Ok(())
}
