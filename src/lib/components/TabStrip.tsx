import type { TabInfo } from "../api/browser";

type Props = {
  tabs: TabInfo[];
  activeId: string | null;
  disabled: boolean;
  onSelect: (id: string) => void;
  onRefresh: () => void;
};

export function TabStrip({ tabs, activeId, disabled, onSelect, onRefresh }: Props) {
  return (
    <div
      role="tablist"
      aria-label="Browser tabs"
      className="flex h-11 items-center gap-1 overflow-x-auto border-b border-[var(--color-border-subtle)] bg-[var(--color-surface-raised)] px-2"
    >
      {tabs.length === 0 && (
        <span className="px-2 text-xs text-[var(--color-ink-muted)]">
          {disabled ? "Browser not running" : "No tabs open"}
        </span>
      )}

      {tabs.map((tab) => {
        const isActive = tab.id === activeId;
        return (
          <button
            key={tab.id}
            role="tab"
            aria-selected={isActive}
            onClick={() => onSelect(tab.id)}
            title={tab.url}
            className={`max-w-56 shrink-0 truncate rounded-t px-3 py-1.5 text-xs ${
              isActive
                ? "border-b-2 border-[var(--color-accent)] bg-[var(--color-surface)] font-medium"
                : "border-b-2 border-transparent text-[var(--color-ink-muted)] hover:bg-black/5 dark:hover:bg-white/10"
            }`}
          >
            {tab.title || tab.url || "Untitled"}
          </button>
        );
      })}

      <button
        onClick={onRefresh}
        disabled={disabled}
        title="Re-read tabs from the browser"
        aria-label="Refresh tabs"
        className="ml-auto shrink-0 rounded px-2 py-1 text-xs text-[var(--color-ink-muted)] hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
      >
        ↻
      </button>
    </div>
  );
}
