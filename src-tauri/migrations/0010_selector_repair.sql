-- Selector repairs, so a site changing its markup does not mean waiting for
-- a new build.
--
-- One row per repaired field. A site running on its bundled defaults has no
-- rows at all, which keeps "unmodified" the normal, empty case.
CREATE TABLE selector_override (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    site       TEXT NOT NULL,
    -- The key in the adapter's *.selectors.json.
    field      TEXT NOT NULL,
    selector   TEXT NOT NULL,
    -- What it replaced, so a repair can be undone and so the log can show
    -- what actually changed.
    replaced   TEXT NOT NULL,
    -- How many cards the proposal matched when it was checked against the
    -- captured page. A repair is never stored without being measured.
    verified_matches INTEGER NOT NULL,
    created_at TEXT NOT NULL
) STRICT;

CREATE UNIQUE INDEX selector_override_field ON selector_override (site, field);
