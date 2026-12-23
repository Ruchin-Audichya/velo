mod renderer;
use crate::retained_image::RetainedImage;
use gpui::{Image, Window, prelude::*, *};
use gpui_component::IconName;
use gpui_component::{
    ActiveTheme as _, Disableable as _, Root, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub(super) fn worker() -> bool {
    renderer::worker()
}

pub(super) fn open(path: &Path, cx: &mut App) {
    let source = path.to_owned();
    if cx
        .open_window(WindowOptions::default(), move |window, cx| {
            window.set_window_title(&format!(
                "{} · Velo",
                source.file_name().unwrap_or_default().to_string_lossy()
            ));
            let reader = cx.new(|cx| Reader::new(source, window, cx));
            cx.new(|cx| Root::new(reader, window, cx))
        })
        .is_err()
    {
        log::warn!("Could not create the PDF viewer window");
    }
}

/// The synthetic desktop runner has a test main instead of a worker entry
/// point, so render the built-in document on its background executor.
#[cfg(all(test, target_os = "windows"))]
pub(crate) fn review(mode: &str, window: &mut Window, cx: &mut App) -> Entity<Root> {
    let reader = cx.new(|cx| Reader::new(PathBuf::from(renderer::REVIEW_PATH), window, cx));
    reader.update(cx, |reader, cx| match mode {
        "width" => {
            reader.fit_width = true;
            reader.zoom(0., cx);
        }
        "search" => {
            reader
                .search
                .update(cx, |input, cx| input.set_value("Gallery", window, cx));
            reader.find(cx);
        }
        _ => {}
    });
    cx.new(|cx| Root::new(reader, window, cx))
}

struct Sheet {
    image: RetainedImage,
    text: SharedString,
    quality: usize,
    thumbs: Vec<(usize, RetainedImage)>,
}

// Immutable page proportions keep the scroll anchor stable as pixels arrive.
// The prefix table changes only on resize, zoom or a change of fit mode.
struct Layout {
    key: (Pixels, Pixels, bool, f32),
    tops: Vec<Pixels>,
    widths: Vec<Pixels>,
    gap: Pixels,
}
impl Layout {
    fn new(ratios: &[f32], key: (Pixels, Pixels, bool, f32), gap: Pixels) -> Self {
        let (width, height, fit_width, zoom) = key;
        let mut tops = Vec::with_capacity(ratios.len() + 1);
        let mut widths = Vec::with_capacity(ratios.len());
        let mut y = Pixels::default();
        for &ratio in ratios {
            let w = if fit_width {
                width
            } else {
                width.min(height * ratio)
            } * zoom;
            tops.push(y);
            widths.push(w);
            // Extreme panoramas on a tall display still need a bounded
            // number of simultaneous rasters. Pad their slot, never the image.
            y += (w / ratio + gap).max(height * 0.125);
        }
        tops.push(y);
        Self {
            key,
            tops,
            widths,
            gap,
        }
    }
    fn at(&self, offset: Pixels) -> usize {
        self.tops
            .partition_point(|y| *y <= offset)
            .saturating_sub(1)
            .min(self.widths.len() - 1)
    }
}

struct Reader {
    source: PathBuf,
    focus: FocusHandle,
    search: Entity<InputState>,
    page_input: Entity<InputState>,
    entering_page: bool,
    page: usize,
    pages: usize,
    zoom: f32,
    ratios: Vec<f32>,
    fit_width: bool,
    layout: Option<Layout>,
    jump: bool,
    visible: (usize, usize),
    cache: BTreeMap<usize, Sheet>,
    failed: Vec<usize>,
    requested: Option<usize>,
    searching: bool,
    downloaded: Option<PathBuf>,
    downloading: bool,
    task: Option<Task<()>>,
    status: &'static str,

    show_text: bool,
    last_query: String,
    scroll: ScrollHandle,
    drag: Option<Point<Pixels>>,
}
impl Reader {
    fn new(source: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Find in PDF"));
        cx.subscribe(&search, |reader, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                reader.find(cx)
            }
        })
        .detach();
        let page_input = cx.new(|cx| InputState::new(window, cx).placeholder("Page"));
        cx.subscribe_in(
            &page_input,
            window,
            |reader, field, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::PressEnter { .. }) {
                    return;
                }
                if let Some(page) = parse_page_number(&field.read(cx).value(), reader.pages) {
                    reader.entering_page = false;
                    window.focus(&reader.focus, cx);
                    reader.load(page - 1, String::new(), cx);
                } else {
                    reader.status = "Enter a valid page number";
                    field.update(cx, |input, cx| input.select_all(window, cx));
                    cx.notify();
                }
            },
        )
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            source,
            focus,
            search,
            page_input,
            entering_page: false,
            page: 0,
            pages: 1,
            zoom: 1.,
            ratios: vec![1.],
            fit_width: false,
            layout: None,
            jump: true,
            visible: (0, 0),
            cache: BTreeMap::new(),
            failed: vec![],
            requested: None,
            searching: false,
            downloaded: None,
            downloading: false,
            task: None,
            status: "",

            show_text: false,
            last_query: String::new(),
            scroll: ScrollHandle::new(),
            drag: None,
        };
        this.load(0, String::new(), cx);
        this
    }
    fn go_to(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.entering_page = true;
        self.page_input.update(cx, |field, cx| {
            field.set_value((self.page + 1).to_string(), window, cx);
            field.select_all(window, cx);
        });
        window.focus(&self.page_input.read(cx).focus_handle(cx), cx);
        cx.notify();
    }
    fn find(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_owned();
        if query.is_empty() {
            return;
        }
        let start = if self.last_query == query {
            (self.page + 1) % self.pages
        } else {
            self.page
        };
        self.last_query = query.clone();
        self.load(start, query, cx);
    }
    fn load(&mut self, page: usize, query: String, cx: &mut Context<Self>) {
        if query.is_empty() {
            if self.searching {
                self.task = None;
                self.requested = None;
                self.searching = false;
            }
            self.page = page;
            self.jump = true;
            self.failed.clear();
            self.status = "";
            // Wait for layout to determine all visible pages before
            // dropping any previous raster, including partial neighbors.
        } else {
            self.render_page(page, query, cx);
        }
        cx.notify();
    }
    fn edge(&self) -> usize {
        (self.zoom * if self.fit_width { 1900. } else { 1500. }).clamp(750., 2800.) as usize
    }
    fn fill(&mut self, cx: &mut Context<Self>) {
        if self.searching || self.jump {
            return;
        }
        let page = self.page;
        let (start, end) = self.visible;
        let keep = start.saturating_sub(1)..=end + 1;
        self.cache.retain(|i, _| keep.contains(i));
        self.failed.retain(|i| keep.contains(i));
        if self.requested.is_some_and(|i| {
            !keep.contains(&i)
                || (i != page && !self.cache.contains_key(&page) && !self.failed.contains(&page))
        }) {
            self.task = None;
            self.requested = None;
        }
        if self.task.is_some() {
            return;
        }
        let edge = self.edge();
        // Finish on-screen sheets before warming the next and previous ones.
        for i in std::iter::once(page)
            .chain(start..=end)
            .chain([end + 1, start.saturating_sub(1)])
        {
            if i >= self.pages || self.failed.contains(&i) {
                continue;
            }
            if self
                .cache
                .get(&i)
                .is_none_or(|s| i == page && s.quality < edge)
            {
                self.render_page(i, String::new(), cx);
                break;
            }
        }
    }
    fn render_page(&mut self, page: usize, query: String, cx: &mut Context<Self>) {
        let path = self.source.clone();
        let searching = !query.is_empty();
        self.searching = searching;
        let edge = if searching || page == self.page {
            self.edge()
        } else if self.visible.1 - self.visible.0 >= 3 {
            800
        } else {
            1200
        };
        self.requested = Some(page);
        if searching {
            self.status = "Searching…"
        }
        self.task = Some(cx.spawn(async move |weak, cx| {
            let result = cx
                .background_spawn(renderer::load(path, page, edge, query))
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.task = None;
                this.requested = None;
                this.searching = false;
                match result {
                    Err(error) => {
                        if searching || this.page == page {
                            this.status = error;
                        }
                        if !searching {
                            this.failed.push(page);
                        }
                    }
                    Ok(data) if !data.found => this.status = "No matching text",
                    Ok(data) => {
                        if data.ratios != this.ratios {
                            this.ratios = data.ratios;
                            this.layout = None;
                            this.cache.clear();
                            this.pages = data.pages;
                            this.page = this.page.min(this.pages - 1);
                        }
                        let mut images = data.images.into_iter().map(|(i, bytes)| {
                            (
                                i,
                                RetainedImage::new(Image::from_bytes(ImageFormat::Png, bytes)),
                            )
                        });
                        let (_, image) = images.next().expect("worker packet has a raster");
                        this.cache.insert(
                            data.page,
                            Sheet {
                                image,
                                quality: edge,
                                thumbs: images.collect(),
                                text: data.text.into(),
                            },
                        );
                        if searching {
                            this.page = data.page;
                            this.jump = true;
                            this.show_text = true;
                            this.status = "Matching page · select text to copy";
                        }
                    }
                }
                cx.notify();
            });
        }));
    }
    fn zoom(&mut self, factor: f32, cx: &mut Context<Self>) {
        self.zoom = if factor == 0. {
            1.
        } else {
            (self.zoom * factor).clamp(0.5, 4.)
        };
        self.load(self.page, String::new(), cx);
    }
    fn download(&mut self, cx: &mut Context<Self>) {
        if self.downloading {
            return;
        }
        self.downloading = true;
        self.status = "Saving…";
        let path = self.source.clone();
        cx.spawn(async move |weak, cx| {
            let result = cx
                .background_spawn(async move {
                    let dir = crate::platform::files::downloads().ok()?;
                    if path.parent() == Some(dir.as_path()) && path.is_file() {
                        Some(path)
                    } else {
                        crate::platform::files::copy_unique(&dir, &path).ok()
                    }
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.downloading = false;
                this.status = if let Some(path) = result {
                    this.downloaded = Some(path);
                    "Saved to Downloads"
                } else {
                    "Download failed · try Save a copy"
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn scrolled(&mut self, cx: &mut Context<Self>) {
        if let Some(layout) = &self.layout {
            let offset = (-self.scroll.offset().y).max(Pixels::default());
            let page = layout.at(offset + self.scroll.bounds().size.height * 0.35);
            if self.page != page {
                self.page = page;
                self.status = "";
            }
        }
        cx.notify();
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        let path = self.source.clone();
        let Some(dir) = path.parent() else { return };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let dialog = cx.prompt_for_new_path(dir, Some(&name));
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(dest))) = dialog.await {
                let result = cx
                    .background_spawn(async move {
                        // A new copy must never truncate the source or an existing file.
                        let mut input = std::fs::File::open(&path)?;
                        let mut out = std::fs::OpenOptions::new()
                            .create_new(true)
                            .write(true)
                            .open(dest)?;
                        std::io::copy(&mut input, &mut out)
                    })
                    .await;
                let _ = weak.update(cx, |this, cx| {
                    this.status = if result.is_ok() {
                        "Copy saved"
                    } else {
                        "Could not save. Choose a new file name."
                    };
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bg = cx.theme().background;
        let fg = cx.theme().foreground;
        let soft = cx.theme().secondary;
        let active = cx.theme().primary;
        let gap = rems(0.5);
        let row = || div().flex().items_center().gap(gap).flex_wrap();
        let divider = cx.theme().border;
        let separator = || div().h(rems(1.1)).w(rems(0.0625)).bg(divider);
        let button = |label: &'static str| {
            Button::new(label)
                .ghost()
                .small()
                .tab_stop(true)
                .label(label)
        };
        let viewport = window.viewport_size();
        let rem = window.rem_size();
        let wide = viewport.width > rem * 46.;
        let thumbs = wide;
        let width = (viewport.width
            - rem
                * ((if thumbs { 10. } else { 2. })
                    + if self.show_text && wide { 19. } else { 0. }))
        .max(rem * 5.);
        let height = (viewport.height - rem * if wide { 9. } else { 13. }).max(rem * 6.);
        let key = (width, height, self.fit_width, self.zoom);
        if self
            .layout
            .as_ref()
            .is_none_or(|layout| layout.key != key || layout.gap != rem)
        {
            self.layout = Some(Layout::new(&self.ratios, key, rem));
            self.jump = true;
        }
        let layout = self.layout.as_ref().unwrap();
        if self.jump {
            self.scroll
                .set_offset(point(Pixels::default(), -layout.tops[self.page]));
            self.jump = false;
        }
        let scroll_height = self.scroll.bounds().size.height;
        let span = if scroll_height > Pixels::default() {
            scroll_height
        } else {
            height
        };
        let max_offset = (layout.tops[self.pages] - span).max(Pixels::default());
        let offset = (-self.scroll.offset().y).clamp(Pixels::default(), max_offset);
        let first = layout.at(offset);
        let last = layout.at(offset + span);
        self.visible = (first, last);
        // A scroll event may have updated the offset before the next-frame
        // callback picks the active page. Never enqueue a stale offscreen page.
        self.page = self.page.clamp(first, last);
        self.fill(cx);
        let layout = self.layout.as_ref().unwrap();
        let visible = first..=last;
        let strip_width = layout.widths[first..=last]
            .iter()
            .copied()
            .max()
            .unwrap_or(width)
            .max(width);
        let sheet = self.cache.get(&self.page);
        let text = sheet.map(|s| s.text.clone()).unwrap_or_default();
        let strip = div()
            .relative()
            .w(strip_width)
            .h(layout.tops[self.pages])
            .flex_shrink_0()
            .children(visible.map(|i| {
                let w = layout.widths[i];
                let h = w / self.ratios[i];
                let image = self.cache.get(&i).map(|s| &s.image);
                // Keep the thumbnail underneath the full page until the
                // replacement PNG has reached the GPU.
                let preview = if image.is_some_and(|im| im.decoded(false, cx).is_some()) {
                    None
                } else {
                    self.cache
                        .values()
                        .find_map(|s| s.thumbs.iter().find(|(n, _)| *n == i).map(|(_, im)| im))
                };
                div()
                    .absolute()
                    .top(layout.tops[i])
                    .left((strip_width - w) * 0.5)
                    .w(w)
                    .h(h)
                    .shadow_md()
                    .bg(bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(preview, |el, im| {
                        el.child(
                            img(im.source(false))
                                .absolute()
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .when_some(image, |el, im| {
                        el.child(
                            img(im.source(false))
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .when(image.is_none() && preview.is_none(), |el| {
                        el.child(if self.failed.contains(&i) {
                            format!("Page {} unavailable", i + 1)
                        } else {
                            format!("Loading page {}…", i + 1)
                        })
                    })
            }));
        let main = div()
            .id("pdf-scroll")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.drag = Some(event.position);
                    window.focus(&this.focus, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    this.drag = None;
                    return;
                }
                if let Some(old) = this.drag.replace(event.position) {
                    this.scroll
                        .set_offset(this.scroll.offset() + event.position - old);
                    this.scrolled(cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.drag = None),
            )
            .on_scroll(cx.listener(|_, _, window, cx| {
                let weak = cx.weak_entity();
                window.on_next_frame(move |_, cx| {
                    let _ = weak.update(cx, |reader, cx| reader.scrolled(cx));
                });
            }))
            .child(strip);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(bg)
            .text_color(fg)
            .track_focus(&self.focus)
            .p(gap)
            .gap(gap)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    if this.entering_page
                        || this.search.read(cx).focus_handle(cx).is_focused(window)
                    {
                        this.entering_page = false;
                        window.focus(&this.focus, cx);
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                    window.remove_window();
                    return;
                }
                if e.keystroke.key == "g"
                    && (e.keystroke.modifiers.control || e.keystroke.modifiers.platform)
                {
                    this.go_to(window, cx);
                    cx.stop_propagation();
                    return;
                }
                if this.page_input.read(cx).focus_handle(cx).is_focused(window)
                    || this.search.read(cx).focus_handle(cx).is_focused(window)
                {
                    return;
                }
                match e.keystroke.key.as_str() {
                    "left" | "pageup" if this.page > 0 => {
                        this.load(this.page - 1, String::new(), cx)
                    }
                    "right" | "pagedown" if this.page + 1 < this.pages => {
                        this.load(this.page + 1, String::new(), cx)
                    }
                    "c" if this.show_text
                        && (e.keystroke.modifiers.control || e.keystroke.modifiers.platform) =>
                    {
                        let selected = gpui_base::TextSelection::selected_text(window, cx);
                        if !selected.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(selected));
                            cx.stop_propagation();
                        }
                    }
                    "f11" => window.toggle_fullscreen(),
                    "+" | "=" => this.zoom(1.25, cx),
                    "-" => this.zoom(0.8, cx),
                    "f" if e.keystroke.modifiers.control || e.keystroke.modifiers.platform => {
                        window.focus(&this.search.read(cx).focus_handle(cx), cx)
                    }
                    _ => {}
                }
            }))
            .child(
                row()
                    .child(
                        Button::new("pdf-previous")
                            .icon(IconName::ChevronLeft)
                            .ghost()
                            .small()
                            .tab_stop(true)
                            .tooltip("Previous page")
                            .disabled(self.page == 0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load(this.page.saturating_sub(1), String::new(), cx)
                            })),
                    )
                    .when(self.entering_page, |bar| {
                        bar.child(div().w(rems(5.)).child(Input::new(&self.page_input)))
                            .child(format!("/ {}", self.pages))
                    })
                    .when(!self.entering_page, |bar| {
                        bar.child(
                            Button::new("pdf-go-to")
                                .ghost()
                                .small()
                                .tab_stop(true)
                                .rounded_full()
                                .label(format!("{} / {}", self.page + 1, self.pages))
                                .tooltip("Go to page")
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.go_to(window, cx)),
                                ),
                        )
                    })
                    .child(
                        Button::new("pdf-next")
                            .icon(IconName::ChevronRight)
                            .ghost()
                            .small()
                            .tab_stop(true)
                            .tooltip("Next page")
                            .disabled(self.page + 1 >= self.pages)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load(this.page + 1, String::new(), cx)
                            })),
                    )
                    .child(separator())
                    .child(
                        button("−")
                            .tooltip("Zoom out")
                            .on_click(cx.listener(|this, _, _, cx| this.zoom(0.8, cx))),
                    )
                    .child(
                        button("Fit page")
                            .when(!self.fit_width && self.zoom == 1., |b| b.bg(soft))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fit_width = false;
                                this.zoom(0., cx)
                            })),
                    )
                    .child(
                        button("Fit width")
                            .when(self.fit_width && self.zoom == 1., |b| b.bg(soft))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fit_width = true;
                                this.zoom(0., cx)
                            })),
                    )
                    .child(format!("{:.0}%", self.zoom * 100.))
                    .child(
                        button("+")
                            .tooltip("Zoom in")
                            .on_click(cx.listener(|this, _, _, cx| this.zoom(1.25, cx))),
                    )
                    .child(
                        button("Full screen").on_click(|_, window, _| window.toggle_fullscreen()),
                    )
                    .child(div().flex_1())
                    .child(
                        button("Download")
                            .disabled(
                                self.downloading
                                    || !self
                                        .source
                                        .extension()
                                        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")),
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.download(cx))),
                    )
                    .child(
                        Button::new("pdf-reveal")
                            .icon(IconName::FolderOpen)
                            .ghost()
                            .small()
                            .tab_stop(true)
                            .tooltip("Show in folder")
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.reveal_path(this.downloaded.as_ref().unwrap_or(&this.source))
                            })),
                    )
                    .child(
                        button("Save a copy").on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    )
                    .child(
                        Button::new("pdf-external")
                            .icon(IconName::ExternalLink)
                            .ghost()
                            .small()
                            .tab_stop(true)
                            .tooltip("Open externally")
                            .disabled(
                                !self
                                    .source
                                    .extension()
                                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")),
                            )
                            .on_click(
                                cx.listener(|this, _, _, cx| cx.open_with_system(&this.source)),
                            ),
                    )
                    .child(
                        Button::new("pdf-close")
                            .icon(IconName::Close)
                            .ghost()
                            .small()
                            .tab_stop(true)
                            .tooltip("Close")
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
            .child(
                row()
                    .child(div().w(rems(13.)).child(Input::new(&self.search)))
                    .child(
                        button("Find next page")
                            .on_click(cx.listener(|this, _, _, cx| this.find(cx))),
                    )
                    .child(
                        button(if self.show_text {
                            "Hide text"
                        } else {
                            "Select text"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_text = !this.show_text;
                            cx.notify();
                        })),
                    )
                    .when(self.show_text && !text.is_empty(), |bar| {
                        bar.child(button("Copy page text").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    this.cache
                                        .get(&this.page)
                                        .map(|s| s.text.to_string())
                                        .unwrap_or_default(),
                                ));
                                this.status = "Text copied";
                                cx.notify();
                            },
                        )))
                    })
                    .when(self.failed.contains(&self.page), |el| {
                        el.child(button("Retry").on_click(
                            cx.listener(|this, _, _, cx| this.load(this.page, String::new(), cx)),
                        ))
                    })
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.status),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(gap)
                    .rounded_lg()
                    .bg(soft)
                    .p(gap)
                    .when(thumbs, |el| {
                        el.child(
                            div()
                                .id("pdf-thumbs")
                                .overflow_y_scroll()
                                .w(rems(7.))
                                .flex()
                                .flex_col()
                                .gap(gap)
                                .children(sheet.into_iter().flat_map(|s| s.thumbs.iter()).map(
                                    |(idx, image)| {
                                        let i = *idx;
                                        div()
                                            .id(("pdf-thumb", i))
                                            .flex_shrink_0()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .cursor_pointer()
                                            .p(gap)
                                            .rounded_md()
                                            .bg(bg)
                                            .when(i == self.page, |el| {
                                                el.border_1().border_color(active)
                                            })
                                            .child(
                                                img(image.source(false))
                                                    .w(rems(5.))
                                                    .h(rems(6.))
                                                    .object_fit(ObjectFit::Contain),
                                            )
                                            .child((i + 1).to_string())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.load(i, String::new(), cx)
                                            }))
                                    },
                                )),
                        )
                    })
                    .when(!self.show_text || wide, |el| el.child(main))
                    .when(self.show_text, |el| {
                        el.child(
                            div()
                                .id(("pdf-text", self.page))
                                .overflow_y_scroll()
                                .bg(bg)
                                .rounded_md()
                                .p(rems(1.))
                                .when(wide, |el| el.w(rems(18.)))
                                .when(!wide, |el| el.flex_1())
                                .when(text.is_empty(), |el| {
                                    el.child("No selectable text on this page.")
                                })
                                .when(!text.is_empty(), |el| {
                                    el.child(gpui_base::SelectableText::new(
                                        ("pdf-copy", self.page),
                                        text.clone(),
                                    ))
                                }),
                        )
                    }),
            )
    }
}
fn parse_page_number(input: &str, pages: usize) -> Option<usize> {
    input
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|page| (1..=pages).contains(page))
}

