import { useEffect, useState } from "react";
import {
  aiSpend,
  DEFAULT_FILTER,
  jobsFind,
  jobDetail,
  jobsOpen,
  jobsRank,
  jobsRanked,
  parseTags,
  relativeTime,
  type AiSpend,
  type DetailReport,
  type FindJobsReport,
  type RankReport,
  type ScoredJob,
  type SearchFilter,
} from "../api/jobs";
import { sitesList, type SiteInfo } from "../api/sites";
import { Button, Card, Empty, TextInput } from "./ui";

type Props = { browserRunning: boolean; onError: (msg: string) => void };

const DATE_CHOICES: { label: string; value: number | null }[] = [
  { label: "Last 24 hours", value: 1 },
  { label: "Last 3 days", value: 3 },
  { label: "Last 7 days", value: 7 },
  { label: "Last 30 days", value: 30 },
  { label: "Any time", value: null },
];

export function JobsPanel({ browserRunning, onError }: Props) {
  const [sites, setSites] = useState<SiteInfo[]>([]);
  const [siteId, setSiteId] = useState("onlinejobs_ph");
  const [filter, setFilter] = useState<SearchFilter>(DEFAULT_FILTER);
  const [jobs, setJobs] = useState<ScoredJob[]>([]);
  const [report, setReport] = useState<FindJobsReport | null>(null);
  const [rank, setRank] = useState<RankReport | null>(null);
  const [spend, setSpend] = useState<AiSpend | null>(null);
  const [busy, setBusy] = useState(false);
  const [openJob, setOpenJob] = useState<number | null>(null);
  const [detail, setDetail] = useState<Record<number, DetailReport>>({});
  const [loadingDetail, setLoadingDetail] = useState<number | null>(null);

  useEffect(() => {
    sitesList()
      .then(setSites)
      .catch((e) => onError(String(e)));
  }, []);

  useEffect(() => {
    jobsRanked(siteId).then(setJobs).catch((e) => onError(String(e)));
    aiSpend().then(setSpend).catch(() => {});
  }, [siteId]);

  const site = sites.find((s) => s.id === siteId);
  const canSearch = browserRunning && (site?.has_adapter ?? false) && !busy;

  const find = async () => {
    setBusy(true);
    setReport(null);
    try {
      const r = await jobsFind(siteId, filter);
      setReport(r);
      setJobs(await jobsRanked(siteId));
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const runRank = async () => {
    setBusy(true);
    setRank(null);
    try {
      const r = await jobsRank(siteId);
      setRank(r);
      setJobs(await jobsRanked(siteId));
      setSpend(await aiSpend());
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  };

  /** Expand a row and read the posting the first time it is opened. */
  const toggleDetail = async (jobId: number) => {
    if (openJob === jobId) {
      setOpenJob(null);
      return;
    }
    setOpenJob(jobId);
    if (detail[jobId]) return;

    setLoadingDetail(jobId);
    try {
      const r = await jobDetail(jobId);
      setDetail((d) => ({ ...d, [jobId]: r }));
    } catch (e) {
      onError(String(e));
      setOpenJob(null);
    } finally {
      setLoadingDetail(null);
    }
  };

  const unscored = jobs.filter((j) => j.score === null).length;
  const stale = jobs.filter((j) => j.stale).length;
  const needsScoring = unscored + stale;

  const set = <K extends keyof SearchFilter>(k: K, v: SearchFilter[K]) =>
    setFilter((f) => ({ ...f, [k]: v }));

  return (
    <>
      <Card
        title="Find jobs"
        subtitle={
          !browserRunning
            ? "Launch the browser from the Sites panel first."
            : site && !site.has_adapter
              ? `${site.name} has no adapter yet — only OnlineJobs.ph can be searched.`
              : "The search runs in the browser window, pacing itself between pages."
        }
        actions={
          <Button variant="primary" disabled={!canSearch} onClick={find}>
            {busy ? "Searching…" : "Find jobs"}
          </Button>
        }
      >
        <div className="space-y-3">
          <div className="flex gap-2">
            <select
              className="shrink-0 rounded border border-[var(--color-border-subtle)] bg-[var(--color-surface)] px-2.5 py-1.5 text-xs"
              value={siteId}
              disabled={busy}
              onChange={(e) => setSiteId(e.target.value)}
            >
              {sites.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.name}
                  {s.has_adapter ? "" : " (no adapter)"}
                </option>
              ))}
            </select>
            <TextInput
              placeholder="Keywords, e.g. react developer"
              value={filter.keywords}
              disabled={busy}
              onChange={(e) => set("keywords", e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && canSearch) void find();
              }}
            />
          </div>

          <div className="flex flex-wrap items-center gap-3">
            <select
              className="rounded border border-[var(--color-border-subtle)] bg-[var(--color-surface)] px-2.5 py-1.5 text-xs"
              value={String(filter.posted_within_days)}
              disabled={busy}
              onChange={(e) =>
                set(
                  "posted_within_days",
                  e.target.value === "null" ? null : Number(e.target.value),
                )
              }
            >
              {DATE_CHOICES.map((c) => (
                <option key={c.label} value={String(c.value)}>
                  {c.label}
                </option>
              ))}
            </select>

            {(["full_time", "part_time", "gig"] as const).map((k) => (
              <label key={k} className="flex items-center gap-1.5 text-xs">
                <input
                  type="checkbox"
                  checked={filter[k]}
                  disabled={busy}
                  onChange={(e) => set(k, e.target.checked)}
                />
                {k === "full_time" ? "Full time" : k === "part_time" ? "Part time" : "Gig"}
              </label>
            ))}

            <label className="ml-auto flex items-center gap-1.5 text-xs text-[var(--color-ink-muted)]">
              Pages
              <input
                type="number"
                min={1}
                max={10}
                value={filter.max_pages}
                disabled={busy}
                onChange={(e) => set("max_pages", Number(e.target.value))}
                className="w-14 rounded border border-[var(--color-border-subtle)] bg-[var(--color-surface)] px-1.5 py-1 text-xs"
              />
              <span>× 30</span>
            </label>
          </div>

          <p className="text-xs text-[var(--color-ink-muted)]">
            Neither site offers a date filter, so the window is applied here
            after fetching. On JobStreet the job-type boxes are applied the
            same way — its own filter controls have no stable URL form.
            Salary is kept exactly as the site writes it (“5/hr”, “₱80,000 –
            ₱100,000 per month”) rather than guessed into a number.
          </p>
        </div>

        {report && (
          <div className="mt-3 rounded border border-[var(--color-border-subtle)] p-2.5 text-xs">
            <div className="font-medium">
              {report.new_jobs} new · {report.stored} kept · {report.cards_seen} seen
              across {report.pages_fetched} page
              {report.pages_fetched === 1 ? "" : "s"}
            </div>
            {report.selectors_may_be_stale && (
              <div className="mt-1.5 text-amber-700 dark:text-amber-400">
                The page loaded and had plenty on it, but nothing could be
                read as a job — this site has most likely changed its
                markup. Open that page in the browser window and use
                “Repair selectors” in the Sites panel.
              </div>
            )}
            {report.challenge && (
              <div className="mt-1.5 text-amber-700 dark:text-amber-400">
                The site answered with {report.challenge} instead of results,
                so the search stopped. Open it in the browser window, clear
                the check yourself, then run Find Jobs again.
              </div>
            )}
            <div className="mt-1 text-[var(--color-ink-muted)]">
              {report.filtered_out_by_date > 0 &&
                `${report.filtered_out_by_date} outside the date window. `}
              {report.dropped_unknown_date > 0 &&
                `${report.dropped_unknown_date} had no readable date and were dropped. `}
              {report.filtered_out_by_job_type > 0 &&
                `${report.filtered_out_by_job_type} were the wrong job type. `}
              {report.dropped_unknown_job_type > 0 &&
                `${report.dropped_unknown_job_type} had no stated job type and were dropped. `}
              {report.logged_in
                ? "Signed in — applying will work."
                : "Not signed in. Searching works, but applying needs a login."}
            </div>

            {report.applied_tagged === null ? (
              <div className="mt-1.5 text-[var(--color-ink-muted)]">
                This site does not mark already-applied jobs in its listings,
                so none are flagged here.
              </div>
            ) : report.applied_tagged > 0 ? (
              <div className="mt-1.5 text-[var(--color-ink-muted)]">
                The board flagged {report.applied_tagged} of these as already
                applied to.
              </div>
            ) : null}
          </div>
        )}
      </Card>

      <Card
        title="Match against your portfolio"
        subtitle={
          needsScoring === 0
            ? "Every stored job has been scored against your current portfolio."
            : [
                unscored > 0 && `${unscored} not scored yet`,
                stale > 0 && `${stale} scored before your portfolio changed`,
              ]
                .filter(Boolean)
                .join(" · ")
        }
        actions={
          <Button variant="primary" disabled={busy || needsScoring === 0} onClick={runRank}>
            {busy ? "Scoring…" : stale > 0 && unscored === 0 ? "Re-rank" : "Rank with AI"}
          </Button>
        }
      >
        <p className="text-xs text-[var(--color-ink-muted)]">
          Scores are kept, so a run only pays for jobs it has not seen. Change
          your portfolio and the affected scores are marked out of date rather
          than left looking current. Your portfolio and the rubric go in a
          cached prefix, so repeat runs cost much less than the first.
        </p>

        {rank && (
          <div className="mt-3 rounded border border-[var(--color-border-subtle)] p-2.5 text-xs">
            {rank.skipped_no_profile_text ? (
              <span className="text-amber-700 dark:text-amber-400">
                No readable portfolio text yet — add a link, paste text, or
                attach a .txt/.md file in the Portfolio panel first.
              </span>
            ) : (
              <>
                <div className="font-medium">
                  Scored {rank.scored} job{rank.scored === 1 ? "" : "s"} in{" "}
                  {rank.batches} request{rank.batches === 1 ? "" : "s"}
                  {rank.rescored_after_profile_change > 0 &&
                    ` · ${rank.rescored_after_profile_change} re-scored against your updated portfolio`}
                </div>
                <div className="mt-1 text-[var(--color-ink-muted)]">
                  {rank.input_tokens.toLocaleString()} in ·{" "}
                  {rank.output_tokens.toLocaleString()} out ·{" "}
                  {rank.cached_input_tokens.toLocaleString()} cached ·{" "}
                  {rank.cost_unknown
                    ? "cost unknown for this endpoint"
                    : `~$${(rank.cost_usd ?? 0).toFixed(4)}`}
                </div>
                {rank.split_retries > 0 && (
                  <div className="mt-1 text-amber-700 dark:text-amber-400">
                    {rank.split_retries} batch
                    {rank.split_retries === 1 ? "" : "es"} had to be re-sent in
                    smaller pieces because the answer did not fit in one reply.
                    Everything was still scored — it just took extra requests.
                  </div>
                )}
                {rank.extracted_sources > 0 && (
                  <div className="mt-1 text-[var(--color-ink-muted)]">
                    Read {rank.extracted_sources} portfolio source
                    {rank.extracted_sources === 1 ? "" : "s"} first.
                  </div>
                )}
                {rank.unsupported_sources.length > 0 && (
                  <div className="mt-1 text-amber-700 dark:text-amber-400">
                    Could not read: {rank.unsupported_sources.join(", ")} — PDF
                    and DOCX need a parser that is not wired up yet.
                  </div>
                )}
              </>
            )}
          </div>
        )}

        {spend && spend.calls > 0 && (
          <p className="mt-2 text-xs text-[var(--color-ink-muted)]">
            All time: {spend.calls} call{spend.calls === 1 ? "" : "s"} ·{" "}
            {(spend.input_tokens + spend.output_tokens).toLocaleString()} tokens
            {spend.cost_usd !== null && ` · ~$${spend.cost_usd.toFixed(4)}`}
            {spend.unpriced_calls > 0 &&
              ` (${spend.unpriced_calls} with unknown pricing, so this is a floor)`}
          </p>
        )}
      </Card>

      <Card
        title="Results"
        subtitle={`${jobs.length} job${jobs.length === 1 ? "" : "s"} stored for this site.`}
      >
        {jobs.length === 0 ? (
          <Empty>Nothing yet. Run a search above.</Empty>
        ) : (
          <ul className="divide-y divide-[var(--color-border-subtle)]">
            {jobs.map((j) => (
              <li key={j.id} className="py-2.5">
                <div className="flex items-start gap-3">
                  <div
                    className={`min-w-0 flex-1 ${
                      j.app_status ? "opacity-55" : ""
                    }`}
                  >
                    <div className="flex flex-wrap items-center gap-2">
                      {j.score !== null && (
                        <span
                          title={
                            j.stale
                              ? "Scored before your portfolio changed — re-rank to update"
                              : j.scored_by
                                ? `Scored by ${j.scored_by}`
                                : undefined
                          }
                          className={`shrink-0 rounded px-1.5 py-px text-[10px] font-semibold ${
                            j.stale
                              ? "bg-black/10 text-[var(--color-ink-muted)] line-through dark:bg-white/10"
                              : j.score >= 80
                              ? "bg-green-500/18 text-green-700 dark:text-green-400"
                              : j.score >= 60
                                ? "bg-[var(--color-accent)]/18 text-[var(--color-accent)]"
                                : "bg-black/10 text-[var(--color-ink-muted)] dark:bg-white/10"
                          }`}
                        >
                          {j.score}
                        </span>
                      )}
                      {j.app_status === "applied" && (
                        <span
                          title={
                            j.applied_at
                              ? `Applied ${relativeTime(j.applied_at)}, per the job board`
                              : "Found on the job board's applications page"
                          }
                          className="shrink-0 rounded bg-green-500/18 px-1.5 py-px text-[10px] font-semibold text-green-700 dark:text-green-400"
                        >
                          ✓ Applied
                        </span>
                      )}
                      <span className={`font-medium ${j.app_status ? "line-through" : ""}`}>
                        {j.title}
                      </span>
                      {j.job_type && (
                        <span className="shrink-0 rounded bg-black/10 px-1.5 py-px text-[10px] text-[var(--color-ink-muted)] dark:bg-white/10">
                          {j.job_type}
                        </span>
                      )}
                      <span className="shrink-0 text-[10px] text-[var(--color-ink-muted)]">
                        {relativeTime(j.posted_at)}
                      </span>
                      {j.salary_text && (
                        <span className="shrink-0 text-[10px] text-[var(--color-accent)]">
                          {j.salary_text}
                        </span>
                      )}
                    </div>
                    {j.snippet && (
                      <p className="selectable mt-1 line-clamp-2 text-xs text-[var(--color-ink-muted)]">
                        {j.snippet}
                      </p>
                    )}
                    {j.reasons && (
                      <p className="selectable mt-1 text-xs">
                        <span className="text-[var(--color-ink-muted)]">Fit: </span>
                        {j.reasons}
                      </p>
                    )}
                    {j.concerns && (
                      <p className="selectable mt-0.5 text-xs">
                        <span className="text-[var(--color-ink-muted)]">Gaps: </span>
                        {j.concerns}
                      </p>
                    )}
                    {openJob === j.id && detail[j.id] && (
                      <div className="mt-2 rounded border border-[var(--color-border-subtle)] p-2.5">
                        {!detail[j.id].supported ? (
                          <p className="text-xs text-amber-700 dark:text-amber-400">
                            Reading job pages is not wired up for this site
                            yet, so only the card's teaser is available.
                          </p>
                        ) : (
                          <>
                            <p className="selectable whitespace-pre-wrap text-xs">
                              {detail[j.id].detail?.description || "The posting has no body text."}
                            </p>
                            <p className="mt-1.5 text-[10px] text-[var(--color-ink-muted)]">
                              {detail[j.id].cached
                                ? "From the copy already stored."
                                : "Read from the job page just now."}{" "}
                              Ranking uses this instead of the teaser.
                            </p>
                          </>
                        )}
                      </div>
                    )}
                    {parseTags(j.tags_json).length > 0 && (
                      <div className="mt-1.5 flex flex-wrap gap-1">
                        {parseTags(j.tags_json).map((t) => (
                          <span
                            key={t}
                            className="rounded bg-[var(--color-accent)]/12 px-1.5 py-px text-[10px] text-[var(--color-accent)]"
                          >
                            {t}
                          </span>
                        ))}
                      </div>
                    )}
                  </div>
                  <Button
                    disabled={!browserRunning}
                    onClick={() => jobsOpen(j.url).catch((e) => onError(String(e)))}
                  >
                    Open
                  </Button>
                  <Button
                    disabled={loadingDetail !== null && loadingDetail !== j.id}
                    title="Read the full posting from the job's own page"
                    onClick={() => toggleDetail(j.id)}
                  >
                    {loadingDetail === j.id
                      ? "Reading…"
                      : openJob === j.id
                        ? "Hide"
                        : "Posting"}
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </Card>
    </>
  );
}
