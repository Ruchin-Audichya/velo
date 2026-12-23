//! One short-lived child per request. The child receives a bounded stream over
//! stdin and returns only bounded metadata and rasterized pages over stdout.
use hayro::{
    hayro_interpret::{self as pdf, TransformExt},
    hayro_syntax::{Pdf, page::Page},
};
use smol::io::AsyncReadExt as _;
use std::{
    io::{Read, Write},
    path::PathBuf,
    time::Duration,
};

const FLAG: &str = "--velo-pdf-worker";
const MAX_BYTES: u64 = 128 * 1024 * 1024;
const MAX_RESPONSE: u64 = 40 * 1024 * 1024;
const MEMORY: usize = 640 * 1024 * 1024;
const ERROR: &str = "Unable to preview this PDF. It may be damaged, protected, or too complex.";
pub(super) struct Frame {
    pub pages: usize,
    pub page: usize,
    pub text: String,
    pub ratios: Vec<f32>,
    pub images: Vec<(usize, Vec<u8>)>,
    pub found: bool,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Metadata {
    pages: usize,
    page: usize,
    text: String,
    ratios: Vec<f32>,
    found: bool,
    images: Vec<(usize, usize)>,
}

#[cfg(unix)]
mod limits {
    pub fn install() -> bool {
        let memory = super::MEMORY as libc::rlim_t;
        let limit = libc::rlimit {
            rlim_cur: memory,
            rlim_max: memory,
        };
        // SAFETY: a valid, initialized rlimit for this worker only.
        unsafe { libc::setrlimit(libc::RLIMIT_AS, &limit) == 0 }
    }
}
#[cfg(windows)]
mod limits {
    use windows_sys::Win32::System::{JobObjects::*, Threading::GetCurrentProcess};
    pub fn install() -> bool {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            ProcessMemoryLimit: super::MEMORY,
            ..Default::default()
        };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        // SAFETY: this process owns the anonymous job until process exit. Only the
        // worker joins it. The pointer and length describe the initialized struct.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            !job.is_null()
                && SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of_val(&info) as u32,
                ) != 0
                && AssignProcessToJobObject(job, GetCurrentProcess()) != 0
        }
    }
}
pub(super) fn worker() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(FLAG)) {
        return false;
    }
    let Some(index) = args.next().and_then(|s| s.to_str()?.parse::<usize>().ok()) else {
        return true;
    };
    let Some(edge) = args.next().and_then(|s| s.to_str()?.parse::<usize>().ok()) else {
        return true;
    };
    if !limits::install() {
        return true;
    }
    // Search text travels over the pipe, never in a process listing.
    // Read the prefix separately so the worker owns just one PDF buffer.
    let mut input = std::io::stdin().lock();
    let mut prefix = [0; 2];
    if input.read_exact(&mut prefix).is_err() {
        return true;
    }
    let len = u16::from_le_bytes(prefix) as usize;
    if len > 512 {
        return true;
    }
    let mut query = vec![0; len];
    let mut bytes = Vec::new();
    if input.read_exact(&mut query).is_ok()
        && let Ok(query) = std::str::from_utf8(&query)
        && input.take(MAX_BYTES + 1).read_to_end(&mut bytes).is_ok()
        && let Some(out) = render(bytes, index, edge, query)
    {
        let _ = std::io::stdout().lock().write_all(&out);
    }
    true
}

#[cfg(all(test, target_os = "windows"))]
pub(super) const REVIEW_PATH: &str = "Velo synthetic studio guide.pdf";

