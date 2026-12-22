-- A score is only meaningful against the portfolio it was computed from.
-- Without this, adding a CV (or fixing a parser so an existing CV finally
-- reads) leaves every stored score silently describing an older, thinner
-- profile while looking perfectly current.
--
-- Existing rows get '' , which matches no real fingerprint, so everything
-- scored before this migration is correctly treated as stale.
ALTER TABLE job_score ADD COLUMN profile_fingerprint TEXT NOT NULL DEFAULT '';
