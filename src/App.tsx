import { useCallback, useEffect, useState } from "react";
import {
  browserLaunch,
  browserShutdown,
  browserStatus,
  errorMessage,
  tabActivate,
  tabOpen,
  tabsList,
  type BrowserStatus,
  type TabInfo,
} from "./lib/api/browser";
import { BrowserPanel } from "./lib/components/BrowserPanel";
import { DocumentsPanel } from "./lib/components/DocumentsPanel";
import { JobsPanel } from "./lib/components/JobsPanel";
import { PortfolioPanel } from "./lib/components/PortfolioPanel";
import { HistoryPanel } from "./lib/components/HistoryPanel";
import { QuestionsPanel } from "./lib/components/QuestionsPanel";
import { SettingsPanel } from "./lib/components/SettingsPanel";
import { Sidebar, type PanelId } from "./lib/components/Sidebar";
import { SitesPanel } from "./lib/components/SitesPanel";
import { StatusBar } from "./lib/components/StatusBar";
import { TabStrip } from "./lib/components/TabStrip";

export default function App() {
  const [collapsed, setCollapsed] = useState(false);
  const [panel, setPanel] = useState<PanelId>("jobs");
  const [status, setStatus] = useState<BrowserStatus | null>(null);
  const [tabs, setTabs] = useState<TabInfo[]>([]);
  const [activeTab, setActiveTab] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const running = status?.running ?? false;

  const run = useCallback(async <T,>(fn: () => Promise<T>): Promise<T | null> => {
    setBusy(true);
    setError(null);
    try {
      return await fn();
    } catch (err) {
      setError(errorMessage(err));
      return null;
    } finally {
      setBusy(false);
    }
  }, []);

  const refreshTabs = useCallback(async () => {
    const next = await run(tabsList);
    if (next) setTabs(next);
  }, [run]);

  // The browser can outlive a frontend reload during `tauri dev`, so ask Rust
  // what is actually attached rather than assuming a cold start.
  useEffect(() => {
    browserStatus()
      .then(setStatus)
      .catch((err) => setError(errorMessage(err)));
  }, []);

  useEffect(() => {
    if (running) void refreshTabs();
    else setTabs([]);
  }, [running, refreshTabs]);

  const handleLaunch = () =>
    run(browserLaunch).then((next) => next && setStatus(next));

  const handleShutdown = () =>
    run(browserShutdown).then(() => {
      setStatus({
        running: false,
        binary_path: null,
        product: null,
        protocol_version: null,
        user_agent: null,
        ws_url: null,
      });
    });

  const handleOpen = (url: string) =>
    run(async () => {
      const tab = await tabOpen(url);
      setActiveTab(tab.id);
      setTabs(await tabsList());
    });

  const handleSelectTab = (id: string) =>
    run(async () => {
      await tabActivate(id);
      setActiveTab(id);
    });

  return (
    <div className="flex h-full">
      <Sidebar
        collapsed={collapsed}
        active={panel}
        onToggle={() => setCollapsed((c) => !c)}
        onSelect={setPanel}
      />

      <div className="flex min-w-0 flex-1 flex-col">
        <TabStrip
          tabs={tabs}
          activeId={activeTab}
          disabled={!running}
          onSelect={handleSelectTab}
          onRefresh={refreshTabs}
        />

        <main className="flex-1 space-y-4 overflow-y-auto p-4">
          {panel === "sites" && (
            <>
              <BrowserPanel
                status={status}
                busy={busy}
                onLaunch={handleLaunch}
                onShutdown={handleShutdown}
              />
              <SitesPanel
                disabled={!running}
                onOpen={handleOpen}
                onError={setError}
                onStatusChange={setStatus}
              />
            </>
          )}

          {panel === "jobs" && (
            <JobsPanel browserRunning={running} onError={setError} />
          )}
          {panel === "portfolio" && <PortfolioPanel onError={setError} />}
          {panel === "docs" && <DocumentsPanel onError={setError} />}
          {panel === "questions" && <QuestionsPanel onError={setError} />}
          {panel === "settings" && <SettingsPanel onError={setError} />}

          {panel === "history" && <HistoryPanel onError={setError} />}
        </main>

        <StatusBar
          error={error}
          hint={
            running
              ? `${tabs.length} tab${tabs.length === 1 ? "" : "s"} · ${status?.product ?? ""}`
              : "Launch the browser to begin"
          }
          onDismiss={() => setError(null)}
        />
      </div>
    </div>
  );
}
