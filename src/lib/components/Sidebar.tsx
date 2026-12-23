export type PanelId =
  | "jobs"
  | "portfolio"
  | "docs"
  | "questions"
  | "sites"
  | "history"
  | "settings";

type Item = { id: PanelId; label: string; icon: string; ready: boolean };

// `ready: false` marks panels whose backing store lands in Phase 1+. They are
// listed from the start so the shell shows its real shape.
const ITEMS: Item[] = [
  { id: "jobs", label: "Find Jobs", icon: "⌕", ready: true },
  { id: "portfolio", label: "Portfolio", icon: "◈", ready: true },
  { id: "docs", label: "Documents", icon: "▤", ready: true },
  { id: "questions", label: "Template Questions", icon: "?", ready: true },
  { id: "sites", label: "Sites", icon: "⬡", ready: true },
  { id: "history", label: "Activity", icon: "↻", ready: true },
  { id: "settings", label: "Settings", icon: "⚙", ready: true },
];

type Props = {
  collapsed: boolean;
  active: PanelId;
  onToggle: () => void;
  onSelect: (id: PanelId) => void;
};

export function Sidebar({ collapsed, active, onToggle, onSelect }: Props) {
  return (
    <nav
      aria-label="Sections"
      className={`flex h-full shrink-0 flex-col border-r border-[var(--color-border-subtle)] bg-[var(--color-surface-raised)] transition-[width] duration-150 ${
        collapsed ? "w-14" : "w-60"
      }`}
    >
      <div className="flex h-11 items-center gap-2 border-b border-[var(--color-border-subtle)] px-3">
        <button
          onClick={onToggle}
          aria-label={collapsed ? "Expand sidebar" : "Collapse sidebar"}
          aria-expanded={!collapsed}
          className="rounded px-1.5 py-0.5 text-[var(--color-ink-muted)] hover:bg-black/5 hover:text-[var(--color-ink)] dark:hover:bg-white/10"
        >
          {collapsed ? "»" : "«"}
        </button>
        {/* The same mark the window and the installer carry. */}
        <img src="/logo.png" alt="" width={18} height={18} className="shrink-0 rounded" />
        {!collapsed && (
          <span className="truncate text-xs font-semibold tracking-wide text-[var(--color-ink-muted)] uppercase">
            Job Browser
          </span>
        )}
      </div>

      <ul className="flex-1 overflow-y-auto py-2">
        {ITEMS.map((item) => {
          const isActive = item.id === active;
          return (
            <li key={item.id}>
              <button
                onClick={() => onSelect(item.id)}
                title={collapsed ? item.label : undefined}
                aria-current={isActive ? "page" : undefined}
                className={`flex w-full items-center gap-3 px-3 py-2 text-left hover:bg-black/5 dark:hover:bg-white/10 ${
                  isActive
                    ? "border-l-2 border-[var(--color-accent)] bg-black/5 font-medium dark:bg-white/10"
                    : "border-l-2 border-transparent"
                }`}
              >
                <span
                  aria-hidden
                  className="w-4 shrink-0 text-center text-[var(--color-ink-muted)]"
                >
                  {item.icon}
                </span>
                {!collapsed && (
                  <span className="flex-1 truncate">{item.label}</span>
                )}
                {!collapsed && !item.ready && (
                  <span className="shrink-0 rounded bg-black/10 px-1.5 py-px text-[10px] text-[var(--color-ink-muted)] dark:bg-white/10">
                    soon
                  </span>
                )}
              </button>
            </li>
          );
        })}
      </ul>
    </nav>
  );
}
