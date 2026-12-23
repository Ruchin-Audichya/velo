CREATE TABLE pruned_channels (
    device_id INTEGER NOT NULL,
    jid TEXT NOT NULL,
    PRIMARY KEY (device_id, jid)
);
