//! How a link is shown: the shape of its picture and its address.

use crate::{LinkPreview, link_host};

/// The place a link's picture gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkShape {
    /// Above the words, as wide as the bubble.
    Wide,
    /// The same, a little higher.
    Video,
    /// Above the words, in a bubble that is narrower.
    Tall,
    /// Small, beside the words.
    Square,
}

/// A picture smaller than this looks torn when it is as wide as a bubble.
const LARGE_SIDE: u32 = 160;
/// Letters of a site that is read inside a sentence. The front goes first:
/// who owns a site stands at its end.
const SITE_LETTERS: usize = 30;
/// Letters of a site and its path together.
const ADDRESS_LETTERS: usize = 40;

impl LinkPreview {
    /// The shape of the picture's place, or `None` without a picture.
    ///
    /// Read from what the message says, so that it is the same before the
    /// picture is here and after.
    pub fn shape(&self) -> Option<LinkShape> {
        let tiny = jpeg_size(&self.thumbnail);
        if self.picture.is_none() {
            let size = tiny?;
            return Some(if size.0.max(size.1) < LARGE_SIDE {
                LinkShape::Square
            } else {
                self.shape_of(size)
            });
        }
        Some(
            self.picture_size
                .or(tiny)
                .map_or_else(|| self.wide(), |size| self.shape_of(size)),
        )
    }

    /// The size of the picture as far as the message tells it.
    pub fn known_size(&self) -> Option<(u32, u32)> {
        self.picture_size.or_else(|| jpeg_size(&self.thumbnail))
    }

    fn shape_of(&self, (width, height): (u32, u32)) -> LinkShape {
        let ratio = width as f32 / height as f32;
        if ratio >= 1.2 {
            self.wide()
        } else if ratio < 0.9 {
            LinkShape::Tall
        } else {
            LinkShape::Square
        }
    }

    fn wide(&self) -> LinkShape {
        if self.plays() {
            LinkShape::Video
        } else {
            LinkShape::Wide
        }
    }

    /// Whether the link leads to a video.
    pub fn plays(&self) -> bool {
        self.video || is_video_link(&self.url)
    }
}

/// Whether `url` is a video on one of the sites that are known by their
/// addresses.
pub fn is_video_link(url: &str) -> bool {
    let Some(host) = link_host(url).map(str::to_ascii_lowercase) else {
        return false;
    };
    let host = host.split(':').next().unwrap_or_default();
    let on = |site: &str| {
        host.strip_suffix(site)
            .is_some_and(|front| front.is_empty() || front.ends_with('.'))
    };
    let mut path = path_of(url)
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .split('/')
        .filter(|part| !part.is_empty());
    let first = path.next().unwrap_or_default();
    let second = path.next().unwrap_or_default();
    if on("youtube.com") {
        first == "watch" || matches!(first, "shorts" | "live" | "embed") && !second.is_empty()
    } else if host == "youtu.be" || on("fb.watch") {
        !first.is_empty()
    } else if on("instagram.com") {
        // Also under the name of whoever made it.
        let reel = |part: &str| matches!(part, "reel" | "reels" | "tv");
        reel(first) && !second.is_empty() || reel(second)
    } else if on("tiktok.com") {
        matches!(host, "vm.tiktok.com" | "vt.tiktok.com") && !first.is_empty()
            || first == "t" && !second.is_empty()
            || second == "video"
    } else if on("vimeo.com") {
        let number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        number(first) || first == "video" && number(second)
    } else if on("facebook.com") {
        first == "watch"
            || first == "reel" && !second.is_empty()
            || second == "videos"
            || first == "share" && matches!(second, "v" | "r")
    } else {
        false
    }
}

