-- The full posting text, fetched from the job's own page.
--
-- A search card carries at most a one-line teaser (and on Indeed, nothing at
-- all), which is too thin to write a cover letter from. The detail page is a
-- page load per job, so it is fetched only when drafting an application and
-- cached here rather than re-read every time.
ALTER TABLE job ADD COLUMN description TEXT;
-- NULL means "never fetched", which is different from "fetched and empty".
ALTER TABLE job ADD COLUMN detail_fetched_at TEXT;
