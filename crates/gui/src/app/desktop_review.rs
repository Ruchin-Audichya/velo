//! Desktop rendering fixture with synthetic chats. No daemon connection.
//! Compare fixed-size captures with VELO_REVIEW_FONT set to an installed
//! family. Leave it unset for the production default. VELO_REVIEW_MIXED=1
//! exercises script fallback; VELO_REVIEW_MESSAGE_SCALE uses percentages.
//! VELO_REVIEW_ACCOUNTS shows two accounts, or =all, settings, rename or remove.
//! VELO_REVIEW_CARDS ends the first chat with "place", "link", or that many
//! photos of an album.
//! VELO_REVIEW_LINK_PICTURES gives the links of "link" their larger pictures.
//! VELO_REVIEW_DEVICES marks what messages were sent from: `group`, `direct`,
//! `info` for Message info, or with VELO_REVIEW_LABS the switch itself.
//! VELO_REVIEW_CHAT=mentions shows tags of long names, sent and received.
//! VELO_REVIEW_CHAT=files shows files as pages, files-types those without a
//! page picture, files-busy transfers, and files-group a group's.
//! VELO_REVIEW_POINT=x,y keeps the pointer there, and with
//! VELO_REVIEW_PRESS presses the right button.
//! VELO_REVIEW_HOVER keeps the icons beside the messages with these ids, with
//! spaces between: "review-runs-0 review-runs-7" with VELO_REVIEW_CHAT=runs,
//! for one received and one sent.
//! VELO_REVIEW_PHOTOS=1 and =2 show photos and videos in every kind of bubble
//! side by side: 1 has the ordinary messages, 2 loading, failure and controls.
//! VELO_REVIEW_FORWARDED marks two in four messages as forwarded, and one as
//! forwarded many times.
//! VELO_REVIEW_MENTIONS=1 puts the "@" mark on the two chats with unread
//! messages, and in the open chat shows the "@" button once scrolled up.
//! VELO_REVIEW_QUICK_REACTIONS shows the quick `strip` on the last message, or
//! the row in Settings: `setting`, or `choosing` with its emoji grid open.
//! VELO_REVIEW_QUICK_ROW gives the row other emoji, with spaces between.
//! VELO_REVIEW_CHAT=sticker-reactions, with -hover, -list or -picker after it,
//! shows reactions with stickers.
//! VELO_REVIEW_CHAT=announcements shows a community's posts, and
//! announcement-replies the replies under one of them.
//! VELO_REVIEW_CHAT=private-reply answers a group's message in private.
//! VELO_REVIEW_CHAT=status shows a status being watched.
//! VELO_REVIEW_TYPING ends the first chat with people typing, or recording
//! with "recording": VELO_REVIEW_TYPISTS of them, in a group unless it is 0.
//! VELO_REVIEW_MENU opens the menu of the message VELO_REVIEW_MENU_ID, at
//! VELO_REVIEW_MENU_AT (parts of the window, like `0.5x0.9`), and presses
//! VELO_REVIEW_MENU_KEYS. VELO_REVIEW_PHOTO=own makes that a photo of ours.
//! VELO_REVIEW_NOTIFICATION shows the notification Velo draws itself on Windows:
//! `one`, `long`, `photo`, `photo-alone`, `group`, `busy`, `two`, `pile`,
//! `voice`, `video`, `video-letter` or `voice-one`, and
//! with VELO_REVIEW_NOTIFICATION_REAL also in the corner of the screen.
//! VELO_REVIEW_PILE shows messages of other chats as cards in the window: `one`,
//! `flood`, `two`, `eight` or `kinds`, laid out with VELO_REVIEW_PILE_OPEN.
//! VELO_REVIEW_WAITING puts invented files at the message box: `one`,
//! `rotated`, `cropped`, `several`, `many`, `file`, `reply`, `offline`,
//! `large`, `large-several` or `crop`. VELO_REVIEW_CLIP adds an MP4 file.
use super::*;
use crate::components::{BubbleText, message_bubble::BubbleProps};
use crate::theme::{self, Preset, ThemeSettings};
use gpui::{Bounds, WindowBounds, WindowOptions, px, size};
use gpui_component::ActiveTheme as _;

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

/// The accent to follow as if it were this computer's, like `#0078d4`.
fn review_accent() -> Option<theme::Rgb> {
    let colour = std::env::var("VELO_REVIEW_ACCENT").ok()?;
    Some(colour.parse().expect("review accent"))
}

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
        language: std::env::var("VELO_REVIEW_LANGUAGE")
            .map(|code| crate::i18n::Language::parse(&code))
            .unwrap_or_default(),
        follow_accent: review_accent().is_some(),
        message_scale,
        font_size: std::env::var("VELO_REVIEW_FONT_SIZE").map_or_else(
            |_| ThemeSettings::default().font_size,
            |v| v.parse().unwrap(),
        ),
        reduce_transparency: std::env::var_os("VELO_REVIEW_OPAQUE").is_some(),
        // VELO_REVIEW_MATERIAL and VELO_REVIEW_SEE_THROUGH take theme.json's ids.
        window_material: std::env::var("VELO_REVIEW_MATERIAL")
            .map_or_else(|_| Default::default(), |id| id.parse().unwrap()),
        see_through: std::env::var("VELO_REVIEW_SEE_THROUGH")
            .map_or_else(|_| Default::default(), |id| id.parse().unwrap()),
        motion: if std::env::var_os("VELO_REVIEW_STILL").is_some() {
            crate::motion::MotionLevel::Off
        } else {
            Default::default()
        },
        wallpaper: std::env::var("VELO_REVIEW_WALLPAPER").map_or_else(
            |_| Default::default(),
            |id| id.parse().expect("review wallpaper"),
        ),
        doodle_size: std::env::var("VELO_REVIEW_DOODLE_SIZE").map_or_else(
            |_| Default::default(),
            |id| id.parse().expect("review doodle size"),
        ),
        // VELO_REVIEW_QUICK_ROW is a list of emoji with spaces between.
        quick_reactions: {
            let row = std::env::var("VELO_REVIEW_QUICK_ROW").ok().map(|row| {
                row.split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            });
            theme::quick_reactions::resolve(row.as_deref(), &mut Vec::new())
        },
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

/// Something that looks like a photo, unlike the gradients above.
fn review_photo() -> Arc<Vec<u8>> {
    Arc::new(include_bytes!("../../assets/wallpapers/golden-coast.jpg").to_vec())
}

/// Snow under a pale sky: the hardest ground for what is drawn on a picture.
fn review_snow() -> Arc<Vec<u8>> {
    use image::ImageEncoder as _;
    let pixels = image::RgbImage::from_fn(800, 500, |x, y| {
        let (x, y) = (x as f32, y as f32);
        let far = 230. + (x / 90.).sin() * 26. + (x / 37.).sin() * 9.;
        let near = 350. + (x / 160. + 2.).sin() * 40.;
        let shade = if y > near {
            [255, 255, 255]
        } else if y > far {
            [214, 224, 236]
        } else {
            [238, 243, 248]
        };
        image::Rgb(shade)
    });
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut bytes)
        .write_image(pixels.as_raw(), 800, 500, image::ExtendedColorType::Rgb8)
        .expect("fixture JPEG");
    Arc::new(bytes)
}

