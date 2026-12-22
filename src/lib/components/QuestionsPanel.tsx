import { useEffect, useState } from "react";
import {
  questionsDelete,
  questionsList,
  questionsUpsert,
  type TemplateQuestion,
} from "../api/store";
import { sitesList, type SiteInfo } from "../api/sites";
import { Button, Card, Empty, TextArea, TextInput } from "./ui";

type Props = { onError: (msg: string) => void };

export function QuestionsPanel({ onError }: Props) {
  const [items, setItems] = useState<TemplateQuestion[]>([]);
  const [question, setQuestion] = useState("");
  const [answer, setAnswer] = useState("");
  const [scope, setScope] = useState("");
  const [sites, setSites] = useState<SiteInfo[]>([]);
  const [busy, setBusy] = useState(false);

  const reload = () => questionsList().then(setItems);
  useEffect(() => {
    reload().catch((e) => onError(String(e)));
    sitesList()
      .then(setSites)
      .catch((e) => onError(String(e)));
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

  const save = () =>
    guard(async () => {
      await questionsUpsert({
        question_text: question.trim(),
        answer: answer.trim(),
        field_type: "text",
        site_scope: scope || null,
      });
      setQuestion("");
      setAnswer("");
    });

  return (
    <>
      <Card
        title="Template questions"
        subtitle="Saved answers to the questions these sites ask over and over. During an application, anything already here is filled in without asking you."
      >
        {items.length === 0 ? (
          <Empty>
            Nothing saved yet. Add the ones you always get asked, or let the
            application popups fill this list as you go.
          </Empty>
        ) : (
          <ul className="divide-y divide-[var(--color-border-subtle)]">
            {items.map((q) => (
              <li key={q.id} className="py-2.5">
                <div className="flex items-start gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <span className="truncate font-medium">{q.question_text}</span>
                      {q.site_scope && (
                        <span className="shrink-0 rounded bg-[var(--color-accent)]/15 px-1.5 py-px text-[10px] text-[var(--color-accent)]">
                          {q.site_scope}
                        </span>
                      )}
                      {q.use_count > 0 && (
                        <span className="shrink-0 text-[10px] text-[var(--color-ink-muted)]">
                          used {q.use_count}×
                        </span>
                      )}
                    </div>
                    <p className="selectable mt-1 whitespace-pre-wrap text-xs text-[var(--color-ink-muted)]">
                      {q.answer}
                    </p>
                  </div>
                  <Button
                    variant="secondary"
                    disabled={busy}
                    onClick={() => {
                      setQuestion(q.question_text);
                      setAnswer(q.answer);
                      setScope(q.site_scope ?? "");
                    }}
                  >
                    Edit
                  </Button>
                  <Button
                    variant="danger"
                    disabled={busy}
                    onClick={() => guard(() => questionsDelete(q.id))}
                  >
                    Delete
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </Card>

      <Card
        title="Add or update an answer"
        subtitle="Re-saving a question you already have overwrites it — wording and punctuation do not have to match exactly."
      >
        <div className="space-y-3">
          <TextInput
            placeholder="Question, e.g. What is your expected hourly rate?"
            value={question}
            disabled={busy}
            onChange={(e) => setQuestion(e.target.value)}
          />
          <TextArea
            rows={4}
            placeholder="Your answer"
            value={answer}
            disabled={busy}
            onChange={(e) => setAnswer(e.target.value)}
          />
          <div className="flex items-center gap-2">
            <select
              className="rounded border border-[var(--color-border-subtle)] bg-[var(--color-surface)] px-2.5 py-1.5 text-xs"
              value={scope}
              disabled={busy}
              onChange={(e) => setScope(e.target.value)}
            >
              <option value="">All sites</option>
              {sites.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.name} only
                </option>
              ))}
            </select>
            <span className="flex-1 text-xs text-[var(--color-ink-muted)]">
              A site-specific answer wins over the “All sites” one.
            </span>
            <Button
              variant="primary"
              disabled={busy || !question.trim() || !answer.trim()}
              onClick={save}
            >
              Save
            </Button>
          </div>
        </div>
      </Card>
    </>
  );
}
