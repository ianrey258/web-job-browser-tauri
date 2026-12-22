import { useEffect, useState } from "react";
import {
  selectorsApply,
  selectorsDiagnose,
  selectorsList,
  selectorsRevert,
  type Proposal,
  type RepairReport,
  type SelectorOverride,
} from "../api/selectors";
import { Button, Card } from "./ui";

type Props = { siteId: string; siteName: string; onError: (m: string) => void };

/** Propose, verify and store replacements for selectors a site outgrew. */
export function RepairPanel({ siteId, siteName, onError }: Props) {
  const [report, setReport] = useState<RepairReport | null>(null);
  const [stored, setStored] = useState<SelectorOverride[]>([]);
  const [busy, setBusy] = useState(false);
  const [applied, setApplied] = useState<Set<string>>(new Set());

  const loadStored = () =>
    selectorsList(siteId)
      .then(setStored)
      .catch((e) => onError(String(e)));

  useEffect(() => {
    setReport(null);
    setApplied(new Set());
    loadStored();
  }, [siteId]);

  const diagnose = async () => {
    setBusy(true);
    setReport(null);
    try {
      setReport(await selectorsDiagnose(siteId));
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const apply = async (p: Proposal) => {
    if (!p.proposed) return;
    try {
      await selectorsApply(siteId, p.field, p.proposed, p.current, p.proposed_matches);
      setApplied((s) => new Set(s).add(p.field));
      await loadStored();
    } catch (e) {
      onError(String(e));
    }
  };

  const revert = async (field: string) => {
    try {
      await selectorsRevert(siteId, field);
      setApplied((s) => {
        const next = new Set(s);
        next.delete(field);
        return next;
      });
      await loadStored();
    } catch (e) {
      onError(String(e));
    }
  };

  return (
    <Card
      title="Repair selectors"
      subtitle={
        stored.length > 0
          ? `${siteName} is running on ${stored.length} repaired selector${
              stored.length === 1 ? "" : "s"
            }.`
          : `${siteName} is running on the selectors the app ships with.`
      }
      actions={
        <Button variant="primary" disabled={busy} onClick={diagnose}>
          {busy ? "Checking…" : "Check this page"}
        </Button>
      }
    >
      <p className="text-xs text-[var(--color-ink-muted)]">
        When a search stops finding jobs on a page that clearly has them, the
        site has changed its markup. Open that page in the browser window,
        then press Check: the model proposes replacements and each one is run
        against the page before you see it. The match count is measured here,
        not claimed by the model.
      </p>

      {stored.length > 0 && (
        <ul className="mt-3 divide-y divide-[var(--color-border-subtle)] rounded border border-[var(--color-border-subtle)]">
          {stored.map((o) => (
            <li key={o.id} className="flex items-center gap-2 p-2 text-xs">
              <span className="w-28 shrink-0 font-medium">{o.field}</span>
              <code className="selectable min-w-0 flex-1 truncate font-mono text-[11px]">
                {o.selector}
              </code>
              <span className="shrink-0 text-[10px] text-[var(--color-ink-muted)]">
                matched {o.verified_matches}
              </span>
              <Button onClick={() => revert(o.field)}>Revert</Button>
            </li>
          ))}
        </ul>
      )}

      {report && !report.supported && (
        <p className="mt-3 text-xs text-[var(--color-ink-muted)]">
          {siteName} has no CSS selectors to repair — it reads the data the
          page already carries, so a styling change cannot break it.
        </p>
      )}

      {report?.supported && (
        <>
          <p className="mt-3 text-xs text-[var(--color-ink-muted)]">
            {report.input_tokens.toLocaleString()} in ·{" "}
            {report.output_tokens.toLocaleString()} out ·{" "}
            {report.cost_unknown
              ? "cost unknown for this endpoint"
              : `~$${(report.cost_usd ?? 0).toFixed(4)}`}
          </p>
          <ul className="mt-2 space-y-2">
            {report.proposals.map((p) => {
              const better = p.proposed_matches > p.current_matches;
              const done = applied.has(p.field);
              return (
                <li
                  key={p.field}
                  className="rounded border border-[var(--color-border-subtle)] p-2.5 text-xs"
                >
                  <div className="flex items-baseline gap-2">
                    <span className="font-medium">{p.field}</span>
                    <span className="text-[10px] text-[var(--color-ink-muted)]">{p.hint}</span>
                  </div>
                  <div className="selectable mt-1 font-mono text-[11px]">
                    <div className={p.current_matches === 0 ? "text-amber-700 dark:text-amber-400" : ""}>
                      now: {p.current || "(none)"} — matches {p.current_matches}
                    </div>
                    {p.proposed ? (
                      <div className={better ? "text-green-700 dark:text-green-400" : ""}>
                        new: {p.proposed} — matches {p.proposed_matches}
                        {p.rejected && ` · ${p.rejected}`}
                      </div>
                    ) : (
                      <div className="text-[var(--color-ink-muted)]">
                        no replacement proposed
                      </div>
                    )}
                  </div>
                  {p.proposed && !p.rejected && (
                    <div className="mt-1.5 flex items-center gap-2">
                      <Button disabled={done || p.proposed_matches === 0} onClick={() => apply(p)}>
                        {done ? "Applied" : "Use this"}
                      </Button>
                      {p.proposed_matches === 0 && (
                        <span className="text-[10px] text-[var(--color-ink-muted)]">
                          Matches nothing on this page, so it is no better than
                          what is there.
                        </span>
                      )}
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
        </>
      )}
    </Card>
  );
}