pub(super) async fn load(
    path: PathBuf,
    index: usize,
    edge: usize,
    query: String,
) -> Result<Frame, &'static str> {
    #[cfg(all(test, target_os = "windows"))]
    if path == std::path::Path::new(REVIEW_PATH) && std::env::var_os("VELO_REVIEW_PDF").is_some() {
        return render(tests::sample(), index, edge, &query)
            .and_then(|bytes| decode(&bytes))
            .ok_or(ERROR);
    }
    let work = async move {
        use smol::io::AsyncWriteExt as _;
        let file = smol::fs::File::open(path)
            .await
            .map_err(|_| "File unavailable. Save the document again.")?;
        let meta = file.metadata().await.map_err(|_| ERROR)?;
        if !meta.is_file() || meta.len() > MAX_BYTES {
            return Err("Preview supports local PDFs up to 128 MB.");
        }
        if query.len() > 512 {
            return Err("Use a shorter search term.");
        }
        #[cfg(windows)]
        let mut cmd = std::process::Command::new(std::env::current_exe().map_err(|_| ERROR)?);
        #[cfg(not(windows))]
        let cmd = std::process::Command::new(std::env::current_exe().map_err(|_| ERROR)?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            cmd.creation_flags(0x08000000);
        }
        use smol::process::{Command, Stdio};
        let mut child = Command::from(cmd)
            .args([FLAG, &index.to_string(), &edge.to_string()])
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| ERROR)?;
        let mut input = child.stdin.take().ok_or(ERROR)?;
        input
            .write_all(&(query.len() as u16).to_le_bytes())
            .await
            .map_err(|_| ERROR)?;
        input.write_all(query.as_bytes()).await.map_err(|_| ERROR)?;
        smol::io::copy(file.take(MAX_BYTES + 1), &mut input)
            .await
            .map_err(|_| ERROR)?;
        drop(input);
        let mut data = vec![];
        child
            .stdout
            .take()
            .ok_or(ERROR)?
            .take(MAX_RESPONSE + 1)
            .read_to_end(&mut data)
            .await
            .map_err(|_| ERROR)?;
        if data.len() as u64 > MAX_RESPONSE || !child.status().await.map_err(|_| ERROR)?.success() {
            return Err(ERROR);
        }
        decode(&data).ok_or(ERROR)
    };
    smol::future::or(work, async {
        smol::Timer::after(Duration::from_secs(15)).await;
        Err("Preview timed out. Try a lower zoom or open externally.")
    })
    .await
}
fn decode(data: &[u8]) -> Option<Frame> {
    let (header, mut rest) = data.split_at_checked(data.iter().position(|&b| b == b'\n')?)?;
    rest = rest.get(1..)?;
    let m: Metadata = serde_json::from_slice(header).ok()?;
    if m.pages == 0
        || m.page >= m.pages
        || m.images.is_empty()
        || m.images.len() > 4
        || m.pages > 20000
        || m.ratios.len() != m.pages
        || m.ratios.iter().any(|r| !r.is_finite() || *r <= 0.)
    {
        return None;
    }
    let mut images = vec![];
    for (idx, len) in m.images {
        let (png, tail) = rest.split_at_checked(len)?;
        if idx >= m.pages || !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return None;
        }
        images.push((idx, png.to_vec()));
        rest = tail;
    }
    Some(Frame {
        pages: m.pages,
        page: m.page,
        text: m.text,
        ratios: m.ratios,
        images,
        found: m.found,
    })
}

fn render(bytes: Vec<u8>, index: usize, edge: usize, query: &str) -> Option<Vec<u8>> {
    if bytes.len() as u64 > MAX_BYTES
        || !bytes.starts_with(b"%PDF-")
        || !(256..=2800).contains(&edge)
    {
        return None;
    }
    let doc = Pdf::new(bytes).ok()?;
    let pages = doc.pages();
    let count = pages.len();
    if index >= count || count > 20000 {
        return None;
    }
    let mut page = index;
    let mut found = query.is_empty();
    if !found {
        let needle = query.to_lowercase();
        for i in 0..count {
            let n = (index + i) % count;
            if text(&pages[n]).to_lowercase().contains(&needle) {
                page = n;
                found = true;
                break;
            }
        }
    }
    let cache = hayro::RenderCache::new();

    let mut m = Metadata {
        page,
        pages: count,
        text: text(&pages[page]),
        ratios: pages
            .iter()
            .map(|p| {
                let (w, h) = p.render_dimensions();
                let r = w / h;
                if r.is_finite() && r > 0. {
                    r.clamp(0.1, 10.)
                } else {
                    1.
                }
            })
            .collect(),
        images: vec![],
        found,
    };
    let mut pixels = vec![];
    let start = page.saturating_sub(1).min(count.saturating_sub(3));
    for (n, limit) in
        std::iter::once((page, edge)).chain((start..(start + 3).min(count)).map(|i| (i, 180)))
    {
        let p = &pages[n];
        let (w, h) = p.render_dimensions();

        let scale = limit as f32 / w.max(h);
        if !scale.is_finite() || w.min(h) * scale < 1.0 {
            if m.images.is_empty() {
                return None;
            }
            continue;
        }
        let settings = hayro::PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        };
        let image = hayro::render(
            p,
            &cache,
            &Default::default(),
            &Default::default(),
            &settings,
        )
        .into_png()
        .ok()?;
        m.images.push((n, image.len()));
        pixels.extend(image);
    }
    let mut out = serde_json::to_vec(&m).ok()?;
    out.push(b'\n');
    out.extend(pixels);
    Some(out)
}

