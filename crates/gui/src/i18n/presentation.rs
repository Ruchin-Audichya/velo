//! Localized projections of domain facts. Stored messages and wire types stay unchanged.
use super::Language;
use velo_core::{
    CallOutcome, CallRecord, ComposingKind, GroupMembership, MembershipAction, NoticeParticipant,
    QuotedKind, QuotedMessage, TypingSummary, format_duration,
};

impl Language {
    /// Faults currently carry developer-owned static prose rather than a kind.
    /// Unknown future faults retain their original text as an English fallback.
    pub fn fault_labels(self, fault: &velo_core::Fault) -> (&'static str, &'static str) {
        use super::TextKey;
        match fault.headline {
            "Can't reach WhatsApp" => (
                self.text(TextKey::FaultUnreachableTitle),
                self.text(TextKey::FaultUnreachableBody),
            ),
            "Reconnecting to the background service" => (
                self.text(TextKey::FaultFellBehindTitle),
                self.text(TextKey::FaultFellBehindBody),
            ),
            "This window cannot read what the background service sent" => (
                self.text(TextKey::FaultOversizedTitle),
                self.text(TextKey::FaultOversizedBody),
            ),
            "This window and the background service disagree" => (
                self.text(TextKey::FaultMismatchedTitle),
                self.text(TextKey::FaultMismatchedBody),
            ),
            _ => (fault.headline, fault.body),
        }
    }

