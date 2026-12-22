-- A record of what the app did, in the user's own terms.
--
-- `ai_call_log` already records model calls for the spend figure, but it
-- says nothing about searches, postings read, or a run that hit a bot
-- challenge. This is the log a person reads to answer "what happened, and
-- did it work?" — including the runs that failed, which are the ones worth
-- keeping.
CREATE TABLE activity (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    at          TEXT NOT NULL,
    -- 'search' | 'rank' | 'posting' | 'capture' | 'sign-in'
    kind        TEXT NOT NULL,
    site        TEXT,
    -- One line, already written for a reader: the UI does not reformat it.
    summary     TEXT NOT NULL,
    -- The full report as JSON, for the expanded view. NULL when there was
    -- nothing more to say than the summary.
    detail_json TEXT,
    -- 0 when the run failed or was blocked. A failed run is kept, not
    -- dropped: "it did not work" is the most useful thing in a log.
    ok          INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE INDEX activity_recent ON activity (at DESC);
