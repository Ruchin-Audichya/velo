//! The request itself, with the limits a stranger's server calls for.

use std::io::Read as _;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use velo_core::{LinkPreview, MAX_CARD_THUMBNAIL_BYTES};

use super::page;

const PAGE_TIMEOUT: Duration = Duration::from_secs(5);
const IMAGE_TIMEOUT: Duration = Duration::from_secs(4);
/// The tags sit near the top. A longer page is read this far and no further.
const MAX_PAGE_BYTES: u64 = 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_IMAGE_SIDE: u32 = 8192;
const MAX_IMAGE_ALLOC: u64 = 96 * 1024 * 1024;
const THUMBNAIL_SIDE: u32 = 320;
/// Says what is asking and nothing about who.
const USER_AGENT: &str = "Velo (link preview)";

pub(super) fn fetch(url: &str) -> Option<LinkPreview> {
    fetch_through(&agent(PublicOnly), url)
}

fn agent(resolver: impl Resolver) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .user_agent(USER_AGENT)
        .max_redirects(5)
        .build();
    ureq::Agent::with_parts(config, DefaultConnector::default(), resolver)
}

fn fetch_through(agent: &ureq::Agent, url: &str) -> Option<LinkPreview> {
    let (address, body) = get(agent, url, PAGE_TIMEOUT, MAX_PAGE_BYTES, "text/html")?;
    let page = page::read(&String::from_utf8_lossy(&body));
    let preview = LinkPreview::new(url, &page.title, &page.description)?;
    let picture = page
        .image
        .and_then(|image| address.join(&image).ok())
        .and_then(|image| {
            get(
                agent,
                image.as_str(),
                IMAGE_TIMEOUT,
                MAX_IMAGE_BYTES,
                "image/",
            )
        })
        .and_then(|(_, bytes)| thumbnail(&bytes));
    Some(preview.with_thumbnail(picture.as_deref()))
}

/// The answer's final address and at most `limit` bytes of it.
fn get(
    agent: &ureq::Agent,
    url: &str,
    timeout: Duration,
    limit: u64,
    kind: &str,
) -> Option<(url::Url, Vec<u8>)> {
    let requested = url::Url::parse(url).ok()?;
    if !matches!(requested.scheme(), "http" | "https") {
        return None;
    }
    let response = agent
        .get(requested.as_str())
        .header("Accept", kind_accepted(kind))
        .config()
        .timeout_global(Some(timeout))
        .build()
        .call()
        // Without the address: a log somebody shares should not hold a link
        // they were writing to a friend.
        .map_err(|error| log::debug!("no link preview: {}", failure(&error)))
        .ok()?;
    use ureq::ResponseExt as _;
    let address = url::Url::parse(&response.get_uri().to_string()).unwrap_or(requested);
    if !response
        .body()
        .mime_type()
        .is_some_and(|mime| mime.to_ascii_lowercase().starts_with(kind))
    {
        return None;
    }
    let mut body = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(limit)
        .read_to_end(&mut body)
        .ok()?;
    Some((address, body))
}

fn kind_accepted(kind: &str) -> &'static str {
    if kind == "text/html" {
        "text/html"
    } else {
        "image/jpeg, image/png, image/webp"
    }
}

fn failure(error: &ureq::Error) -> &'static str {
    match error {
        ureq::Error::StatusCode(_) => "the site refused",
        ureq::Error::Timeout(_) => "the site took too long",
        ureq::Error::HostNotFound => "no public address",
        _ => "the site could not be read",
    }
}

/// A small JPEG of whatever picture the page names.
fn thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    let format = velo_session::media::allowed_image_format(bytes)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_IMAGE_ALLOC);
    let picture = velo_session::media::decode(bytes, format, limits).ok()?;
    let picture = picture.thumbnail(THUMBNAIL_SIDE, THUMBNAIL_SIDE).to_rgba8();
    // A JPEG has no transparency, and a logo is usually drawn for white.
    let flat = image::RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [r, g, b, a] = picture.get_pixel(x, y).0;
        let over = |c: u8| ((u32::from(c) * u32::from(a) + 255 * (255 - u32::from(a))) / 255) as u8;
        image::Rgb([over(r), over(g), over(b)])
    });
    [80, 60, 40].into_iter().find_map(|quality| {
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality)
            .encode_image(&flat)
            .ok()?;
        (jpeg.len() <= MAX_CARD_THUMBNAIL_BYTES).then_some(jpeg)
    })
}

