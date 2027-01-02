        });
    }

    // Check for existing message with same msg_id, chat_jid, from_me, and sender_jid
    // to prevent duplicates when the same message arrives from different devices
    // but allow different senders to have messages with the same msg_id in the same chat
    let existing_any = dsl::messages
        .filter(dsl::device_id.eq(device_id))
        .filter(dsl::chat_jid.eq(new.chat_jid))
        .filter(dsl::msg_id.eq(new.msg_id))
        .filter(dsl::from_me.eq(new.from_me))
        .filter(dsl::sender_jid.eq(&sender))
        .select((
            dsl::id,
            dsl::kind,
            dsl::text_content,
            dsl::proto,
            dsl::proto_codec,
        ))
        .first::<(i64, String, Option<String>, Option<Vec<u8>>, i32)>(conn)
        .optional()?;

    if let Some((_existing_id, existing_kind, existing_text, existing_proto, existing_codec)) =
        existing_any
    {
        // If content matches, skip insertion to prevent duplicates
        let content_matches = existing_kind == new.kind
            && existing_text.as_deref() == new.text
            && existing_proto.as_deref() == new.proto.as_deref()
            && existing_codec == new.proto_codec;

        if content_matches {
            return Ok(StoredRow::Skipped);
        }
        // If content differs, fall through to insert (might be a different message with same ID)
    }

    let inserted = diesel::insert_into(dsl::messages)
        .values((
            dsl::device_id.eq(device_id),
            dsl::chat_jid.eq(new.chat_jid),
            dsl::msg_id.eq(new.msg_id),
            dsl::sender_jid.eq(&sender),
            dsl::from_me.eq(new.from_me),
            dsl::timestamp_ms.eq(new.timestamp_ms),
            dsl::kind.eq(new.kind),
            dsl::text_content.eq(new.text),
            dsl::proto.eq(new.proto),
            dsl::proto_codec.eq(new.proto_codec),
            dsl::status.eq(new.status),
            dsl::starred.eq(new.starred),
        ))
        .on_conflict_do_nothing()
        .execute(conn)?
        > 0;
    Ok(if inserted {
        StoredRow::Inserted
    } else {
        StoredRow::Skipped
    })
}

pub(crate) type MessageRowFilter<'a> = diesel::dsl::Filter<
    schema::messages::table,
    diesel::dsl::And<
        diesel::dsl::And<
            diesel::dsl::Eq<schema::messages::device_id, i32>,
            diesel::dsl::Eq<schema::messages::chat_jid, &'a str>,
        >,
        diesel::dsl::Eq<schema::messages::msg_id, &'a str>,
    >,
>;

pub(crate) fn message_row<'a>(
    device_id: i32,
    chat: &'a str,
    msg_id: &'a str,
) -> MessageRowFilter<'a> {
    schema::messages::table.filter(
        schema::messages::device_id
            .eq(device_id)
            .and(schema::messages::chat_jid.eq(chat))
            .and(schema::messages::msg_id.eq(msg_id)),
    )
}
