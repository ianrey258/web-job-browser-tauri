-- Phase 1 schema. Later phases add their own tables in their own migrations;
-- migrations are append-only, so nothing here is speculative.

PRAGMA foreign_keys = ON;

-- Non-secret configuration. The Claude API key is NOT here: it lives in the
-- OS keychain (see secrets.rs), so a copied database file leaks nothing.
CREATE TABLE app_setting (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

-- A named set of portfolio inputs. Several may exist (e.g. one per role the
-- user targets); exactly one is active at a time.
CREATE TABLE profile (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL,
    is_active  INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

-- At most one active profile, enforced by the engine rather than by code.
CREATE UNIQUE INDEX profile_one_active
    ON profile (is_active) WHERE is_active = 1;

-- Where a profile's text came from. `extracted_text` is filled in by the
-- URL fetcher or file reader and is what gets sent to Claude.
CREATE TABLE profile_source (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id     INTEGER NOT NULL REFERENCES profile (id) ON DELETE CASCADE,
    kind           TEXT NOT NULL CHECK (kind IN ('url', 'text', 'file')),
    label          TEXT NOT NULL,
    location       TEXT,
    extracted_text TEXT,
    extracted_at   TEXT,
    created_at     TEXT NOT NULL
) STRICT;

CREATE INDEX profile_source_by_profile ON profile_source (profile_id);

-- Résumés and attachments. Files stay where the user put them; we store the
-- path so the picker does not have to run again on every application.
CREATE TABLE document (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    label             TEXT NOT NULL,
    path              TEXT NOT NULL,
    mime              TEXT,
    size_bytes        INTEGER,
    is_default_resume INTEGER NOT NULL DEFAULT 0,
    created_at        TEXT NOT NULL
) STRICT;

-- Saved answers to the questions these sites ask over and over. `key` is the
-- normalised form of the question used for lookup; `question_text` is the
-- wording the user last saw.
CREATE TABLE template_question (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    key           TEXT NOT NULL,
    question_text TEXT NOT NULL,
    answer        TEXT NOT NULL,
    field_type    TEXT NOT NULL DEFAULT 'text',
    -- NULL means "applies to every site"; a site id scopes it to one.
    site_scope    TEXT,
    use_count     INTEGER NOT NULL DEFAULT 0,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
) STRICT;

-- One answer per question per scope. COALESCE keeps the global (NULL) scope
-- in the index, which a plain UNIQUE(key, site_scope) would not do.
CREATE UNIQUE INDEX template_question_key
    ON template_question (key, COALESCE(site_scope, ''));
