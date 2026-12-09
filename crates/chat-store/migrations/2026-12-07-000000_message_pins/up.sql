CREATE TABLE message_pins (
    device_id INTEGER NOT NULL REFERENCES device(id) ON DELETE CASCADE,
    chat_jid TEXT NOT NULL,
    msg_id TEXT NOT NULL,
    sender_jid TEXT NOT NULL,
    updated_ms INTEGER NOT NULL,
    expires_ms INTEGER NOT NULL,
    PRIMARY KEY (device_id, chat_jid, msg_id, sender_jid)
) WITHOUT ROWID;
CREATE INDEX message_pins_active ON message_pins(device_id, expires_ms) WHERE expires_ms > 0;
