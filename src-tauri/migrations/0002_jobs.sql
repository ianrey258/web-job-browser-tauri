-- Phase 2: scraped job listings.

-- Jobs are keyed by (site, external_id) so re-running a search is idempotent
-- and the UI can show "3 new since last run" rather than 30 duplicates.
CREATE TABLE job (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    site        TEXT NOT NULL,
    external_id TEXT NOT NULL,
    title       TEXT NOT NULL,
    url         TEXT NOT NULL,
    employer    TEXT,
    -- RFC 3339 UTC. onlinejobs.ph exposes an exact timestamp per card, so
    -- this is never a guess from "posted 3 days ago" text.
    posted_at   TEXT,
    -- Free text on purpose: real values range from "5/hr" to "Up to USD 2500
    -- per mo" to "N/A". Parsing it into a number would invent precision.
    salary_text TEXT,
    job_type    TEXT,
    snippet     TEXT,
    tags_json   TEXT NOT NULL DEFAULT '[]',
    first_seen  TEXT NOT NULL,
    last_seen   TEXT NOT NULL
) STRICT;

CREATE UNIQUE INDEX job_identity ON job (site, external_id);
CREATE INDEX job_by_posted ON job (posted_at DESC);

-- Named filter presets, so a search you like is one click next time.
CREATE TABLE search_filter (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    name               TEXT NOT NULL UNIQUE,
    site               TEXT NOT NULL,
    keywords           TEXT NOT NULL DEFAULT '',
    posted_within_days INTEGER,
    full_time          INTEGER NOT NULL DEFAULT 0,
    part_time          INTEGER NOT NULL DEFAULT 0,
    gig                INTEGER NOT NULL DEFAULT 0,
    max_pages          INTEGER NOT NULL DEFAULT 2,
    created_at         TEXT NOT NULL
) STRICT;
