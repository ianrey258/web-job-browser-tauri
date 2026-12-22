-- What has been done about a job, as opposed to what the job is.
--
-- One row per job: you apply once. Marking by hand (Phase 3) writes only
-- status/applied_at; the draft columns stay NULL until the apply pipeline
-- fills them, so Phase 4 needs no further migration.
--
-- Every status the pipeline will use is already allowed here, for the same
-- reason: a CHECK constraint is the one thing an append-only migration
-- cannot widen in SQLite without rebuilding the table.
CREATE TABLE application (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id       INTEGER NOT NULL UNIQUE REFERENCES job (id) ON DELETE CASCADE,
    status       TEXT NOT NULL CHECK (
                     status IN ('drafted', 'awaiting_review', 'applied',
                                'skipped', 'failed')
                 ),
    -- Why it was skipped, or anything worth remembering about the apply.
    note         TEXT NOT NULL DEFAULT '',
    cover_letter TEXT,
    answers_json TEXT,
    -- Set only when status becomes 'applied'; a skipped job has no date.
    applied_at   TEXT,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
) STRICT;

CREATE INDEX application_status ON application (status);
