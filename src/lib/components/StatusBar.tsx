type Props = { error: string | null; hint: string; onDismiss: () => void };

export function StatusBar({ error, hint, onDismiss }: Props) {
  return (
    <footer
      className={`flex h-8 shrink-0 items-center gap-2 border-t border-[var(--color-border-subtle)] px-3 text-xs ${
        error ? "bg-red-500/10 text-red-700 dark:text-red-300" : "text-[var(--color-ink-muted)]"
      }`}
    >
      {error ? (
        <>
          <span className="selectable min-w-0 flex-1 truncate" title={error} role="alert">
            {error}
          </span>
          <button
            onClick={onDismiss}
            aria-label="Dismiss error"
            className="shrink-0 rounded px-1.5 hover:bg-black/10 dark:hover:bg-white/10"
          >
            ✕
          </button>
        </>
      ) : (
        <span className="truncate">{hint}</span>
      )}
    </footer>
  );
}
