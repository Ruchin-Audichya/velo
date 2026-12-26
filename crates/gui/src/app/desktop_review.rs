//! Desktop rendering fixture with synthetic chats. No daemon connection.
//! Compare fixed-size captures with VELO_REVIEW_FONT set to an installed
//! family. Leave it unset for the production default. VELO_REVIEW_MIXED=1
//! exercises script fallback; VELO_REVIEW_MESSAGE_SCALE uses percentages.
use super::*;
use crate::theme::{self, Preset, ThemeSettings};
use gpui::{Bounds, WindowBounds, WindowOptions, px, size};

const CHATS: [(&str, &str); 8] = [
    ("Mira", "See you at the studio!"),
    ("North Loop", "The map looks good."),
    ("Studio Eight", "New sketches are ready."),
    ("Kai", "Can you bring the camera?"),
    ("Weekend hikes", "Two more seats left"),
    ("Arun", "Sent the guest list"),
    ("Design notes", "Try the blue version"),
    ("Book club", "Saturday works for me."),
];

const STUDIO: &[&str] = &[
    "How is the exhibition coming along?",
    "Almost ready! We finished hanging the prints this morning.",
    "I can help with the lighting. What time should I arrive?",
    "Around four would be perfect. The sun comes through the west windows just before five.",
    "Great, I’ll bring the small tripod.",
    "Thank you! I’ll leave the side door open.",
];

/// Right-to-left paragraphs with numbers, links, Latin words and long wraps.
const ARABIC: &[&str] = &[
    "كيف تسير التحضيرات للمعرض؟",
    "جاهزون تقريبًا! انتهينا من تعليق اللوحات هذا الصباح، وبقي أن نختار مكان الإضاءة قبل وصول الضيوف.",
    "I'll bring the tripod. مرحبا",
    "سنلتقي في المعرض الساعة 4:30 مساءً، ورابط الخريطة https://example.invalid/map ولا تنس *الحامل*.",
    "تمام، see you at four 👋",
    "שלום, ניפגש בשעה 16:00 ליד הכניסה הצפונית של הגלריה.",
];

const MIXED: &[&str] = &[
    "How is the exhibition coming along?",
    "प्रदर्शनी की तैयारी पूरी है। कल शाम 4 बजे मिलते हैं!",
    "Ótimo! Vou levar a câmera e o tripé.",
    "سنلتقي في المعرض الساعة ٤ مساءً.",
    "明日の展示会で会いましょう。📷",
    "ठीक है, see you at 4:00 👋🏽",
];

fn review_settings() -> ThemeSettings {
    let preset = if let Ok(id) = std::env::var("VELO_REVIEW_PRESET") {
        id.parse::<Preset>().expect("review preset")
    } else if std::env::var_os("VELO_REVIEW_LIGHT").is_some() {
        Preset::ClassicLight
    } else {
        Preset::ClassicDark
    };
    let message_scale = std::env::var("VELO_REVIEW_MESSAGE_SCALE")
        .map_or(100, |v| v.parse().expect("review message scale"));
    assert!(
        theme::config::MESSAGE_SCALES.contains(&message_scale),
        "unsupported message scale {message_scale}"
    );
    ThemeSettings {
        preset,
        palette: preset.palette(),
        message_scale,
        font_size: std::env::var("VELO_REVIEW_FONT_SIZE").map_or_else(
            |_| ThemeSettings::default().font_size,
            |v| v.parse().unwrap(),
        ),
        reduce_transparency: std::env::var_os("VELO_REVIEW_OPAQUE").is_some(),
        motion: if std::env::var_os("VELO_REVIEW_STILL").is_some() {
            crate::motion::MotionLevel::Off
        } else {
            Default::default()
        },
        wallpaper: std::env::var("VELO_REVIEW_WALLPAPER").map_or_else(
            |_| Default::default(),
            |id| id.parse().expect("review wallpaper"),
        ),
        ..Default::default()
    }
}

/// Deterministic JPEG payloads exercise the ordinary media cache and decoder.
/// All generated before the measured scroll, without any remote media keys.
fn review_images() -> Vec<Arc<Vec<u8>>> {
    use image::ImageEncoder as _;
    (0..16u8)
        .map(|seed| {
            let pixels = image::RgbImage::from_fn(320, 180, |x, y| {
                image::Rgb([
                    ((x * 255 / 320) as u8).wrapping_add(seed * 8),
                    (y * 255 / 180) as u8,
                    seed * 16,
                ])
            });
            let mut bytes = Vec::new();
            image::codecs::jpeg::JpegEncoder::new(&mut bytes)
                .write_image(pixels.as_raw(), 320, 180, image::ExtendedColorType::Rgb8)
                .expect("fixture JPEG");
            Arc::new(bytes)
        })
        .collect()
}

