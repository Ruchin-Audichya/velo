//! Made-up messages with links for the desktop review, in every state their
//! pictures can be in. The sites are not there.

use super::link_pictures::LinkPicture;
use super::link_pictures::tests::{place, stored};
use super::*;
use velo_core::LinkPreview;

const MIRA: &str = "sample1@example.invalid";
const KAI: &str = "sample2@example.invalid";
const ME: &str = "Me";

const WALK: &str = "https://harbourwalk.example/routes/2026/short-way-round?from=chat&s=8Kd2";
const FRAMES: &str = "https://framesandmore.example/catalogue/2026/spring/oak-and-ash?page=2";

/// The message of `links-states` whose picture is lost, counted from one.
const LOST: u8 = 4;

/// Where the larger picture of a link is.
#[derive(Clone, Copy)]
enum At {
    Here,
    OnTheWay,
}

/// A link's page as its preview tells of it.
#[derive(Clone, Copy)]
struct Page {
    url: &'static str,
    title: &'static str,
    about: &'static str,
    /// The larger picture: its size and where it is.
    large: Option<(u32, u32, At)>,
    /// The longer side of the one in the message.
    tiny: Option<(u32, u32)>,
    video: bool,
}

const PLAIN: Page = Page {
    url: "",
    title: "",
    about: "",
    large: None,
    tiny: None,
    video: false,
};
const HARBOUR: Page = Page {
    url: WALK,
    title: "The harbour walk, the short way round",
    about: "Nine kilometres along the water, flat all the way, with two places for coffee.",
    large: Some((1200, 628, At::Here)),
    ..PLAIN
};
const CLIP: Page = Page {
    url: "https://clips.example/v/48213",
    title: "How to hang a print straight, with one nail and a cup of water",
    about: "No drill, no level. Works on old walls too, and nobody will see the hole.",
    large: Some((720, 1280, At::Here)),
    video: true,
    ..PLAIN
};
const LAMP: Page = Page {
    url: "https://watch.example/lamp",
    title: "Mend an old lamp in an evening",
    about: "Which two tools you need, and why the switch is nearly always to blame.",
    large: Some((1280, 720, At::Here)),
    video: true,
    ..PLAIN
};
const PRINT: Page = Page {
    url: "https://northprint.example/visit",
    title: "Opening hours and the way to the print shop",
    about: "Monday to Friday from nine until six, Saturdays until two. The door is in the yard.",
    ..PLAIN
};
const BOATS: Page = Page {
    url: "https://musicbox.example/slow-boats",
    title: "Slow Boats, a small record for long evenings",
    tiny: Some((100, 100)),
    ..PLAIN
};
const PARCEL: Page = Page {
    url: "https://parcel.harbour-post.example.sign-in.lookalike.example/track/4471",
    title: "Your parcel is waiting",
    ..PLAIN
};
const MINA: Page = Page {
    url: "https://mina.example/walk",
    title: "جولة قصيرة حول الميناء القديم",
    about: "تسعة كيلومترات بجانب الماء، مع مكانين للقهوة.",
    ..PLAIN
};

fn drawn(which: usize, width: u32, height: u32) -> Vec<u8> {
    const PICTURES: [&[u8]; 4] = [
        include_bytes!("../../assets/wallpapers/golden-coast.jpg"),
        include_bytes!("../../assets/wallpapers/lagoon-fold.jpg"),
        include_bytes!("../../assets/wallpapers/sunset-coast.jpg"),
        include_bytes!("../../assets/wallpapers/alpine-dawn.jpg"),
    ];
    let mut jpeg = std::io::Cursor::new(Vec::new());
    image::load_from_memory(PICTURES[which % PICTURES.len()])
        .unwrap()
        .resize_to_fill(width, height, image::imageops::FilterType::Triangle)
        .to_rgb8()
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)
        .unwrap();
    jpeg.into_inner()
}

/// A picture that fails while the chat is open: opening it asks again.
pub(super) fn lose(app: &mut WhatsAppApp, mode: &str) {
    if mode == "links-states" {
        place(app, LOST, LinkPicture::Failed);
    }
}