/// `url` in one line: its site and where its path starts, without `https://`
/// and without what stands behind a question mark.
///
/// The site is the one that opens, whatever else the address was made to look
/// like.
pub fn short_address(url: &str) -> String {
    let Some(host) = link_host(url) else {
        return visible(url).collect();
    };
    let host: Vec<char> = visible(host).collect();
    if host.len() > SITE_LETTERS {
        let end = &host[host.len() - SITE_LETTERS..];
        return std::iter::once('…').chain(end.iter().copied()).collect();
    }
    let mut short: String = host.iter().collect();
    let path = path_of(url);
    let (path, more) = match path.split_once(['?', '#']) {
        Some((path, query)) => (path, !query.is_empty()),
        None => (path, false),
    };
    let path = path.trim_matches(['/', '\\']);
    let (first, deeper) = match path.split_once(['/', '\\']) {
        Some((first, _)) => (first, true),
        None => (path, false),
    };
    if first.is_empty() {
        return short;
    }
    short.push('/');
    let first: Vec<char> = visible(first).collect();
    let room = ADDRESS_LETTERS.saturating_sub(host.len() + 1);
    if first.len() > room {
        short.extend(&first[..room]);
        short.push('…');
    } else {
        short.extend(&first);
        if deeper {
            short.push_str("/…");
        } else if more {
            short.push('…');
        }
    }
    short
}

/// `text` with every address in it short, for one line about a message.
pub fn with_short_addresses(text: &str) -> std::borrow::Cow<'_, str> {
    let links = crate::find_message_links(text);
    if links.is_empty() {
        return text.into();
    }
    let mut short = String::with_capacity(text.len());
    let mut at = 0;
    for link in links {
        short.push_str(&text[at..link.range.start]);
        short.push_str(&short_address(&link.target));
        at = link.range.end;
    }
    short.push_str(&text[at..]);
    short.into()
}

/// The site of `url` as it is shown under a preview.
pub fn shown_site(url: &str) -> String {
    link_host(url).map_or_else(String::new, |host| visible(host).collect())
}

/// Without the letters nobody sees, some of which turn the ones after them
/// around: `moc.elpmaxe` must not read as another site.
fn visible(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().filter(|c| {
        !c.is_control()
            && !matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}')
    })
}

/// What stands behind the site, from its first `/`, `?` or `#`.
fn path_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.find(['/', '\\', '?', '#'])
        .map_or("", |at| &rest[at..])
}

