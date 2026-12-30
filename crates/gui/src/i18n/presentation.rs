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
            return "você".to_owned();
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

    pub fn membership(self, event: &GroupMembership) -> String {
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

/// The number of a noun: one, or how many.
fn counted(count: u64, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// The same in Arabic, which has words of their own for one and two, and
/// another form for a few than for many.
fn counted_in_arabic(count: u64, [one, two, few, many]: [&str; 4]) -> String {
    match (count, count % 100) {
        (1, _) => one.to_owned(),
        (2, _) => two.to_owned(),
        (_, 3..=10) => format!("{count} {few}"),
        _ => format!("{count} {many}"),
    }
}

/// Seconds as they are said: under a minute, minutes, or hours and minutes,
/// to the nearest minute.
enum Length {
    Seconds(u64),
    Minutes(u64),
    Hours(u64, u64),
}

impl Length {
    fn of(seconds: u64) -> Self {
        let minutes = seconds.saturating_add(30) / 60;
        match (seconds, minutes) {
            (..60, _) => Self::Seconds(seconds),
            (_, ..60) => Self::Minutes(minutes),
            _ => Self::Hours(minutes / 60, minutes % 60),
        }
    }
}

impl Language {
    /// "1 call", "3 calls".
    pub fn call_count(self, count: usize) -> String {
        let (one, many) = match self {
            Self::English => ("call", "calls"),
            Self::Portuguese => ("chamada", "chamadas"),
            Self::Hindi => ("कॉल", "कॉल"),
            Self::Arabic => {
                let call = ["مكالمة واحدة", "مكالمتان", "مكالمات", "مكالمة"];
                return counted_in_arabic(count as u64, call);
            }
            Self::French => ("appel", "appels"),
            Self::Italian => ("chiamata", "chiamate"),
            Self::Spanish => ("llamada", "llamadas"),
            Self::German => ("Anruf", "Anrufe"),
            Self::Japanese => ("件の通話", "件の通話"),
            Self::Chinese => ("个通话", "个通话"),
            Self::Bengali => ("টি কল", "টি কল"),
        };
        counted(count as u64, one, many)
    }

    /// How long a call lasted, short: "38 s", "9 min", "1 h 12 min". Not
    /// `9:12`, which beside a time of day reads as another one.
    pub fn call_length(self, seconds: u64) -> String {
        let (second, minute, hour) = match self {
            Self::English
            | Self::Portuguese
            | Self::French
            | Self::Italian
            | Self::Spanish
            | Self::German => ("s", "min", "h"),
            Self::Hindi => ("से॰", "मि॰", "घं॰"),
            Self::Arabic => ("ث", "د", "س"),
            Self::Japanese => ("秒", "分", "時間"),
            Self::Chinese => ("秒", "分钟", "小时"),
            Self::Bengali => ("সে.", "মি.", "ঘ."),
        };
        match Length::of(seconds) {
            Length::Seconds(seconds) => format!("{seconds} {second}"),
            Length::Minutes(minutes) => format!("{minutes} {minute}"),
            Length::Hours(hours, 0) => format!("{hours} {hour}"),
            Length::Hours(hours, minutes) => format!("{hours} {hour} {minutes} {minute}"),
        }
    }

    /// The same in whole words, for a screen reader.
    pub fn call_length_spoken(self, seconds: u64) -> String {
        let [second, minute, hour] = match self {
            Self::English => [
                ("second", "seconds"),
                ("minute", "minutes"),
                ("hour", "hours"),
            ],
            Self::Portuguese => [
                ("segundo", "segundos"),
                ("minuto", "minutos"),
                ("hora", "horas"),
            ],
            Self::Hindi => [("सेकंड", "सेकंड"), ("मिनट", "मिनट"), ("घंटा", "घंटे")],
            Self::Arabic => return Self::arabic_length(seconds),
            Self::French => [
                ("seconde", "secondes"),
                ("minute", "minutes"),
                ("heure", "heures"),
            ],
            Self::Italian => [("secondo", "secondi"), ("minuto", "minuti"), ("ora", "ore")],
            Self::Spanish => [
                ("segundo", "segundos"),
                ("minuto", "minutos"),
                ("hora", "horas"),
            ],
            Self::German => [
                ("Sekunde", "Sekunden"),
                ("Minute", "Minuten"),
                ("Stunde", "Stunden"),
            ],
            Self::Japanese => [("秒", "秒"), ("分", "分"), ("時間", "時間")],
            Self::Chinese => [("秒", "秒"), ("分钟", "分钟"), ("小时", "小时")],
            Self::Bengali => [("সেকেন্ড", "সেকেন্ড"), ("মিনিট", "মিনিট"), ("ঘণ্টা", "ঘণ্টা")],
        };
        let say = |count, (one, many): (&str, &str)| counted(count, one, many);
        match Length::of(seconds) {
            Length::Seconds(seconds) => say(seconds, second),
            Length::Minutes(minutes) => say(minutes, minute),
            Length::Hours(hours, 0) => say(hours, hour),
            Length::Hours(hours, minutes) => {
                let and = match self {
                    Self::Portuguese | Self::Italian => " e ",
                    Self::French => " et ",
                    Self::Spanish => " y ",
                    Self::German => " und ",
                    _ => " ",
                };
                format!("{}{and}{}", say(hours, hour), say(minutes, minute))
            }
        }
    }

    fn arabic_length(seconds: u64) -> String {
        let second = ["ثانية واحدة", "ثانيتان", "ثوانٍ", "ثانية"];
        let minute = ["دقيقة واحدة", "دقيقتان", "دقائق", "دقيقة"];
        let hour = ["ساعة واحدة", "ساعتان", "ساعات", "ساعة"];
        match Length::of(seconds) {
            Length::Seconds(seconds) => counted_in_arabic(seconds, second),
            Length::Minutes(minutes) => counted_in_arabic(minutes, minute),
            Length::Hours(hours, 0) => counted_in_arabic(hours, hour),
            Length::Hours(hours, minutes) => format!(
                "{} و{}",
                counted_in_arabic(hours, hour),
                counted_in_arabic(minutes, minute)
            ),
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

    #[test]
    fn a_call_lasts_seconds_minutes_or_hours() {
        for (seconds, expected) in [
            (1, "1 s"),
            (38, "38 s"),
            (59, "59 s"),
            (60, "1 min"),
            (89, "1 min"),
            (90, "2 min"),
            (24 * 60, "24 min"),
            (3_569, "59 min"),
            (3_570, "1 h"),
            (3_600, "1 h"),
            (72 * 60, "1 h 12 min"),
            (7_190, "2 h"),
        ] {
            assert_eq!(Language::English.call_length(seconds), expected);
        }
        assert_eq!(Language::Hindi.call_length(540), "9 मि॰");
    }

    #[test]
    fn calls_and_lengths_have_their_plurals() {
        for (language, one, many, length) in [
            (Language::English, "1 call", "3 calls", "1 hour 2 minutes"),
            (
                Language::Portuguese,
                "1 chamada",
                "3 chamadas",
                "1 hora e 2 minutos",
            ),
            (Language::Hindi, "1 कॉल", "3 कॉल", "1 घंटा 2 मिनट"),
            (
                Language::Arabic,
                "مكالمة واحدة",
                "3 مكالمات",
                "ساعة واحدة ودقيقتان",
            ),
            (
                Language::German,
                "1 Anruf",
                "3 Anrufe",
                "1 Stunde und 2 Minuten",
            ),
            (
                Language::Japanese,
                "1 件の通話",
                "3 件の通話",
                "1 時間 2 分",
            ),
        ] {
            assert_eq!(language.call_count(1), one);
            assert_eq!(language.call_count(3), many);
            assert_eq!(language.call_length_spoken(62 * 60), length);
        }
        assert_eq!(Language::English.call_length_spoken(60), "1 minute");
        assert_eq!(Language::Portuguese.call_length_spoken(1), "1 segundo");
        assert_eq!(Language::Arabic.call_count(2), "مكالمتان");
        assert_eq!(Language::Arabic.call_count(11), "11 مكالمة");
        assert_eq!(Language::Arabic.call_count(103), "103 مكالمات");
    }
}
