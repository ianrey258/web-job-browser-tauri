# AI Job Browser

A desktop app that searches Philippine job boards — onlinejobs.ph,
JobStreet PH and Indeed PH — and scores every posting against your own
portfolio using Claude.

You sign in to the job sites yourself, in a real browser window. The app
searches, ranks, and keeps a record of everything it did.

**The app never clicks Submit.** There is no auto-apply, and that is
deliberate — see [Why there is no auto-apply](#why-there-is-no-auto-apply).

---

## Contents

- [What it does](#what-it-does)
- [Quick start](#quick-start)
- [Manual](#manual)
- [Troubleshooting](#troubleshooting)
- [How it works](#how-it-works)
- [Development](#development)
- [Security](#security)

---

## What it does

| | Feature |
|---|---|
| ✅ | Job search across **onlinejobs.ph**, **JobStreet PH**, **Indeed PH** |
| ✅ | Posting-date and job-type filters, with deduplication |
| ✅ | AI ranking: a 0–100 score with Fit and Gaps, against your portfolio |
| ✅ | Portfolio from **.docx**, **.pdf**, .txt, .md, .html, a URL, or pasted text |
| ✅ | Automatic **Applied** badge, read from the job board itself |
| ✅ | Full job-posting text on demand, cached |
| ✅ | Activity log of everything the app did, including what failed |
| ✅ | Self-healing selectors for when a site changes its markup |
| ✅ | Three AI providers: Claude API key, OpenAI-compatible, Claude Code (local) |
| ⛔ | **No auto-apply.** No form filling, no cover letters, no Submit |

Two panels exist but **nothing consumes them yet**: **Documents** and
**Template Questions**. They were built for the apply pipeline that was
never written, so you can store things there but nothing reads them. They
are kept because they do no harm and may be useful later.

---

## Quick start

### 1. Prerequisites

**All platforms**
- [Node.js](https://nodejs.org) 20+ and `pnpm` (`npm i -g pnpm`)
- [Rust](https://rustup.rs) 1.85+
- A Chromium-based browser: Chrome (recommended), Edge, or Chromium — the
  app finds it automatically

**Windows, additionally**
- [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
  — select "Desktop development with C++"
- WebView2 — already present on Windows 11 and up-to-date Windows 10

**Linux / WSL2, additionally**
```bash
sudo apt update
sudo apt install -y libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev pkg-config
```
WSL2 also needs WSLg (included in Windows 11) to show a GUI.

If `vite build` complains about esbuild on Linux:
```bash
pnpm approve-builds        # select esbuild
```

### 2. Run it

```bash
pnpm install
pnpm app          # = tauri dev
```

The **first** `cargo build` is genuinely slow — 5 to 15 minutes.
`chromiumoxide_cdp` generates roughly 60,000 lines of CDP bindings. This
happens once.

### 3. First-time setup

Do these in order. Each step depends on the one before it.

**a. Choose an AI provider** — Settings → AI provider. See
[Settings](#settings--ai-provider) below for the three options. Press
**Test connection** before moving on.

**b. Feed it your portfolio** — the Portfolio panel. Without a portfolio
the AI cannot rank anything: it has nothing to compare against.

**c. Launch the browser** — the button at the top. A separate Chromium
window opens. That is expected: there are two windows by design.

**d. Sign in to the job sites** — the Sites panel. You do this yourself, in
the browser window. The app never sees your password.

**e. Find Jobs**, then **Rank with AI**.

---

## Manual

### Settings — AI provider

Three options:

| Provider | Auth | Cost | When to use |
|---|---|---|---|
| **Claude (API key)** | API key, in the OS keychain | Cheapest, and known | The default choice |
| **OpenAI-compatible** | base URL + key you supply | **Unknown** | MiniMax, OpenRouter, Ollama, LM Studio |
| **Claude Code (local)** | **none** — it is already signed in | +~29K tokens per call | If you would rather not hold a key |

The **Check it works** card verifies the setup. For an API key it only
lists models, which costs nothing. For Claude Code it **does send a short
prompt**, because the CLI offers no way to list models — so it costs a
fraction of a cent.

**Claude Code** needs the `claude` CLI — **not** the Claude desktop app;
they are different programs. Install it with:

```bash
npm install -g @anthropic-ai/claude-code
claude auth login
```

The app finds it on your PATH. If it cannot, set the full path in Settings.
The CLI keeps its own credentials: **signing into the desktop app does not
sign in the CLI**, not even the copy that app ships with.

**OpenAI-compatible:** include the version path — `/v1` for OpenAI and
Ollama; Azure and OpenRouter differ, so the URL is used exactly as entered.
**Your API key is sent to whatever host you name**, so only point it
somewhere you trust.

### Portfolio

This is where your CV goes. **It is the only panel that actually feeds the
AI ranking.**

Accepted: **.docx**, **.pdf**, .txt, .md, .html, a URL (fetched through the
browser), and pasted text. You can add several sources; they are
concatenated.

You can keep multiple profiles (say "Frontend" and "Mobile"), but only one
is active at a time.

**Scanned PDFs:** if a PDF has no text layer (it is just images), the app
says it needs OCR rather than passing noise to the AI. Export a text PDF,
or paste the text instead.

### Documents and Template Questions

You can store files and answers here, but **nothing uses them yet.** They
were built for the apply pipeline that was never written. Do not expect
them to affect ranking — they do not.

### Sites — signing in

The app never sees your password. The session lives only in the Chromium
profile directory, and survives restarts.

Two ways in:

1. **Email + password** — type it in the browser window. This is the
   simplest path.
2. **"Continue with Google"** — needs the **Sign in…** button. The app
   opens a plain window with no automation flags, you sign in there, then
   press **"Done — reconnect"**. See [Google sign-in](#google-sign-in) for
   why.

### Find Jobs

Pick a site, enter keywords, set the date window and job type, then press
**Find jobs**.

- **Pages × 30** — how many pages to fetch. There is a jittered 2.5–4.5 s
  pause between pages: that protects your account; it is not a bug.
- **Date and job type** — applied here after fetching, because the sites'
  own filter controls have no stable URL form.
- **Salary** — kept exactly as the site writes it ("$5/hr",
  "₱80,000 – ₱100,000 per month") rather than guessed into a number.
- **Deduplication** — running the search again does not create duplicates.

The report says how many are new, how many were seen, and whether you are
signed in. If the site blocked the request, it says so — it does not report
"0 jobs", which would read as "there is no work".

### Match against your portfolio

**Rank with AI** scores each job 0–100 with **Fit** and **Gaps**.

- Scores are stored, so a later run only pays for jobs it has not seen.
- Your portfolio and the rubric form a **cached prefix**, so repeat runs
  cost much less than the first. Check the "cached" figure — if it is
  always 0, something is invalidating the prefix.
- Change your portfolio and the affected scores are marked **out of date**
  (struck through) rather than left looking current. Each score carries a
  **fingerprint** of the prompt prefix that produced it, so a change to the
  portfolio or the rubric marks exactly the affected rows.
- Jobs you have applied to keep their score position — only the badge
  differs.

### Posting

The **Posting** button on each job reads that job's own page and caches the
full text, which the ranking then uses instead of the teaser.

Each job is one page load, so it is fetched only when you ask — not on
every Find Jobs. Only onlinejobs.ph has a parser so far; for the others the
app says so rather than showing a blank posting.

### Activity

A record of what the app did: every search, ranking, posting read, capture
and repair — with a timestamp, a readable one-line summary, and the full
report as JSON under **details**.

Runs that failed are kept and marked in amber. "It did not work" is the
most useful line in a log.

**Clear log** removes everything, and asks first.

### Repair selectors

At the bottom of the Sites panel. For when a site changes its markup and
the search stops finding jobs. See
[Self-healing selectors](#self-healing-selectors).

---

## Troubleshooting

### The app closes immediately on launch

The window never appears, and nothing is reported. Tauri runs the setup
hook inside the event loop and panics if it fails, so the failure lands
before there is a window to show it in -- and the Windows release is linked
without a console, so the message printed to stderr goes nowhere.

**Look here first:**

```
%LOCALAPPDATA%\com.ianrey258.webjobbrowser\crash.log
```

The app now also shows a native dialog with the same text, so a silent exit
should not happen again. The log is written even when no display is
available, and it covers any panic, not only startup.

**The cause in v0.1.0 was line endings.** `sqlx` hashes each migration
file's raw bytes and stores that hash in the database it creates. GitHub's
windows runners default to `core.autocrlf=true`, so the released build
embedded CRLF migrations whose checksums no longer matched the LF ones
already recorded by a local dev build:

> *database migration failed: migration 1 was previously applied but has
> been modified*

The SQL was byte-identical apart from the line endings. `.gitattributes`
now pins the whole repository to LF on checkout, which keeps the Windows and
Linux builds of a tag interchangeable, and a test fails if any migration is
ever built with CR bytes in it.

Your data was never at risk: the database and the browser profile survive
this untouched, and reinstalling does not remove them.

### The browser will not start

> *the browser did not expose a debugging port…*

Chrome takes an **exclusive lock** on a profile directory. If another
window is already using the app's profile, the new Chrome hands its command
line to the existing instance and **exits immediately** — no
`DevToolsActivePort` is ever written. Measured: 71 ms, exit code 0.

**Fix:** close every browser window the app opened. If the app crashed and
left processes behind:

```powershell
Get-CimInstance Win32_Process |
  Where-Object { $_.CommandLine -like "*webjobbrowser*profiles*" } |
  ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
```

Your job-site sessions live in the profile directory, not in the process,
so no logins are lost.

**The lock file is not deleted automatically.** If a live process holds it,
removing it corrupts the profile — and the profile is the only thing
holding your job-site logins.

If the sign-in window is still open, the app says so instead of timing out.
It does not close that window for you: you may be halfway through typing a
password into it.

### The ranking was cut off

> *expected `,` or `]` at line 3 column 1*

The answer hit the output ceiling. On Opus 5.5 **thinking cannot be turned
off, and thinking tokens count against `max_tokens`** — in a measured call,
35 of 39 output tokens were thinking.

The app handles this: it checks `stop_reason` before parsing, the ceiling
is now 32,000, and if an answer still does not fit it **splits the batch**
(20 → 10+10 → 5+5…) until it does. The UI reports how many batches were
split.

If this happens constantly, use a model with a larger output limit.

### The model replied in prose

> *expected value at line 1 column 2*

There was no JSON in the reply. This is usually an OpenAI-compatible
endpoint that does not honour `response_format`.

Handled by stripping a reasoning model's `<think>` block first, reading
`reasoning_content` when `content` is empty, and — if there is still no
JSON — splitting the batch, since a shorter answer gives the model less
room to drift. Capped at 12 retries.

If it still fails, the error shows what the model **actually** said.

### A bot challenge or Security Check

`--remote-debugging-port` sets `navigator.webdriver = true`, and many sites
check it. Indeed serves a Security Check on a fresh profile.

**You solve the challenge yourself** in the browser window. The clearance
cookie stays in the profile directory, so later requests pass.

The app detects a challenge page and says so, rather than parsing 0 cards
and reporting that there is no work. Indeed gets a 45 s timeout (15 s is
the default) because it waits about 15 s after the check.

**The flag is not spoofed.**
`--disable-blink-features=AutomationControlled` would hide it, but that is
circumventing bot detection — against the sites' terms, and the single
largest account-ban risk in this project.

### Google sign-in

> *Couldn't sign you in — This browser or app may not be secure*

Google blocks this to prevent credential phishing through embedded
browsers. It affects JobStreet/SEEK and Indeed if you use "Continue with
Google". `--remote-debugging-pipe` does not avoid it: it sets the same
flag.

Two ways through: (1) sign in with email + password, or (2) use the
**Sign in…** button, which opens a plain window with no automation flags.

The flag is not spoofed here either: it is a Google security control
against phishing, not an anti-scraping measure.

### "No adapter yet"

No selectors have been written for that site — this is unrelated to being
logged in. See [Adding an adapter](#adding-an-adapter).

---

## How it works

### Architecture

Two processes:

- **Cockpit** — the Tauri window: sidebar, tab strip, filters, job results.
- **Chromium** — a real browser window the app launches and drives over the
  Chrome DevTools Protocol (CDP). You sign in here. The profile lives in
  the app's own directory, so **your personal Chrome profile is never
  touched**, and logins survive restarts.

Why CDP rather than the Tauri webview: no `unstable` multiwebview flag, no
CSP blocking the IPC bridge, and it is Chromium on both Windows and Linux —
so **the same code runs on both**. The cost is two windows.

### The adapters

| Site | Method | Applied badge | Posting |
|---|---|---|---|
| onlinejobs.ph | CSS selectors | ❌ the site has no marker | ✅ |
| JobStreet PH | CSS selectors (`data-automation`) | ✅ | ❌ |
| Indeed PH | **Embedded JSON** | ✅ (`appliedOrGreater`) | ❌ |

### Indeed: JSON, not the DOM

The Indeed adapter reads
`window.mosaic.providerData["mosaic-provider-jobcards"]` rather than the
rendered DOM. The reason: the visible card says "30+ days ago", while the
JSON carries an exact `pubDate`. You cannot filter on "30+ days ago"; you
can filter on `2026-07-23`.

Extraction is brace-matching, not a regex: the object is ~150 KB and
contains braces inside strings.

Two limitations worth stating plainly:

- **No snippet.** It was empty for every posting in the capture, so Indeed
  ranking works from title, company, salary and location — not the
  description. That is weaker than JobStreet.
- **`pubDate` is day-accurate.** It looks minute-precise but every value
  lands at midnight in Indeed's timezone.

The URL used is `viewjob?jk=`, not the card's `link` — that is a tracking
redirect which changes per search and would break deduplication.

### The Applied badge

No button to press and no extra page load. JobStreet renders
`data-automation="applied-job"` on the card, and the adapter reads it while
parsing the search results.

Two rules:

- **Positive only.** A missing marker means "nothing was said", not "you
  did not apply". A search never removes a mark.
- **No date.** The card says *that* you applied, not *when*. The date stays
  NULL rather than being stamped with today.

### Self-healing selectors

When a site changes its markup, the search returns 0 jobs — which looks
exactly like a search that genuinely found nothing.

1. **Detection.** If the first page is substantial (>20 KB), is not a
   challenge, and parses to zero, Find Jobs says the markup has probably
   changed. A later empty page is just the end of the results, not a bug.
2. **Proposal.** Open the broken page in the browser, then press **Check
   this page**. Script and style are stripped — they are most of the bytes
   and none of the structure.
3. **Verification.** Every proposal is compiled and run against the page it
   came from. **A proposal is never stored without being measured.**
   Invalid CSS, or zero matches, means it cannot be applied.

You choose, and what it replaced is kept so it can be reverted.

Indeed has no CSS selectors to repair — it reads the data the page already
carries, so a styling change cannot break it.

### What the AI costs

Pricing is only known for the Claude models. For an OpenAI-compatible
endpoint, tokens are still logged but the cost shows as **"unknown" — not
zero.** Claude Code reports its own real cost, which is used instead of our
price table.

**Claude Code overhead:** every call carries the CLI's own tool
definitions — roughly 29,000 tokens that the direct API route does not
have. It is cached between calls (dropping from $0.0059 to $0.00030 on the
next one), but with churn. For regular use an API key is still cheaper.

**Claude Code has no structured output.** The CLI has no `json_schema`
flag, so the schema is asked for in words and checked on the way back —
weaker than the direct API.

**The prompt does not go on the command line.** The npm install on Windows
produces `claude.cmd`, and a batch file has to run through `cmd.exe`, whose
limit is **8,191 characters** — below the 32,767 of `CreateProcess`. A
portfolio plus rubric exceeds that, and the only message is *"The command
line is too long"*, which says nothing about what was too long. The system
prompt goes through `--system-prompt-file` and the user prompt through
**stdin**, for the same reason.

### Portfolio extraction

A `.docx` is a zip containing `word/document.xml` — the `<w:t>` runs are
collected, with `<w:p>` as the line boundary. PDFs go through
`pdf-extract`.

Claude's base64 `document` block, which the original plan called for, is
not used: it is Anthropic-only and would break on MiniMax and other
OpenAI-compatible providers. Local extraction works everywhere, costs no
tokens, and happens once rather than per request.

### Why there is no auto-apply

Phase 4 (form enumeration, cover letters, CDP form filling) was planned and
then **deliberately not built**. Filling and submitting applications is the
single largest account-ban risk in the whole project. The app searches,
ranks and records — you apply.

### Why there is no OAuth2 for Claude

Anthropic has no public OAuth flow that a third-party app can use to reach
the Messages API on someone's behalf. An API key from the Console is the
way in.

Claude Code has its own OAuth login, but that is a **first-party**
credential — it is not available to another app, and lifting its token out
of the keychain would violate the terms. That is not done here. Instead the
CLI is run as a subprocess, so the app never sees a credential at all.

### Why not the Claude desktop app

Claude Desktop has no outbound API. Its `claude_desktop_config.json` is
a list of MCP servers it **connects to** — the direction is inbound. There
is no localhost port to talk to.

It does ship a real `claude.exe` inside its data folder, but the path
carries a version and a hash (so it changes on every update) and its
**credentials are separate** — signing into the desktop app does not sign
in the CLI. That is why the npm install is the recommended route.

---

## Development

### Building from both Windows and WSL

Building from both against the same folder makes two toolchains fight over
one `target/` directory — a full rebuild on every switch. Cargo is also
very slow on `/mnt/d` (the 9p filesystem).

Fix it by setting this in `~/.bashrc`:

```bash
export CARGO_TARGET_DIR="$HOME/.cache/web-job-browser-target"
```

Windows builds stay in `src-tauri/target/`; WSL builds go to the Linux
filesystem, where they are fast.

### Tests

```bash
cd src-tauri && cargo test     # 187 tests
```

Covered: `DevToolsActivePort` parsing, question-key normalisation, API
error extraction, JSON extraction from prose and from reasoning blocks, the
schema invariants against real SQLite, the date-filter logic, the
batch-split schedule, the Claude Code lockdown flags, and **card extraction
against real HTML** in `tests/fixtures/`.

A failing `sites::*` test means the site changed its markup — refetch the
fixture and fix the matching `*.selectors.json`.

### Adding an adapter

JobStreet and Indeed block plain HTTP (403 from Cloudflare) and render
results in the browser, so their markup cannot be fetched with `curl`.

1. Sign in to the site through **Sites → Sign in…**
2. Get the markup:
   - **Capture** — paste the search-results URL and the app navigates there
   - **Capture current** — browse to the results yourself, then press this.
     The app does **not** navigate, so there is no automated page load to
     block. Use this for Indeed.
3. It is saved to `%LOCALAPPDATA%\com.ianrey258.webjobbrowser\captures\`
4. Write the adapter and a fixture test from that file

**Captures contain personal information** — email addresses, session
tokens, CSRF tokens. Scrub them **by shape, not by key name**: a list of
key names will always miss some. Real content survives because it contains
spaces and punctuation.

### Releases

Pushing to `master` runs CI. A **release** is published when the `version`
in `src-tauri/tauri.conf.json` changes — not on every push, because the
version names the tag and a second push without a bump would try to create
a tag that already exists.

To ship a version:

1. Bump `version` in `src-tauri/tauri.conf.json`
2. Merge to `master`

The workflow then builds installers on Windows and Linux, attaches them to
a draft release, and publishes it with the download links in the notes. The
[download page](https://github.com/ianrey258/web-job-browser-tauri) reads
that release from the GitHub API, so it needs no edit.

A release with no installers is **left as a draft and the run fails**,
rather than published — an empty release would put a dead download link on
the site.

`workflow_dispatch` has a **force** option that deletes and recreates an
existing tag, for a build that failed halfway.

CI gates `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`,
`tsc --noEmit` and `vite build`. Run them locally before pushing:

```bash
cd src-tauri && cargo fmt --all && cargo clippy --all-targets -- -D warnings && cargo test
cd .. && pnpm exec tsc --noEmit && pnpm exec vite build
```

`rustfmt.toml` sets `use_small_heuristics = "Max"` to match the style the
code was written in.

### Migrations

Append-only. Never edit a migration that has already been applied — add a
new one. STRICT tables, WAL, `foreign_keys(true)`.

---

## Security

- **No passwords are stored.** Job-site sessions live only in the cookies
  inside the Chromium profile directory.
- **API keys go to the OS keychain**, never to the database or a config
  file.
- **CDP on `127.0.0.1` is unauthenticated.** Any program running as your
  user can connect while the browser is open. This is mitigated with an
  ephemeral port and a separate profile, but **it is not airtight** — do
  not leave the browser running when you are not using it.
- **Your personal Chrome profile is never touched** — a dedicated
  `--user-data-dir` is used.
- **Claude Code runs locked down.** It is an agent with file and shell
  tools, so every call uses `--restricted` (no command-running tools, and
  your settings and CLAUDE.md files ignored), no MCP servers, every
  remaining tool denied, permission prompts auto-denied, an empty working
  directory, and a `--max-budget-usd` cap. The system prompt — which
  contains your CV — is written to a **sibling** directory, not the one the
  agent is standing in, and is removed via `Drop` so a timeout cannot leave
  it behind.
- **The OpenAI base URL is yours to supply**, so your API key goes to
  whatever host you name. Only point it somewhere you trust.
- **Rate limiting** (2.5–4.5 s jittered, page caps) is a core
  account-protection feature, not decoration.
