import { useEffect, useState } from "react";
import { activityClear, activityRecent, type Activity } from "../api/activity";
import { relativeTime } from "../api/jobs";
import { Button, Card, Empty } from "./ui";

const KIND_LABEL: Record<string, string> = {
  search: "Search",
  rank: "Ranking",
  posting: "Posting",
  capture: "Capture",
};

type Props = { onError: (message: string) => void };

/** Everything the app has done, newest first — including what failed. */
export function HistoryPanel({ onError }: Props) {
  const [rows, setRows] = useState<Activity[]>([]);
  const [open, setOpen] = useState<number | null>(null);
  const [confirming, setConfirming] = useState(false);

  const load = () =>
    activityRecent()
      .then(setRows)
      .catch((e) => onError(String(e)));

  useEffect(() => {
    load();
  }, []);

  const clear = async () => {
    try {
      await activityClear();
      setConfirming(false);
      await load();
    } catch (e) {
      onError(String(e));
    }
  };

  const failures = rows.filter((r) => !r.ok).length;

  return (
    <Card
      title="Activity"
      subtitle={
        rows.length === 0
          ? "Nothing recorded yet."
          : `${rows.length} entr${rows.length === 1 ? "y" : "ies"}` +
            (failures > 0 ? ` · ${failures} did not succeed` : "")
      }
      actions={
        rows.length > 0 &&
        (confirming ? (
          <div className="flex items-center gap-2">
            <span className="text-xs text-[var(--color-ink-muted)]">
              Erase all {rows.length}?
            </span>
            <Button onClick={clear}>Erase</Button>
            <Button onClick={() => setConfirming(false)}>Keep</Button>
          </div>
        ) : (
          <Button onClick={() => setConfirming(true)}>Clear log</Button>
        ))
      }
    >
      {rows.length === 0 ? (
        <Empty>
          Searches, rankings and postings read are recorded here as they
          happen, along with the runs that failed.
        </Empty>
      ) : (
        <ul className="divide-y divide-[var(--color-border-subtle)]">
          {rows.map((r) => (
            <li key={r.id} className="py-2">
              <div className="flex items-baseline gap-2">
                <span
                  className={`shrink-0 rounded px-1.5 py-px text-[10px] font-semibold ${
                    r.ok
                      ? "bg-black/10 text-[var(--color-ink-muted)] dark:bg-white/10"
                      : "bg-amber-500/18 text-amber-700 dark:text-amber-400"
                  }`}
                >
                  {KIND_LABEL[r.kind] ?? r.kind}
                </span>
                <span className="selectable min-w-0 flex-1 text-xs">{r.summary}</span>
                <span
                  title={r.at}
                  className="shrink-0 text-[10px] text-[var(--color-ink-muted)]"
                >
                  {relativeTime(r.at)}
                </span>
                {r.detail_json && (
                  <button
                    className="shrink-0 text-[10px] text-[var(--color-accent)] hover:underline"
                    onClick={() => setOpen(open === r.id ? null : r.id)}
                  >
                    {open === r.id ? "less" : "details"}
                  </button>
                )}
              </div>
              {open === r.id && r.detail_json && (
                <pre className="selectable mt-1.5 overflow-x-auto rounded bg-black/5 p-2 text-[10px] dark:bg-white/5">
                  {JSON.stringify(JSON.parse(r.detail_json), null, 2)}
                </pre>
              )}
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}