fn seed_chats(app: &mut WhatsAppApp) {
    let mixed_size = std::env::var("VELO_REVIEW_ROWS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|v| matches!(v, 1000 | 5000 | 10000));
    let stress = std::env::var_os("VELO_REVIEW_10K").is_some() || mixed_size.is_some();
    let images = stress.then(review_images);
    let now = velo_core::clock::now_utc();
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
            // What was sent has more commands than what is still on its way.
            if msg.is_from_me && std::env::var_os("VELO_REVIEW_MENU").is_some() {
                msg.status = velo_core::MessageStatus::Read;
            }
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
            // "own" puts the photo in the message after it, which is ours.
            let photo_at = match std::env::var("VELO_REVIEW_PHOTO").as_deref() {
                Ok("own") => 5,
                _ => 4,
            };
            if i == 0 && j == photo_at && std::env::var_os("VELO_REVIEW_PHOTO").is_some() {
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
        if i == 0
            && let Ok(mode) = std::env::var("VELO_REVIEW_CARDS")
        {
            for mut msg in card_messages(&mode, &jid) {
                if std::env::var_os("VELO_REVIEW_LINK_PICTURES").is_some()
                    && let Some(preview) = &mut msg.link_preview
                {
                    app.review_link_picture(preview);
                }
                chat.add_message(msg);
            }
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
        if std::env::var_os("VELO_REVIEW_MENTIONS").is_some() {
            if chat.unread_count > 0 {
                chat.is_group = true;
                chat.unread_for_me = true;
            }
            if i == 0 {
                for message in chat.messages.iter_mut().filter(|m| !m.is_from_me).take(2) {
                    message.for_me = Some(velo_core::ForMe::Mention);
                }
            }
        }
        app.chats.push(Arc::new(chat));
    }
}

/// The last messages of the first chat, by what is being looked at: "place",
/// "link", or a number of photos for an album.
fn card_messages(mode: &str, jid: &str) -> Vec<ChatMessage> {
    const PICTURES: [&[u8]; 4] = [
        include_bytes!("../../assets/wallpapers/lagoon-fold.jpg"),
        include_bytes!("../../assets/wallpapers/sunset-coast.jpg"),
        include_bytes!("../../assets/wallpapers/alpine-dawn.jpg"),
        include_bytes!("../../assets/wallpapers/golden-coast.jpg"),
    ];
    let small = || {
        let picture = image::load_from_memory(PICTURES[1])
            .unwrap()
            .thumbnail(320, 320);
        let mut jpeg = std::io::Cursor::new(Vec::new());
        picture
            .to_rgb8()
            .write_to(&mut jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        jpeg.into_inner()
    };
    let now = velo_core::clock::now_utc();
    let incoming = |id: &str, text: &str| {
        let mut msg = ChatMessage::new_incoming(id.into(), jid.into(), text.into());
        msg.timestamp = now;
        msg
    };
    match mode {
        "place" => {
            let mut plain = incoming("place-0", "West Gallery\n12 Example Street");
            plain.location = velo_core::LocationContent::new(12.345678, -45.678901);
            let mut live = incoming("place-1", "Live location");
            live.location = velo_core::LocationContent::new(12.5, 45.25).map(|mut place| {
                place.live = true;
                place.with_thumbnail(Some(&small()))
            });
            vec![plain, live]
        }
        "link" => {
            let url = "https://www.example.com/exhibition";
            let preview = |description: &str| {
                velo_core::LinkPreview::new(url, "Winter exhibition opens Saturday", description)
            };
            let mut bare = incoming("link-0", &format!("Have you seen {url}"));
            bare.link_preview = preview("");
            let mut full = ChatMessage::new_outgoing("link-1".into(), format!("Yes! {url}"));
            full.timestamp = now;
            full.link_preview = preview("Forty prints from the west coast, with a talk at five and drinks after. Free entry for members.")
                .map(|preview| preview.with_thumbnail(Some(&small())));
            vec![bare, full]
        }
        count => (0..count.parse().expect("a number of photos"))
            .map(|n: usize| {
                let mut msg = incoming(
                    &format!("album-{n}"),
                    if n == 0 { "The hanging" } else { "" },
                );
                let mut photo = velo_core::MediaContent::image(
                    Arc::new(PICTURES[n % PICTURES.len()].to_vec()),
                    "image/jpeg".into(),
                    false,
                );
                (photo.width, photo.height) = (Some(1600), Some(1000));
                msg.media = Some(photo);
                msg.album = Some(velo_core::AlbumPart::Item {
                    album_id: "SET".into(),
                });
                if n == 1 {
                    msg.reactions
                        .insert("❤️".into(), vec!["a".into(), "b".into()]);
                }
                msg
            })
            .collect(),
    }
}

/// A made-up picture for somebody there is no chat with, as if WhatsApp had
/// answered. The other members keep the silhouette.
fn review_member_picture(app: &mut WhatsAppApp, jid: &str) {
    let key = format!("review-member-{jid}");
    let pixels = image::RgbaImage::from_fn(96, 96, |x, y| {
        let face = (x as f32 - 48.).hypot(y as f32 - 42.) < 22.;
        let shade = if face { 235 } else { 60 + y as u8 };
        image::Rgba([110, 90, shade, 255])
    });
    let picture = gpui::RenderImage::new(smallvec::smallvec![image::Frame::new(pixels)]);
    crate::session::put_avatar_image(key.clone(), Arc::new(picture), 96 * 96 * 4);
    app.people_pictures.keep(jid, key);
}

fn review_pile(app: &mut WhatsAppApp, mode: &str, cx: &mut Context<WhatsAppApp>) {
    const PEOPLE: [&str; 4] = ["Mira", "Kai", "Arun", "Lea"];
    // Chat, whether it is a group, who writes, what, and how many times.
    let script: Vec<(&str, bool, usize, &str, usize)> = match mode {
        "one" => vec![
            ("Mira", false, 0, "Bring the tripod too", 11),
            ("Mira", false, 0, "And the spare battery, please", 1),
        ],
        "flood" => (0..48)
            .map(|n| ("Weekend hikes", true, n % 4, "I can drive four people", 1))
            .collect(),
        "two" => vec![
            ("Kai", false, 1, "See you at four", 1),
            (
                "Weekend hikes",
                true,
                0,
                "Shall we take the early train on Sunday?",
                5,
            ),
        ],
        "kinds" => vec![
            ("Lea", false, 3, "voice", 1),
            ("Design notes", true, 2, "poll", 1),
            ("Arun", false, 2, "file", 1),
            ("Book club", true, 0, "sticker", 1),
            ("Kai", false, 1, "video:From the roof", 1),
            ("Mira", false, 0, "photo:The light at four", 1),
        ],
        _ => vec![
            ("Design notes", true, 2, "Try the blue version", 3),
            ("Arun", false, 2, "Sent the guest list", 1),
            ("Lea", false, 3, "Dinner at eight?", 9),
            ("Book club", true, 0, "Saturday works for me", 1),
            ("North Loop", true, 2, "The map looks good", 2),
            ("Mira", false, 0, "Bring the tripod too", 12),
            ("Kai", false, 1, "See you at four", 1),
            ("Weekend hikes", true, 0, "Up there!", 5),
        ],
    };
    let address = |name: &str| format!("{}@example.invalid", name.replace(' ', "-"));
    for name in ["Mira", "Lea", "Weekend hikes", "North Loop"] {
        review_member_picture(app, &address(name));
    }
    for (chat, group, who, text, times) in script {
        let mut message =
            ChatMessage::new_incoming("m".into(), address(PEOPLE[who]), String::new());
        message.sender_name = Some(PEOPLE[who].into());
        let picture = |bytes: &[u8], mime: &str| {
            velo_core::MediaContent::image(Arc::new(bytes.to_vec()), mime.into(), true)
        };
        let view = include_bytes!("../../assets/wallpapers/sunset-coast.jpg");
        let sticker = include_bytes!("../../assets/stickers/english-00.webp");
        let (kind, words) = text.split_once(':').unwrap_or((text, ""));
        let mut media = match kind {
            "photo" | "video" => picture(view, "image/jpeg"),
            "sticker" => picture(sticker, "image/webp"),
            _ => picture(&[], ""),
        };
        media.media_type = match kind {
            "photo" => velo_core::MediaType::Image,
            "video" => velo_core::MediaType::Video,
            "sticker" => velo_core::MediaType::Sticker,
            "voice" => velo_core::MediaType::Audio,
            _ => velo_core::MediaType::Document,
        };
        media.duration_secs = Some(24);
        media.waveform = Some(Arc::new(
            (0..64_usize)
                .map(|n| [30, 70, 45, 95, 60, 25, 80][n % 7])
                .collect(),
        ));
        media.file_name = Some("Train tickets.pdf".into());
        if ["photo", "video", "sticker", "voice", "file"].contains(&kind) {
            message.content = words.into();
            message.media = Some(media);
        } else {
            message.content = text.into();
        }
        let mut said = message_pile::said(&message);
        if kind == "poll" {
            said.text = "Which day suits you?".into();
            said.look = message_pile::Look::Poll;
        }
        for _ in 0..times {
            app.message_pile.update(cx, |pile, cx| {
                let incoming = message_pile::Incoming {
                    chat: address(chat),
                    title: chat.into(),
                    group,
                    said: said.clone(),
                };
                pile.receive(incoming, cx);
                pile.stay();
            });
        }
    }
    if std::env::var_os("VELO_REVIEW_PILE_OPEN").is_some() {
        app.message_pile.update(cx, |pile, cx| pile.hover(true, cx));
    }
}

fn review_group(app: &mut WhatsAppApp, window: &mut Window, cx: &mut Context<WhatsAppApp>) {
    let jid = "review@g.us";
    review_member_picture(app, "sample1@example.invalid");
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
    let now = velo_core::clock::now_utc();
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

/// One message of every kind that can carry a device mark, or go without.
/// The ids only have the shapes of real ones.
fn review_sender_devices(
    app: &mut WhatsAppApp,
    mode: &str,
    window: &mut Window,
    cx: &mut Context<WhatsAppApp>,
) {
    let group = mode == "group";
    let jid = if group {
        "review-devices@g.us"
    } else {
        "review-devices@example.invalid"
    };
    let mut chat = Chat::new(jid.into());
    chat.is_group = group;
    chat.name = if group { "Studio collective" } else { "Mira" }.into();
    let picture =
        || Arc::new(include_bytes!("../../assets/wallpapers/previews/sunset-coast.jpg").to_vec());
    // A plain disc: a sticker has to be a WebP to be drawn.
    let sticker = || {
        let disc = image::RgbaImage::from_fn(128, 128, |x, y| {
            let (x, y) = (x as i32 - 64, y as i32 - 64);
            let inside = x * x + y * y < 60 * 60;
            image::Rgba([240, 180, 60, if inside { 255 } else { 0 }])
        });
        let mut bytes = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
            .encode(disc.as_raw(), 128, 128, image::ExtendedColorType::Rgba8)
            .expect("fixture WebP");
        Arc::new(bytes)
    };
    let now = velo_core::clock::now_utc();
    let long = "Around four would be perfect. The sun comes through the west windows just before five, so we can try the lamps in the dark as well.";
    let rows = [
        ("AC000000000000000000000000000001", "Mira", "ok"),
        ("AC000000000000000000000000000002", "Mira", long),
        (
            "3A000000000000000003",
            "Kai",
            "I can help with the lighting.",
        ),
        ("3A000000000000000004", "Kai", "[photo]"),
        ("3EB0000000000000000005", "Arun", "Sent the guest list"),
        ("AC000000000000000000000000000006", "Arun", "[sticker]"),
        ("unknown-7", "Noor", "Nobody can tell where this is from."),
        ("3A000000000000000008", "", "From my phone"),
        ("3EB0000000000000000009", "", "👍 from here"),
        ("3EB000000000000000000A", "", "[photo]"),
    ];
    for (index, (id, name, body)) in rows.into_iter().enumerate() {
        let from_me = name.is_empty();
        let mut message = if from_me {
            ChatMessage::new_outgoing(id.into(), body.into())
        } else {
            let sender = if group {
                format!("{}@example.invalid", name.to_lowercase())
            } else {
                jid.to_owned()
            };
            ChatMessage::new_incoming(id.into(), sender, body.into())
        };
        if from_me {
            message.status = velo_core::MessageStatus::Read;
        } else if group {
            message.sender_name = Some(name.into());
        }
        let media = match body {
            "[photo]" => {
                let mut photo =
                    velo_core::MediaContent::image(picture(), "image/jpeg".into(), false);
                photo.width = Some(1600);
                photo.height = Some(1000);
                Some(photo)
            }
            "[sticker]" => Some(velo_core::MediaContent::sticker(
                sticker(),
                "image/webp".into(),
                false,
                false,
            )),
            _ => None,
        };
        if media.is_some() {
            message.content.clear();
            message.is_text = false;
            message.media = media;
        }
        message.edited = index == 1;
        message.timestamp = now - chrono::TimeDelta::minutes(12 - index as i64);
        chat.messages.push(message);
    }
    app.chats.push(Arc::new(chat));
    app.invalidate_chat_cache();
    app.select_chat(jid.into(), ChatOpen::ToCompose, window, cx);
    if mode == "info" {
        let id = "3A000000000000000008";
        app.open_message_info(jid, id, cx);
        app.review_message_info_answer(velo_core::MessageInfo {
            chat_jid: jid.into(),
            message_id: id.into(),
            recipients: Vec::new(),
        });
    }
}

/// Isolated chat-path fixtures for unread, group avatars, reactions and `@`.
fn review_chat_polish(
    app: &mut WhatsAppApp,
    window: &mut Window,
    cx: &mut Context<WhatsAppApp>,
    mode: &str,
) {
    match mode {
        "announcements" | "announcement-replies" => {
            let replies = seed_announcements_review_chat(app);
            app.select_chat(ANNOUNCEMENTS_CHAT.into(), ChatOpen::ToCompose, window, cx);
            if mode == "announcement-replies" {
                app.open_thread_replies(ANNOUNCEMENTS_CHAT, "review-post-0", window, cx);
                app.show_thread_replies(ANNOUNCEMENTS_CHAT, "review-post-0", Ok(replies), cx);
            }
        }
        "status" => {
            let author = seed_status_review(app);
            app.destination = Destination::Status;
            app.open_status(author, cx);
        }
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
        // The chips with stickers in them; "-list" and "-hover" for who gave
        // them, "-picker" for the page they are chosen on.
        "sticker-reactions"
        | "sticker-reactions-hover"
        | "sticker-reactions-list"
        | "sticker-reactions-picker" => {
            seed_reactions_review_chat(app);
            seed_sticker_reactions(app);
            app.select_chat(REACTIONS_CHAT.into(), ChatOpen::ToCompose, window, cx);
            if mode.ends_with("-list") {
                let show = reactors::ShowReactors {
                    jid: REACTIONS_CHAT.into(),
                    id: "review-reactions-0".into(),
                };
                app.open_reactors(&show, cx);
            }
            if mode.ends_with("-picker") {
                app.open_full_reaction_picker("review-reactions-7", window, cx);
                app.show_reaction_stickers(true, window, cx);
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
        "mentions" => {
            seed_mentions_review_chat(app);
            app.select_chat(
                "review-mentions@g.us".into(),
                ChatOpen::ToCompose,
                window,
                cx,
            );
        }
        "poll" | "poll-votes" | "poll-votes-missing" => {
            seed_poll_review_chat(app);
            app.select_chat("review-poll@g.us".into(), ChatOpen::ToCompose, window, cx);
            if mode == "poll-votes-missing" {
                app.earlier_votes_unanswered("review-poll@g.us", "review-poll-several");
            }
            if mode != "poll" {
                app.open_poll_votes(
                    "review-poll@g.us",
                    "review-poll-several",
                    None,
                    false,
                    window,
                    cx,
                );
            }
        }
        // Message info of our own poll.
        "poll-info" => {
            seed_votes_panel(app, mode, true);
            let (jid, id) = ("review-votes@g.us", "review-votes-poll");
            app.select_chat(jid.into(), ChatOpen::ToCompose, window, cx);
            app.open_message_info(jid, id, cx);
            app.review_message_info_answer(velo_core::MessageInfo {
                chat_jid: jid.into(),
                message_id: id.into(),
                recipients: Vec::new(),
            });
        }
        // The panel beside the chat: everybody, one answer, enough people to
        // search, nobody yet, and who has not voted.
        "votes" | "votes-chosen" | "votes-many" | "votes-nobody" | "votes-waiting" => {
            seed_votes_panel(app, mode, false);
            let jid = "review-votes@g.us";
            app.select_chat(jid.into(), ChatOpen::ToCompose, window, cx);
            let answer = match mode {
                "votes-chosen" => Some(1),
                "votes-many" => Some(5),
                _ => None,
            };
            app.open_poll_votes(jid, "review-votes-poll", answer, false, window, cx);
            if mode == "votes-waiting" {
                app.review_not_voted(cx);
            }
        }
        // A poll that was not sent, under one that was.
        "poll-unsent" => {
            seed_votes_panel(app, mode, true);
            let jid = "review-votes@g.us";
            app.select_chat(jid.into(), ChatOpen::ToCompose, window, cx);
            app.send_new_poll(
                jid,
                velo_core::PollContent {
                    question: "Pizza after?".into(),
                    options: vec!["Yes".into(), "No".into()],
                    selectable_count: 1,
                    votes: Vec::new(),
                },
                cx,
            );
        }
        "polls" | "polls-several" | "polls-long" => {
            seed_poll_states(app, mode);
            app.select_chat("review-polls@g.us".into(), ChatOpen::ToCompose, window, cx);
        }
        "files" | "files-types" | "files-busy" | "files-group" => {
            let jid = seed_files_review_chat(app, mode, cx);
            app.select_chat(jid, ChatOpen::ToCompose, window, cx);
        }
        "runs" | "runs-media" | "emoji" | "emoji-marks" => {
            seed_runs_review_chat(app, mode);
            app.select_chat("review-runs@g.us".into(), ChatOpen::ToCompose, window, cx);
        }
        "private-reply" => {
            seed_runs_review_chat(app, "runs");
            let group = "review-runs@g.us";
            app.select_chat(group.into(), ChatOpen::ToCompose, window, cx);
            app.begin_private_reply("review-runs-11", window, cx);
            let person = app.selected_chat.clone().expect("a private chat");
            let mut answer = velo_core::ChatMessage::new_outgoing(
                "review-private".into(),
                "No problem at all".into(),
            );
            answer.status = velo_core::MessageStatus::Read;
            answer.quoted = app.reply_to.clone().map(Into::into);
            app.add_message_to_chat(&person, answer, cx);
        }
        _ => {}
    }
}

/// A made-up first page, small as WhatsApp sends one: a list, a plan, a poster
/// or a letter.
fn review_page(kind: usize) -> Vec<u8> {
    use image::{ImageEncoder as _, Rgb};
    let (width, height) = (400u32, 566u32);
    let mut page = image::RgbImage::from_pixel(width, height, Rgb([252, 252, 250]));
    let mut fill = |x: u32, y: u32, w: u32, h: u32, colour: [u8; 3]| {
        for y in y..(y + h).min(height) {
            for x in x..(x + w).min(width) {
                page.put_pixel(x, y, Rgb(colour));
            }
        }
    };
    let ink = [70, 74, 82];
    let pale = [196, 200, 206];
    match kind % 4 {
        0 => {
            fill(48, 44, 170, 16, ink);
            for row in 0..14 {
                let y = 88 + row * 32;
                fill(48, y, 14, 14, [120, 170, 140]);
                fill(76, y + 2, 120 + (row * 37) % 70, 9, pale);
                fill(290, y + 2, 60, 9, pale);
            }
        }
        1 => {
            fill(48, 40, 130, 14, ink);
            for (x, y, w, h) in [
                (48, 80, 304, 6),
                (48, 80, 6, 300),
                (346, 80, 6, 300),
                (48, 374, 304, 6),
                (190, 80, 6, 150),
                (48, 224, 100, 6),
                (240, 224, 112, 6),
            ] {
                fill(x, y, w, h, [96, 104, 118]);
            }
            fill(220, 110, 90, 60, [214, 226, 240]);
        }
        2 => {
            fill(0, 0, 400, 250, [223, 122, 84]);
            fill(48, 60, 220, 26, [255, 244, 232]);
            fill(48, 104, 140, 14, [255, 226, 206]);
            fill(280, 130, 80, 80, [250, 206, 120]);
            for row in 0..8 {
                fill(48, 290 + row * 28, 300 - (row * 43) % 90, 9, pale);
            }
        }
        _ => {
            fill(130, 60, 140, 16, ink);
            for row in 0..16 {
                fill(60, 110 + row * 24, 280 - (row * 61) % 110, 8, pale);
            }
        }
    }
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut bytes)
        .write_image(page.as_raw(), width, height, image::ExtendedColorType::Rgb8)
        .expect("fixture JPEG");
    bytes
}

/// Files alone and in blocks. Answers the chat to open.
fn seed_files_review_chat(app: &mut WhatsAppApp, mode: &str, cx: &mut App) -> String {
    const MIRA: &str = "fixture0@example.invalid";
    const KAI: &str = "fixture3@example.invalid";
    const ME: &str = "";
    const MB: f64 = 1024. * 1024.;
    let jid = if mode == "files-group" {
        "review-files@g.us"
    } else {
        "review-files@example.invalid"
    };
    let mut chat = Chat::new(jid.into());
    chat.is_group = mode == "files-group";
    chat.name = "Studio Eight".into();
    let start = velo_core::clock::now_utc() - chrono::TimeDelta::minutes(90);
    let mut minute = 0;
    let mut add = |from: &str, text: &str, file: Option<(&str, f64, Option<usize>)>| {
        // Files follow each other at once, and anything else after a while.
        minute += if file.is_some() && text.is_empty() {
            1
        } else {
            4
        };
        let id = format!("review-file-{}", chat.messages.len());
        let mut message = if from == ME {
            ChatMessage::new_outgoing(id, text.into())
        } else {
            ChatMessage::new_incoming(id, from.into(), text.into())
        };
        message.timestamp = start + chrono::TimeDelta::minutes(minute);
        message.status = velo_core::MessageStatus::Read;
        message.sender_name = Some(if from == KAI { "Kai" } else { "Mira" }.into());
        if let Some((name, megabytes, page)) = file {
            let mime = if name.ends_with(".pdf") {
                "application/pdf"
            } else {
                "application/octet-stream"
            };
            message.is_text = false;
            message.media = Some(
                velo_core::MediaContent::document(mime.into(), Some(name.into()))
                    .with_page_picture(page.map(review_page))
                    .with_download(Some(velo_core::DownloadableMedia {
                        direct_path: "/synthetic".into(),
                        media_key: vec![],
                        file_enc_sha256: vec![],
                        file_sha256: vec![],
                        static_url: None,
                        is_thumbnail: false,
                        file_length: (megabytes * MB) as u64,
                        mime_type: mime.into(),
                        duration_secs: None,
                        download_type: wacore::download::MediaType::Document,
                    })),
            );
        }
        chat.messages.push(message);
        chat.messages.len() - 1
    };
    let long = "Invitation text for the summer exhibition, second version (final).pdf";
    match mode {
        "files-types" => {
            add(MIRA, "And the rest", None);
            add(MIRA, "", Some(("Prices.xlsx", 0.0605, None)));
            add(MIRA, "", Some(("Table order.docx", 0.082, None)));
            add(MIRA, "", Some(("Studio photos.zip", 48., None)));
            add(MIRA, "", Some(("Guest list.pdf", 1.3, Some(0))));
            add(ME, "", Some(("Table order.docx", 0.082, None)));
            add(ME, "Here are ours", None);
            add(ME, "", Some(("Floor plan.pdf", 1.4, Some(1))));
            add(ME, "", Some(("notes", 0.002, None)));
            add(ME, "", Some(("Budget.xlsx", 0.3, None)));
        }
        "files-busy" => {
            add(MIRA, "", Some(("Guest list.pdf", 1.3, Some(0))));
            add(MIRA, "", Some(("Floor plan.pdf", 1.4, Some(1))));
            add(MIRA, "", Some(("Prices.xlsx", 2.4, None)));
            add(ME, "", Some(("Poster.pdf", 3.2, Some(2))));
            add(ME, "Thank you", None);
            add(MIRA, "", Some(("Letter.pdf", 1.3, Some(3))));
        }
        "files-group" => {
            add(MIRA, "", Some(("Guest list.pdf", 1.3, Some(0))));
            add(MIRA, "", Some((long, 1.8, Some(3))));
            add(KAI, "", Some(("Floor plan.pdf", 1.4, Some(1))));
            add(
                MIRA,
                "This is the poster",
                Some(("Poster.pdf", 3.2, Some(2))),
            );
            let answer = add(KAI, "", Some(("Letter.pdf", 0.4, Some(3))));
            chat.messages[answer].quoted = Some(velo_core::QuotedMessage {
                message_id: "review-file-3".into(),
                sender: MIRA.into(),
                sender_name: "Mira".into(),
                preview: "This is the poster".into(),
                kind: None,
                from_status: false,
                from_chat: None,
            });
        }
        _ => {
            add(MIRA, "", Some(("Guest list.pdf", 1.3, Some(0))));
            let liked = add(
                MIRA,
                "",
                Some(("Floor plan, ground floor.pdf", 1.4, Some(1))),
            );
            add(MIRA, "", Some(("Print order (reviewed).pdf", 1.6, Some(2))));
            add(MIRA, "", Some((long, 1.8, Some(3))));
            add(ME, "Thanks, and the last ones?", None);
            add(MIRA, "", Some(("Guest list.pdf", 1.3, Some(0))));
            add(MIRA, "", Some(("Floor plan.pdf", 1.4, Some(1))));
            add(MIRA, "", Some(("Print order (reviewed).pdf", 1.6, Some(2))));
            add(ME, "", Some(("Table order.docx", 0.082, None)));
            add(
                MIRA,
                "The door is on the left",
                Some(("Floor plan.pdf", 1.4, Some(1))),
            );
            chat.messages[liked]
                .reactions
                .insert("👍".into(), vec![KAI.into()]);
        }
    }
    app.chats.push(Arc::new(chat));
    app.invalidate_chat_cache();
    if mode == "files-busy" {
        let total = (1.4 * MB) as u64;
        app.review_file_transfer(jid, "review-file-1", total, Some(total * 6 / 10), cx);
        app.review_file_transfer(jid, "review-file-2", total, None, cx);
        let total = (3.2 * MB) as u64;
        app.review_file_transfer(jid, "review-file-3", total, Some(total / 4), cx);
    }
    jid.into()
}

/// Tags of a two-word and a three-word name in a received message, a sent one
/// and a caption, and a word after an `@` that tags nobody.
fn seed_mentions_review_chat(app: &mut WhatsAppApp) {
    let jid = "review-mentions@g.us";
    let mut group = Chat::new(jid.into());
    group.is_group = true;
    group.name = "Weekend walks".into();
    let now = velo_core::clock::now_utc();
    let people = [("9990001", "Leela Raman"), ("9990002", "Ana Maria Lima")];
    let rows = [
        (
            "Mira",
            "Is @9990001 coming too? @9990002 has the *big* tent.",
        ),
        ("", "@9990002 and @9990001: we leave from the station."),
        ("Kai", "See you @noon, nobody is tagged here."),
        ("Kai", "The view @9990002 told us about"),
    ];
    let last = rows.len() - 1;
    for (i, (name, body)) in rows.into_iter().enumerate() {
        let id = format!("review-mentions-{i}");
        let tagged: Vec<_> = people
            .iter()
            .copied()
            .filter(|(user, _)| body.contains(&format!("@{user}")))
            .collect();
        let named = velo_core::name_mentions(body, &tagged, false, false);
        let mut msg = if name.is_empty() {
            ChatMessage::new_outgoing(id, named.text)
        } else {
            let sender = format!("{}@example.invalid", name.to_lowercase());
            ChatMessage::new_incoming(id, sender, named.text)
        };
        msg.mentions = named.mentions;
        if name.is_empty() {
            msg.status = velo_core::MessageStatus::Read;
        } else {
            msg.sender_name = Some(name.into());
        }
        if i == last {
            let mut photo = velo_core::MediaContent::image(
                Arc::new(include_bytes!("../../assets/wallpapers/alpine-dawn.jpg").to_vec()),
                "image/jpeg".into(),
                false,
            );
            photo.width = Some(1600);
            photo.height = Some(1000);
            photo.caption = Some(msg.content.clone());
            msg.is_text = false;
            msg.media = Some(photo);
        }
        msg.timestamp = now - chrono::TimeDelta::minutes(10 - i as i64);
        group.messages.push(msg);
    }
    app.chats.push(Arc::new(group));
    app.invalidate_chat_cache();
}

/// Three polls: one choice with our vote in it, several choices with enough
/// voters to need "+N", and one nobody is known to have voted in. Under them
/// a reply to a poll, and one to a message that was deleted.
fn seed_poll_review_chat(app: &mut WhatsAppApp) {
    let jid = "review-poll@g.us";
    let mut group = Chat::new(jid.into());
    group.is_group = true;
    group.name = "Weekend walks".into();
    let now = velo_core::clock::now_utc();
    let ago = |minutes| now - chrono::TimeDelta::minutes(minutes);
    let people = [
        "Mira",
        "Kai",
        "Arun",
        "Noor",
        "Jonas",
        "Priya",
        "Leela Raman",
    ];
    let vote = |person: usize, options: &[u32]| velo_core::PollVote {
        voter: format!("sample{}@example.invalid", person + 1),
        name: Some(people[person].into()),
        from_me: false,
        options: options.to_vec(),
        at: Some(ago(5 + person as i64)),
    };
    let own = |options: &[u32]| velo_core::PollVote {
        voter: String::new(),
        name: None,
        from_me: true,
        options: options.to_vec(),
        at: Some(ago(4)),
    };
    let polls = [
        (
            "review-poll-one",
            false,
            "Which day suits you?",
            &["Saturday", "Sunday"][..],
            1,
            vec![own(&[0]), vote(0, &[0]), vote(1, &[1])],
        ),
        (
            "review-poll-several",
            true,
            "Where should we go?",
            &[
                "The lake",
                "The old railway path, if the bridge by the mill is open again",
                "The hills",
                "The coast",
            ][..],
            0,
            vec![
                own(&[0, 2]),
                vote(0, &[0]),
                vote(1, &[0, 1]),
                vote(2, &[0, 2]),
                vote(3, &[0]),
                vote(4, &[0, 1]),
                vote(5, &[2]),
                vote(6, &[0]),
            ],
        ),
        (
            "review-poll-none",
            false,
            "Who brings lunch?",
            &["I can", "Next time"][..],
            1,
            Vec::new(),
        ),
    ];
    for (place, (id, from_me, question, options, selectable_count, votes)) in
        polls.into_iter().enumerate()
    {
        let mut message = if from_me {
            ChatMessage::new_outgoing(id.into(), String::new())
        } else {
            let mut message = ChatMessage::new_incoming(
                id.into(),
                "sample1@example.invalid".into(),
                String::new(),
            );
            message.sender_name = Some("Mira".into());
            message
        };
        message.timestamp = ago(30 - place as i64);
        message.poll = Some(velo_core::PollContent {
            question: question.into(),
            options: options.iter().map(|option| option.to_string()).collect(),
            selectable_count,
            votes,
        });
        group.messages.push(message);
    }
    for (place, (id, from_me, text, quoted_id, preview, kind)) in [
        (
            "review-poll-reply",
            false,
            "I can on Sunday",
            "review-poll-one",
            "Which day suits you?",
            Some(velo_core::QuotedKind::Poll),
        ),
        (
            "review-poll-deleted-reply",
            true,
            "No problem",
            "review-poll-gone",
            velo_core::DELETED_PLACEHOLDER,
            None,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut message = if from_me {
            ChatMessage::new_outgoing(id.into(), text.into())
        } else {
            let mut message =
                ChatMessage::new_incoming(id.into(), "sample2@example.invalid".into(), text.into());
            message.sender_name = Some("Kai".into());
            message
        };
        message.timestamp = ago(3 - place as i64);
        message.quoted = Some(velo_core::QuotedMessage {
            message_id: quoted_id.into(),
            sender: "sample1@example.invalid".into(),
            sender_name: "Mira".into(),
            preview: preview.into(),
            kind,
            from_status: false,
            from_chat: None,
        });
        group.messages.push(message);
    }
    app.chats.push(Arc::new(group));
    app.invalidate_chat_cache();
}

/// One poll in a group whose members are known, for the panel of its votes.
fn seed_votes_panel(app: &mut WhatsAppApp, mode: &str, ours: bool) {
    const PEOPLE: [&str; 10] = [
        "Us", "Mira", "Kai", "Noor", "Lea", "Omar", "Jonas", "Priya", "Arun", "Ines",
    ];
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let jid = "review-votes@g.us";
    let person = |place: usize| format!("sample{place}@example.invalid");
    for place in [1, 3, 6] {
        review_member_picture(app, &person(place));
    }
    let name = |place: usize| match PEOPLE.get(place) {
        Some(name) => (*name).to_owned(),
        None => format!("Walker {place:02}"),
    };
    // Who chose what, by person. Person 0 is us.
    let (question, options, members, votes): (_, &[&str], _, Vec<(usize, u32)>) = match mode {
        "votes-many" => (
            "Best month for the trip?",
            &MONTHS,
            34,
            (0..30)
                .map(|place| (place, if place % 3 == 0 { 5 } else { place as u32 % 12 }))
                .collect(),
        ),
        "votes-nobody" => (
            "Eat there or bring food?",
            &["Eat there", "Bring food"],
            4,
            Vec::new(),
        ),
        _ => (
            "Which day?",
            &["Friday", "Saturday", "Sunday"],
            5,
            vec![(1, 0), (2, 0), (0, 1)],
        ),
    };
    let now = velo_core::clock::now_utc();
    let ago = |minutes| now - chrono::TimeDelta::minutes(minutes);
    let mut group = Chat::new(jid.into());
    group.is_group = true;
    group.name = "Weekend walks".into();
    let id = "review-votes-poll".to_string();
    let mut message = if ours {
        let mut message = ChatMessage::new_outgoing(id, String::new());
        message.status = MessageStatus::Read;
        message
    } else {
        let mut message = ChatMessage::new_incoming(id, person(2), String::new());
        message.sender_name = Some(name(2));
        message
    };
    message.timestamp = ago(70);
    message.poll = Some(velo_core::PollContent {
        question: question.into(),
        options: options.iter().map(|option| option.to_string()).collect(),
        selectable_count: 1,
        votes: votes
            .into_iter()
            .enumerate()
            .map(|(age, (place, option))| velo_core::PollVote {
                voter: if place == 0 {
                    String::new()
                } else {
                    person(place)
                },
                name: (place != 0).then(|| name(place)),
                from_me: place == 0,
                options: vec![option],
                at: Some(ago(2 + 2 * age as i64)),
            })
            .collect(),
    });
    group.messages.push(message);
    app.chats.push(Arc::new(group));
    app.group_rosters.insert(
        jid.into(),
        velo_core::GroupRoster {
            jid: jid.into(),
            members: (0..members)
                .map(|place| velo_core::GroupMember {
                    jid: person(place),
                    name: Some(name(place)),
                    phone: None,
                    is_self: place == 0,
                    is_admin: false,
                })
                .collect(),
            posting_blocked: None,
            details: None,
            posting_known: true,
        },
    );
    app.account_name.get_or_insert_with(|| "Sam".into());
    app.invalidate_chat_cache();
}

/// Every state of a poll in the conversation, a screen at a time: `polls` has
/// one answer to give and what happens to a vote, `polls-several` several
/// answers and votes that may be missing, `polls-long` long texts and the
/// most answers there can be. Some of the people have pictures.
fn seed_poll_states(app: &mut WhatsAppApp, mode: &str) {
    struct Sample {
        id: &'static str,
        from_me: bool,
        question: &'static str,
        options: Vec<&'static str>,
        limit: u32,
        /// Who voted for what. Person 0 is us.
        votes: Vec<(usize, Vec<u32>)>,
    }
    let jid = "review-polls@g.us";
    const PEOPLE: [&str; 8] = [
        "Us", "Mira", "Kai", "Arun", "Noor", "Jonas", "Priya", "Leela",
    ];
    let person = |place: usize| format!("sample{place}@example.invalid");
    for place in [1, 4, 6] {
        review_member_picture(app, &person(place));
    }
    let sample = |id, from_me, question, options: &[&'static str], limit, votes| Sample {
        id,
        from_me,
        question,
        options: options.to_vec(),
        limit,
        votes,
    };
    let samples = match mode {
        "polls" => vec![
            sample(
                "open",
                false,
                "Lunch today?",
                &["Noodles", "Pizza"],
                1,
                vec![],
            ),
            sample(
                "voted",
                true,
                "Which day?",
                &["Friday", "Saturday", "Sunday"],
                1,
                vec![
                    (0, vec![1]),
                    (1, vec![0]),
                    (2, vec![0]),
                    (3, vec![1]),
                    (4, vec![0]),
                    (5, vec![0]),
                    (6, vec![0]),
                ],
            ),
            sample(
                "sending",
                false,
                "Film or games after?",
                &["Film", "Games"],
                1,
                vec![(2, vec![0]), (4, vec![1])],
            ),
            sample(
                "failed",
                false,
                "Tea or coffee?",
                &["Tea", "Coffee"],
                1,
                vec![(3, vec![0]), (4, vec![1])],
            ),
        ],
        "polls-several" => vec![
            sample(
                "several",
                true,
                "What should I bring?",
                &["Salad", "Bread", "Juice"],
                0,
                vec![
                    (0, vec![1, 2]),
                    (1, vec![0, 1]),
                    (2, vec![0]),
                    (3, vec![0]),
                    (4, vec![2]),
                ],
            ),
            sample(
                "limited",
                false,
                "How do we get there?",
                &["Train", "Car", "Bike"],
                2,
                vec![(0, vec![0]), (5, vec![0, 2])],
            ),
            sample(
                "missing",
                false,
                "Train or car?",
                &["Train", "Car"],
                1,
                vec![(1, vec![0]), (4, vec![0]), (3, vec![1])],
            ),
        ],
        _ => vec![
            sample(
                "many",
                true,
                "Best month for the trip?",
                &[
                    "January",
                    "February",
                    "March",
                    "April",
                    "May",
                    "June",
                    "July",
                    "August",
                    "September",
                    "October",
                    "November",
                    "December",
                ],
                1,
                vec![
                    (0, vec![5]),
                    (1, vec![5]),
                    (2, vec![4]),
                    (3, vec![5]),
                    (4, vec![6]),
                    (5, vec![5]),
                    (6, vec![5]),
                ],
            ),
            sample(
                "long",
                false,
                "Who can help on moving day, and when would it suit you best?",
                &[
                    "Early in the morning, before it gets hot",
                    "Donaudampfschifffahrtsgesellschaft",
                    "Evening",
                ],
                0,
                vec![
                    (0, vec![0, 2]),
                    (1, vec![0]),
                    (2, vec![0, 1]),
                    (3, vec![0]),
                    (5, vec![0]),
                ],
            ),
        ],
    };
    let mut group = Chat::new(jid.into());
    group.is_group = true;
    group.name = "Weekend walks".into();
    let now = velo_core::clock::now_utc();
    let ago = |minutes| now - chrono::TimeDelta::minutes(minutes);
    for (place, sample) in samples.into_iter().enumerate() {
        let id = format!("review-polls-{}", sample.id);
        // Two people ask in turn, so that each poll starts a run of its own.
        let asker = 1 + place % 2;
        let mut message = if sample.from_me {
            ChatMessage::new_outgoing(id, String::new())
        } else {
            let mut message = ChatMessage::new_incoming(id, person(asker), String::new());
            message.sender_name = Some(PEOPLE[asker].into());
            message
        };
        message.timestamp = ago(30 - place as i64);
        message.poll = Some(velo_core::PollContent {
            question: sample.question.into(),
            options: sample.options.iter().map(|text| text.to_string()).collect(),
            selectable_count: sample.limit,
            votes: sample
                .votes
                .into_iter()
                .map(|(place, options)| velo_core::PollVote {
                    voter: if place == 0 {
                        String::new()
                    } else {
                        person(place)
                    },
                    name: (place != 0).then(|| PEOPLE[place].into()),
                    from_me: place == 0,
                    options,
                    at: Some(ago(5 + place as i64)),
                })
                .collect(),
        });
        group.messages.push(message);
    }
    app.chats.push(Arc::new(group));
    app.invalidate_chat_cache();
    app.account_name.get_or_insert_with(|| "Sam".into());
    app.review_ballots(jid, "review-polls-sending", "review-polls-failed");
    app.earlier_votes_unanswered(jid, "review-polls-missing");
}

/// Runs of three and more on both sides. The rows carry the addresses real
/// ones do: ours before and after the store has them, and a member writing
/// from two devices. "emoji" has messages of nothing but emoji inside such
/// runs, "emoji-marks" what else can be on them.
fn seed_runs_review_chat(app: &mut WhatsAppApp, mode: &str) {
    use velo_core::{CallOutcome, CallRecord, MediaContent, SystemNotice};
    let jid = "review-runs@g.us";
    let mut group = Chat::new(jid.into());
    group.is_group = true;
    group.name = "Studio collective".into();
    let picture = review_photo();
    let photo = || {
        MediaContent::image(picture.clone(), "image/jpeg".into(), false)
            .with_size(Some(1586), Some(992))
    };
    let tall = || photo().with_size(Some(180), Some(390));
    let sticker = || MediaContent::sticker(picture.clone(), "image/jpeg".into(), false, false);
    let file = || MediaContent::document("application/pdf".into(), Some("Floor plan.pdf".into()));
    let voice = || {
        let bars = (0..64u8).map(|i| 20 + i % 9 * 8).collect();
        MediaContent::audio(
            Arc::new(vec![0; 64]),
            "audio/ogg".into(),
            Some(14),
            Some(Arc::new(bars)),
        )
    };
    const MIRA: &str = "sample1@example.invalid";
    const MIRA_LAPTOP: &str = "sample1:7@example.invalid";
    const KAI: &str = "sample2@example.invalid";
    const ME: &str = "Me";
    const ME_STORED: &str = "sample0:3@example.invalid";
    let rows: Vec<(&str, &str, Option<MediaContent>)> = match mode {
        "emoji" => vec![
            (MIRA, "The prints are up!", None),
            (MIRA_LAPTOP, "😍", None),
            (MIRA, "Come and see", None),
            (KAI, "🎉🎉", None),
            (ME_STORED, "On my way", None),
            (ME, "👍🏽", None),
            (ME, "👨\u{200d}👩\u{200d}👧🇮🇳1\u{fe0f}\u{20e3}", None),
            (ME, "Save me a seat", None),
        ],
        "emoji-marks" => vec![
            (MIRA, "❤", None),
            (MIRA, "Lunch?", None),
            (KAI, "😋", None),
            (KAI, "😂😂😂😂", None),
            (ME, "🔥", None),
            (ME, "😅😅", None),
            (ME, "1", None),
        ],
        "runs-media" => vec![
            (MIRA, "", Some(photo())),
            (
                MIRA_LAPTOP,
                "The west wall, before the lights went up and the last two frames were moved",
                Some(photo()),
            ),
            (MIRA, "", Some(file())),
            (MIRA_LAPTOP, "And the tall one by the stairs", Some(tall())),
            (ME_STORED, "", Some(voice())),
            (ME, "", Some(photo())),
            (ME, "", Some(file())),
            (ME, "", Some(sticker())),
            (ME, "Done", None),
        ],
        _ => vec![
            (MIRA, "How is it going?", None),
            (
                MIRA_LAPTOP,
                "We finished hanging the prints this morning.",
                None,
            ),
            (MIRA, "deleted", None),
            (MIRA, "Lunch?", None),
            (KAI, "I can help with the lighting.", None),
            (ME_STORED, "Around four would be perfect.", None),
            (ME, "reply", None),
            (ME, "I'll bring the tripod", None),
            (ME, "The map: https://example.invalid/studio/map", None),
            (ME, "Ok", None),
            (KAI, "call", None),
            (KAI, "Sorry, wrong button", None),
            (KAI, "See you at four", None),
            (MIRA_LAPTOP, "business", None),
        ],
    };
    let now = velo_core::clock::now_utc();
    for (i, (sender, body, media)) in rows.into_iter().enumerate() {
        let id = format!("review-runs-{i}");
        let mut msg = ChatMessage::new_incoming(id, sender.into(), body.into());
        msg.is_from_me = sender == ME || sender == ME_STORED;
        msg.is_read = true;
        msg.status = velo_core::MessageStatus::Read;
        msg.sender_name = Some(if sender == KAI { "Kai" } else { "Mira" }.into());
        msg.timestamp = now - chrono::TimeDelta::minutes(20 - i as i64);
        msg.media = media;
        match body {
            "deleted" => msg.mark_revoked(),
            "call" => {
                msg.system = Some(SystemNotice::Call(CallRecord {
                    is_video: false,
                    is_outgoing: false,
                    outcome: CallOutcome::Missed,
                }))
            }
            "reply" => {
                msg.content = "Yes, right after the light check".into();
                msg.quoted = Some(velo_core::QuotedMessage {
                    message_id: "review-runs-3".into(),
                    sender: MIRA.into(),
                    sender_name: "Mira".into(),
                    preview: "Lunch?".into(),
                    kind: None,
                    from_status: false,
                    from_chat: None,
                });
            }
            "business" => {
                msg.content = "The prints are packed and at the front desk.".into();
                msg.business = Some(velo_core::BusinessContent {
                    kind: velo_core::BusinessKind::Template,
                    header: "Your order is ready".into(),
                    body: msg.content.clone(),
                    footer: "Studio Eight".into(),
                    buttons: vec![velo_core::BusinessButton {
                        label: "Track order".into(),
                        action: velo_core::BusinessAction::OpenLink,
                    }],
                    notice: None,
                });
            }
            "I'll bring the tripod" => {
                msg.reactions.insert("👍".into(), vec![MIRA.into()]);
            }
            "❤" => {
                msg.reactions.insert("🙏".into(), vec![KAI.into()]);
            }
            "😋" => {
                msg.quoted = Some(velo_core::QuotedMessage {
                    message_id: "review-runs-1".into(),
                    sender: MIRA.into(),
                    sender_name: "Mira".into(),
                    preview: "Lunch?".into(),
                    kind: None,
                    from_status: false,
                    from_chat: None,
                });
            }
            "🔥" => {
                msg.edited = true;
                msg.reactions
                    .insert("😂".into(), vec![MIRA.into(), KAI.into()]);
            }
            "😅😅" => msg.status = velo_core::MessageStatus::Failed,
            _ => {}
        }
        group.messages.push(msg);
    }
    app.chats.push(Arc::new(group));
    app.invalidate_chat_cache();
}

fn seed_unread_review_chat(app: &mut WhatsAppApp) {
    let jid = "fixture1@example.invalid";
    let Some(at) = app.chats.iter().position(|chat| chat.jid == jid) else {
        return;
    };
    let chat = Arc::make_mut(&mut app.chats[at]);
    chat.messages.clear();
    let now = velo_core::clock::now_utc();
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

const ANNOUNCEMENTS_CHAT: &str = "review-announcements@g.us";

/// Three posts, one of them ours, and the replies to the first.
fn seed_announcements_review_chat(app: &mut WhatsAppApp) -> Vec<ChatMessage> {
    let now = velo_core::clock::now_utc();
    let said = |id: &str, name: &str, text: &str, minutes: i64| {
        let sender = format!("{}@example.invalid", name.to_lowercase());
        let mut message = ChatMessage::new_incoming(id.into(), sender, text.into());
        message.sender_name = Some(name.into());
        message.timestamp = now - chrono::TimeDelta::minutes(minutes);
        message
    };
    let mut chat = Chat::with_name(ANNOUNCEMENTS_CHAT.into(), "Weekend hikes".into());
    chat.is_group = true;
    chat.group_hierarchy = Some(velo_core::GroupHierarchy::Subgroup {
        parent_jid: "review-community@g.us".into(),
        kind: velo_core::SubgroupKind::Announcement,
    });
    let mut first = said(
        "review-post-0",
        "Leela",
        "Saturday's walk starts at the north car park at 8. Bring water and a warm layer, it is windy at the top.",
        90,
    );
    first.replies = 3;
    let mut ours = ChatMessage::new_outgoing(
        "review-post-2".into(),
        "The photos from last week are up.".into(),
    );
    ours.status = MessageStatus::Read;
    ours.timestamp = now - chrono::TimeDelta::minutes(5);
    ours.replies = 1;
    chat.messages = vec![
        first,
        said(
            "review-post-1",
            "Leela",
            "Two more seats left in Kai's car.",
            40,
        ),
        ours,
    ];
    app.chats.insert(0, Arc::new(chat));
    app.invalidate_chat_cache();
    vec![
        said(
            "review-reply-0",
            "Kai",
            "I can take three people from the station.",
            70,
        ),
        said(
            "review-reply-1",
            "Noor",
            "One of those seats for me, please!",
            66,
        ),
        said(
            "review-reply-2",
            "Arun",
            "Is the path all right for a pushchair?",
            30,
        ),
    ]
}

/// Somebody's update in words. The author, to open it with.
fn seed_status_review(app: &mut WhatsAppApp) -> String {
    let author = "mira@example.invalid".to_owned();
    let mut chat = Chat::new(velo_core::STATUS_BROADCAST_JID.into());
    for (id, text) in [
        ("review-status-0", "The prints are up. Doors open at five!"),
        ("review-status-1", "Tea first."),
    ] {
        let mut update = ChatMessage::new_incoming(id.into(), author.clone(), text.into());
        update.sender_name = Some("Mira".into());
        chat.messages.push(update);
    }
    app.chats.push(Arc::new(chat));
    app.invalidate_chat_cache();
    author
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
    let now = velo_core::clock::now_utc();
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

/// One of the built-in stickers as somebody would react with it.
fn review_sticker(name: &str) -> (String, velo_core::MediaContent) {
    use sha2::Digest as _;
    let bytes = crate::components::sticker_packs::bytes(name).expect("built-in sticker");
    let key = velo_core::sticker_reaction(&sha2::Sha256::digest(&bytes));
    let picture =
        velo_core::MediaContent::sticker(Arc::new(bytes), "image/webp".into(), false, false);
    (key, picture)
}

/// Stickers among the reactions: some given by several, one by us alone, and
/// one whose picture has not arrived.
fn seed_sticker_reactions(app: &mut WhatsAppApp) {
    let (first, first_picture) = review_sticker(REVIEW_STICKER);
    let (second, second_picture) = review_sticker("hinglish-03");
    let lost = velo_core::sticker_reaction(b"lost");
    app.reaction_stickers.remember(&first, &first_picture);
    app.reaction_stickers.remember(&second, &second_picture);
    let given = [
        (0, &first, "fixture0@example.invalid"),
        (0, &first, "fixture5@example.invalid"),
        (0, &second, "guest20@example.invalid"),
        (1, &second, "1@lid"),
        (3, &first, "fixture3@example.invalid"),
        (4, &lost, "guest3@example.invalid"),
    ];
    let chat = app.find_chat_mut(REACTIONS_CHAT).expect("review chat");
    for (row, sticker, who) in given {
        chat.messages[row].add_reaction(sticker.clone(), who.into());
    }
}

const REVIEW_STICKER: &str = "hinglish-01";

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

/// The quick reactions as Settings shows them, without the page above them.
struct QuickReactionsSetting(Entity<WhatsAppApp>);

impl Render for QuickReactionsSetting {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = cx.product().metrics;
        let app = self.0.read(cx);
        div()
            .size_full()
            .bg(cx.theme().background)
            .p(metrics.space_xxl())
            .children(app.settings(cx).map(|settings| {
                crate::views::render_quick_reactions(
                    &settings.draft.quick_reactions,
                    app.quick_reaction_editor(),
                    self.0.clone(),
                    metrics,
                    cx,
                )
            }))
    }
}

fn seed_group_review_chat(app: &mut WhatsAppApp) {
    review_member_picture(app, "sample1@example.invalid");
    let jid = "review-chat@g.us";
    let mut group = Chat::new(jid.into());
    group.is_group = true;
    group.name = "Studio collective".into();
    let now = velo_core::clock::now_utc();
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

/// The notification's cards, on a plain ground instead of the desktop.
#[cfg(windows)]
struct NotificationSheet {
    cards: Entity<crate::own_notification::Cards>,
    /// The cards only borrow it.
    _app: Entity<WhatsAppApp>,
}

#[cfg(windows)]
impl gpui::Render for NotificationSheet {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};
        gpui::div()
            .size_full()
            .bg(gpui::rgb(0x5b6b7a))
            .child(self.cards.clone())
    }
}

#[cfg(windows)]
fn review_calls(kind: &str) -> Vec<crate::own_notification::Call> {
    let video = kind.starts_with("video");
    if !video && !kind.starts_with("voice") {
        return Vec::new();
    }
    vec![crate::own_notification::Call {
        id: "call".into(),
        chat: "mira@example.invalid".into(),
        name: "Mira".into(),
        account: std::env::var("VELO_REVIEW_ACCOUNT").ok(),
        video,
        shown: false,
        answerable: true,
        replies: true,
    }]
}

#[cfg(windows)]
fn review_notification(
    app: Entity<WhatsAppApp>,
    kind: &str,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Entity<gpui_component::Root> {
    const GROUP: &str = "hikes@g.us";
    const PEOPLE: [(&str, &str); 4] = [
        ("kai@example.invalid", "Kai"),
        ("mira@example.invalid", "Mira"),
        ("lea@example.invalid", "Lea"),
        ("theo@example.invalid", "Theo"),
    ];
    let script: Vec<(&str, usize, &str)> = match kind {
        "group" => vec![
            (GROUP, 2, "Bring something warm"),
            (GROUP, 2, "And good shoes"),
            (GROUP, 0, "I have the map"),
            (GROUP, 3, "@You which bus do we take?"),
        ],
        "busy" => (0..9)
            .map(|n| (GROUP, n % 4, "Then we take the early bus"))
            .collect(),
        "two" => vec![
            ("", 0, "Shall I bring the rope too?"),
            (GROUP, 3, "The one at nine"),
        ],
        "voice" | "video" | "video-letter" => Vec::new(),
        "voice-one" => vec![("", 0, "Are you there?")],
        "pile" => vec![
            ("", 0, "One"),
            ("", 1, "Two"),
            ("", 2, "Three"),
            (GROUP, 3, "Four"),
            ("", 3, "Five"),
        ],
        "photo" => vec![("", 1, "photo:The view this morning")],
        "photo-alone" => vec![("", 1, "photo:")],
        "long" => vec![(
            "",
            0,
            "If the weather stays like this we could also go around the lake and come back over the ridge, it is a bit longer but the view is much better and there is a hut where we can eat something warm before the last part of the way down to the station",
        )],
        _ => vec![
            ("", 0, "I have the map"),
            ("", 0, "And two thermos flasks 🎉"),
            ("", 0, "Shall I bring the rope too?"),
        ],
    };
    let messages = app.update(cx, |app, cx| {
        app.app_state = AppState::Connected;
        app.account_jid = Some("1@example.invalid".into());
        for (jid, name) in PEOPLE.into_iter().chain([(GROUP, "Weekend hikes")]) {
            app.chats
                .push(Arc::new(Chat::with_name(jid.into(), name.into())));
        }
        for (jid, _) in &PEOPLE[..3] {
            review_member_picture(app, jid);
        }
        let mut messages = Vec::new();
        for (n, (chat, who, text)) in script.into_iter().enumerate() {
            let (jid, name) = PEOPLE[who];
            let chat = if chat.is_empty() { jid } else { chat };
            let (photo, text) = match text.strip_prefix("photo:") {
                Some(text) => (true, text),
                None => (false, text),
            };
            let mut message = ChatMessage::new_incoming(format!("n{n}"), jid.into(), text.into());
            message.sender_name = Some(name.into());
            if text.starts_with("@You") {
                message.mentions = Some(std::iter::once(0..4).collect());
                message.for_me = Some(velo_core::ForMe::Mention);
            }
            if photo {
                message.media = Some(velo_core::MediaContent::image(
                    Arc::new(include_bytes!("../../assets/wallpapers/sunset-coast.jpg").to_vec()),
                    "image/jpeg".into(),
                    true,
                ));
            }
            if n == 2 && kind == "one" {
                message.add_reaction("👍".into(), "1@example.invalid".into());
            }
            let title = app.find_chat(chat).unwrap().name.clone();
            messages.push(crate::own_notification::Message {
                chat: chat.into(),
                title,
                group: chat == GROUP,
                words: super::notified::words(&message),
            });
            app.add_message_to_chat(chat, message, cx);
        }
        messages
    });
    let calls = review_calls(kind);
    let real = std::env::var_os("VELO_REVIEW_NOTIFICATION_REAL").is_some();
    if real {
        crate::labs::review(|labs| {
            labs.enabled = true;
            labs.set_trial(crate::labs::Trial::OwnNotifications, true);
        });
        crate::own_notification::start(app.downgrade(), window.window_handle(), cx);
        for message in messages.clone() {
            assert!(
                crate::own_notification::show(message, cx),
                "Windows says no"
            );
        }
        for call in calls.clone() {
            assert!(crate::own_notification::ring(call, cx), "Windows says no");
        }
    }
    let cards = crate::own_notification::review(&app, messages, calls.clone(), window, cx);
    if kind != "video-letter" {
        // A photo of somebody, where there is one to hand.
        let bytes = std::env::var_os("VELO_REVIEW_FACE").map_or_else(
            || include_bytes!("../../assets/wallpapers/sunset-coast.jpg").to_vec(),
            |path| std::fs::read(path).unwrap(),
        );
        let (face, poster) = super::notified::portraits(&bytes).unwrap();
        let (face, poster) = (
            super::notified::framed(face),
            super::notified::framed(poster),
        );
        for call in &calls {
            let (face, poster) = (face.clone(), poster.clone());
            cards.update(cx, |cards, cx| cards.pictured(&call.id, face, poster, cx));
        }
    }
    let sheet = cx.new(|_| NotificationSheet { cards, _app: app });
    cx.new(|cx| gpui_component::Root::new(sheet, window, cx))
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
        theme::set_system_accent(review_accent(), cx);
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
        let opening = cx.open_window(options, move |window, cx| {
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
            if let Ok(page) = std::env::var("VELO_REVIEW_PHOTOS") {
                let sheet = cx.new(|_| PhotoSheet::new(app, &page));
                return cx.new(|cx| gpui_component::Root::new(sheet, window, cx));
            }
            #[cfg(windows)]
            if let Ok(kind) = std::env::var("VELO_REVIEW_NOTIFICATION") {
                return review_notification(app, &kind, window, cx);
            }
            app.update(cx, |app, cx| {
                app.account_window = Some(window.window_handle());
                if std::env::var_os("VELO_REVIEW_ACCOUNTS").is_some() {
                    app.account_name = Some("Noor".into());
                    app.account_jid = Some("999000111@s.whatsapp.net".into());
                    app.adopt_accounts(accounts::sample_accounts(), cx);
                }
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
                                    velo_core::clock::now_utc(),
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
                let devices = std::env::var("VELO_REVIEW_DEVICES").ok();
                if devices.is_some() {
                    crate::labs::review(|labs| {
                        labs.enabled = true;
                        labs.show_sender_device = true;
                    });
                }
                if std::env::var_os("VELO_REVIEW_TRIALS").is_some() {
                    crate::labs::review(|labs| {
                        labs.enabled = true;
                        labs.trials = crate::labs::Trial::ALL.to_vec();
                    });
                }
                let appearance = std::env::var_os("VELO_REVIEW_APPEARANCE").is_some();
                let account = std::env::var("VELO_REVIEW_ACCOUNTS").unwrap_or_default();
                if account == "all" {
                    app.show_all_accounts(window, cx);
                    let now = velo_core::clock::now_utc();
                    let chats = [
                        ("Client: Harbour", 3, 2),
                        ("Mira", 0, 40),
                        ("Print shop", 0, 90),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (name, unread, minutes))| {
                        let mut chat = Chat::new(format!("99900090{i}@s.whatsapp.net"));
                        chat.name = name.into();
                        chat.unread_count = unread;
                        chat.last_message = Some("The proofs are ready.".into());
                        chat.last_message_time = Some(now - chrono::Duration::minutes(minutes));
                        chat
                    })
                    .collect();
                    let id = velo_core::AccountId::new(2).unwrap();
                    app.follow_event(id, FromDaemon::Summaries(chats), cx);
                }
                if account == "remove" {
                    let id = velo_core::AccountId::new(2).unwrap();
                    app.request_account_removal(id, window, cx);
                }
                if account == "settings"
                    || account == "rename"
                    || appearance
                    || std::env::var_os("VELO_REVIEW_LABS").is_some()
                    || std::env::var_os("VELO_REVIEW_SETTINGS").is_some()
                {
                    // Show the settings state directly without requesting storage or plugins.
                    let mut state = SettingsState::new(review_settings());
                    if account == "rename" {
                        let id = velo_core::AccountId::new(2).unwrap();
                        app.begin_account_rename(id, window, cx);
                    }
                    let page = std::env::var("VELO_REVIEW_SETTINGS").ok();
                    let page = page.as_deref().and_then(|id| {
                        SettingsSection::all()
                            .chain([SettingsSection::Plugins, SettingsSection::Advanced])
                            .find(|section| section.id() == id)
                    });
                    state.section = if let Some(page) = page {
                        page
                    } else if account == "settings" || account == "rename" {
                        SettingsSection::Account
                    } else if appearance {
                        SettingsSection::Appearance
                    } else {
                        SettingsSection::Labs
                    };
                    app.settings
                        .update(cx, |settings, cx| settings.show(state, cx));
                    if devices.is_some() && !appearance {
                        // Only this experiment, or it is below the fold.
                        if let Some(settings) = app.settings(cx) {
                            let scroll = settings.scroll.clone();
                            let title = crate::tr!(LabsDeviceMark);
                            crate::views::settings_find::point_at(title, scroll, cx);
                        }
                    }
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
                if std::env::var_os("VELO_REVIEW_MENTIONS").is_some() {
                    app.for_me_waiting = app
                        .selected_chat_data()
                        .into_iter()
                        .flat_map(|chat| chat.messages.iter())
                        .filter(|message| message.for_me.is_some())
                        .map(|message| message.id.clone())
                        .collect();
                }
                if let Ok(mode) = std::env::var("VELO_REVIEW_CHAT") {
                    review_chat_polish(app, window, cx, &mode);
                }
                if std::env::var_os("VELO_REVIEW_FORWARDED").is_some() {
                    for chat in &mut app.chats {
                        let messages = Arc::make_mut(chat).messages.iter_mut();
                        for (place, message) in messages.enumerate() {
                            if message.quoted.is_none() && message.system.is_none() {
                                message.forwarded = match place % 4 {
                                    0 | 1 => velo_core::Forwarded::Yes,
                                    2 => velo_core::Forwarded::ManyTimes,
                                    _ => velo_core::Forwarded::No,
                                };
                            }
                        }
                    }
                    app.invalidate_chat_cache();
                }
                if let Ok(mode) = std::env::var("VELO_REVIEW_PILE") {
                    review_pile(app, &mode, cx);
                }
                if let Ok(mode) = std::env::var("VELO_REVIEW_TYPING") {
                    let kind = match mode.as_str() {
                        "recording" => velo_core::ComposingKind::Audio,
                        _ => velo_core::ComposingKind::Text,
                    };
                    let jid = "fixture0@example.invalid";
                    let typists = std::env::var("VELO_REVIEW_TYPISTS")
                        .ok()
                        .and_then(|count| count.parse::<usize>().ok())
                        .unwrap_or(1);
                    if typists > 0
                        && let Some(chat) = app.find_chat_mut(jid)
                    {
                        chat.is_group = true;
                    }
                    for name in ["Theo", "Kai", "Lea", "Arun"].iter().take(typists.max(1)) {
                        app.presence.set_composing(
                            jid.into(),
                            format!("{}@example.invalid", name.to_lowercase()),
                            (*name).into(),
                            kind,
                        );
                    }
                    app.invalidate_message_cache(jid, cx);
                }
                if let Ok(mode) = std::env::var("VELO_REVIEW_WAITING") {
                    review_waiting_files(app, &mode, window, cx);
                }
                if let Ok(mode) = std::env::var("VELO_REVIEW_MESSAGE_INFO") {
                    review_message_info(app, &mode, cx);
                }
                if let Some(mode) = &devices {
                    review_sender_devices(app, mode, window, cx);
                }
                if std::env::var_os("VELO_REVIEW_GALLERY").is_some() {
                    app.files_open = std::env::var_os("VELO_REVIEW_VIEWER").is_none();
                }
                if std::env::var_os("VELO_REVIEW_DOWNLOADS").is_some() {
                    app.review_transfers(cx);
                }
                if let Some(path) = std::env::var_os("VELO_REVIEW_VIDEO") {
                    review_video(app, std::path::Path::new(&path), window, cx);
                } else if std::env::var_os("VELO_REVIEW_VIEWER").is_some()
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
                        let at = std::env::var("VELO_REVIEW_MENU_AT")
                            .ok()
                            .and_then(|at| {
                                let (x, y) = at.split_once('x')?;
                                Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?))
                            })
                            .unwrap_or((0.69, 0.35));
                        target.update(cx, |app, cx| {
                            if let Ok(mode) = std::env::var("VELO_REVIEW_MENU")
                                && mode == "cycle"
                            {
                                for _ in 0..12 {
                                    app.open_message_menu(
                                        message_menu::review_message(),
                                        gpui::point(viewport.width * 0.99, viewport.height * 0.95),
                                        builder.clone(),
                                        window,
                                        cx,
                                    );
                                    assert!(app.close_message_menu(window, cx));
                                }
                            }
                            app.open_message_menu(
                                message_menu::review_message(),
                                gpui::point(viewport.width * at.0, viewport.height * at.1),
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
                        if let Ok(keys) = std::env::var("VELO_REVIEW_MENU_KEYS") {
                            // Parsing a keystroke asks for a string that stays.
                            let keys: &'static str = keys.leak();
                            window.on_next_frame(move |window, cx| {
                                for key in keys.split_whitespace() {
                                    if let Ok(key) = gpui::Keystroke::parse(key) {
                                        window.dispatch_keystroke(key, cx);
                                    }
                                }
                            });
                        }
                    }
                });
            }
            if let Ok(tab) = std::env::var("VELO_REVIEW_PICKER") {
                app.update(cx, |app, cx| {
                    let media = app.picker_media();
                    if let Some(input) = app.input_area.clone() {
                        input.update(cx, |view, cx| {
                            view.set_recent_media(media, cx);
                            view.review_picker(&tab, cx);
                        });
                    }
                });
            }
            if let Ok(path) = std::env::var("VELO_REVIEW_MAKER") {
                let bytes = std::fs::read(path).expect("a picture to make a sticker of");
                app.update(cx, |app, cx| app.open_sticker_maker(Arc::new(bytes), cx));
            }
            if std::env::var_os("VELO_REVIEW_IMPROVE").is_some() {
                use crate::improve::{Trouble, note, switch};
                switch(true).unwrap();
                note(Trouble::ConnectionLost);
                note(Trouble::ConnectionLost);
                note(Trouble::MessageNotSent);
            }
            if let Ok(which) = std::env::var("VELO_REVIEW_TRANSCRIPT") {
                app.update(cx, |app, cx| {
                    if let Some(chat) = app.find_chat_mut("fixture0@example.invalid") {
                        for at in [2, 5] {
                            if let Some(message) = chat.messages.get_mut(at) {
                                let mut note = velo_core::MediaContent::document(
                                    "audio/ogg; codecs=opus".into(),
                                    None,
                                );
                                note.media_type = velo_core::MediaType::Audio;
                                note.data = Arc::new(vec![0]);
                                note.duration_secs = Some(9);
                                note.waveform = Some(Arc::new(
                                    (0..64_u32).map(|n| (n * 37 % 90 + 8) as u8).collect(),
                                ));
                                message.content = String::new();
                                message.media = Some(note);
                            }
                        }
                    }
                    app.review_transcripts(&which, cx);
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
            if let Some(position) = std::env::var("VELO_REVIEW_POINT")
                .ok()
                .and_then(|at| at.split_once(',').map(|(x, y)| (x.parse(), y.parse())))
                .and_then(|(x, y)| Some(gpui::point(px(x.ok()?), px(y.ok()?))))
            {
                review_point(position, window, cx);
            }
            // The strip on the last message, or "setting" and "choosing" for
            // the row in Settings, without and with its grid open.
            if let Ok(mode) = std::env::var("VELO_REVIEW_QUICK_REACTIONS") {
                app.update(cx, |app, cx| {
                    if mode == "strip" {
                        let id = app
                            .selected_chat_data()
                            .and_then(|chat| chat.messages.last())
                            .map(|message| message.id.clone());
                        if let Some(id) = id {
                            app.toggle_reaction_picker(&id, cx);
                        }
                        return;
                    }
                    let mut state = SettingsState::new(review_settings());
                    state.section = SettingsSection::Chats;
                    app.settings
                        .update(cx, |settings, cx| settings.show(state, cx));
                    if mode == "choosing" {
                        app.edit_quick_reaction(1, window, cx);
                    }
                });
                if mode != "strip" {
                    let setting = cx.new(|cx| {
                        cx.observe(&app, |_, _, cx| cx.notify()).detach();
                        QuickReactionsSetting(app)
                    });
                    return cx.new(|cx| gpui_component::Root::new(setting, window, cx));
                }
            }
            let hovered = match std::env::var("VELO_REVIEW_CHAT").as_deref() {
                Ok("reactions-hover") => Some("👍".to_owned()),
                Ok("sticker-reactions-hover") => Some(review_sticker(REVIEW_STICKER).0),
                _ => None,
            };
            if let Some(hovered) = hovered {
                let card = reactors::ReactorsCard::build(
                    app.clone(),
                    REACTIONS_CHAT.into(),
                    "review-reactions-0".into(),
                    hovered.into(),
                    cx,
                );
                let hover = cx.new(|_| ReactorsHover { app, card });
                return cx.new(|cx| gpui_component::Root::new(hover, window, cx));
            }
            cx.new(|cx| gpui_component::Root::new(app, window, cx))
        });
        cx.spawn(async move |cx| {
            opening.await.expect("review window");
            if !passive {
                cx.update(|cx| cx.activate(true));
            }
        })
        .detach();
    });
}

/// Keep the pointer somewhere in this window only, not the computer's own:
/// over and over, because a picture is taken after the window is resized.
fn review_point(position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
    let press = std::env::var_os("VELO_REVIEW_PRESS").is_some();
    window
        .spawn(cx, async move |cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(700))
                    .await;
                let sent = cx.update(|window, cx| {
                    window.dispatch_event(
                        gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                            position,
                            pressed_button: None,
                            modifiers: Default::default(),
                        }),
                        cx,
                    );
                    if press {
                        window.dispatch_event(
                            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                                button: gpui::MouseButton::Right,
                                position,
                                modifiers: Default::default(),
                                click_count: 1,
                                first_mouse: false,
                            }),
                            cx,
                        );
                    }
                });
                if sent.is_err() {
                    break;
                }
            }
        })
        .detach();
}

