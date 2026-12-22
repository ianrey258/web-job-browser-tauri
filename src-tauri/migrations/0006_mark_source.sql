-- Where a mark came from.
--
-- 'site' means the job board's own applications page says so — ground truth,
-- refreshed on every sync. 'manual' means the user pressed the button, which
-- a sync must not quietly overwrite with "not applied" just because the board
-- no longer lists it (boards drop old applications).
--
-- Existing rows predate any sync, so 'manual' is the correct default.
ALTER TABLE application ADD COLUMN source TEXT NOT NULL DEFAULT 'manual'
    CHECK (source IN ('manual', 'site'));

-- The board's own id for the application, when it exposes one. Lets a sync
-- tell "same application, seen again" from "a second application".
ALTER TABLE application ADD COLUMN site_ref TEXT;
