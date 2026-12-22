import { invoke } from "@tauri-apps/api/core";

export type SearchFilter = {
  keywords: string;
  posted_within_days: number | null;
  full_time: boolean;
  part_time: boolean;
  gig: boolean;
  max_pages: number;
};

export type Job = {
  id: number;
  site: string;
  external_id: string;
  title: string;
  url: string;
  employer: string | null;
  posted_at: string | null;
  salary_text: string | null;
  job_type: string | null;
  snippet: string | null;
  tags_json: string;
  first_seen: string;
  last_seen: string;
  /** The full posting, once its own page has been read. */
  description: string | null;
  /** null means never fetched, which differs from fetched-and-empty. */
  detail_fetched_at: string | null;
};

/** A job joined with its score for the active profile. */
export type JobDetail = { description: string; skills: string[] };

export type DetailReport = {
  /** False when this site has no verified parser for its job pages. */
  supported: boolean;
  /** True when the text came from cache instead of a fresh page load. */
  cached: boolean;
  detail: JobDetail | null;
};

export type ScoredJob = Job & {
  score: number | null;
  reasons: string | null;
  concerns: string | null;
  scored_by: string | null;
  /** The score predates a change to your portfolio, so it is out of date. */
  stale: boolean;
  /** "applied" when the board (or an older hand-made mark) says so. */
  app_status: "applied" | "skipped" | null;
  /** "site" when the job board itself reported it, "manual" when you did. */
  mark_source: "manual" | "site" | null;
  applied_at: string | null;
};

export type RankReport = {
  scored: number;
  rescored_after_profile_change: number;
  batches: number;
  /** How many batches had to be split because the answer did not fit. */
  split_retries: number;
  skipped_no_profile_text: boolean;
  extracted_sources: number;
  unsupported_sources: string[];
  input_tokens: number;
  output_tokens: number;
  cached_input_tokens: number;
  cost_usd: number | null;
  cost_unknown: boolean;
};

export type AiSpend = {
  calls: number;
  input_tokens: number;
  output_tokens: number;
  cached_input_tokens: number;
  cost_usd: number | null;
  unpriced_calls: number;
};

export type FindJobsReport = {
  pages_fetched: number;
  cards_seen: number;
  filtered_out_by_date: number;
  dropped_unknown_date: number;
  filtered_out_by_job_type: number;
  dropped_unknown_job_type: number;
  /**
   * Cards the board itself marked as already applied to. `null` means this
   * site has no such marker, which is not the same as finding none.
   */
  applied_tagged: number | null;
  /** Set when the site served a bot challenge instead of results. */
  challenge: string | null;
  /** The first page was substantial but parsed to nothing — what a markup
   * change looks like, as opposed to a search that found no jobs. */
  selectors_may_be_stale: boolean;
  stored: number;
  new_jobs: number;
  logged_in: boolean;
};

export const DEFAULT_FILTER: SearchFilter = {
  keywords: "",
  posted_within_days: 7,
  full_time: false,
  part_time: false,
  gig: false,
  max_pages: 2,
};

export const jobsFind = (site: string, filter: SearchFilter) =>
  invoke<FindJobsReport>("jobs_find", { site, filter });
export const jobsList = (site: string, limit?: number) =>
  invoke<Job[]>("jobs_list", { site, limit: limit ?? null });
export const jobsRank = (site: string, limit?: number) =>
  invoke<RankReport>("jobs_rank", { site, limit: limit ?? null });
export const jobsRanked = (site: string, limit?: number) =>
  invoke<ScoredJob[]>("jobs_ranked", { site, limit: limit ?? null });
export const aiSpend = () => invoke<AiSpend>("ai_spend");

/**
 * Save a page's rendered DOM to disk. Needed to build or repair a site
 * adapter: Cloudflare blocks plain fetches of JobStreet and Indeed, and both
 * render results client-side, so only the signed-in browser can see the real
 * markup. Returns the file path.
 */
export const sitesCapture = (site: string, url?: string) =>
  invoke<string>("sites_capture", { site, url: url ?? null });

/**
 * Capture the page the browser already shows, without navigating. The only
 * capture that works on sites which block automated page loads.
 */
export const sitesCaptureCurrent = (site: string, tabId?: string) =>
  invoke<string>("sites_capture_current", { site, tabId: tabId ?? null });
/** Read a job's own page for the full posting. Cached after the first read. */
export const jobDetail = (jobId: number, refresh = false) =>
  invoke<DetailReport>("job_detail", { jobId, refresh });
export const jobsOpen = (url: string) => invoke<void>("jobs_open", { url });

export function parseTags(json: string): string[] {
  try {
    const v: unknown = JSON.parse(json);
    return Array.isArray(v) ? v.filter((t): t is string => typeof t === "string") : [];
  } catch {
    return [];
  }
}

/** "3 days ago" style, from an RFC 3339 timestamp. */
export function relativeTime(iso: string | null): string {
  if (!iso) return "—";
  const then = Date.parse(iso);
  if (Number.isNaN(then)) return "—";
  const mins = Math.round((Date.now() - then) / 60000);
  if (mins < 60) return `${Math.max(mins, 0)}m ago`;
  const hours = Math.round(mins / 60);
  if (hours < 24) return `${hours}h ago`;
  return `${Math.round(hours / 24)}d ago`;
}
