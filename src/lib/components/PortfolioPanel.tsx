import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  profileActive,
  profileAddSource,
  profileCreate,
  profileDeleteSource,
  profileList,
  profileSetActive,
  profileSources,
  type Profile,
  type ProfileSource,
} from "../api/store";
import { Button, Card, Empty, TextArea, TextInput } from "./ui";

type Props = { onError: (msg: string) => void };

const KIND_LABEL: Record<ProfileSource["kind"], string> = {
  url: "Link",
  text: "Pasted",
  file: "File",
};

export function PortfolioPanel({ onError }: Props) {
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [active, setActive] = useState<Profile | null>(null);
  const [sources, setSources] = useState<ProfileSource[]>([]);
  const [newName, setNewName] = useState("");
  const [url, setUrl] = useState("");
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);

  const reload = async () => {
    const [list, act] = await Promise.all([profileList(), profileActive()]);
    setProfiles(list);
    setActive(act);
    setSources(act ? await profileSources() : []);
  };

  useEffect(() => {
    reload().catch((e) => onError(String(e)));
  }, []);

  const guard = async (fn: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await fn();
      await reload();
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Card
        title="Profile"
        subtitle="A named set of portfolio inputs. One is active; it is what the AI matches jobs against."
      >
        {profiles.length > 0 && (
          <select
            className="mb-3 w-full rounded border border-[var(--color-border-subtle)] bg-[var(--color-surface)] px-2.5 py-1.5 text-xs"
            value={active?.id ?? ""}
            disabled={busy}
            onChange={(e) => guard(() => profileSetActive(Number(e.target.value)))}
          >
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        )}

        <div className="flex gap-2">
          <TextInput
            placeholder="New profile name, e.g. Full-stack dev"
            value={newName}
            disabled={busy}
            onChange={(e) => setNewName(e.target.value)}
          />
          <Button
            variant="primary"
            disabled={busy || !newName.trim()}
            onClick={() =>
              guard(async () => {
                await profileCreate(newName);
                setNewName("");
              })
            }
          >
            Create
          </Button>
        </div>
      </Card>

      {!active ? (
        <Card title="Portfolio sources" subtitle="Create a profile first.">
          <Empty>No active profile.</Empty>
        </Card>
      ) : (
        <>
          <Card
            title="Portfolio sources"
            subtitle={`${sources.length} source${sources.length === 1 ? "" : "s"} feeding “${active.name}”.`}
          >
            {sources.length === 0 ? (
              <Empty>Nothing yet. Add a link, paste some text, or attach a file below.</Empty>
            ) : (
              <ul className="divide-y divide-[var(--color-border-subtle)]">
                {sources.map((s) => (
                  <li key={s.id} className="flex items-center gap-3 py-2">
                    <span className="w-14 shrink-0 rounded bg-black/10 px-1.5 py-px text-center text-[10px] text-[var(--color-ink-muted)] dark:bg-white/10">
                      {KIND_LABEL[s.kind]}
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="truncate">{s.label}</div>
                      <div className="selectable truncate font-mono text-[11px] text-[var(--color-ink-muted)]">
                        {s.location ??
                          `${(s.extracted_text ?? "").slice(0, 80)}${(s.extracted_text ?? "").length > 80 ? "…" : ""}`}
                      </div>
                    </div>
                    {!s.extracted_at && (
                      <span
                        title="Text has not been pulled from this source yet"
                        className="shrink-0 rounded bg-amber-500/15 px-1.5 py-px text-[10px] text-amber-700 dark:text-amber-400"
                      >
                        not read
                      </span>
                    )}
                    <Button
                      variant="danger"
                      disabled={busy}
                      onClick={() => guard(() => profileDeleteSource(s.id))}
                    >
                      Remove
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </Card>

          <Card title="Add a source">
            <div className="space-y-4">
              <div>
                <label className="mb-1 block text-xs text-[var(--color-ink-muted)]">
                  Portfolio or profile link
                </label>
                <div className="flex gap-2">
                  <TextInput
                    placeholder="https://your-portfolio.com"
                    value={url}
                    disabled={busy}
                    onChange={(e) => setUrl(e.target.value)}
                  />
                  <Button
                    disabled={busy || !url.trim()}
                    onClick={() =>
                      guard(async () => {
                        await profileAddSource({
                          kind: "url",
                          label: url.trim(),
                          location: url.trim(),
                          extracted_text: null,
                        });
                        setUrl("");
                      })
                    }
                  >
                    Add link
                  </Button>
                </div>
              </div>

              <div>
                <label className="mb-1 block text-xs text-[var(--color-ink-muted)]">
                  Paste your bio, experience, or anything else worth matching on
                </label>
                <TextArea
                  rows={5}
                  placeholder="I'm a full-stack developer with 6 years…"
                  value={text}
                  disabled={busy}
                  onChange={(e) => setText(e.target.value)}
                />
                <div className="mt-2 flex justify-end gap-2">
                  <Button
                    disabled={busy}
                    onClick={() =>
                      guard(async () => {
                        const picked = await open({
                          multiple: false,
                          directory: false,
                          title: "Attach a portfolio file",
                          filters: [
                            { name: "Documents", extensions: ["pdf", "md", "txt", "docx"] },
                          ],
                        });
                        if (typeof picked === "string") {
                          await profileAddSource({
                            kind: "file",
                            label: picked.split(/[\\/]/).pop() ?? picked,
                            location: picked,
                            extracted_text: null,
                          });
                        }
                      })
                    }
                  >
                    Attach file…
                  </Button>
                  <Button
                    variant="primary"
                    disabled={busy || !text.trim()}
                    onClick={() =>
                      guard(async () => {
                        await profileAddSource({
                          kind: "text",
                          label: `Pasted ${new Date().toLocaleDateString()}`,
                          location: null,
                          extracted_text: text.trim(),
                        });
                        setText("");
                      })
                    }
                  >
                    Add text
                  </Button>
                </div>
              </div>
            </div>
          </Card>
        </>
      )}
    </>
  );
}
