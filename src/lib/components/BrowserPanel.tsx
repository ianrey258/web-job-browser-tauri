import type { BrowserStatus } from "../api/browser";

type Props = {
  status: BrowserStatus | null;
  busy: boolean;
  onLaunch: () => void;
  onShutdown: () => void;
};

function Row({ label, value }: { label: string; value: string | null }) {
  if (!value) return null;
  return (
    <div className="flex gap-3 py-1">
      <dt className="w-32 shrink-0 text-xs text-[var(--color-ink-muted)]">{label}</dt>
      <dd className="selectable min-w-0 flex-1 truncate font-mono text-xs" title={value}>
        {value}
      </dd>
    </div>
  );
}

export function BrowserPanel({ status, busy, onLaunch, onShutdown }: Props) {
  const running = status?.running ?? false;

  return (
    <section className="rounded-lg border border-[var(--color-border-subtle)] bg-[var(--color-surface-raised)] p-4">
      <header className="mb-3 flex items-center gap-3">
        <span
          aria-hidden
          className={`h-2 w-2 rounded-full ${running ? "bg-green-500" : "bg-neutral-400"}`}
        />
        <h2 className="flex-1 font-medium">
          Browser {running ? "attached" : "not running"}
        </h2>
        {running ? (
          <button
            onClick={onShutdown}
            disabled={busy}
            className="rounded border border-[var(--color-border-subtle)] px-3 py-1 text-xs hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
          >
            Stop browser
          </button>
        ) : (
          <button
            onClick={onLaunch}
            disabled={busy}
            className="rounded bg-[var(--color-accent)] px-3 py-1 text-xs font-medium text-white disabled:opacity-40"
          >
            {busy ? "Starting…" : "Launch browser"}
          </button>
        )}
      </header>

      {running ? (
        <dl className="divide-y divide-[var(--color-border-subtle)]">
          <Row label="Product" value={status?.product ?? null} />
          <Row label="CDP version" value={status?.protocol_version ?? null} />
          <Row label="User agent" value={status?.user_agent ?? null} />
          <Row label="Binary" value={status?.binary_path ?? null} />
          <Row label="WebSocket" value={status?.ws_url ?? null} />
        </dl>
      ) : (
        <p className="text-xs leading-relaxed text-[var(--color-ink-muted)]">
          The app drives a separate Chromium window over the DevTools Protocol.
          Launching opens that window with its own profile directory, so your
          personal Chrome profile is untouched and job-site logins persist
          between runs.
        </p>
      )}
    </section>
  );
}