/// Files waiting at the message box, in each of their states.
fn review_waiting_files(
    app: &mut WhatsAppApp,
    mode: &str,
    window: &mut Window,
    cx: &mut Context<WhatsAppApp>,
) {
    use crate::components::photo_edit::CropShape;
    use crate::platform::picker::{Chosen, Picked};
    let jid = app.selected_chat.clone().expect("an open chat");
    let photo =
        |name: &str, bytes: Vec<u8>, mime: &str| Picked::automatic(name.into(), mime.into(), bytes);
    let coast = || photo("coast.jpg", review_photo().to_vec(), "image/jpeg");
    let colours = |seed: usize| {
        photo(
            "colours.jpg",
            review_images()[seed].as_ref().clone(),
            "image/jpeg",
        )
    };
    let document = || photo("Guest list.pdf", vec![0; 184_000], "application/pdf");
    let files = match mode {
        "several" | "large-several" => {
            let clip = std::env::var("VELO_REVIEW_CLIP")
                .map(|path| photo("clip.mp4", std::fs::read(path).unwrap(), "video/mp4"));
            [coast(), colours(4)].into_iter().chain(clip).collect()
        }
        "many" => (0..9)
            .map(|i| if i % 4 == 1 { document() } else { colours(i) })
            .collect(),
        "file" => vec![document()],
        _ => vec![coast()],
    };
    app.add_waiting_files(
        jid.clone(),
        None,
        Chosen {
            files,
            refused: Vec::new(),
        },
        cx,
    );
    app.toggle_waiting_quality(cx);
    let id = app.waiting_files[&jid].files[0].id;
    if mode != "several" && mode != "many" {
        app.input_area.as_ref().unwrap().update(cx, |input, cx| {
            input.swap_text("This is the view from here", window, cx);
        });
    }
    match mode {
        "reply" => {
            let message = app.chats[0].messages.last().unwrap().id.clone();
            app.begin_reply(&message, window, cx);
        }
        "offline" => app.app_state = AppState::Offline,
        "large" | "large-several" => app.open_picture(id, cx),
        _ => {}
    }
    if !matches!(mode, "rotated" | "cropped" | "crop") {
        return;
    }
    // Edited once it is drawn, the way a person does it.
    let mode = mode.to_owned();
    cx.spawn(async move |entity: WeakEntity<WhatsAppApp>, cx| {
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(50))
                .await;
            let done = entity.update(cx, |app, cx| {
                if app.waiting_files[&jid].files[0].image.is_none() {
                    return false;
                }
                if mode == "rotated" {
                    app.rotate_waiting_photo(id, cx);
                } else {
                    app.open_crop(id, cx);
                    app.shape_crop(CropShape::Square, cx);
                    if mode == "cropped" {
                        app.finish_crop(cx);
                    }
                }
                true
            });
            if done.unwrap_or(true) {
                return;
            }
        }
    })
    .detach();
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
/// A clip between two photos, open in the viewer.
///
/// `VELO_REVIEW_VIDEO_STATE` holds it at one state: `paused`, `loading`,
/// `error`, `gif`, `awake` with its controls up, or `chat`, which leaves the viewer shut.
/// `VELO_REVIEW_VIDEO_POSTER` is its thumbnail while there is no file.
fn review_video(
    app: &mut WhatsAppApp,
    path: &std::path::Path,
    window: &mut Window,
    cx: &mut Context<WhatsAppApp>,
) {
    use velo_core::MediaContent;
    const CHAT: &str = "fixture0@example.invalid";
    let state = std::env::var("VELO_REVIEW_VIDEO_STATE").unwrap_or_default();
    let read = |path: &std::path::Path| Arc::new(std::fs::read(path).expect("review media"));
    let poster = std::env::var_os("VELO_REVIEW_VIDEO_POSTER").map(|path| read(path.as_ref()));
    let shape = std::env::var("VELO_REVIEW_VIDEO_SHAPE")
        .ok()
        .and_then(|shape| {
            let (width, height) = shape.split_once('x')?;
            Some((width.parse().ok()?, height.parse().ok()?))
        });
    let mut clip = match (state.as_str(), &poster) {
        ("loading" | "error" | "chat", Some(poster)) => {
            let mut clip = MediaContent::video(poster.clone(), Some(75));
            clip.downloadable = Some(velo_core::DownloadableMedia {
                direct_path: "/synthetic".into(),
                media_key: vec![],
                file_enc_sha256: vec![],
                file_sha256: vec![],
                static_url: None,
                is_thumbnail: false,
                file_length: 18_400_000,
                mime_type: "video/mp4".into(),
                duration_secs: Some(75),
                download_type: wacore::download::MediaType::Video,
            });
            clip
        }
        _ => {
            let mut clip = MediaContent::video(read(path), Some(75));
            clip.mime_type = "video/mp4".into();
            clip.data_is_preview = false;
            clip
        }
    };
    clip.is_animated = state == "gif";
    clip = clip.with_size(
        shape.map(|(width, _)| width),
        shape.map(|(_, height)| height),
    );
    let mut rows = Vec::new();
    let photo = || {
        poster
            .clone()
            .map(|poster| MediaContent::image(poster, "image/jpeg".into(), false))
    };
    for (id, media) in [
        ("video-before", photo()),
        ("video-clip", Some(clip)),
        ("video-after", photo()),
    ] {
        let mut message = velo_core::fixtures::message(id, CHAT, "");
        message.timestamp = velo_core::clock::now_utc();
        message.media = media;
        rows.push(message);
    }
    if let Some(chat) = app.chats.iter_mut().find(|chat| chat.jid == CHAT) {
        let chat = Arc::make_mut(chat);
        for row in rows {
            chat.messages.push(row);
        }
    }
    if state == "chat" {
        return;
    }
    app.open_media_viewer("video-clip", window, cx);
    match state.as_str() {
        "loading" => app.review_video_loading("video-clip", cx),
        "paused" | "awake" => {
            cx.spawn(async move |entity: WeakEntity<WhatsAppApp>, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(4))
                    .await;
                let _ = entity.update(cx, |app, cx| {
                    if state == "paused" {
                        app.toggle_viewer_video(cx);
                        app.step_viewer_video(true, cx);
                    } else {
                        app.viewer_controls_hovered(true, cx);
                    }
                });
            })
            .detach();
        }
        _ => {}
    }
    if std::env::var_os("VELO_REVIEW_VIDEO_TRACE").is_some() {
        trace_video(cx);
    }
}