fn seed_chats(app: &mut WhatsAppApp) {
    let mixed_size = std::env::var("VELO_REVIEW_ROWS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|v| matches!(v, 1000 | 5000 | 10000));
    let stress = std::env::var_os("VELO_REVIEW_10K").is_some() || mixed_size.is_some();
    let images = stress.then(review_images);
    let now = wacore::time::now_utc();
    let conversation = if std::env::var_os("VELO_REVIEW_ARABIC").is_some() {
        ARABIC
    } else if std::env::var("VELO_REVIEW_MIXED").as_deref() == Ok("1") {
        MIXED
    } else {
        STUDIO
    };
    let arabic = std::env::var_os("VELO_REVIEW_ARABIC").is_some();
    for (i, (name, last)) in CHATS.into_iter().enumerate() {
        let (name, last) = match i {
            0 | 1 if arabic => ("ليلى الأحمد", ARABIC[1 - i]),
            _ => (name, last),
        };
        let jid = format!("fixture{i}@example.invalid");
        let mut chat = Chat::new(jid.clone());
        chat.name = name.to_owned();
        let preceding = if i == 0 { conversation } else { &[] };
        let copies = if i == 0 && std::env::var_os("VELO_REVIEW_SCROLL").is_some() {
            60
        } else {
            1
        };
        let long = stress && i == 0;
        let history = if long {
            mixed_size.unwrap_or(10000) - 1
        } else {
            preceding.len() * copies
        };
        let texts = preceding
            .iter()
            .copied()
            .cycle()
            .take(history)
            .chain(std::iter::once(last));
        for (j, body) in texts.enumerate() {
            let body = if i == 0 && j == history && std::env::var_os("VELO_REVIEW_LINKS").is_some()
            {
                "Studio handoff\n\nRead the brief at https://example.invalid/studio/preview.pdf\n\nGallery https://example.invalid/gallery\n\nSchedule https://example.invalid/calendar"
            } else {
                body
            };
            let id = format!("review-{i}-{j}");
            let mut msg = if j % 2 == 0 {
                ChatMessage::new_incoming(id, jid.clone(), body.into())
            } else {
                ChatMessage::new_outgoing(id, body.into())
            };
            msg.timestamp = now
                - chrono::TimeDelta::minutes(
                    8 + (copies as i64 - 1) * 6 + i as i64 * 15 - j as i64,
                );
            if long && j < history {
                msg.timestamp = velo_core::fixtures::at(j as i64 * 20);
                let images = images.as_ref().unwrap();
                let index = j / 16 % images.len();
                msg.media = match j % 16 {
                    4 | 10 if mixed_size.is_some() => Some(velo_core::MediaContent::sticker(
                        images[index].clone(),
                        "image/jpeg".into(),
                        false,
                        false,
                    )),
                    6 | 15 if mixed_size.is_some() => Some(velo_core::MediaContent::video(
                        images[index].clone(),
                        Some(12),
                    )),
                    0 | 12 if mixed_size.is_some() => Some(velo_core::MediaContent::image(
                        images[index].clone(),
                        "image/jpeg".into(),
                        false,
                    )),
                    2 => Some(velo_core::MediaContent::image(
                        images[index].clone(),
                        "image/jpeg".into(),
                        false,
                    )),
                    8 => Some(velo_core::MediaContent::document(
                        "application/pdf".into(),
                        Some(format!("Study-{j}.pdf")),
                    )),
                    13 => Some(velo_core::MediaContent::video(
                        images[index].clone(),
                        Some(12),
                    )),
                    _ => None,
                };
                // Synthetic history is already sorted and unique. Avoid 50M
                // live redelivery checks while preparing the test window.
                chat.messages.push(msg);
                continue;
            }
            if long {
                msg.timestamp = velo_core::fixtures::at(j as i64 * 20);
            }
            if std::env::var_os("VELO_REVIEW_GALLERY").is_some() {
                let pictures: &[&[u8]] = &[
                    include_bytes!("../../assets/wallpapers/lagoon-fold.jpg"),
                    include_bytes!("../../assets/wallpapers/sunset-coast.jpg"),
                    include_bytes!("../../assets/wallpapers/alpine-dawn.jpg"),
                    include_bytes!("../../assets/wallpapers/aurora-veil.jpg"),
                    include_bytes!("../../assets/wallpapers/golden-coast.jpg"),
                    include_bytes!("../../assets/wallpapers/deep-space.jpg"),
                ];
                let mut photo = velo_core::MediaContent::image(
                    Arc::new(pictures[(i + j) % pictures.len()].to_vec()),
                    "image/jpeg".into(),
                    false,
                );
                if i == 0 && j < 3 {
                    photo.file_name =
                        Some(["Lagoon.jpg", "Sunset coast.jpg", "Alpine dawn.jpg"][j].into());
                }
                photo.width = Some(1600);
                photo.height = Some(1000);
                msg.media = Some(photo);
            }
            if i == 0 && j == 4 && std::env::var_os("VELO_REVIEW_PHOTO").is_some() {
                let mut photo = velo_core::MediaContent::image(
                    Arc::new(include_bytes!("../../assets/wallpapers/sunset-coast.jpg").to_vec()),
                    "image/jpeg".into(),
                    false,
                );
                if std::env::var_os("VELO_REVIEW_BLUR").is_some() {
                    photo.data_is_preview = true;
                    photo.downloadable = Some(velo_core::DownloadableMedia {
                        direct_path: "/synthetic-only".into(),
                        media_key: vec![],
                        file_enc_sha256: vec![],
                        file_sha256: vec![],
                        static_url: None,
                        is_thumbnail: false,
                        file_length: 2457600,
                        mime_type: "image/jpeg".into(),
                        duration_secs: None,
                        download_type: wacore::download::MediaType::Image,
                    });
                }
                photo.width = Some(1600);
                photo.height = Some(1000);
                photo.caption = Some(msg.content.clone());
                msg.media = Some(photo);
            }
            if i == 0 && j == 4 && std::env::var_os("VELO_REVIEW_DOCUMENT").is_some() {
                let name = "Studio preview.apk";
                let mime = crate::platform::picker::mime_for_name(name);
                let mut media = velo_core::MediaContent::document(mime.into(), Some(name.into()));
                media.downloadable = Some(velo_core::DownloadableMedia {
                    direct_path: "/synthetic".into(),
                    media_key: vec![],
                    file_enc_sha256: vec![],
                    file_sha256: vec![],
                    static_url: None,
                    is_thumbnail: false,
                    file_length: 84 * 1024 * 1024,
                    mime_type: mime.into(),
                    duration_secs: None,
                    download_type: wacore::download::MediaType::Document,
                });
                msg.media = Some(media);
            }
            chat.add_message(msg);
        }
        if long {
            assert_eq!(chat.messages.len(), mixed_size.unwrap_or(10_000));
            assert_eq!(
                chat.messages.iter().filter(|m| m.media.is_some()).count(),
                match mixed_size {
                    Some(1000) => 562,
                    Some(5000) => 2812,
                    Some(10000) => 5624,
                    None => 1875,
                    _ => unreachable!(),
                }
            );
        }
        chat.unread_count = if i == 1 || i == 4 { 2 } else { 0 };
        app.chats.push(Arc::new(chat));
    }
}

fn review_group(app: &mut WhatsAppApp, window: &mut Window, cx: &mut Context<WhatsAppApp>) {
    let jid = "review@g.us";
    let mut group = Chat::new(jid.into());
    group.is_group = true;
    group.name = "Studio collective".into();
    app.chats.push(Arc::new(group));
    app.invalidate_chat_cache();
    app.group_rosters.insert(
        jid.into(),
        velo_core::GroupRoster {
            jid: jid.into(),
            members: (0..360)
                .map(|i| velo_core::GroupMember {
                    jid: format!("sample{i}@example.invalid"),
                    name: Some(format!("Studio member {i:03}")),
                    phone: None,
                    is_self: i == 0,
                    is_admin: i < 3,
                })
                .collect(),
            posting_blocked: None,
            details: Some(Box::new(velo_core::GroupSummary {
                description: Some("Planning our winter exhibition".into()),
                announce_only: false,
                locked: true,
                protected_members: Vec::new(),
            })),
            posting_known: true,
        },
    );
    app.select_chat(jid.into(), ChatOpen::ToCompose, window, cx);
    app.toggle_contact_info(cx);
    match std::env::var("VELO_REVIEW_GROUP").as_deref() {
        Ok("members") => app.show_members(window, cx),
        Ok("settings") => app.open_group_panel(jid, cx),
        _ => {}
    }
}

/// "Message info" over a group or a direct chat, with made-up receipts.
fn review_message_info(app: &mut WhatsAppApp, mode: &str, cx: &mut Context<WhatsAppApp>) {
    use velo_core::{GroupMember, GroupRoster, MessageInfo, RecipientReceipt};
    let now = wacore::time::now_utc();
    let ago = |minutes: i64| Some(now - chrono::TimeDelta::minutes(minutes));
    let people = [
        ("Mira", ago(7), ago(2), None),
        ("Kai", ago(7), ago(4), ago(3)),
        ("Arun", ago(6), ago(5), None),
        ("Leela Raman", ago(6), ago(5), None),
        ("Tomás Oliveira", ago(6), ago(6), None),
        ("Noor", ago(7), None, None),
        ("Studio Eight front desk", ago(5), None, None),
        ("Jonas", None, None, None),
        ("Priya", None, None, None),
    ];
    let jid = |index: usize| format!("person{index}@example.invalid");
    let direct = mode.starts_with("direct");
    let (chat, id) = if direct {
        ("fixture0@example.invalid", "review-0-5")
    } else {
        ("review-chat@g.us", "review-group-3")
    };
    if !direct {
        app.group_rosters.insert(
            chat.into(),
            GroupRoster {
                jid: chat.into(),
                members: people
                    .iter()
                    .enumerate()
                    .map(|(index, (name, ..))| GroupMember {
                        jid: jid(index),
                        name: Some((*name).into()),
                        phone: None,
                        is_self: false,
                        is_admin: false,
                    })
                    .collect(),
                posting_blocked: None,
                details: None,
                posting_known: true,
            },
        );
    }
    if let Some(message) = app
        .find_chat_mut(chat)
        .and_then(|chat| chat.messages.iter_mut().find(|m| m.id == id))
    {
        message.status = if mode == "direct-delivered" {
            velo_core::MessageStatus::Delivered
        } else {
            velo_core::MessageStatus::Read
        };
    }
    let mut recipients: Vec<RecipientReceipt> = people
        .iter()
        .enumerate()
        .filter(|(_, (_, delivered, ..))| delivered.is_some())
        .take(if direct { 1 } else { people.len() })
        .map(
            |(index, (name, delivered, read, played))| RecipientReceipt {
                jid: jid(index),
                aliases: Vec::new(),
                name: Some((*name).into()),
                delivered_at: *delivered,
                read_at: *read,
                played_at: *played,
            },
        )
        .collect();
    if direct {
        recipients[0].delivered_at = ago(3);
    }
    if mode == "direct-delivered" {
        recipients[0].read_at = None;
    }
    app.open_message_info(chat, id, cx);
    app.review_message_info_answer(MessageInfo {
        chat_jid: chat.into(),
        message_id: id.into(),
        recipients,
    });
}

/// Isolated chat-path fixtures for unread, group avatars, reactions and `@`.
fn review_chat_polish(
    app: &mut WhatsAppApp,
    window: &mut Window,
    cx: &mut Context<WhatsAppApp>,
    mode: &str,
) {
    match mode {
        "unread" | "jump" => {
            seed_unread_review_chat(app);
            app.select_chat(
                "fixture1@example.invalid".into(),
                ChatOpen::ToCompose,
                window,
                cx,
            );
        }
        "reactions" | "reactions-hover" | "reactions-list" => {
            seed_reactions_review_chat(app);
            app.select_chat(REACTIONS_CHAT.into(), ChatOpen::ToCompose, window, cx);
            if mode == "reactions-list" {
                let show = reactors::ShowReactors {
                    jid: REACTIONS_CHAT.into(),
                    id: "review-reactions-0".into(),
                };
                app.open_reactors(&show, cx);
            }
        }
        "group" | "reaction" | "mention" => {
            seed_group_review_chat(app);
            app.select_chat("review-chat@g.us".into(), ChatOpen::ToCompose, window, cx);
            if let Ok(draft) = std::env::var("VELO_REVIEW_DRAFT") {
                app.ensure_input_area(window, cx);
                if let Some(input) = app.input_area() {
                    input.update(cx, |view, cx| view.swap_text(&draft, window, cx));
                }
            }
            if mode == "mention" {
                app.ensure_input_area(window, cx);
                if let Some(input) = app.input_area() {
                    input.update(cx, |view, cx| view.review_open_mentions(window, cx));
                }
            }
        }
        _ => {}
    }
}

fn seed_unread_review_chat(app: &mut WhatsAppApp) {
    let jid = "fixture1@example.invalid";
    let Some(at) = app.chats.iter().position(|chat| chat.jid == jid) else {
        return;
    };
    let chat = Arc::make_mut(&mut app.chats[at]);
    chat.messages.clear();
    let now = wacore::time::now_utc();
    let rows = [
        (false, "The map looks good.", true),
        (true, "I'll bring the printed version.", true),
        (false, "Can you check the north entrance?", false),
        (false, "Two more seats left", false),
    ];
    for (i, (from_me, body, read)) in rows.into_iter().enumerate() {
        let id = format!("review-unread-{i}");
        let mut msg = if from_me {
            ChatMessage::new_outgoing(id, body.into())
        } else {
            ChatMessage::new_incoming(id, jid.into(), body.into())
        };
        msg.timestamp = now - chrono::TimeDelta::minutes(12 - i as i64);
        msg.is_read = read;
        chat.messages.push(msg);
    }
    chat.unread_count = 2;
    app.invalidate_chat_cache();
}

/// Each emoji with who gave it.
type Reacted = Vec<(&'static str, Vec<String>)>;

const REACTIONS_CHAT: &str = "review-reactions@g.us";

/// One, several and many people on a reaction, with and without pictures and
/// with our own, then more emoji than fit in a line.
fn seed_reactions_review_chat(app: &mut WhatsAppApp) {
    const ME: &str = "1@lid";
    const MIRA: &str = "fixture0@example.invalid";
    const KAI: &str = "fixture3@example.invalid";
    const ARUN: &str = "fixture5@example.invalid";
    const EMOJI: [&str; 16] = [
        "👍", "❤️", "😂", "😮", "😢", "🙏", "🎉", "🔥", "👏", "💯", "😍", "🤔", "😅", "🥳", "😎",
        "🤝",
    ];
    app.account_lid = Some(ME.into());
    let mut own = Chat::new(ME.into());
    own.name = "My notes".into();
    app.chats.push(Arc::new(own));
    for (seed, jid) in [ME, MIRA, KAI].into_iter().enumerate() {
        let key = format!("review-picture-{seed}");
        let pixels = image::RgbaImage::from_fn(96, 96, |x, y| {
            let face = (x as f32 - 48.).hypot(y as f32 - 42.) < 22.;
            let shade = if face { 235 } else { 60 + y as u8 };
            let mut pixel = [70, 90, 110, 255];
            pixel[seed] = shade;
            image::Rgba(pixel)
        });
        let picture = gpui::RenderImage::new(smallvec::smallvec![image::Frame::new(pixels)]);
        crate::session::put_avatar_image(key.clone(), Arc::new(picture), 96 * 96 * 4);
        app.find_chat_mut(jid)
            .expect("review person")
            .avatar_cache_key = Some(key);
    }
    let guest = |n: usize| format!("guest{n}@example.invalid");
    for (n, name) in [
        "Noor",
        "Jonas",
        "Priya",
        "Leela Raman",
        "Tomás Oliveira",
        "Studio Eight front desk and deliveries",
        "Ines",
        "Omar",
        "Yuki",
    ]
    .into_iter()
    .enumerate()
    {
        app.name_cache.insert(guest(n), name.into());
    }
    let of = |people: &[&str]| {
        people
            .iter()
            .map(|jid| (*jid).to_owned())
            .collect::<Vec<_>>()
    };
    let crowd = || {
        (0..9)
            .map(guest)
            .chain(of(&[ARUN, KAI, MIRA, ME]))
            .collect::<Vec<_>>()
    };
    let rows: Vec<(&str, &str, Reacted)> = vec![
        (
            MIRA,
            "We finished hanging the prints this morning.",
            vec![
                ("👍", crowd()),
                ("❤️", vec![guest(20), guest(21)]),
                ("🎉", of(&[KAI])),
            ],
        ),
        (MIRA, "Lunch?", vec![("😂", of(&[ME]))]),
        (MIRA, "The side door is open.", vec![]),
        (ME, "On my way", vec![("🙏", of(&[MIRA, KAI]))]),
        (ME, "Ok", vec![("👍", of(&[ARUN]))]),
        (ME, "Ten minutes", vec![]),
        (
            KAI,
            "Vote for the poster with an emoji",
            EMOJI
                .into_iter()
                .enumerate()
                .map(|(n, emoji)| (emoji, (0..=n % 4).map(|k| guest(n * 4 + k)).collect()))
                .collect(),
        ),
        (KAI, "Thanks all", vec![]),
    ];
    let mut group = Chat::new(REACTIONS_CHAT.into());
    group.is_group = true;
    group.name = "Studio collective".into();
    let now = wacore::time::now_utc();
    for (i, (sender, body, reactions)) in rows.into_iter().enumerate() {
        let id = format!("review-reactions-{i}");
        let mut msg = if sender == ME {
            ChatMessage::new_outgoing(id, body.into())
        } else {
            ChatMessage::new_incoming(id, sender.into(), body.into())
        };
        if sender != ME {
            msg.sender_name = Some(if sender == KAI { "Kai" } else { "Mira" }.into());
        }
        msg.is_read = true;
        msg.timestamp = now - chrono::TimeDelta::minutes(10 - i as i64);
        for (emoji, people) in reactions {
            msg.reactions.insert(emoji.into(), people);
        }
        group.messages.push(msg);
    }
    app.chats.push(Arc::new(group));
    app.invalidate_chat_cache();
}

/// The window with the card of one reaction on it, as under a pointer.
struct ReactorsHover {
    app: Entity<WhatsAppApp>,
    card: gpui::AnyView,
}

impl Render for ReactorsHover {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().relative().size_full().child(self.app.clone()).child(
            div()
                .absolute()
                .right(px(80.))
                .top(px(120.))
                .child(self.card.clone()),
        )
    }
}

fn seed_group_review_chat(app: &mut WhatsAppApp) {
    let jid = "review-chat@g.us";
    let mut group = Chat::new(jid.into());
    group.is_group = true;
    group.name = "Studio collective".into();
    let now = wacore::time::now_utc();
    let rows = [
        (
            "sample1@example.invalid",
            "Mira",
            "How is the exhibition coming along?",
            false,
        ),
        (
            "sample1@example.invalid",
            "Mira",
            "We finished hanging the prints this morning.",
            false,
        ),
        (
            "sample2@example.invalid",
            "Kai",
            "I can help with the lighting.",
            false,
        ),
        ("", "", "Around four would be perfect.", true),
        (
            "sample1@example.invalid",
            "Mira",
            "@Kai thank you — I'll leave the side door open.",
            false,
        ),
    ];
    for (i, (sender, name, body, from_me)) in rows.into_iter().enumerate() {
        let id = format!("review-group-{i}");
        let mut msg = if from_me {
            ChatMessage::new_outgoing(id, body.into())
        } else {
            ChatMessage::new_incoming(id, sender.into(), body.into())
        };
        if !from_me {
            msg.sender_name = Some(name.into());
        }
        msg.timestamp = now - chrono::TimeDelta::minutes(10 - i as i64);
        if i == 4 {
            msg.reactions
                .insert("👍".into(), vec!["sample2@example.invalid".into()]);
        }
        group.messages.push(msg);
    }
    app.chats.push(Arc::new(group));
    app.group_rosters.insert(
        jid.into(),
        velo_core::GroupRoster {
            jid: jid.into(),
            members: vec![
                velo_core::GroupMember {
                    jid: "sample0@example.invalid".into(),
                    name: Some("You".into()),
                    phone: None,
                    is_self: true,
                    is_admin: true,
                },
                velo_core::GroupMember {
                    jid: "sample1@example.invalid".into(),
                    name: Some("Mira".into()),
                    phone: None,
                    is_self: false,
                    is_admin: false,
                },
                velo_core::GroupMember {
                    jid: "sample2@example.invalid".into(),
                    name: Some("Kai".into()),
                    phone: None,
                    is_self: false,
                    is_admin: false,
                },
            ],
            posting_blocked: None,
            details: None,
            posting_known: true,
        },
    );
    app.invalidate_chat_cache();
}

#[test]
#[ignore = "interactive GPUI review using synthetic chats"]
fn synthetic_desktop() {
    assert_eq!(
        std::env::var("VELO_VISUAL_REVIEW").as_deref(),
        Ok("synthetic")
    );
    let application = crate::platform::application().with_assets(crate::assets::Assets);
    crate::platform::run(application, |cx| {
        crate::platform::fonts(cx);
        gpui_component::init(cx);
        theme::init(cx);
        init_app_bindings(cx);
        theme::install(review_settings(), cx);
        eprintln!(
            "Native glass enabled: {}",
            theme::material::native_enabled(cx)
        );
        let width = std::env::var("VELO_REVIEW_WIDTH").map_or(1140., |v| v.parse().unwrap());
        let passive = std::env::var_os("VELO_REVIEW_PASSIVE").is_some();
        let options = WindowOptions {
            window_background: theme::material::appearance(cx),
            // The passive harness deliberately never takes desktop focus.
            // Model active scrolling without changing power or thermal limits.
            inactive_frame_interval: if std::env::var_os("VELO_REVIEW_ACTIVE_RATE").is_some() {
                None
            } else {
                WindowOptions::default().inactive_frame_interval
            },
            focus: !passive,
            show: !passive,
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(width), px(704.)),
                cx,
            ))),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("Velo synthetic review".into()),
                ..gpui_component::TitleBar::title_bar_options()
            }),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            // Fitting the viewport reinstalls the theme, including its family.
            // Resolve it first so the first render keeps the requested face.
            theme::fit_to_viewport(window.viewport_size(), cx);
            if let Ok(family) = std::env::var("VELO_REVIEW_FONT") {
                assert!(
                    cx.text_system().all_font_names().contains(&family),
                    "GPUI cannot find font family {family:?}"
                );
                cx.global_mut::<gpui_component::theme::Theme>().font_family = family.into();
            }
            if std::env::var_os("VELO_REVIEW_OPAQUE").is_some() {
                theme::material::refresh_backdrop(cx);
                assert_eq!(
                    theme::material::appearance(cx),
                    gpui::WindowBackgroundAppearance::Opaque
                );
                assert!(cx.product().glass.is_none());
                assert!(cx.product().settings().reduce_transparency);
            }
            #[cfg(target_os = "windows")]
            if let Ok(mode) = std::env::var("VELO_REVIEW_PDF") {
                return crate::platform::pdf::review(&mode, window, cx);
            }
            if let Ok(phase) = std::env::var("VELO_REVIEW_GRID") {
                let phase = phase.parse::<u8>().expect("grid phase");
                let grid = cx.new(|_| PrismGrid(phase));
                return cx.new(|cx| gpui_component::Root::new(grid, window, cx));
            }
            let app = cx.new(WhatsAppApp::new);
            app.update(cx, |app, cx| {
                if let Ok(stage) = std::env::var("VELO_REVIEW_START") {
                    app.app_state = match stage.as_str() {
                        "sync" => AppState::Syncing,
                        "connect" => AppState::Connecting,
                        "link" => {
                            let data = "Synthetic Velo layout sample".to_owned();
                            let png_bytes =
                                Arc::new(crate::views::pairing::generate_qr_png(&data).unwrap());
                            AppState::WaitingForPairing {
                                qr_code: Some(velo_core::Issued::new(
                                    velo_core::CachedQrCode { data, png_bytes },
                                    60,
                                    wacore::time::now_utc(),
                                )),
                                pair_code: None,
                            }
                        }
                        _ => AppState::Loading,
                    };
                    return;
                }
                app.app_state = AppState::Connected;
                app.destination = Destination::Chats;
                app.set_modal_window(window.window_handle());
                seed_chats(app);
                let appearance = std::env::var_os("VELO_REVIEW_APPEARANCE").is_some();
                if appearance || std::env::var_os("VELO_REVIEW_LABS").is_some() {
                    // Show the settings state directly without requesting storage or plugins.
                    let mut state = SettingsState::new(review_settings());
                    state.section = if appearance {
                        SettingsSection::Appearance
                    } else {
                        SettingsSection::Labs
                    };
                    app.settings
                        .update(cx, |settings, cx| settings.show(state, cx));
                    return;
                }
                if std::env::var_os("VELO_REVIEW_NEWS").is_some() {
                    app.open_news(cx);
                }
                if std::env::var_os("VELO_REVIEW_GROUP").is_some() {
                    return review_group(app, window, cx);
                }
                app.select_chat(
                    "fixture0@example.invalid".into(),
                    ChatOpen::ToCompose,
                    window,
                    cx,
                );
                if let Ok(mode) = std::env::var("VELO_REVIEW_CHAT") {
                    review_chat_polish(app, window, cx, &mode);
                }
                if let Ok(mode) = std::env::var("VELO_REVIEW_MESSAGE_INFO") {
                    review_message_info(app, &mode, cx);
                }
                if std::env::var_os("VELO_REVIEW_GALLERY").is_some() {
                    app.files_open = std::env::var_os("VELO_REVIEW_VIEWER").is_none();
                }
                if std::env::var_os("VELO_REVIEW_DOWNLOADS").is_some() {
                    app.review_transfers(cx);
                }
                if std::env::var_os("VELO_REVIEW_VIEWER").is_some()
                    && let Some(id) = app
                        .find_chat("fixture0@example.invalid")
                        .and_then(|c| c.messages.iter().find(|m| m.media.is_some()))
                        .map(|m| m.id.clone())
                {
                    app.open_media_viewer(&id, window, cx);
                }
            });
            if let Ok(mode) = std::env::var("VELO_REVIEW_CALL_MENU") {
                app.update(cx, |app, cx| {
                    app.calls.update(cx, |calls, _| {
                        calls.review_microphone_menu(mode.starts_with("video"));
                        calls.review_audio(&mode);
                    });
                    app.settings.update(cx, |settings, _| {
                        settings.devices.preferences_ready = true;
                        settings.devices.inventory = Some(velo_core::CallDeviceInventory {
                            microphones: ["Studio USB", "Headset"]
                                .into_iter()
                                .map(|label| velo_core::CallDevice {
                                    label: label.into(),
                                    id: label.into(),
                                    is_default: false,
                                    modes: vec![],
                                })
                                .collect(),
                            speakers: ["Studio Monitors", "Headset"]
                                .into_iter()
                                .map(|label| velo_core::CallDevice {
                                    label: label.into(),
                                    id: label.into(),
                                    is_default: false,
                                    modes: vec![],
                                })
                                .collect(),
                            ..Default::default()
                        });
                    });
                });
            }
            if std::env::var_os("VELO_REVIEW_MENU").is_some() {
                let target = app.clone();
                window.on_next_frame(move |window, cx| {
                    if let Some(builder) = message_menu::REVIEW_MENU.take() {
                        let viewport = window.viewport_size();
                        target.update(cx, |app, cx| {
                            if let Ok(mode) = std::env::var("VELO_REVIEW_MENU")
                                && mode == "cycle"
                            {
                                for _ in 0..12 {
                                    app.open_message_menu(
                                        "review-0-5",
                                        gpui::point(viewport.width * 0.99, viewport.height * 0.95),
                                        builder.clone(),
                                        window,
                                        cx,
                                    );
                                    assert!(app.close_message_menu(window, cx));
                                }
                            }
                            app.open_message_menu(
                                "review-0-5",
                                gpui::point(viewport.width * 0.69, viewport.height * 0.35),
                                builder,
                                window,
                                cx,
                            );
                            if let Ok(variant) = std::env::var("VELO_REVIEW_MENU_THEME") {
                                let preset = variant.parse::<Preset>().expect("review menu theme");
                                crate::theme::install(
                                    ThemeSettings {
                                        preset,
                                        palette: preset.palette(),
                                        ..review_settings()
                                    },
                                    cx,
                                );
                            }
                        });
                    }
                });
            }
            if let Ok(mood) = std::env::var("VELO_REVIEW_EMOJI") {
                app.update(cx, |app, cx| {
                    let id = app
                        .find_chat("fixture0@example.invalid")
                        .and_then(|chat| chat.messages.last())
                        .map(|message| message.id.clone());
                    if let Some(id) = id {
                        app.open_full_reaction_picker(&id, window, cx);
                        if let Some(input) = &app.reaction_picker_search {
                            input.update(cx, |state, cx| state.set_value(mood, window, cx));
                        }
                    }
                });
            }
            // "button", "offer", or the words being said.
            if let Ok(mode) = std::env::var("VELO_REVIEW_DICTATION") {
                app.update(cx, |app, cx| {
                    app.ensure_input_area(window, cx);
                    app.input_area()
                        .unwrap()
                        .update(cx, |view, cx| view.review_dictation(&mode, window, cx));
                });
            }
            if std::env::var_os("VELO_REVIEW_RECORDER").is_some() {
                app.update(cx, |app, cx| {
                    app.ensure_input_area(window, cx);
                    app.input_area().unwrap().update(cx, |view, cx| {
                        view.set_recording(true, cx);
                        for i in 0..32 {
                            view.set_level(((i as f32 * 0.62).sin() * 0.8).abs(), cx);
                        }
                    });
                });
            }
            if std::env::var_os("VELO_REVIEW_FILTERS").is_some() {
                sample_filters(app.clone(), window, 0);
            }
            if std::env::var_os("VELO_REVIEW_BUSY").is_some() {
                let senders = app.update(cx, |app, cx| app.review_progress(cx));
                simulate_progress(senders, window, 0);
            }
            if std::env::var_os("VELO_REVIEW_CYCLE").is_some() {
                cycle_photos(app.clone(), window, 0);
            }
            if std::env::var_os("VELO_REVIEW_FULLSCREEN").is_some() {
                app.update(cx, |app, cx| {
                    app.viewer_focus_mode = Some(false);
                    cx.notify();
                });
            }
            if std::env::var_os("VELO_REVIEW_PACING").is_some() {
                sample_switches(
                    window,
                    app.clone(),
                    Vec::with_capacity(120),
                    std::env::var_os("VELO_REVIEW_SCROLL").is_some(),
                );
            }
            if !passive {
                window.activate_window();
            }
            if std::env::var("VELO_REVIEW_CHAT").as_deref() == Ok("reactions-hover") {
                let card = reactors::ReactorsCard::build(
                    app.clone(),
                    REACTIONS_CHAT.into(),
                    "review-reactions-0".into(),
                    "👍".into(),
                    cx,
                );
                let hover = cx.new(|_| ReactorsHover { app, card });
                return cx.new(|cx| gpui_component::Root::new(hover, window, cx));
            }
            cx.new(|cx| gpui_component::Root::new(app, window, cx))
        })
        .expect("review window");
        if !passive {
            cx.activate(true);
        }
    });
}

