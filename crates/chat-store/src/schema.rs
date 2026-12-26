diesel::table! {
    pruned_channels (device_id, jid) {
        device_id -> Integer,
        jid -> Text,
    }
}

diesel::table! {
    chats (device_id, jid) {
        device_id -> Integer,
        jid -> Text,
        name -> Nullable<Text>,
        last_message_ts -> BigInt,
        last_message_preview -> Nullable<Text>,
        last_message_kind -> Nullable<Text>,
        unread_count -> Integer,
        pinned_at -> Nullable<BigInt>,
        muted_until -> Nullable<BigInt>,
        archived -> Bool,
        ephemeral_expiration -> Nullable<Integer>,
        read_boundary_ms -> BigInt,
        read_boundary_ids -> Nullable<Text>,
        mute_appstate_seen -> Bool,
        mute_revision -> BigInt,
        archive_appstate_seen -> Bool,
        name_from_address_book -> Bool,
        address_book_fallback -> Nullable<Text>,
        group_hierarchy -> Nullable<Text>,
        unread_initialized -> Bool,
    }
}

diesel::table! {
    messages (id) {
        // Explicit, persisted alias of the rowid: the arrival counter the
        // readers sort and page on, by a name a VACUUM or table rewrite
        // preserves. Never written: the INSERT assigns it (`max(id) + 1`)
        // and every UPDATE the writer does leaves it alone, which is exactly
        // the "order the socket delivered this row" the message sort needs.
        id -> BigInt,
        device_id -> Integer,
        chat_jid -> Text,
        msg_id -> Text,
        sender_jid -> Text,
        from_me -> Bool,
        timestamp_ms -> BigInt,
        kind -> Text,
        text_content -> Nullable<Text>,
        proto -> Nullable<Binary>,
        // Storage representation of `proto`: 0 = raw protobuf,
        // 1 = zlib-compressed protobuf. See `proto_codec`.
        proto_codec -> Integer,
        status -> Integer,
        starred -> Bool,
        edited_at_ms -> Nullable<BigInt>,
        revoked -> Bool,
        local_revoke_placeholder -> Bool,
        received_as_shared_history -> Bool,
        group_membership -> Nullable<Text>,
    }
}

diesel::table! {
    reactions (device_id, chat_jid, msg_id, sender_jid) {
        device_id -> Integer,
        chat_jid -> Text,
        msg_id -> Text,
        sender_jid -> Text,
        emoji -> Text,
        ts_ms -> BigInt,
    }
}

diesel::table! {
    contacts (device_id, jid) {
        device_id -> Integer,
        jid -> Text,
        push_name -> Nullable<Text>,
        full_name -> Nullable<Text>,
        first_name -> Nullable<Text>,
        business_name -> Nullable<Text>,
    }
}

diesel::table! {
    contact_labels (device_id, jid) {
        device_id -> Integer,
        jid -> Text,
        alias -> Nullable<Text>,
        tags -> Text,
    }
}

diesel::table! {
    message_receipts (device_id, chat_jid, msg_id, user_jid, receipt_type) {
        device_id -> Integer,
        chat_jid -> Text,
        msg_id -> Text,
        user_jid -> Text,
        receipt_type -> Integer,
        ts_ms -> BigInt,
    }
}

diesel::table! {
    media_refs (device_id, file_sha256) {
        device_id -> Integer,
        file_sha256 -> Binary,
        file_path -> Text,
        mime_type -> Nullable<Text>,
        size_bytes -> Nullable<BigInt>,
        downloaded_at_ms -> BigInt,
    }
}

// Not ours: the device store owns this table, and this crate only reads it.
// Declared rather than spelled as SQL text at every call, so a column renamed
// under us is a compile error here and in `lid.rs` instead of a query that
// parses fine and fails inside the writer loop, where a failed batch stops
// history materializing with nothing on screen to say so.
diesel::table! {
    lid_pn_mapping (device_id, lid) {
        device_id -> Integer,
        lid -> Text,
        phone_number -> Text,
        updated_at -> BigInt,
    }
}

// Also the device store's: the member list it routes a group's messages by, as
// JSON. Read (never written) to know who a group message went to.
diesel::table! {
    group_metadata (group_jid, device_id) {
        group_jid -> Text,
        info -> Binary,
        device_id -> Integer,
    }
}

// Also the device store's: the sync keys every app-state MAC is keyed by.
// Read (never written) by the session's muted-status removal matching.
diesel::table! {
    app_state_keys (key_id, device_id) {
        key_id -> Binary,
        key_data -> Binary,
        device_id -> Integer,
    }
}

diesel::table! {
    message_identity_repair_state (device_id) {
        device_id -> Integer,
        mapping_revision -> BigInt,
        repaired_revision -> BigInt,
        full_repair_pending -> Bool,
    }
}

diesel::table! {
    message_identity_repair_pending (device_id, lid) {
        device_id -> Integer,
        lid -> Text,
    }
}

diesel::table! {
    contact_name_removals (device_id, jid) {
        device_id -> Integer,
        jid -> Text,
    }
}

diesel::table! {
    status_mutes (device_id, jid) {
        device_id -> Integer,
        jid -> Text,
        in_snapshot -> Integer,
        muted -> Integer,
        decided_at_ms -> BigInt,
    }
}

diesel::table! {
    group_tick_repairs (device_id, chat_jid) {
        device_id -> Integer,
        chat_jid -> Text,
    }
}

diesel::table! {
    status_mute_seeded (device_id) {
        device_id -> Integer,
    }
}

diesel::table! {
    avatar_descriptors (device_id, jid) {
        device_id -> Integer,
        jid -> Text,
        picture_id -> Text,
        cache_key -> Text,
        updated_at_ms -> BigInt,
        seq -> BigInt,
    }
}

diesel::allow_tables_to_appear_in_same_query!(
    offline_receipts,
    chats,
    messages,
    reactions,
    contacts,
    contact_labels,
    message_receipts,
    message_identity_repair_state,
    message_identity_repair_pending,
    contact_name_removals,
    status_mutes,
    status_mute_seeded,
    app_state_keys
);

diesel::table! {
    audio_played_pending (device_id, chat_jid, msg_id, author_jid) {
        device_id -> Integer,
        chat_jid -> Text,
        msg_id -> Text,
        author_jid -> Text,
        received_at_ms -> BigInt,
        ambiguous -> Bool,
    }
}

diesel::table! {
    offline_receipts (device_id, chat_jid, msg_id, user_jid, receipt_type) {
        device_id -> Integer,
        chat_jid -> Text,
        msg_id -> Text,
        user_jid -> Text,
        receipt_type -> Integer,
        ts_ms -> BigInt,
        received_at_ms -> BigInt,
    }
}
