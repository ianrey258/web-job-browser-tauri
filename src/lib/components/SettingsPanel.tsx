import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  settingsClearApiKey,
  settingsGet,
  settingsSetApiKey,
  settingsSetBrowserPath,
  settingsSetModel,
  settingsSetClaudeCodePath,
  settingsSetOpenaiBaseUrl,
  settingsSetProvider,
  settingsTestConnection,
  type ConnectionCheck,
  type Provider,
  type SettingsView,
} from "../api/store";
import { Button, Card, TextInput } from "./ui";

type Props = { onError: (msg: string) => void };

const PROVIDERS: { id: Provider; label: string }[] = [
  { id: "anthropic", label: "Claude" },
  { id: "openai", label: "OpenAI-compatible" },
  { id: "claude_code", label: "Claude Code (local)" },
];

export function SettingsPanel({ onError }: Props) {
  const [view, setView] = useState<SettingsView | null>(null);
  const [keyDraft, setKeyDraft] = useState("");
  const [baseUrlDraft, setBaseUrlDraft] = useState("");
  const [cliPathDraft, setCliPathDraft] = useState("");
  const [modelDraft, setModelDraft] = useState("");
  const [check, setCheck] = useState<ConnectionCheck | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = async () => {
    const v = await settingsGet();
    setView(v);
    setBaseUrlDraft(v.openai_base_url);
    setModelDraft(
      v.provider === "openai"
        ? v.openai_model
        : v.provider === "claude_code"
          ? v.claude_code_model
          : v.model,
    );
    setCliPathDraft(v.claude_code_path);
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

  if (!view) return null;

  const isOpenAi = view.provider === "openai";
  // Claude Code signs in on its own, so there is no key for us to hold.
  const isClaudeCode = view.provider === "claude_code";
  const keySet = isOpenAi ? view.openai_key_set : view.anthropic_key_set;
  // A check run against the other provider says nothing about this one.
  const relevantCheck = check?.provider === view.provider ? check : null;

  return (
    <>
      <Card
        title="AI provider"
        subtitle="Which service drafts cover letters, answers form fields, and ranks jobs."
      >
        <div className="flex gap-2">
          {PROVIDERS.map((p) => (
            <Button
              key={p.id}
              variant={view.provider === p.id ? "primary" : "secondary"}
              disabled={busy}
              onClick={() =>
                guard(async () => {
                  await settingsSetProvider(p.id);
                  setCheck(null);
                  setKeyDraft("");
                })
              }
            >
              {p.label}
            </Button>
          ))}
        </div>
        <p className="mt-2 text-xs text-[var(--color-ink-muted)]">
          Each provider keeps its own key and model, so switching back and
          forth does not lose either one.
        </p>
      </Card>

      {isClaudeCode && (
        <Card
          title="Claude Code"
          subtitle={
            view.claude_code_found
              ? "Found on this machine. The app runs it and reads the answer."
              : "Not found. Install Claude Code and sign in, or give the path below."
          }
        >
          <p className="text-xs text-[var(--color-ink-muted)]">
            There is no API key here. Claude Code is already signed in as you,
            so this app never holds a credential of any kind — it starts{" "}
            <code>claude --print</code> and reads the JSON it prints.
          </p>

          {!view.claude_code_found && (
            <div className="mt-2 rounded border border-amber-500/40 bg-amber-500/10 p-2.5 text-xs">
              <p className="font-medium">
                This needs Claude Code, not the Claude desktop app.
              </p>
              <p className="mt-1">
                They are different programs. Install the CLI with{" "}
                <code>npm install -g @anthropic-ai/claude-code</code>, then run{" "}
                <code>claude</code> once and sign in with <code>/login</code>.
              </p>
              <p className="mt-1 text-[var(--color-ink-muted)]">
                The CLI keeps its own credentials, so signing into the desktop
                app does not sign in the CLI — not even the copy that app
                ships with.
              </p>
            </div>
          )}

          {view.claude_code_found && (
            <p className="selectable mt-2 break-all font-mono text-[11px] text-[var(--color-accent)]">
              {view.claude_code_found}
            </p>
          )}

          <div className="mt-3 flex gap-2">
            <TextInput
              placeholder={view.claude_code_found ?? "/path/to/claude"}
              value={cliPathDraft}
              disabled={busy}
              onChange={(e) => setCliPathDraft(e.target.value)}
            />
            <Button
              variant="primary"
              disabled={busy || cliPathDraft.trim() === view.claude_code_path}
              onClick={() =>
                guard(async () => {
                  await settingsSetClaudeCodePath(cliPathDraft);
                  setCheck(null);
                })
              }
            >
              Save
            </Button>
          </div>
          <p className="mt-2 text-xs text-[var(--color-ink-muted)]">
            Leave it empty to let the app find <code>claude</code> itself.
          </p>

          <div className="mt-3 rounded border border-[var(--color-border-subtle)] p-2.5 text-xs">
            <p className="font-medium">How this is kept safe</p>
            <p className="mt-1 text-[var(--color-ink-muted)]">
              Claude Code is an agent with file and shell tools, so every call
              runs with <code>--restricted</code> (no command-running tools, and
              your settings and CLAUDE.md files ignored), no MCP servers, every
              remaining tool denied, permission prompts auto-denied, and a
              working directory that is an empty folder rather than anywhere
              with your files in it.
            </p>
          </div>

          <p className="mt-2 text-xs text-amber-700 dark:text-amber-400">
            Each call also carries Claude Code&apos;s own tool definitions —
            about 29,000 tokens — which the direct API route does not. It is
            cached between calls, but ranking is still cheaper with an API key.
          </p>
        </Card>
      )}

      {isOpenAi && (
        <Card
          title="Endpoint"
          subtitle="Any OpenAI-compatible server: OpenAI, Azure, OpenRouter, Ollama, LM Studio."
        >
          <div className="flex gap-2">
            <TextInput
              placeholder="https://api.openai.com/v1"
              value={baseUrlDraft}
              disabled={busy}
              onChange={(e) => setBaseUrlDraft(e.target.value)}
            />
            <Button
              variant="primary"
              disabled={busy || baseUrlDraft.trim() === view.openai_base_url}
              onClick={() =>
                guard(async () => {
                  await settingsSetOpenaiBaseUrl(baseUrlDraft);
                  setCheck(null);
                })
              }
            >
              Save
            </Button>
          </div>
          <p className="mt-2 text-xs text-[var(--color-ink-muted)]">
            Include the version path — <code>/v1</code> for OpenAI and Ollama;
            Azure and OpenRouter differ, so the URL is used exactly as entered.
          </p>
          <p className="mt-1 text-xs text-amber-700 dark:text-amber-400">
            Your API key is sent to this host. Only point it somewhere you
            trust.
          </p>
        </Card>
      )}

      {!isClaudeCode && (
      <Card
        title="API key"
        subtitle={
          view.keychain_available
            ? "Stored in the OS keychain, never in the database or a config file."
            : "No OS keychain is reachable here, so the key cannot be stored."
        }
      >
        {!view.keychain_available && (
          <p className="mb-3 rounded border border-amber-500/40 bg-amber-500/10 p-2 text-xs">
            On Windows this uses Credential Manager and should always work. On
            Linux it needs a Secret Service provider such as gnome-keyring —
            headless sessions and plain WSL have none.
          </p>
        )}

        <div className="flex gap-2">
          <TextInput
            type="password"
            autoComplete="off"
            placeholder={
              keySet ? "•••••••• (a key is saved)" : isOpenAi ? "sk-..." : "sk-ant-..."
            }
            value={keyDraft}
            disabled={!view.keychain_available}
            onChange={(e) => setKeyDraft(e.target.value)}
          />
          <Button
            variant="primary"
            disabled={busy || !keyDraft.trim() || !view.keychain_available}
            onClick={() =>
              guard(async () => {
                await settingsSetApiKey(view.provider, keyDraft);
                setKeyDraft("");
                setCheck(null);
              })
            }
          >
            Save
          </Button>
          {keySet && (
            <Button
              variant="danger"
              disabled={busy}
              onClick={() =>
                guard(async () => {
                  await settingsClearApiKey(view.provider);
                  setCheck(null);
                })
              }
            >
              Clear
            </Button>
          )}
        </div>

      </Card>

      )}

      {/* Its own card rather than part of the API key one: Claude Code has
          no key to enter but still needs checking, and hiding the check with
          the key field left it with no way to verify the setup at all. */}
      <Card
        title="Check it works"
        subtitle={
          isClaudeCode
            ? "Runs the CLI once and reads what comes back."
            : "Lists the models your key can reach."
        }
      >
        <div className="flex items-center gap-3">
          <Button
            variant="primary"
            disabled={busy || (!keySet && !isClaudeCode)}
            onClick={() => guard(async () => setCheck(await settingsTestConnection()))}
          >
            Test connection
          </Button>
          {relevantCheck && (
            <span className="text-xs text-[var(--color-ink-muted)]">
              {isClaudeCode
                ? relevantCheck.configured_model_available
                  ? "✓ Claude Code answered. It is installed and signed in."
                  : "Claude Code ran but returned nothing."
                : relevantCheck.configured_model
                  ? relevantCheck.configured_model_available
                    ? `✓ Key works. ${relevantCheck.configured_model} is available.`
                    : `✓ Key works, but ${relevantCheck.configured_model} is not in this endpoint's model list.`
                  : `✓ Key works. ${relevantCheck.available_models.length} models available — pick one below.`}
            </span>
          )}
        </div>
        <p className="mt-2 text-xs text-[var(--color-ink-muted)]">
          {isClaudeCode
            ? "This one does send a short prompt, because the CLI offers no way to list models — so it costs a fraction of a cent."
            : "The test lists models rather than sending a message, so it costs nothing."}
        </p>
      </Card>

      <Card
        title="Model"
        subtitle={
          isClaudeCode
            ? "Any model your Claude Code sign-in can reach."
            : "Run “Test connection” to populate the list from your key."
        }
      >
        <div className="flex gap-2">
          <TextInput
            list="model-options"
            placeholder={isOpenAi ? "gpt-… (pick after testing)" : "claude-opus-5-5"}
            value={modelDraft}
            disabled={busy}
            onChange={(e) => setModelDraft(e.target.value)}
          />
          <Button
            variant="primary"
            disabled={
              busy ||
              !modelDraft.trim() ||
              modelDraft.trim() ===
                (isOpenAi
                  ? view.openai_model
                  : isClaudeCode
                    ? view.claude_code_model
                    : view.model)
            }
            onClick={() => guard(() => settingsSetModel(view.provider, modelDraft))}
          >
            Save
          </Button>
        </div>
        {/* Free text with suggestions rather than a locked <select>: a local
            server can expose any model id, including ones we never listed. */}
        <datalist id="model-options">
          {(relevantCheck?.available_models ?? []).map((m) => (
            <option key={m} value={m} />
          ))}
        </datalist>
      </Card>

      <Card
        title="Browser"
        subtitle="Leave empty to auto-detect: Chrome, then Edge, then Chromium."
      >
        <div className="flex gap-2">
          <TextInput placeholder="(auto-detect)" value={view.browser_path ?? ""} readOnly />
          <Button
            disabled={busy}
            onClick={() =>
              guard(async () => {
                const picked = await open({
                  multiple: false,
                  directory: false,
                  title: "Pick a Chromium-based browser",
                });
                if (typeof picked === "string") await settingsSetBrowserPath(picked);
              })
            }
          >
            Browse…
          </Button>
          {view.browser_path && (
            <Button disabled={busy} onClick={() => guard(() => settingsSetBrowserPath(null))}>
              Reset
            </Button>
          )}
        </div>
      </Card>
    </>
  );
}