fn text(page: &Page<'_>) -> String {
    let mut output = Text(String::new());
    let cache = pdf::InterpreterCache::new();
    let (w, h) = page.render_dimensions();
    let mut ctx = pdf::Context::new(
        page.initial_transform(true).to_kurbo(),
        hayro::kurbo::Rect::new(0., 0., w as f64, h as f64),
        &cache,
        page.xref(),
        Default::default(),
    );
    pdf::interpret_page(page, &mut ctx, &mut output);
    output.0
}
struct Text(String);
impl pdf::Device<'_> for Text {
    fn draw_glyph_run(
        &mut self,
        run: &pdf::font::GlyphRun<'_, '_>,
        _: pdf::DrawProps<'_>,
        _: &pdf::DrawMode,
    ) {
        use pdf::hayro_cmap::BfString;
        if self.0.len() >= 131072 {
            return;
        }
        if !self.0.is_empty() {
            self.0.push(' ')
        }
        for g in run.glyphs() {
            if self.0.len() >= 131072 {
                break;
            }
            match g.as_unicode() {
                Some(BfString::Char(c)) => self.0.push(c),
                Some(BfString::String(s)) => self.0.push_str(&s),
                None => {}
            }
        }
    }
    fn draw_path(&mut self, _: &hayro::kurbo::BezPath, _: pdf::DrawProps<'_>, _: &pdf::DrawMode) {}
    fn draw_image(&mut self, _: pdf::Image<'_, '_>, _: pdf::ImageDrawProps<'_>) {}
    fn push_clip_path(&mut self, _: &pdf::ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<pdf::SoftMask<'_>>,
        _: pdf::BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn sample() -> Vec<u8> {
        let mut source = String::from("%PDF-1.4\n");
        let mut offsets = vec![];
        let mut add = |body: String| {
            offsets.push(source.len());
            source.push_str(&format!("{} 0 obj\n{body}\nendobj\n", offsets.len()));
        };
        add("<< /Type /Catalog /Pages 2 0 R >>".into());
        add("<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >>".into());
        for n in [5, 6] {
            add(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 500] /Resources << /Font << /F1 7 0 R >> >> /Contents {n} 0 R >>"
            ));
        }
        for (number, phrase, title, accent, body) in [
            (
                1,
                "Welcome",
                "Studio Eight",
                "0.06 0.41 0.37",
                "Meet the artists behind the new collection.",
            ),
            (
                2,
                "Gallery",
                "West Wing",
                "0.30 0.23 0.61",
                "Follow the evening light through the west wing.",
            ),
        ] {
            let stream = format!(
                "
                0.96 0.97 0.96 rg 0 0 300 500 re f
                {accent} rg 0 303 300 197 re f
                0.89 0.96 0.84 rg 210 431 m 210 469 267 469 267 431 c 267 393 210 393 210 431 c f
                0.35 0.75 0.63 rg 0 305 m 74 366 l 133 339 l 207 391 l 300 350 l 300 303 l 0 303 l f
                0.08 0.24 0.29 rg 0 303 m 122 331 l 197 320 l 300 355 l 300 303 l f
                1 1 1 rg BT /F1 8 Tf 22 473 Td (STUDIO   /   FIELD GUIDE) Tj ET
                BT /F1 29 Tf 22 416 Td ({title}) Tj ET
                0.08 0.18 0.21 rg BT /F1 23 Tf 22 258 Td ({phrase}) Tj ET
                BT /F1 10 Tf 22 234 Td ({body}) Tj ET
                {accent} rg 22 202 256 1 re f
                BT /F1 9 Tf 22 181 Td (01     Doors open) Tj ET
                BT /F1 9 Tf 223 181 Td (16:00) Tj ET
                BT /F1 9 Tf 22 151 Td (02     Guided walk) Tj ET
                BT /F1 9 Tf 223 151 Td (17:30) Tj ET
                BT /F1 9 Tf 22 121 Td (03     Artist conversation) Tj ET
                BT /F1 9 Tf 223 121 Td (18:00) Tj ET
                0.78 0.85 0.85 rg 22 95 256 1 re f
                0.08 0.18 0.21 rg BT /F1 8 Tf 22 24 Td (EXHIBITION     /     VISITOR NOTES) Tj ET
                BT /F1 8 Tf 246 24 Td (0{number} / 02) Tj ET
            "
            );
            add(format!(
                "<< /Length {} >>\nstream\n{stream}endstream",
                stream.len()
            ));
        }
        add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into());
        let xref = source.len();
        source.push_str("xref\n0 8\n0000000000 65535 f \n");
        for offset in offsets {
            source.push_str(&format!("{offset:010} 00000 n \n"));
        }
        source.push_str(&format!(
            "trailer\n<< /Size 8 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        ));
        source.into_bytes()
    }
    #[test]
    fn search_and_render_pages() {
        let packet = render(sample(), 0, 500, "gAllEry").unwrap();
        let frame = decode(&packet).unwrap();
        assert!(frame.found, "Page text {}", frame.text);
        assert_eq!((frame.page, frame.pages), (1, 2));
        assert!(frame.text.contains("Gallery"));
        assert_eq!(frame.images.len(), 3);
        assert_eq!(frame.ratios, vec![0.6, 0.6]);
        let image = image::load_from_memory(&frame.images[0].1).unwrap();
        assert_eq!((image.width(), image.height()), (300, 500));
        assert!(image.to_rgba8().pixels().any(|p| p.0[0] < 100));
        assert!(decode(&packet[..packet.len() - 1]).is_none());
    }
    #[test]
    fn invalid_requests_fail_closed() {
        assert!(render(b"not a PDF".to_vec(), 0, 400, "").is_none());
        assert!(render(sample(), 2, 400, "").is_none());
        assert!(render(sample(), 0, 30000, "").is_none());
        assert!(decode(&[]).is_none());
    }
}