/// Note how late the window's thread is for a 5 ms timer while a video plays
/// (to 8 s), is sought in (to 12 s) and has been closed (to 20 s).
fn trace_video(cx: &mut Context<WhatsAppApp>) {
    cx.spawn(async move |app: WeakEntity<WhatsAppApp>, cx| {
        let start = wacore::time::Instant::now();
        let mut due = vec![0];
        while let Some(&last) = due.last().filter(|last| **last < 20_000) {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(5))
                .await;
            let now = start.elapsed().as_millis();
            due.push(now);
            let _ = app.update(cx, |app, cx| {
                if (8000..12_000).contains(&now) && now / 250 != last / 250 {
                    app.step_viewer_video((now / 1000).is_multiple_of(2), cx);
                }
                if now >= 12_000 && last < 12_000 {
                    app.close_media_viewer(cx);
                }
            });
        }
        let lines: Vec<String> = due.iter().map(u128::to_string).collect();
        std::fs::write(
            std::env::temp_dir().join("velo-video-frames-ms.txt"),
            lines.join("\n"),
        )
        .expect("trace written");
    })
    .detach();
}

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

/// Photos and videos in every kind of bubble, in columns that are each as
/// narrow as a phone. The bubbles are the timeline's own.
struct PhotoSheet {
    app: Entity<WhatsAppApp>,
    columns: Vec<Vec<PhotoRow>>,
}