    pub fn log_note(self, level: velo_core::LogLevel) -> &'static str {
        use super::TextKey;
        use velo_core::LogLevel;
        self.text(match level {
            LogLevel::Off => TextKey::LogOffNote,
            LogLevel::Error => TextKey::LogErrorNote,
            LogLevel::Warn => TextKey::LogWarnNote,
            LogLevel::Info => TextKey::LogInfoNote,
            LogLevel::Debug => TextKey::LogDebugNote,
            LogLevel::Trace => TextKey::LogTraceNote,
        })
    }

    pub fn outgoing_status(self, state: velo_core::OutgoingCallState) -> &'static str {
        use super::TextKey;
        use velo_core::OutgoingCallState;
        self.text(match state {
            OutgoingCallState::Initiating => TextKey::OutgoingCalling,
            OutgoingCallState::Ringing => TextKey::OutgoingRinging,
            OutgoingCallState::Connected => TextKey::OutgoingConnected,
            OutgoingCallState::Declined => TextKey::CallDeclined,
            OutgoingCallState::Timeout => TextKey::NoAnswer,
        })
    }

    pub fn quote_author(self, quoted: &QuotedMessage, sender_is_self: bool) -> &str {
        if sender_is_self {
            self.text(super::TextKey::You)
        } else if quoted.sender_name.is_empty() {
            self.text(super::TextKey::Message)
        } else {
            &quoted.sender_name
        }
    }

    pub fn typing(self, summary: &TypingSummary, is_group: bool, compact: bool) -> String {
        // One writer, several, one recording, several recording.
        let words = match self {
            Language::Portuguese => [
                "está digitando",
                "estão digitando",
                "está gravando áudio",
                "estão gravando áudio",
            ],
            Language::Hindi => [
                "लिख रहे हैं",
                "लिख रहे हैं",
                "ऑडियो रिकॉर्ड कर रहे हैं",
                "ऑडियो रिकॉर्ड कर रहे हैं",
            ],
            Language::Arabic => ["يكتب", "يكتبون", "يسجّل صوتًا", "يسجّلون صوتًا"],
            Language::French => [
                "est en train d’écrire",
                "sont en train d’écrire",
                "enregistre un audio",
                "enregistrent un audio",
            ],
            Language::Italian => [
                "sta scrivendo",
                "stanno scrivendo",
                "sta registrando un audio",
                "stanno registrando un audio",
            ],
            Language::Spanish => [
                "está escribiendo",
                "están escribiendo",
                "está grabando un audio",
                "están grabando un audio",
            ],
            Language::German => [
                "schreibt",
                "schreiben",
                "nimmt Audio auf",
                "nehmen Audio auf",
            ],
            Language::Japanese => ["入力中", "入力中", "録音中", "録音中"],
            Language::Chinese => ["正在输入", "正在输入", "正在录音", "正在录音"],
            Language::Polish => ["pisze", "piszą", "nagrywa audio", "nagrywają audio"],
            Language::Turkish => ["yazıyor", "yazıyor", "ses kaydediyor", "ses kaydediyor"],
            // English, and any language with no words of its own here yet.
            _ => {
                return if compact {
                    summary.compact_label(is_group)
                } else {
                    summary.label()
                };
            }
        };
        let recording = matches!(summary.kind, ComposingKind::Audio);
        let verb = words[usize::from(recording) * 2 + usize::from(summary.total != 1)];
        if !is_group {
            return format!("{verb}…");
        }
        let mut names = summary.names().collect::<Vec<_>>().join(", ");
        if summary.overflow() > 0 {
            names.push_str(&format!(" +{}", summary.overflow()));
        }
        format!("{names} {verb}{}", if compact { "…" } else { "" })
    }

    pub fn call_title(self, record: &CallRecord) -> String {
        if self == Language::English {
            return record.title();
        }
        if self != Language::Portuguese {
            use super::TextKey;
            let plain = self.text(if record.is_video {
                TextKey::VideoCall
            } else {
                TextKey::VoiceCall
            });
            return match (record.outcome, record.is_outgoing, record.is_video) {
                (CallOutcome::Missed, false, true) => {
                    self.text(TextKey::MissedVideoCall).to_owned()
                }
                (CallOutcome::Missed, false, false) => {
                    self.text(TextKey::MissedVoiceCall).to_owned()
                }
                (CallOutcome::Missed, true, _) => {
                    format!("{plain} · {}", self.text(TextKey::NoAnswer))
                }
                _ => plain.to_owned(),
            };
        }
        match (record.is_video, record.outcome, record.is_outgoing) {
            (true, CallOutcome::Missed, false) => "Chamada de vídeo perdida",
            (false, CallOutcome::Missed, false) => "Chamada de voz perdida",
            (true, CallOutcome::Missed, true) => "Chamada de vídeo, sem resposta",
            (false, CallOutcome::Missed, true) => "Chamada de voz, sem resposta",
            (true, _, _) => "Chamada de vídeo",
            (false, _, _) => "Chamada de voz",
        }
        .to_owned()
    }

    pub fn call_summary(self, record: &CallRecord) -> String {
        let title = self.call_title(record);
        match record.outcome {
            CallOutcome::Completed(secs) => format!("{title} · {}", format_duration(secs)),
            _ => title,
        }
    }

    pub fn call_detail(self, record: &CallRecord) -> String {
        if self == Language::English {
            return record.detail();
        }
        if self != Language::Portuguese {
            use super::TextKey;
            return match record.outcome {
                CallOutcome::Completed(secs) => format_duration(secs),
                CallOutcome::Missed => self.text(TextKey::CallBack).to_owned(),
                CallOutcome::Declined => self.text(TextKey::OutcomeDeclined).to_owned(),
            };
        }
        let direction = if record.is_outgoing {
            "realizada"
        } else {
            "recebida"
        };
        match record.outcome {
            CallOutcome::Completed(secs) => format!("{direction} · {}", format_duration(secs)),
            CallOutcome::Missed => "toque para retornar a chamada".to_owned(),
            CallOutcome::Declined => format!("{direction} · recusada"),
        }
    }

    pub fn quoted_kind(self, kind: QuotedKind) -> &'static str {
        match kind {
            QuotedKind::Image => self.text(super::TextKey::Photo),
            QuotedKind::Video => self.text(super::TextKey::Video),
            QuotedKind::Audio => self.text(super::TextKey::VoiceMessage),
            QuotedKind::Document => self.text(super::TextKey::Document),
            QuotedKind::Sticker => self.text(super::TextKey::StickerText),
            QuotedKind::Poll => self.text(super::TextKey::AttachPoll),
        }
    }

    /// The line under the name of whoever is quoted. Never empty: an original
    /// nobody knows anything about is still a message.
    pub fn quoted_summary(self, preview: &str, kind: Option<QuotedKind>) -> &str {
        if preview == velo_core::DELETED_PLACEHOLDER {
            return self.text(super::TextKey::MessageDeleted);
        }
        if !preview.trim().is_empty() {
            return preview;
        }
        kind.map_or_else(
            || self.text(super::TextKey::Message),
            |kind| self.quoted_kind(kind),
        )
    }

    fn participant(self, person: &NoticeParticipant) -> String {
        if person.is_self {
            return match self {
                Language::Polish => "Ty",
                Language::Turkish => "Siz",
                _ => "você",
            }
            .to_owned();
        }
        if let Some(name) = person
            .label
            .as_deref()
            .or(person.offered_name.as_deref())
            .filter(|name| !name.trim().is_empty())
        {
            return name.to_owned();
        }
        let fallback = person.fallback_label();
        if fallback == "Unknown contact" {
            self.text(super::TextKey::UnknownContact).to_owned()
        } else {
            fallback
        }
    }

    /// The name of a month after a day number, where it differs from the name
    /// on its own: Polish says "marzec 2027" but "14 marca 2027".
    pub fn month_in_date(self, index: u32) -> Option<&'static str> {
        const POLISH: [&str; 12] = [
            "stycznia",
            "lutego",
            "marca",
            "kwietnia",
            "maja",
            "czerwca",
            "lipca",
            "sierpnia",
            "września",
            "października",
            "listopada",
            "grudnia",
        ];
        match self {
            Language::Polish => POLISH.get(index as usize).copied(),
            _ => None,
        }
    }

    /// Polish verbs have a gender that Velo does not know, so both endings are
    /// written, and the names follow a colon to stay in their own form.
    fn polish_membership(self, event: &GroupMembership) -> String {
        let actor = event.actor.as_ref();
        let by_self = actor.is_some_and(|actor| actor.is_self);
        let who = actor.map_or_else(|| "Ktoś".to_owned(), |person| self.participant(person));
        if event.action == MembershipAction::Remove
            && event.participants.len() == 1
            && actor.is_some_and(|actor| actor.same_person(&event.participants[0]))
        {
            return if by_self {
                "Opuściłeś(-aś) grupę".to_owned()
            } else {
                format!("{who} opuścił(a) grupę")
            };
        }
        let names = match event.participants.as_slice() {
            [] => "ktoś".to_owned(),
            [one] => self.participant(one),
            [one, two] => format!("{} i {}", self.participant(one), self.participant(two)),
            [one, rest @ ..] => format!(
                "{} i jeszcze inne osoby: {}",
                self.participant(one),
                rest.len()
            ),
        };
        let (own, other) = match event.action {
            MembershipAction::Add => ("Dodałeś(-aś)", "dodał(a)"),
            MembershipAction::Remove => ("Usunąłeś(-ęłaś)", "usunął(-ęła)"),
            MembershipAction::Promote => (
                "Mianowałeś(-aś) administratorem",
                "mianował(a) administratorem",
            ),
            MembershipAction::Demote => (
                "Odebrałeś(-aś) rolę administratora",
                "odebrał(a) rolę administratora",
            ),
        };
        if by_self {
            format!("{own}: {names}")
        } else {
            format!("{who} {other}: {names}")
        }
    }

    /// A Turkish object takes an ending that depends on how the name sounds, so
    /// the names follow a colon to stay as they are.
    fn turkish_membership(self, event: &GroupMembership) -> String {
        let actor = event.actor.as_ref();
        let by_self = actor.is_some_and(|actor| actor.is_self);
        let who = actor.map_or_else(|| "Birisi".to_owned(), |person| self.participant(person));
        if event.action == MembershipAction::Remove
            && event.participants.len() == 1
            && actor.is_some_and(|actor| actor.same_person(&event.participants[0]))
        {
            return if by_self {
                "Gruptan çıktınız".to_owned()
            } else {
                format!("{who} gruptan çıktı")
            };
        }
        let names = match event.participants.as_slice() {
            [] => "birisi".to_owned(),
            [one] => self.participant(one),
            [one, two] => format!("{} ve {}", self.participant(one), self.participant(two)),
            [one, rest @ ..] => format!("{} ve {} kişi daha", self.participant(one), rest.len()),
        };
        let (own, other) = match event.action {
            MembershipAction::Add => ("Gruba eklediniz", "gruba ekledi"),
            MembershipAction::Remove => ("Gruptan çıkardınız", "gruptan çıkardı"),
            MembershipAction::Promote => ("Yönetici yaptınız", "yönetici yaptı"),
            MembershipAction::Demote => ("Yöneticilikten çıkardınız", "yöneticilikten çıkardı"),
        };
        if by_self {
            format!("{own}: {names}")
        } else {
            format!("{who} {other}: {names}")
        }
    }

    pub fn membership(self, event: &GroupMembership) -> String {
        if self == Language::Polish {
            return self.polish_membership(event);
        }
        if self == Language::Turkish {
            return self.turkish_membership(event);
        }
        if self != Language::Portuguese {
            return event.summary();
        }
        let who = event
            .actor
            .as_ref()
            .map(|person| {
                if person.is_self {
                    "Você".to_owned()
                } else {
                    self.participant(person)
                }
            })
            .unwrap_or_else(|| "Alguém".to_owned());
        if event.action == MembershipAction::Remove
            && event.participants.len() == 1
            && event
                .actor
                .as_ref()
                .is_some_and(|actor| actor.same_person(&event.participants[0]))
        {
            return format!("{who} saiu");
        }
        let names = match event.participants.as_slice() {
            [] => "alguém".to_owned(),
            [one] => self.participant(one),
            [one, two] => format!("{} e {}", self.participant(one), self.participant(two)),
            [one, rest @ ..] => format!("{} e mais {} pessoas", self.participant(one), rest.len()),
        };
        match event.action {
            MembershipAction::Add => format!("{who} adicionou {names}"),
            MembershipAction::Remove => format!("{who} removeu {names}"),
            MembershipAction::Promote => {
                let role = if event.participants.len() > 1 {
                    "administradores"
                } else {
                    "administrador"
                };
                format!("{who} promoveu {names} a {role}")
            }
            MembershipAction::Demote => {
                format!("{who} removeu a função de administrador de {names}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use velo_core::Typist;

    #[test]
    fn every_outgoing_call_state_uses_the_selected_language() {
        use velo_core::OutgoingCallState::*;
        for (state, english, portuguese) in [
            (Initiating, "calling", "chamando"),
            (Ringing, "ringing", "tocando"),
            (Connected, "connected", "conectada"),
            (Declined, "call declined", "chamada recusada"),
            (Timeout, "no answer", "sem resposta"),
        ] {
            assert_eq!(Language::English.outgoing_status(state), english);
            assert_eq!(Language::Portuguese.outgoing_status(state), portuguese);
        }
    }

    #[test]
    fn quote_authorship_is_localized_from_identity_not_a_saved_label() {
        let mut quote = QuotedMessage {
            message_id: "synthetic".into(),
            sender: "1@s.whatsapp.net".into(),
            sender_name: "Account owner".into(),
            preview: String::new(),
            kind: None,
            from_status: false,
            from_chat: None,
        };
        assert_eq!(Language::Portuguese.quote_author(&quote, true), "Você");
        assert_eq!(Language::English.quote_author(&quote, true), "You");
        assert_eq!(quote.sender_name, "Account owner");
        quote.sender_name = "Você".into();
        assert_eq!(Language::English.quote_author(&quote, false), "Você");
        assert_eq!(Language::Portuguese.quote_author(&quote, false), "Você");
    }

    #[test]
    fn translated_faults_follow_the_domain_constructors() {
        use velo_core::Fault;
        for fault in [
            Fault::unreachable("synthetic"),
            Fault::fell_behind("synthetic"),
            Fault::oversized("synthetic"),
            Fault::mismatched("synthetic"),
        ] {
            assert_eq!(
                Language::English.fault_labels(&fault),
                (fault.headline, fault.body)
            );
            let (headline, body) = Language::Portuguese.fault_labels(&fault);
            assert_ne!(headline, fault.headline);
            assert_ne!(body, fault.body);
        }
        let unknown = Fault {
            headline: "A future failure",
            body: "Keep this fallback",
            detail: String::new(),
            recovery: velo_core::Recovery::Nothing,
        };
        assert_eq!(
            Language::Portuguese.fault_labels(&unknown),
            (unknown.headline, unknown.body)
        );
    }

    #[test]
    fn diagnostic_guidance_tracks_every_log_level() {
        for level in velo_core::LogLevel::ALL {
            assert_eq!(Language::English.log_note(level), level.note());
            assert_ne!(Language::Portuguese.log_note(level), level.note());
        }
    }

    #[test]
    fn typing_covers_audio_plural_and_overflow_without_changing_names() {
        let mut summary = TypingSummary {
            typists: vec![Typist {
                jid: "peer@example.invalid".into(),
                name: "Photo".into(),
            }],
            total: 1,
            kind: ComposingKind::Text,
        };
        assert_eq!(Language::English.typing(&summary, false, true), "typing…");
        assert_eq!(
            Language::Bengali.typing(&summary, false, true),
            Language::English.typing(&summary, false, true)
        );
        assert_eq!(Language::Hindi.typing(&summary, false, true), "लिख रहे हैं…");
        assert_eq!(
            Language::Portuguese.typing(&summary, false, true),
            "está digitando…"
        );
        assert_eq!(
            Language::Portuguese.typing(&summary, true, false),
            "Photo está digitando"
        );
        summary.kind = ComposingKind::Audio;
        summary.total = 2;
        assert_eq!(
            Language::Portuguese.typing(&summary, true, true),
            "Photo +1 estão gravando áudio…"
        );
        assert_eq!(
            Language::Hindi.typing(&summary, true, true),
            "Photo +1 ऑडियो रिकॉर्ड कर रहे हैं…"
        );
    }

    #[test]
    fn polish_has_its_own_typing_dates_and_group_notices() {
        let mut summary = TypingSummary {
            typists: vec![Typist {
                jid: "peer@example.invalid".into(),
                name: "Ola".into(),
            }],
            total: 1,
            kind: ComposingKind::Text,
        };
        assert_eq!(Language::parse("pl-PL"), Language::Polish);
        assert_eq!(Language::Polish.typing(&summary, false, true), "pisze…");
        summary.total = 2;
        assert_eq!(
            Language::Polish.typing(&summary, true, false),
            "Ola +1 piszą"
        );
        assert_eq!(Language::Polish.month_in_date(2), Some("marca"));
        assert_eq!(Language::English.month_in_date(2), None);
        let person = NoticeParticipant {
            jid: "10000000001@s.whatsapp.net".into(),
            phone_jid: None,
            lid: None,
            offered_name: None,
            label: Some("Ola".into()),
            is_self: false,
            canonical_jid: None,
        };
        let mut event = GroupMembership {
            action: MembershipAction::Add,
            actor: Some(person.clone()),
            participants: vec![person],
        };
        assert_eq!(Language::Polish.membership(&event), "Ola dodał(a): Ola");
        event.actor.as_mut().unwrap().is_self = true;
        assert_eq!(Language::Polish.membership(&event), "Dodałeś(-aś): Ola");
        event.action = MembershipAction::Remove;
        event.actor = Some(event.participants[0].clone());
        assert_eq!(Language::Polish.membership(&event), "Ola opuścił(a) grupę");
    }

    #[test]
    fn turkish_has_its_own_typing_and_group_notices() {
        let mut summary = TypingSummary {
            typists: vec![Typist {
                jid: "peer@example.invalid".into(),
                name: "Deniz".into(),
            }],
            total: 1,
            kind: ComposingKind::Text,
        };
        assert_eq!(Language::parse("tr-TR"), Language::Turkish);
        assert_eq!(Language::Turkish.typing(&summary, false, true), "yazıyor…");
        summary.total = 2;
        assert_eq!(
            Language::Turkish.typing(&summary, true, false),
            "Deniz +1 yazıyor"
        );
        let person = NoticeParticipant {
            jid: "10000000001@s.whatsapp.net".into(),
            phone_jid: None,
            lid: None,
            offered_name: None,
            label: Some("Deniz".into()),
            is_self: false,
            canonical_jid: None,
        };
        let mut event = GroupMembership {
            action: MembershipAction::Add,
            actor: Some(person.clone()),
            participants: vec![person],
        };
        assert_eq!(
            Language::Turkish.membership(&event),
            "Deniz gruba ekledi: Deniz"
        );
        event.actor.as_mut().unwrap().is_self = true;
        assert_eq!(
            Language::Turkish.membership(&event),
            "Gruba eklediniz: Deniz"
        );
        event.action = MembershipAction::Remove;
        event.actor = Some(event.participants[0].clone());
        assert_eq!(Language::Turkish.membership(&event), "Deniz gruptan çıktı");
    }

    #[test]
    fn call_records_cover_outcomes_and_direction() {
        let mut record = CallRecord {
            is_video: false,
            is_outgoing: false,
            outcome: CallOutcome::Missed,
        };
        assert_eq!(Language::English.call_title(&record), record.title());
        assert_eq!(
            Language::Portuguese.call_summary(&record),
            "Chamada de voz perdida"
        );
        record.is_outgoing = true;
        record.is_video = true;
        assert_eq!(
            Language::Portuguese.call_title(&record),
            "Chamada de vídeo, sem resposta"
        );
        record.outcome = CallOutcome::Completed(65);
        assert_eq!(
            Language::Portuguese.call_summary(&record),
            "Chamada de vídeo · 1:05"
        );
        assert_eq!(
            Language::Portuguese.call_detail(&record),
            "realizada · 1:05"
        );
        record.outcome = CallOutcome::Declined;
        assert_eq!(
            Language::Portuguese.call_detail(&record),
            "realizada · recusada"
        );
    }

    #[test]
    fn a_quote_has_a_line_in_every_language() {
        let kinds = [
            None,
            Some(QuotedKind::Image),
            Some(QuotedKind::Video),
            Some(QuotedKind::Audio),
            Some(QuotedKind::Document),
            Some(QuotedKind::Sticker),
            Some(QuotedKind::Poll),
        ];
        for &language in Language::ALL {
            for kind in kinds {
                for preview in ["", " \n", velo_core::DELETED_PLACEHOLDER] {
                    let line = language.quoted_summary(preview, kind);
                    assert!(!line.trim().is_empty(), "{language:?} {kind:?}");
                    assert_ne!(line, velo_core::DELETED_PLACEHOLDER);
                }
            }
        }
        assert_eq!(
            Language::Portuguese.quoted_summary("", Some(QuotedKind::Poll)),
            "Enquete"
        );
        assert_eq!(
            Language::English.quoted_summary("Which day?", Some(QuotedKind::Poll)),
            "Which day?"
        );
    }

    #[test]
    fn captions_and_contact_names_are_never_used_as_translation_keys() {
        let mut quote = QuotedMessage {
            message_id: "synthetic".into(),
            sender: "peer@example.invalid".into(),
            sender_name: "You".into(),
            preview: "Photo".into(),
            kind: Some(QuotedKind::Image),
            from_status: false,
            from_chat: None,
        };
        let summary = |language: Language, quote: &QuotedMessage| {
            language
                .quoted_summary(&quote.preview, quote.kind)
                .to_owned()
        };
        assert_eq!(summary(Language::Portuguese, &quote), "Photo");
        quote.preview.clear();
        assert_eq!(summary(Language::Portuguese, &quote), "Foto");
        assert_eq!(summary(Language::English, &quote), "Photo");
        let person = NoticeParticipant {
            jid: "peer@example.invalid".into(),
            phone_jid: None,
            lid: None,
            offered_name: None,
            label: Some("You".into()),
            is_self: false,
            canonical_jid: None,
        };
        let mut event = GroupMembership {
            action: MembershipAction::Add,
            actor: Some(person.clone()),
            participants: vec![person],
        };
        assert_eq!(Language::Portuguese.membership(&event), "You adicionou You");
        event.actor.as_mut().unwrap().is_self = true;
        event.participants[0].label = None;
        assert_eq!(
            Language::Portuguese.membership(&event),
            "Você adicionou Contato desconhecido"
        );
    }
}
