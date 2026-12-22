-- Phase 3: AI job matching and spend tracking.

CREATE TABLE job_score (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id       INTEGER NOT NULL REFERENCES job (id) ON DELETE CASCADE,
    profile_id   INTEGER NOT NULL REFERENCES profile (id) ON DELETE CASCADE,
    -- 0-100. The rubric lives in the prompt, not here, so re-scoring with a
    -- changed rubric produces a new row rather than silently reinterpreting
    -- an old number.
    score        INTEGER NOT NULL,
    reasons      TEXT NOT NULL DEFAULT '',
    concerns     TEXT NOT NULL DEFAULT '',
    model        TEXT NOT NULL,
    created_at   TEXT NOT NULL
) STRICT;

-- One score per job per profile: re-running a ranking updates in place.
CREATE UNIQUE INDEX job_score_identity ON job_score (job_id, profile_id);

-- Every billable call, so spend is visible instead of a surprise.
CREATE TABLE ai_call_log (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    provider            TEXT NOT NULL,
    model               TEXT NOT NULL,
    purpose             TEXT NOT NULL,
    input_tokens        INTEGER NOT NULL DEFAULT 0,
    output_tokens       INTEGER NOT NULL DEFAULT 0,
    cached_input_tokens INTEGER NOT NULL DEFAULT 0,
    -- NULL when the provider's pricing is unknown, which is every
    -- OpenAI-compatible endpoint the user can point at. Tokens are always
    -- recorded; a missing price is shown as unknown, never as zero.
    cost_usd            REAL,
    created_at          TEXT NOT NULL
) STRICT;

CREATE INDEX ai_call_log_recent ON ai_call_log (created_at DESC);
