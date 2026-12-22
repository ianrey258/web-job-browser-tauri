## What this changes

<!-- One or two sentences. What is different after this merges? -->

## Why

<!-- The problem being solved. If it fixes an issue, write "Fixes #123". -->

## How it was verified

<!-- What you actually ran, and what it said. Not what you expect to pass. -->

- [ ] `cargo test` passes
- [ ] `pnpm exec tsc --noEmit` and `pnpm exec vite build` pass
- [ ] Ran the app and exercised the changed path

## Checklist

- [ ] No API key, cookie, session token or personal data in the diff — check
      any new fixture in `src-tauri/tests/fixtures/`, since captures carry
      email addresses and auth tokens and must be scrubbed by shape
- [ ] New migrations are **appended**, never edits to applied ones
- [ ] A changed selector has a fixture test covering it
- [ ] If this bumps `version` in `src-tauri/tauri.conf.json`, a release will
      be published on merge — intended?

## Anything reviewers should look at closely

<!-- Known trade-offs, things you were unsure about, or follow-up work. -->
