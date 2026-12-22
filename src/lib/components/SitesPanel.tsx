import { useEffect, useState } from "react";
import {
  browserBeginSignIn,
  browserFinishSignIn,
  browserSignInPending,
  type BrowserStatus,
} from "../api/browser";
import { sitesCapture, sitesCaptureCurrent } from "../api/jobs";
import { RepairPanel } from "./RepairPanel";
import { sitesList, type SiteInfo } from "../api/sites";
import { Button, Card, Empty } from "./ui";

type Props = {
  disabled: boolean;
  onOpen: (url: string) => void;
  onError: (msg: string) => void;
  onStatusChange: (s: BrowserStatus) => void;
};

export function SitesPanel({ disabled, onOpen, onError, onStatusChange }: Props) {
  const [sites, setSites] = useState<SiteInfo[]>([]);
  const [pending, setPending] = useState(false);
  const [busy, setBusy] = useState(false);
  const [captured, setCaptured] = useState<string | null>(null);
  const [captureUrl, setCaptureUrl] = useState("");

  useEffect(() => {
    sitesList()
      .then(setSites)
      .catch((e) => onError(String(e)));
    browserSignInPending()
      .then(setPending)
      .catch(() => {});
  }, []);

  const signIn = async (site: SiteInfo) => {
    setBusy(true);
    try {
      await browserBeginSignIn(site.login_url);
      setPending(true);
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const reconnect = async () => {
    setBusy(true);
    try {
      onStatusChange(await browserFinishSignIn());
      setPending(false);
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const capture = async (site: SiteInfo, navigate: boolean) => {
    setBusy(true);
    setCaptured(null);
    try {
      setCaptured(
        navigate
          ? await sitesCapture(site.id, captureUrl || undefined)
          : await sitesCaptureCurrent(site.id),
      );
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  };

  if (pending) {
    return (
      <Card title="Finish signing in" subtitle="A separate browser window is open.">
        <div className="space-y-3 text-xs">
          <p className="leading-relaxed">
            That window has no automation attached, which is the only way
            Google will let you sign in — a browser with a debugging port
            reports <code>navigator.webdriver</code>, and Google blocks it to
            stop credential phishing.
          </p>
          <ol className="ml-4 list-decimal space-y-1 text-[var(--color-ink-muted)]">
            <li>Sign in there, all the way to your job-site dashboard.</li>
            <li>Close that window.</li>
            <li>Click below — your session carries over.</li>
          </ol>
          <Button variant="primary" disabled={busy} onClick={reconnect}>
            {busy ? "Reconnecting…" : "Done — reconnect"}
          </Button>
        </div>
      </Card>
    );
  }

  return (
    <>
    <Card
      title="Job sites"
      subtitle="Sign in yourself — the app never sees or stores your password."
    >
      {sites.length === 0 ? (
        <Empty>Loading sites…</Empty>
      ) : (
        <ul className="divide-y divide-[var(--color-border-subtle)]">
          {sites.map((site) => (
            <li key={site.id} className="flex items-center gap-3 py-2">
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className="truncate">{site.name}</span>
                  {!site.has_adapter && (
                    <span className="shrink-0 rounded bg-black/10 px-1.5 py-px text-[10px] text-[var(--color-ink-muted)] dark:bg-white/10">
                      no adapter yet
                    </span>
                  )}
                </div>
                <div className="selectable truncate font-mono text-[11px] text-[var(--color-ink-muted)]">
                  {site.home_url}
                </div>
              </div>
              <Button disabled={busy} onClick={() => signIn(site)}>
                Sign in…
              </Button>
              <Button disabled={disabled} onClick={() => onOpen(site.home_url)}>
                Open
              </Button>
              <Button
                disabled={disabled || busy}
                title="Navigate to the URL below and save the page's HTML"
                onClick={() => capture(site, true)}
              >
                Capture
              </Button>
              <Button
                disabled={disabled || busy}
                title="Save the page the browser is already showing, without navigating"
                onClick={() => capture(site, false)}
              >
                Capture current
              </Button>
            </li>
          ))}
        </ul>
      )}
      <p className="mt-3 text-xs text-[var(--color-ink-muted)]">
        “Sign in…” opens a plain window with no automation attached, because
        Google rejects sign-in from a browser that exposes a debugging port.
        Signing in with an email and password instead of “Continue with
        Google” avoids the handoff entirely.
      </p>

      <div className="mt-4 border-t border-[var(--color-border-subtle)] pt-3">
        <h3 className="text-xs font-medium">Capture a page for adapter work</h3>
        <p className="mt-1 text-xs text-[var(--color-ink-muted)]">
          A site with “no adapter yet” has no selectors written for it.
          JobStreet and Indeed block plain fetches and render results in the
          browser, so the only way to see their real markup is to capture it
          from your signed-in session.
        </p>
        <ul className="mt-2 ml-4 list-disc space-y-1 text-xs text-[var(--color-ink-muted)]">
          <li>
            <strong>Capture</strong> — paste a search-results URL below, and
            the app navigates there first.
          </li>
          <li>
            <strong>Capture current</strong> — browse to the results yourself
            in the browser window, then press this. The app never navigates,
            so there is nothing for a strict site to react to. Use this one
            for Indeed. It refuses if the tab in front belongs to a
            different site than the row you pressed.
          </li>
        </ul>
        <div className="mt-2">
          <input
            className="selectable w-full rounded border border-[var(--color-border-subtle)] bg-[var(--color-surface)] px-2.5 py-1.5 font-mono text-[11px] outline-none focus:border-[var(--color-accent)]"
            placeholder="https://ph.jobstreet.com/developer-jobs   (empty = the site's home page)"
            value={captureUrl}
            disabled={busy}
            onChange={(e) => setCaptureUrl(e.target.value)}
          />
        </div>
        {captured && (
          <p className="selectable mt-2 break-all font-mono text-[11px] text-[var(--color-accent)]">
            Saved: {captured}
          </p>
        )}
      </div>
      </Card>

      {sites
        .filter((s) => s.has_adapter)
        .map((s) => (
          <RepairPanel key={s.id} siteId={s.id} siteName={s.name} onError={onError} />
        ))}
    </>
  );
}
