import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  documentsAdd,
  documentsDelete,
  documentsList,
  documentsSetDefaultResume,
  type AppDocument,
} from "../api/store";
import { Button, Card, Empty } from "./ui";

type Props = { onError: (msg: string) => void };

function size(bytes: number | null): string {
  if (bytes === null) return "missing";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export function DocumentsPanel({ onError }: Props) {
  const [docs, setDocs] = useState<AppDocument[]>([]);
  const [busy, setBusy] = useState(false);

  const reload = () => documentsList().then(setDocs);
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
    <Card
      title="Documents"
      subtitle="Résumés and attachments. Files stay where they are — only the path is stored."
      actions={
        <Button
          variant="primary"
          disabled={busy}
          onClick={() =>
            guard(async () => {
              const picked = await open({
                multiple: false,
                directory: false,
                title: "Add a document",
                filters: [{ name: "Documents", extensions: ["pdf", "md", "txt", "docx"] }],
              });
              if (typeof picked === "string") {
                await documentsAdd(picked.split(/[\\/]/).pop() ?? picked, picked);
              }
            })
          }
        >
          Add document…
        </Button>
      }
    >
      {docs.length === 0 ? (
        <Empty>No documents yet.</Empty>
      ) : (
        <ul className="divide-y divide-[var(--color-border-subtle)]">
          {docs.map((d) => (
            <li key={d.id} className="flex items-center gap-3 py-2">
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className="truncate">{d.label}</span>
                  {d.is_default_resume === 1 && (
                    <span className="shrink-0 rounded bg-[var(--color-accent)]/15 px-1.5 py-px text-[10px] text-[var(--color-accent)]">
                      default résumé
                    </span>
                  )}
                </div>
                <div className="selectable truncate font-mono text-[11px] text-[var(--color-ink-muted)]">
                  {d.path} · {size(d.size_bytes)}
                </div>
              </div>
              {d.is_default_resume !== 1 && (
                <Button
                  disabled={busy}
                  onClick={() => guard(() => documentsSetDefaultResume(d.id))}
                >
                  Make default
                </Button>
              )}
              <Button
                variant="danger"
                disabled={busy}
                onClick={() => guard(() => documentsDelete(d.id))}
              >
                Remove
              </Button>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}
