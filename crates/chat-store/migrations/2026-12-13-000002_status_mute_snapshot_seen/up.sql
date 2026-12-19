-- Whether a stored status mute was seen in the latest snapshot replay.
-- The session replays the mute list from a snapshot at startup and prunes
-- rows the snapshot did not send: an unmute made on the phone while Velo
-- was closed (or sent as a bare removal) produces no event here, and
-- absence from the snapshot is the only sign of it.
ALTER TABLE status_mutes ADD COLUMN in_snapshot INTEGER NOT NULL DEFAULT 1;