/// Names that lead to the public internet and nowhere else.
///
/// The address is checked where it is connected to, so a redirect or a public
/// name that points at a router on this network is refused as well.
#[derive(Debug)]
struct PublicOnly;

impl Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = DefaultResolver::default().resolve(uri, config, timeout)?;
        let mut public = self.empty();
        for address in found.iter().filter(|address| is_public(address.ip())) {
            public.push(*address);
        }
        if public.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(public)
    }
}

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();
    !(address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_documentation()
        || a == 0
        // Carrier NAT, protocol assignments, benchmarking, then multicast
        // and everything reserved above it.
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19))
        || a >= 224)
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    let parts = address.segments();
    let embedded = |high: u16, low: u16| {
        let [a, b] = high.to_be_bytes();
        let [c, d] = low.to_be_bytes();
        is_public_v4(Ipv4Addr::new(a, b, c, d))
    };
    match parts {
        // An IPv4 address behind a NAT64 gateway, or inside a 6to4 one.
        [0x64, 0xff9b, 0, 0, 0, 0, high, low] => embedded(high, low),
        [0x2002, high, low, ..] => embedded(high, low),
        // Teredo and documentation, then the rest of what is handed out.
        [0x2001, 0 | 0xdb8, ..] => false,
        [first, ..] => first & 0xe000 == 0x2000,
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn only_public_addresses_are_asked() {
        for address in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "::ffff:127.0.0.1",
            "fe80::1",
            "fd00::1",
            "64:ff9b::a00:1",
            "2002:7f00:1::",
        ] {
            assert!(!is_public(address.parse().unwrap()), "{address}");
        }
        for address in ["1.1.1.1", "172.32.0.1", "2606:4700::1111"] {
            assert!(is_public(address.parse().unwrap()), "{address}");
        }
    }

    #[test]
    fn a_link_to_this_computer_is_never_opened() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert_eq!(fetch(&format!("http://127.0.0.1:{port}/")), None);
        assert_eq!(fetch(&format!("http://localhost:{port}/")), None);
        assert_eq!(fetch("file:///etc/hostname"), None);
        assert!(listener.accept().is_err(), "nothing connected");
    }

    /// Serve `answers` in order, one connection each.
    fn site(answers: Vec<(&'static str, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/post", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for (kind, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 2048];
                let _ = stream.read(&mut request);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            }
        });
        address
    }

    /// The one difference from what ships: a test's site is on this computer.
    fn local_agent() -> ureq::Agent {
        let config = ureq::Agent::config_builder().proxy(None).build();
        ureq::Agent::with_parts(
            config,
            DefaultConnector::default(),
            DefaultResolver::default(),
        )
    }

    #[test]
    fn a_page_becomes_a_title_a_line_and_a_small_picture() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(1200, 630, image::Rgba([10, 120, 60, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let html = br#"<meta property="og:title" content="A post">
            <meta property="og:description" content="About it">
            <meta property="og:image" content="/cover.png">"#;
        let url = site(vec![
            ("text/html; charset=utf-8", html.to_vec()),
            ("image/png", png.into_inner()),
        ]);
        let preview = fetch_through(&local_agent(), &url).unwrap();
        assert_eq!(
            (preview.title.as_str(), preview.description.as_str()),
            ("A post", "About it")
        );
        let picture = image::load_from_memory(&preview.thumbnail).unwrap();
        assert_eq!((picture.width(), picture.height()), (320, 168));
    }

    #[test]
    fn a_picture_that_is_not_one_leaves_the_words() {
        let html = br#"<title>Words</title><meta property="og:image" content="x.png">"#;
        let url = site(vec![
            ("text/html", html.to_vec()),
            ("image/png", b"not a picture".to_vec()),
        ]);
        let preview = fetch_through(&local_agent(), &url).unwrap();
        assert_eq!(preview.title, "Words");
        assert!(preview.thumbnail.is_empty());
    }

    #[test]
    fn a_file_that_is_not_a_page_has_no_preview() {
        let url = site(vec![("application/pdf", b"<title>no</title>".to_vec())]);
        assert_eq!(fetch_through(&local_agent(), &url), None);
    }
}
