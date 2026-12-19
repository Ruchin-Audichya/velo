CREATE TABLE status_mutes (
    device_id INTEGER NOT NULL REFERENCES device(id) ON DELETE CASCADE,
    jid TEXT NOT NULL,
    PRIMARY KEY (device_id, jid)
) WITHOUT ROWID;
