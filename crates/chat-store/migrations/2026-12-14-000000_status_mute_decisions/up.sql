-- The newest mute decision a person has per device, kept as an ordered
-- record instead of row presence.
--
-- Replaying app-state can deliver an older mute under one wire identity
-- after a newer unmute under the other, and the unmute itself can arrive
-- as a bare removal the event stream never sends. A stored decision time
-- lets the newest record win, and keeping an unmuted row as a tombstone
-- stops an older mute from being replayed back over it.
ALTER TABLE status_mutes ADD COLUMN muted INTEGER NOT NULL DEFAULT 1;
ALTER TABLE status_mutes ADD COLUMN decided_at_ms BIGINT NOT NULL DEFAULT 0;