struct PhotoRow {
    message: Arc<ChatMessage>,
    picture: Option<RetainedImage>,
    is_group: bool,
    adjust: fn(&mut BubbleProps),
}

impl PhotoSheet {
    fn new(app: Entity<WhatsAppApp>, page: &str) -> Self {
        use velo_core::{BusinessContent, BusinessKind, MediaContent, MessageStatus};
        const MIRA: &str = "sample1@example.invalid";
        const KAI: &str = "sample2@example.invalid";
        const ME: &str = "Me";
        const LONG: &str =
            "The bay just before the lights went up, from the path behind the studio";
        const RTL: &str = "الخليج قبل الغروب بقليل";

        let (coast, snow) = (review_photo(), review_snow());
        let photo = |width, height| {
            MediaContent::image(coast.clone(), "image/jpeg".into(), false)
                .with_size(Some(width), Some(height))
        };
        let bright = || {
            MediaContent::image(snow.clone(), "image/jpeg".into(), false)
                .with_size(Some(800), Some(500))
        };
        let video =
            || MediaContent::video(coast.clone(), Some(75)).with_size(Some(1600), Some(900));
        let remote = |mut media: MediaContent, preview: bool| {
            media.downloadable = Some(velo_core::DownloadableMedia {
                direct_path: "/synthetic".into(),
                media_key: vec![],
                file_enc_sha256: vec![],
                file_sha256: vec![],
                static_url: None,
                is_thumbnail: false,
                file_length: 2_457_600,
                mime_type: media.mime_type.clone(),
                duration_secs: None,
                download_type: wacore::download::MediaType::Image,
            });
            media.data_is_preview = preview;
            if !preview {
                media.data = Arc::new(vec![]);
            }
            media
        };
        let mut count = 0;
        let mut row = |sender: &str, text: &str, media: Option<MediaContent>| {
            count += 1;
            let id = format!("photo-{count}");
            let mut message = ChatMessage::new_incoming(id, sender.into(), text.into());
            message.is_from_me = sender == ME;
            message.status = MessageStatus::Read;
            message.sender_name = Some(if sender == KAI { "Kai" } else { "Mira" }.into());
            let picture = media
                .as_ref()
                .filter(|media| !media.data.is_empty())
                .map(|media| {
                    RetainedImage::new(gpui::Image::from_bytes(
                        gpui::ImageFormat::Jpeg,
                        media.data.to_vec(),
                    ))
                });
            message.media = media;
            PhotoRow {
                message: Arc::new(message),
                picture,
                is_group: false,
                adjust: |_| {},
            }
        };
        let edit = |row: &mut PhotoRow, change: &dyn Fn(&mut ChatMessage)| {
            change(Arc::make_mut(&mut row.message));
        };
        let quote = |message: &mut ChatMessage| {
            message.quoted = Some(velo_core::QuotedMessage {
                message_id: "photo-1".into(),
                sender: MIRA.into(),
                sender_name: "Mira".into(),
                preview: "Which one shall we print for the entrance?".into(),
                kind: None,
                from_status: false,
                from_chat: None,
            });
        };

        let columns = if page == "2" {
            let mut loading = row(MIRA, "", Some(remote(photo(1600, 1000), true)));
            loading.adjust = |props| props.is_downloading = true;
            let waiting = vec![
                row(MIRA, "", Some(remote(photo(1600, 1000), false))),
                row(MIRA, "", Some(remote(photo(1600, 1000), true))),
                loading,
                row(MIRA, "", Some(remote(photo(120, 90), true))),
            ];

            let mut gif = video();
            gif.is_animated = true;
            let clips = vec![
                row(ME, "", Some(remote(video(), true))),
                row(ME, "", Some(video())),
                row(ME, "The moment itself", Some(gif)),
            ];

            let mut sending = row(ME, "", Some(photo(1600, 1000)));
            edit(&mut sending, &|m| m.status = MessageStatus::Pending);
            let mut failed = row(ME, "", Some(photo(1600, 1000)));
            edit(&mut failed, &|m| m.status = MessageStatus::Failed);
            let mut chosen = row(ME, "", Some(photo(1600, 1000)));
            chosen.adjust = |props| props.selected = true;
            let states = vec![sending, failed, chosen, row(ME, "", Some(bright()))];

            let mut card = row(
                MIRA,
                "Your print is at the front desk.",
                Some(photo(1600, 1000)),
            );
            edit(&mut card, &|m| {
                m.business = Some(BusinessContent {
                    kind: BusinessKind::Template,
                    header: "Ready to collect".into(),
                    body: m.content.clone(),
                    footer: "Studio Eight".into(),
                    buttons: Vec::new(),
                    notice: None,
                });
            });
            let file =
                MediaContent::document("application/pdf".into(), Some("Floor plan.pdf".into()));
            let others = vec![
                card,
                row(KAI, "Words keep this distance to the edge", None),
                row(KAI, "And these the same one", Some(bright())),
                row(KAI, "", Some(file)),
            ];
            vec![waiting, clips, states, others]
        } else {
            let mut group = vec![
                row(MIRA, "", Some(photo(1600, 1000))),
                row(MIRA, "", Some(bright())),
                row(MIRA, "The west side", Some(photo(1600, 1000))),
                row(KAI, "", Some(photo(900, 1600))),
            ];
            for row in &mut group {
                row.is_group = true;
            }
            let run = vec![
                row(ME, "", Some(photo(1600, 1000))),
                row(ME, "", Some(bright())),
                row(ME, "", Some(photo(4000, 500))),
                row(ME, "", Some(photo(120, 90))),
                row(ME, "The west side", Some(photo(1600, 1000))),
            ];
            let shapes = vec![
                row(MIRA, "", Some(photo(900, 1600))),
                row(MIRA, LONG, Some(photo(900, 1600))),
                row(MIRA, RTL, Some(photo(1600, 1000))),
            ];
            let mut reply = row(ME, "", Some(photo(1600, 1000)));
            edit(&mut reply, &quote);
            let mut captioned = row(ME, "This one, from the hill", Some(photo(1600, 1000)));
            edit(&mut captioned, &quote);
            let mut marked = row(ME, "", Some(photo(1600, 1000)));
            marked.adjust = |props| props.pinned = true;
            edit(&mut marked, &|m| {
                m.edited = true;
                m.reactions.insert("👍".into(), vec![MIRA.into()]);
            });
            vec![group, run, shapes, vec![reply, captioned, marked]]
        };
        Self { app, columns }
    }
}

