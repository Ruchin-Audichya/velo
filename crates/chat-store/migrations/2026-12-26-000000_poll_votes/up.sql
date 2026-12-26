-- One row per person and poll: the newest ballot they cast. `selected` is the
-- SHA-256 hashes of the options they chose, one after another, because that is
-- what a vote carries. An empty one is a vote taken back, kept so that an
-- older copy of the vote cannot return.
CREATE TABLE poll_votes (
    device_id INTEGER NOT NULL REFERENCES device(id) ON DELETE CASCADE,
    chat_jid TEXT NOT NULL,
    msg_id TEXT NOT NULL,
    voter_jid TEXT NOT NULL,
    selected BLOB NOT NULL,
    voted_ms INTEGER NOT NULL,
    PRIMARY KEY (device_id, chat_jid, msg_id, voter_jid)
) WITHOUT ROWID;
