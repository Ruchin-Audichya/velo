-- Whether the account's muted-status list has been replayed from a snapshot.
-- App-state sends a collection's full list only when the device first syncs
-- it; an account that synced before status mutes were stored here would
-- otherwise never be told who is muted. The session replays the collection
-- once and marks the row; from then on the server's own changes are enough.
CREATE TABLE status_mute_seeded (
    device_id INTEGER NOT NULL REFERENCES device(id) ON DELETE CASCADE,
    PRIMARY KEY (device_id)
) WITHOUT ROWID;