impl Render for PhotoSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_component::ActiveTheme as _;
        let metrics = cx.product().metrics;
        let mut column = window.viewport_size();
        column.width /= self.columns.len() as f32;
        let layout = ResponsiveLayout::new(column, MobilePanel::Chat, metrics);
        div()
            .size_full()
            .flex()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .children(self.columns.iter().map(|rows| {
                let from = |ix: usize| rows.get(ix).map(|row| &row.message.sender);
                div()
                    .w(column.width)
                    .flex_shrink_0()
                    .px(layout.conversation_padding())
                    .children(rows.iter().enumerate().map(|(ix, row)| {
                        let mut props = BubbleProps {
                            reaction_at: None,
                            sender_device: velo_core::SenderDevice::of(&row.message),
                            chat_jid: "photos@example.invalid".into(),
                            ids: BubbleIds::of(&row.message),
                            selection_order: ix as u64,
                            text: BubbleText::of_message(&row.message),
                            message: row.message.clone(),
                            poll_marks: Default::default(),
                            announcements: false,
                            playing_message_id: None,
                            is_group: row.is_group,
                            is_own_number: false,
                            quoted_sender_is_self: false,
                            quoted_group: None,
                            starts_run: ix == 0 || from(ix - 1) != from(ix),
                            picture_place: None,
                            in_sight: Default::default(),
                            meets_above: ix > 0 && from(ix - 1) == from(ix),
                            meets_below: from(ix + 1) == from(ix),
                            video_poster: None,
                            decoded_image: row.picture.clone(),
                            card_image: None,
                            link_picture: None,
                            album: None,
                            files: Vec::new(),
                            audio: None,
                            playback_speed: 1.0,
                            transcript: None,
                            is_downloading: false,
                            is_preparing: false,
                            saved_document_path: None,
                            reaction_picker_for: None,
                            reaction_picker_full: false,
                            reaction_picker_query: String::new(),
                            reaction_picker_search: None,
                            reaction_picker_stickers: None,
                            posting_blocked: None,
                            pinned: false,
                            selecting: false,
                            selected: false,
                            reaction_faces: HashMap::new(),
                            reaction_stickers: Default::default(),
                        };
                        (row.adjust)(&mut props);
                        crate::components::render_message_bubble(
                            props,
                            self.app.clone(),
                            layout,
                            cx,
                        )
                    }))
            }))
    }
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