/// The width and height a JPEG gives for itself.
fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    loop {
        // Any number of fill bytes may stand before a marker.
        let marker = match bytes.get(at..at + 2)? {
            [0xff, 0xff] => {
                at += 1;
                continue;
            }
            [0xff, marker] => *marker,
            _ => return None,
        };
        let length = usize::from(u16::from_be_bytes(
            bytes.get(at + 2..at + 4)?.try_into().ok()?,
        ));
        if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            let side = |at: usize| {
                Some(u32::from(u16::from_be_bytes([
                    *bytes.get(at)?,
                    *bytes.get(at + 1)?,
                ])))
            };
            let (height, width) = (side(at + 5)?, side(at + 7)?);
            return (width > 0 && height > 0).then_some((width, height));
        }
        if length < 2 || marker == 0xda {
            return None;
        }
        at += 2 + length;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DownloadableMedia;

    /// The start of a JPEG of this size, which is all that is read.
    fn jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut bytes = vec![
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xff, 0xc0, 0, 11, 8,
        ];
        bytes.extend(height.to_be_bytes());
        bytes.extend(width.to_be_bytes());
        bytes
    }

    fn preview(
        url: &str,
        tiny: Option<(u16, u16)>,
        large: Option<Option<(u32, u32)>>,
    ) -> LinkPreview {
        let picture = || DownloadableMedia {
            direct_path: "/v/link".into(),
            media_key: vec![1; 32],
            file_enc_sha256: vec![2; 32],
            file_sha256: Vec::new(),
            static_url: None,
            is_thumbnail: true,
            file_length: 0,
            mime_type: "image/jpeg".into(),
            duration_secs: None,
            download_type: wacore::download::MediaType::LinkThumbnail,
        };
        LinkPreview::new(url, "Title", "")
            .unwrap()
            .with_thumbnail(tiny.map(|(w, h)| jpeg(w, h)).as_deref())
            .with_picture(large.map(|_| picture()), large.flatten())
    }

    #[test]
    fn the_shape_follows_the_size_the_message_gives() {
        use LinkShape::*;
        let page = "https://harbourwalk.example/routes";
        let clip = "https://youtu.be/abc";
        for (url, tiny, large, shape) in [
            (page, None, None, None),
            (page, None, Some(Some((1200, 628))), Some(Wide)),
            (clip, None, Some(Some((1280, 720))), Some(Video)),
            (clip, None, Some(Some((720, 1280))), Some(Tall)),
            (page, None, Some(Some((640, 640))), Some(Square)),
            // Without a size, the shape of the tiny one, else wide.
            (page, Some((60, 100)), Some(None), Some(Tall)),
            (page, None, Some(None), Some(Wide)),
            (clip, None, Some(None), Some(Video)),
            // An absurd size counts as none.
            (page, None, Some(Some((90_000, 10))), Some(Wide)),
            // Only a tiny one stays small; one of our own is large enough.
            (page, Some((100, 52)), None, Some(Square)),
            (page, Some((320, 167)), None, Some(Wide)),
            (page, Some((240, 320)), None, Some(Tall)),
        ] {
            assert_eq!(
                preview(url, tiny, large).shape(),
                shape,
                "{url} {tiny:?} {large:?}"
            );
        }
        let mut said = preview(page, None, Some(Some((1280, 720))));
        said.video = true;
        assert_eq!(said.shape(), Some(Video));
    }

    #[test]
    fn a_jpeg_that_breaks_off_has_no_size() {
        let whole = jpeg(320, 167);
        assert_eq!(jpeg_size(&whole), Some((320, 167)));
        for end in 0..whole.len() {
            assert_eq!(jpeg_size(&whole[..end]), None);
        }
        assert_eq!(jpeg_size(&jpeg(0, 10)), None);
    }

    #[test]
    fn only_known_video_addresses_play() {
        for url in [
            "https://www.youtube.com/watch?v=abc",
            "https://m.youtube.com/shorts/abc",
            "https://youtu.be/abc?t=3",
            "https://www.instagram.com/reel/abc/",
            "https://instagram.com/mira/reel/abc",
            "https://www.tiktok.com/@mira/video/123",
            "https://vm.tiktok.com/ZM1/",
            "https://vimeo.com/123",
            "https://www.facebook.com/watch/?v=1",
            "https://www.facebook.com/reel/1",
            "https://fb.watch/abc/",
        ] {
            assert!(is_video_link(url), "{url}");
        }
        for url in [
            "https://www.youtube.com/@channel",
            "https://youtube.com",
            "https://www.instagram.com/p/abc/",
            "https://vimeo.com/about",
            "https://notyoutube.com/watch?v=abc",
            "https://youtube.com.lookalike.example/watch?v=abc",
            "https://youtube.com@lookalike.example/watch",
            "https://harbourwalk.example/watch?u=https://youtu.be/abc",
        ] {
            assert!(!is_video_link(url), "{url}");
        }
    }

    #[test]
    fn an_address_is_shown_short() {
        for (url, shown) in [
            ("https://www.lakeside.example/map", "lakeside.example/map"),
            ("https://lakeside.example/", "lakeside.example"),
            ("https://lakeside.example?from=chat", "lakeside.example"),
            (
                "https://framesandmore.example/catalogue/2026/oak?page=2",
                "framesandmore.example/catalogue/…",
            ),
            (
                "https://lakeside.example/map?s=8Kd2",
                "lakeside.example/map…",
            ),
            (
                "https://lakeside.example/a-very-long-name-that-never-ends",
                "lakeside.example/a-very-long-name-that-n…",
            ),
        ] {
            assert_eq!(short_address(url), shown);
        }
    }

    #[test]
    fn a_short_address_names_the_site_that_opens() {
        for (url, shown) in [
            (
                "https://bank.example@lookalike.example/in",
                "lookalike.example/in",
            ),
            (
                "https://lookalike.example\\@bank.example/in",
                "lookalike.example/@bank.example/…",
            ),
            ("https://xn--bnk-5cd.example/in", "xn--bnk-5cd.example/in"),
            ("https://elpmaxe.\u{202e}example/in", "elpmaxe.example/in"),
            (
                "https://parcel.harbour-post.example.sign-in.lookalike.example/track",
                "…mple.sign-in.lookalike.example",
            ),
        ] {
            assert_eq!(short_address(url), shown);
        }
    }
}