/// Adds the messages of `mode` to a new chat and answers the chat to open.
pub(super) fn seed(app: &mut WhatsAppApp, mode: &str) -> &'static str {
    let in_group = mode == "links-group";
    let jid = if in_group { "review-links@g.us" } else { MIRA };
    let mut chat = Chat::new(jid.into());
    chat.is_group = in_group;
    chat.name = if in_group {
        "Studio collective"
    } else {
        "Mira"
    }
    .into();
    let walk = |words: &str| format!("{words} {WALK}");
    let alone = |page: Page| page.url.to_owned();
    let with = |page: Page, at| Page {
        large: page.large.map(|(width, height, _)| (width, height, at)),
        ..page
    };
    let kai = if in_group { KAI } else { MIRA };
    // Who, what they wrote, the page of the preview, and whether it answers
    // the message with the link before it.
    let rows: Vec<(&str, String, Option<Page>, bool)> = match mode {
        "links-states" => vec![
            (MIRA, alone(LAMP), Some(LAMP), false),
            (
                MIRA,
                alone(HARBOUR),
                Some(Page {
                    tiny: Some((96, 50)),
                    ..with(HARBOUR, At::OnTheWay)
                }),
                false,
            ),
            (ME, alone(HARBOUR), Some(with(HARBOUR, At::OnTheWay)), false),
            (
                MIRA,
                alone(HARBOUR),
                Some(with(HARBOUR, At::OnTheWay)),
                false,
            ),
            (
                MIRA,
                alone(PRINT),
                Some(Page {
                    title: "Everything you need to know before you frame a large print yourself, \
                            from the right glass to the last nail, told by three people who do it daily",
                    about: "",
                    ..PRINT
                }),
                false,
            ),
            (MIRA, alone(MINA), Some(MINA), false),
            (ME, alone(PARCEL), Some(PARCEL), false),
            (
                MIRA,
                alone(PRINT),
                Some(Page {
                    title: "Print shop",
                    about: "",
                    ..PRINT
                }),
                false,
            ),
            (
                MIRA,
                format!("Either {WALK} or https://lakeside.example/map, both are flat"),
                Some(HARBOUR),
                false,
            ),
            (
                ME,
                format!("The list is on {FRAMES} and the prices are below"),
                None,
                false,
            ),
            (ME, FRAMES.into(), None, false),
        ],
        "links-group" => vec![
            (MIRA, alone(HARBOUR), Some(HARBOUR), false),
            (MIRA, alone(PRINT), Some(PRINT), false),
            (ME, "Yes, and coffee at the end".into(), None, true),
            (
                kai,
                walk("Shall we take this one on Sunday?"),
                Some(HARBOUR),
                false,
            ),
            (kai, alone(BOATS), Some(BOATS), false),
            (
                kai,
                format!("The frames are here, look at the second page {FRAMES}"),
                None,
                false,
            ),
            (ME, alone(CLIP), Some(CLIP), true),
        ],
        _ => vec![
            (MIRA, alone(CLIP), Some(CLIP), false),
            (
                ME,
                walk("Shall we take this one on Sunday?"),
                Some(HARBOUR),
                false,
            ),
            (MIRA, alone(PRINT), Some(PRINT), false),
            (
                ME,
                format!("The frames are here, look at the second page {FRAMES}"),
                None,
                false,
            ),
            (MIRA, alone(BOATS), Some(BOATS), false),
            (ME, "Yes, and coffee at the end".into(), None, true),
            (ME, alone(HARBOUR), Some(HARBOUR), false),
        ],
    };
    let name = |jid: &str| if jid == KAI { "Kai" } else { "Mira" };
    let now = velo_core::clock::now_utc();
    let last = rows.len() - 1;
    for (i, (sender, text, page, answers)) in rows.into_iter().enumerate() {
        let id = if i == last {
            "review-links-menu".to_owned()
        } else {
            format!("review-links-{i}")
        };
        let mut message = if sender == ME {
            ChatMessage::new_outgoing(id, text)
        } else {
            ChatMessage::new_incoming(id, sender.into(), text)
        };
        if sender == ME {
            message.status = velo_core::MessageStatus::Read;
        } else {
            message.sender_name = Some(name(sender).into());
        }
        message.is_read = true;
        message.timestamp = now - chrono::TimeDelta::minutes(20 - i as i64);
        message.link_preview = page.and_then(|page| {
            let hash = i as u8 + 1;
            let large = page.large.map(|(width, height, at)| {
                let picture = match at {
                    At::Here => {
                        LinkPicture::Here(media_ctl::retained_picture(&drawn(i, width, height)))
                    }
                    At::OnTheWay => LinkPicture::Loading,
                };
                place(app, hash, picture);
                (stored(hash), (width, height))
            });
            let (picture, size) = large.unzip();
            let tiny = page.tiny.map(|(width, height)| drawn(i, width, height));
            let mut preview = LinkPreview::new(page.url, page.title, page.about)?;
            preview.video = page.video;
            Some(
                preview
                    .with_thumbnail(tiny.as_deref())
                    .with_picture(picture, size),
            )
        });
        if answers {
            let original = chat
                .messages
                .iter()
                .rev()
                .find(|m| m.link_preview.is_some());
            message.quoted = original.map(|original| velo_core::QuotedMessage {
                message_id: original.id.clone(),
                from_status: false,
                from_chat: None,
                sender: original.sender.clone(),
                sender_name: name(&original.sender).into(),
                preview: original.content.clone(),
                kind: None,
                media: original
                    .link_preview
                    .as_ref()
                    .map(|preview| velo_core::QuotedMedia::of_link(preview, &original.content))
                    .unwrap_or_default(),
            });
        }
        chat.messages.push(message);
    }
    app.chats.push(Arc::new(chat));
    app.invalidate_chat_cache();
    jid
}
