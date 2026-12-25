//! The few tags a preview is made of, read without an HTML engine.

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Page {
    pub(super) title: String,
    pub(super) description: String,
    pub(super) image: Option<String>,
}

/// Elements whose contents are not markup, so a `<meta` inside one is text.
const RAW_TEXT: [&str; 4] = ["script", "style", "textarea", "template"];

/// Read the preview tags. Open Graph first, then what a page without it has.
pub(super) fn read(html: &str) -> Page {
    let mut found = Found::default();
    let mut at = 0;
    while let Some(open) = html[at..].find('<').map(|step| at + step) {
        if html[open..].starts_with("<!--") {
            match html[open..].find("-->") {
                Some(end) => at = open + end + 3,
                None => break,
            }
            continue;
        }
        let Some((tag, after)) = Tag::at(html, open + 1) else {
            // A tag the page ends inside is the last thing in it. Looking for
            // another in the same stretch would read it once per `<`.
            if html[open + 1..].starts_with(|c: char| c.is_ascii_alphanumeric()) {
                break;
            }
            at = open + 1;
            continue;
        };
        at = after;
        if tag.is("meta") {
            found.meta(&tag);
        } else if tag.is("title") && found.title.is_none() {
            // The first only: an inline SVG has a `<title>` too.
            let end = html[at..].find('<').map_or(html.len(), |step| at + step);
            found.title = Some(decode(&html[at..end]));
            at = end;
        } else if let Some(raw) = RAW_TEXT.iter().find(|name| tag.is(name)) {
            match closing(html, at, raw) {
                Some(end) => at = end,
                None => break,
            }
        }
    }
    found.page()
}

#[derive(Default)]
struct Found {
    og: [Option<String>; 3],
    twitter: [Option<String>; 3],
    title: Option<String>,
    description: Option<String>,
}

impl Found {
    fn meta(&mut self, tag: &Tag) {
        let Some(name) = tag.get("property").or_else(|| tag.get("name")) else {
            return;
        };
        let slot = match name.to_ascii_lowercase().as_str() {
            "og:title" => &mut self.og[0],
            "og:description" => &mut self.og[1],
            "og:image" | "og:image:url" | "og:image:secure_url" => &mut self.og[2],
            "twitter:title" => &mut self.twitter[0],
            "twitter:description" => &mut self.twitter[1],
            "twitter:image" | "twitter:image:src" => &mut self.twitter[2],
            "description" => &mut self.description,
            _ => return,
        };
        let content = tag.get("content").map(decode).unwrap_or_default();
        if slot.is_none() && !content.trim().is_empty() {
            *slot = Some(content.trim().to_owned());
        }
    }

    fn page(self) -> Page {
        let [og_title, og_description, og_image] = self.og;
        let [title, description, image] = self.twitter;
        Page {
            title: og_title.or(title).or(self.title).unwrap_or_default(),
            description: og_description
                .or(description)
                .or(self.description)
                .unwrap_or_default(),
            image: og_image.or(image),
        }
    }
}

struct Tag<'a> {
    name: &'a str,
    attributes: Vec<(&'a str, &'a str)>,
}

impl<'a> Tag<'a> {
    /// The opening tag whose name starts at `from`, and where it ends.
    fn at(html: &'a str, from: usize) -> Option<(Self, usize)> {
        let bytes = html.as_bytes();
        let skip = |mut at: usize, keep: fn(u8) -> bool| {
            while at < bytes.len() && keep(bytes[at]) {
                at += 1;
            }
            at
        };
        let name_end = skip(from, |b| b.is_ascii_alphanumeric());
        if name_end == from {
            return None;
        }
        let mut tag = Self {
            name: &html[from..name_end],
            attributes: Vec::new(),
        };
        let mut at = name_end;
        loop {
            at = skip(at, |b| b.is_ascii_whitespace() || b == b'/');
            match bytes.get(at) {
                None => return None,
                Some(b'>') => return Some((tag, at + 1)),
                Some(_) => {}
            }
            let key_start = at;
            // At least one byte, so a stray `=` cannot hold the loop still.
            at = skip(at + 1, |b| {
                !b.is_ascii_whitespace() && !matches!(b, b'=' | b'>' | b'/')
            });
            let key = html.get(key_start..at)?;
            let equals = skip(at, |b| b.is_ascii_whitespace());
            if bytes.get(equals) != Some(&b'=') {
                continue;
            }
            at = skip(equals + 1, |b| b.is_ascii_whitespace());
            let value = match bytes.get(at) {
                Some(&quote @ (b'"' | b'\'')) => {
                    let start = at + 1;
                    let end = start + html[start..].find(quote as char)?;
                    at = end + 1;
                    &html[start..end]
                }
                _ => {
                    let start = at;
                    at = skip(at, |b| !b.is_ascii_whitespace() && b != b'>');
                    &html[start..at]
                }
            };
            tag.attributes.push((key, value));
        }
    }

    fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    fn get(&self, key: &str) -> Option<&'a str> {
        self.attributes
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| *value)
    }
}

/// Where `</name` starts, from `at` on.
fn closing(html: &str, mut at: usize, name: &str) -> Option<usize> {
    loop {
        at += html[at..].find("</")? + 2;
        if html
            .get(at..at + name.len())
            .is_some_and(|found| found.eq_ignore_ascii_case(name))
        {
            return Some(at);
        }
    }
}

/// Undo the character references titles are written with. One this does not
/// know stays as written.
fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let reference = rest
            .bytes()
            .take(12)
            .position(|b| b == b';')
            .and_then(|end| Some((character(&rest[1..end])?, end + 1)));
        match reference {
            Some((character, length)) => {
                out.push(character);
                rest = &rest[length..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn character(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code).filter(|c| !c.is_control() || c.is_whitespace());
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "middot" => '·',
        "bull" => '•',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_graph_wins_over_the_page_title() {
        let page = read(
            r#"<!doctype html><HTML><head><title>Plain</title>
            <meta name="description" content="Plain description">
            <META content='Tom &amp; Jerry&#39;s &#x201C;day&#x201D;' property='og:title' />
            <meta property=og:description content=Short>
            <meta property="og:image" content="/cover.jpg?a=1&amp;b=2"></head>"#,
        );
        assert_eq!(page.title, "Tom & Jerry's “day”");
        assert_eq!(page.description, "Short");
        assert_eq!(page.image.as_deref(), Some("/cover.jpg?a=1&b=2"));
    }

    #[test]
    fn a_page_without_open_graph_still_has_a_title() {
        let page =
            read("<title> A page </title><meta name=description content='About'><svg><title>Icon");
        assert_eq!(page.title.trim(), "A page");
        assert_eq!(page.description, "About");
        assert_eq!(page.image, None);
    }

    #[test]
    fn tags_in_comments_and_scripts_are_not_tags() {
        let page = read(
            r#"<!-- <meta property="og:title" content="comment"> -->
            <script>x = '<meta property="og:title" content="script">'</SCRIPT>
            <meta property="og:title" content="real">"#,
        );
        assert_eq!(page.title, "real");
    }

    #[test]
    fn a_page_of_tags_that_never_close_is_read_once() {
        let started = wacore::time::Instant::now();
        for tag in ["<a ", "<a b=\"", "<", "</", "<!-", "<a b='x' "] {
            let html = tag.repeat(1024 * 1024 / tag.len());
            assert_eq!(read(&html), Page::default(), "{tag}");
        }
        // Minutes when each `<` read to the end, and well under a second now.
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    #[test]
    fn broken_markup_ends_without_a_panic() {
        for html in [
            "",
            "<",
            "<meta",
            "<meta =",
            "<meta = >",
            "<meta content=\"open",
            "<!--",
            "<script>",
            "< é <é é=é é>",
            "<title>&#xD800; &unknown; & &;",
            "<meta property=\"og:title\" content=\"é&é\">",
            "<script></scrié",
        ] {
            read(html);
        }
        assert_eq!(read("<title>a & b &nope; c").title, "a & b &nope; c");
    }
}
