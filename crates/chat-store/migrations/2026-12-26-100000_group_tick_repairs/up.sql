-- Groups whose saved ticks were set by the first member's receipt instead of
-- by everybody's. Each is put right once, as soon as its member list is known,
-- and then leaves this table.
CREATE TABLE group_tick_repairs (
    device_id INTEGER NOT NULL REFERENCES device(id) ON DELETE CASCADE,
    chat_jid TEXT NOT NULL,
    PRIMARY KEY (device_id, chat_jid)
);

INSERT INTO group_tick_repairs (device_id, chat_jid)
SELECT DISTINCT device_id, chat_jid FROM message_receipts WHERE chat_jid LIKE '%@g.us';