#[cfg(test)]
mod layout_tests {
    use super::{Layout, parse_page_number};
    use gpui::px;
    #[test]
    fn page_jump_accepts_only_pages_in_the_document() {
        assert_eq!(parse_page_number("1", 12), Some(1));
        assert_eq!(parse_page_number(" 12 ", 12), Some(12));
        assert_eq!(parse_page_number("0", 12), None);
        assert_eq!(parse_page_number("13", 12), None);
        assert_eq!(parse_page_number("", 12), None);
        assert_eq!(parse_page_number("two", 12), None);
        assert_eq!(parse_page_number("-1", 12), None);
    }
    #[test]
    fn mixed_page_scroll_and_fit() {
        let ratios = [0.5, 2., 1.];
        let layout = Layout::new(&ratios, (px(600.), px(800.), false, 1.), px(16.));
        assert_eq!(layout.widths, vec![px(400.), px(600.), px(600.)]);
        assert_eq!(layout.tops, vec![px(0.), px(816.), px(1132.), px(1748.)]);
        assert_eq!(layout.at(px(-20.)), 0);
        assert_eq!(layout.at(px(816.)), 1);
        assert_eq!(layout.at(px(9000.)), 2);
        let fit = Layout::new(&ratios, (px(600.), px(800.), true, 1.), px(16.));
        assert_eq!(fit.tops[1], px(1216.));
        assert_eq!(fit.at(px(816.)), 0);
        let short = Layout::new(&[5.; 10000], (px(300.), px(900.), false, 0.5), px(16.));
        assert_eq!(short.at(px(900.)), 8);
        assert_eq!(short.at(px(1800.)), 16);
    }
}