// Synthetic byte updates without contacting any server or saving a file.
fn simulate_progress(senders: Vec<crate::session::ByteSender>, window: &Window, n: u64) {
    window.on_next_frame(move |window, _| {
        for tx in &senders {
            let _ = tx.send((1, (n + 1) * 50000));
        }
        if n < 119 {
            simulate_progress(senders, window, n + 1);
        }
    });
}

// Exercise the same viewer commands used by arrow keys and Escape.
fn cycle_photos(app: Entity<WhatsAppApp>, window: &Window, n: usize) {
    window.on_next_frame(move |window, cx| {
        if n.is_multiple_of(5) {
            app.update(cx, |app, cx| match n % 50 {
                0 => app.open_media_viewer("review-0-0", window, cx),
                45 => {
                    app.close_media_viewer(cx);
                }
                _ => app.step_media_viewer(true, cx),
            });
        }
        if n < 600 {
            cycle_photos(app, window, n + 1);
        } else {
            std::fs::write(std::env::temp_dir().join("cycles-done.txt"), "12 cycles").unwrap();
        }
    });
}

/// Bounded synthetic load. These are callback intervals, not GPU presentation times.
fn sample_switches(
    window: &Window,
    app: Entity<WhatsAppApp>,
    mut samples: Vec<u128>,
    scroll: bool,
) {
    let start = wacore::time::Instant::now();
    window.on_next_frame(move |window, cx| {
        samples.push(start.elapsed().as_micros());
        let n = samples.len();
        if n == 120 {
            let measured = &mut samples[20..];
            std::fs::write(
                std::env::temp_dir().join("velo-review-callbacks-us.csv"),
                measured
                    .iter()
                    .map(u128::to_string)
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
            .expect("write raw samples");
            measured.sort_unstable();
            std::fs::write(
                std::env::temp_dir().join("velo-review-pacing.txt"),
                format!(
                    "100 frame callbacks in microseconds, median {} p95 {} p99 {} worst {}",
                    measured[49], measured[94], measured[98], measured[99]
                ),
            )
            .expect("write pacing report");
            return;
        }
        if scroll {
            let state = app.read(cx);
            // Exercise both directions away from the follow-tail boundary.
            // Address measured rows directly so unmeasured virtual rows
            // cannot collapse the distance to zero.
            let list = state.message_list();
            if n == 55 {
                assert!(
                    (if std::env::var_os("VELO_REVIEW_RAPID").is_some() {
                        72..87
                    } else {
                        208..220
                    })
                    .contains(&list.logical_scroll_top().item_ix),
                    "scroll probe did not traverse the expected rows"
                );
            }
            let step = n.min(120 - n);
            let rapid = std::env::var_os("VELO_REVIEW_RAPID").is_some();
            list.scroll_to(gpui::ListOffset {
                item_ix: if rapid {
                    240 - step * 3
                } else {
                    240 - step.div_ceil(2)
                },
                offset_in_item: px(if step.is_multiple_of(2) { 0. } else { 18. }),
            });
            // Like GPUI's wheel path, invalidate the list's owning view.
            if let Some(body) = &state.body {
                cx.notify(body.entity_id());
            }
        } else if n.is_multiple_of(5) {
            app.update(cx, |app, cx| {
                let i = if n >= 110 { 0 } else { (n / 5) % CHATS.len() };
                app.select_chat(
                    format!("fixture{i}@example.invalid"),
                    ChatOpen::ToCompose,
                    window,
                    cx,
                );
                if n.is_multiple_of(10) {
                    app.rail_expanded = (n / 10) % 2 == 1 && n < 100;
                    cx.notify();
                }
            });
        }
        sample_switches(window, app, samples, scroll);
    });
}

/// Render the same five placements with and without the renderer extension.
/// Advance the grid independently of the foreground using VELO_REVIEW_GRID.
struct PrismGrid(u8);

impl Render for PrismGrid {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::theme::{
            ActiveProductTheme as _,
            liquid_glass::{Surface, glass_panel},
        };
        use gpui_component::ActiveTheme as _;
        let m = cx.product().metrics;
        let phase = self.0 as f32;
        let ink = cx.theme().foreground;
        let base = cx.product().hsla(cx.product().palette.background);
        let mut scene = div().relative().size_full().bg(base).overflow_hidden();
        for i in -1..96 {
            let at = i as f32 * 20.;
            let line = div().absolute().bg(ink);
            scene = scene
                .child(line.left(m.scaled(at + phase)).w(m.scaled(2.)).h_full())
                .child(
                    div()
                        .absolute()
                        .bg(ink)
                        .top(m.scaled(at + phase * 0.5))
                        .h(m.scaled(2.))
                        .w_full(),
                );
        }
        for (x, y, w, h, label, role) in [
            (24., 24., 216., 482., "Chats", Surface::Popover),
            (260., 24., 580., 74., "Header", Surface::Popover),
            (260., 432., 480., 74., "Type a message", Surface::Composer),
            (550., 144., 290., 234., "Message options", Surface::Popover),
            (766., 432., 74., 74., "Send", Surface::Composer),
        ] {
            let card = div()
                .absolute()
                .left(m.scaled(x))
                .top(m.scaled(y))
                .w(m.scaled(w))
                .h(m.scaled(h))
                .rounded(m.scaled(34.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(ink)
                .child(label);
            scene = scene.child(glass_panel(card, role, cx));
        }
        scene
    }
}

/// Interrupt the glide, reverse it and leave a non-default filter selected.
fn sample_filters(app: Entity<WhatsAppApp>, window: &Window, frame: usize) {
    window.on_next_frame(move |window, cx| {
        let next = match frame {
            1 => Some(ChatFilter::Archived),
            4 => Some(ChatFilter::Unread),
            8 => Some(ChatFilter::Personal),
            _ => None,
        };
        if let Some(filter) = next {
            app.update(cx, |app, cx| app.set_chat_filter(filter, cx));
        }
        if frame < 8 {
            sample_filters(app, window, frame + 1);
        }
    });
}
