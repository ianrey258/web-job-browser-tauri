-- Remove marks left over from the hand-marking buttons.
--
-- Those buttons existed briefly and were used to try the feature out, so the
-- rows they wrote are test clicks, not applications. They are also now
-- unreachable: nothing writes 'manual' any more, and with the buttons gone
-- there is no way to clear one — a wrong mark would sit on screen forever.
--
-- Anything real comes back on the next sync, because the board is now the
-- only source. Deleting is therefore recoverable; leaving them is not.
DELETE FROM application WHERE source = 'manual';
