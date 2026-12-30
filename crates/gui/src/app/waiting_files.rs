//! Files waiting in their chat until Send, and the edits on their pictures.
//!
//! A file belongs to the chat it was added in, like a draft: opening another
//! chat leaves it there, and Send only ever takes what waits in the open
//! one.

use super::uploads::Caption;
use super::*;
use crate::components::photo_edit::{CropArea, CropHandle, CropShape, PhotoEdit, PhotoQuality};
use crate::components::{
    CropDraft, PictureView, PictureViewProps, WaitingFile, WaitingFiles, cut, draw, turned,
};

/// The long edge of a picture drawn at the size of the conversation.
const LARGE: u32 = 1600;
/// The long edge of the small copy of a picture on its own, and of one
/// among several.
const ALONE: u32 = 640;
const AMONG: u32 = 400;

impl WhatsAppApp {
    /// What waits in the open chat. Nothing while a sent message is edited:
    /// the message box is that message's then.
    pub(crate) fn waiting_here(&self) -> Option<&WaitingFiles> {
        if self.edit_draft.is_some() {
            return None;
        }
        self.waiting_files.get(self.selected_chat.as_deref()?)
    }

    /// The open picture, while its chat is the one shown.
    pub(crate) fn picture_view(&self) -> Option<&PictureView> {
        self.picture_view
            .as_ref()
            .filter(|_| self.destination.has_conversations())
            .filter(|view| self.selected_chat.as_deref() == Some(view.jid.as_str()))
    }

    /// What the picture page draws, while one is open.
    pub(crate) fn picture_view_props(&self) -> Option<PictureViewProps<'_>> {
        let view = self.picture_view()?;
        Some(PictureViewProps {
            view,
            waiting: self.waiting_files.get(&view.jid)?,
            name: self.chat_named(&view.jid)?.name.clone().into(),
            can_send: self.can_send(),
            caption: self.input_area().filter(|_| !self.is_offline()),
            crop_focus: &self.crop_focus,
        })
    }

    /// Add files to the ones waiting in `jid`. Refusals are said out loud
    /// whatever happens to the rest.
    pub(crate) fn add_waiting_files(
        &mut self,
        jid: String,
        reply: Option<ReplyDraft>,
        chosen: crate::platform::picker::Chosen,
        cx: &mut Context<Self>,
    ) -> bool {
        for refusal in chosen.refused {
            self.notify_user(refusal, notices::Tone::Problem, cx);
        }
        // A chat that went away while its files were read has no message box
        // to keep them at.
        if chosen.files.is_empty() || self.find_chat(&jid).is_none() {
            return false;
        }
        let (mut count, mut bytes) = self
            .waiting_files
            .values()
            .flat_map(|waiting| &waiting.files)
            .fold((0, 0), |(count, bytes), file| {
                (count + 1, bytes + file.file.bytes.len() as u64)
            });
        let mut added = Vec::new();
        let mut full = false;
        for file in chosen.files {
            let size = file.bytes.len() as u64;
            if count >= uploads::MAX_ROWS || bytes + size > uploads::MAX_BYTES {
                full = true;
                continue;
            }
            count += 1;
            bytes += size;
            self.last_waiting_file += 1;
            added.push(WaitingFile::new(self.last_waiting_file, file));
        }
        if full {
            self.notify_user(crate::tr!(UploadFull), notices::Tone::Problem, cx);
        }
        if added.is_empty() {
            return false;
        }
        let here = self.selected_chat.as_deref() == Some(jid.as_str());
        let quality = self.photo_quality;
        let waiting = self
            .waiting_files
            .entry(jid)
            .or_insert_with(|| WaitingFiles {
                quality,
                ..Default::default()
            });
        if !here && waiting.reply.is_none() {
            waiting.reply = reply;
        }
        waiting.files.extend(added);
        waiting.scroll.scroll_to_item(waiting.files.len() - 1);
        if here {
            // Typing goes on as the caption.
            self.keyboard_intent = ChatOpen::ToCompose;
        }
        self.waiting_files_changed(cx);
        self.draw_waiting_files(cx);
        true
    }

    /// Bring what depends on the waiting files up to date.
    fn waiting_files_changed(&mut self, cx: &mut Context<Self>) {
        self.waiting_files
            .retain(|_, waiting| !waiting.files.is_empty());
        if self.picture_view.as_ref().is_some_and(|view| {
            self.selected_chat.as_deref() != Some(view.jid.as_str())
                || self
                    .waiting_files
                    .get(&view.jid)
                    .is_none_or(|waiting| waiting.files.iter().all(|file| file.id != view.file))
        }) {
            self.picture_view = None;
        }
        self.tell_message_box(cx);
        self.invalidate_chat_cache();
        cx.notify();
    }

    /// Tell the message box what its text is for: a caption while files
    /// wait here, and the picture page's own field while one is open.
    pub(crate) fn tell_message_box(&self, cx: &mut Context<Self>) {
        let waiting = self.waiting_here().is_some();
        let page = self
            .picture_view()
            .is_some_and(|view| view.crop.is_none() && waiting);
        if let Some(input) = &self.input_area {
            input.update(cx, |view, cx| view.set_files_waiting(waiting, page, cx));
        }
    }

    /// Leave the files of the open chat waiting there, with what they
    /// answer. The reply part itself is one for all chats.
    pub(super) fn stash_waiting_reply(&mut self) {
        if let Some(jid) = &self.selected_chat
            && let Some(waiting) = self.waiting_files.get_mut(jid)
        {
            waiting.reply = self.reply_to.clone();
        }
    }

    /// Bring back what waited in the chat that was just opened.
    pub(super) fn restore_waiting_files(&mut self, cx: &mut Context<Self>) {
        if let Some(jid) = &self.selected_chat
            && let Some(waiting) = self.waiting_files.get_mut(jid)
            && let Some(reply) = waiting.reply.take()
            && self.reply_to.is_none()
        {
            // A message no longer loaded is still shown by its own words.
            let target = self
                .find_chat(jid)
                .and_then(|chat| {
                    let message = chat.messages.iter().find(|m| m.id == reply.message_id)?;
                    Some(self.reply_target(chat, message, cx))
                })
                .unwrap_or_else(|| crate::components::input_area_view::ReplyTarget {
                    line: reply.preview.clone().into(),
                    ..Default::default()
                });
            self.reply_to = Some(reply.clone());
            if let Some(input) = &self.input_area {
                input.update(cx, |view, cx| view.set_reply(Some((reply, target)), cx));
            }
        }
        self.waiting_files_changed(cx);
    }

    /// Take back what waited in an account that is shown again.
    pub(super) fn return_waiting_files(
        &mut self,
        mut waiting: HashMap<String, WaitingFiles>,
        cx: &mut Context<Self>,
    ) {
        // A copy that was being drawn when the account was left found nobody.
        for file in waiting
            .values_mut()
            .flat_map(|waiting| &mut waiting.files)
            .filter(|file| file.image.is_none())
        {
            file.stale = file.drawable;
        }
        self.waiting_files = waiting;
        self.draw_waiting_files(cx);
    }

    /// Forget what waits in chats that are gone.
    pub(super) fn forget_waiting_files(&mut self, jid: &str) {
        self.waiting_files.remove(jid);
        if self
            .picture_view
            .as_ref()
            .is_some_and(|view| view.jid == jid)
        {
            self.picture_view = None;
        }
    }

    /// The line the chat list shows for a chat with something unsent.
    pub(super) fn unsent_label(&self, jid: &str) -> Option<&str> {
        self.drafts
            .get(jid)
            .map(|draft| draft.text().as_str())
            .filter(|text| !text.trim().is_empty())
            .or_else(|| Some(self.waiting_files.get(jid)?.files.first()?.label()))
    }

    /// A waiting file of the open chat.
    fn waiting_file(&mut self, id: u64) -> Option<&mut WaitingFile> {
        self.waiting_files
            .get_mut(self.selected_chat.as_deref()?)?
            .files
            .iter_mut()
            .find(|file| file.id == id)
    }

    pub(crate) fn remove_waiting_file(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(jid) = self.selected_chat.as_deref() else {
            return;
        };
        let Some(waiting) = self.waiting_files.get_mut(jid) else {
            return;
        };
        waiting.files.retain(|file| file.id != id);
        // The last one left is shown larger.
        if let [only] = waiting.files.as_mut_slice() {
            only.stale = only.drawable;
        }
        self.waiting_files_changed(cx);
        self.draw_waiting_files(cx);
    }

    /// Switch every photo waiting here between standard and full quality.
    pub(crate) fn toggle_waiting_quality(&mut self, cx: &mut Context<Self>) {
        if let Some(jid) = self.selected_chat.as_deref()
            && let Some(waiting) = self.waiting_files.get_mut(jid)
        {
            waiting.quality = match waiting.quality {
                PhotoQuality::Standard => PhotoQuality::Hd,
                PhotoQuality::Hd => PhotoQuality::Standard,
            };
            cx.notify();
        }
    }

    /// A quarter turn clockwise. What is already drawn is turned at once.
    pub(crate) fn rotate_waiting_photo(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(file) = self.waiting_file(id).filter(|file| file.editable()) else {
            return;
        };
        file.edit = file.edit.rotated();
        file.image = file.image.as_ref().map(|image| turned(image, 1));
        if let Some(view) = self
            .picture_view
            .as_mut()
            .filter(|view| view.file == id && view.crop.is_none())
        {
            view.picture = view.picture.as_ref().map(|picture| turned(picture, 1));
        }
        cx.notify();
    }

    /// Send what waits in the open chat. Answers whether it was handed over;
    /// if not, it all stays where it is.
    pub(crate) fn send_waiting_files(&mut self, caption: Caption, cx: &mut Context<Self>) -> bool {
        if self.edit_draft.is_some() {
            return false;
        }
        let Some(jid) = self
            .selected_chat
            .clone()
            .filter(|jid| self.waiting_files.contains_key(jid))
        else {
            return false;
        };
        if !self.can_send() {
            self.notify_user(
                crate::tr!(FilesCannotBeSentRightNowNotConnected),
                notices::Tone::Problem,
                cx,
            );
            return false;
        }
        if !self.uploads.room(&self.waiting_files[&jid].files) {
            self.notify_user(crate::tr!(UploadFull), notices::Tone::Problem, cx);
            return false;
        }
        let Some(waiting) = self.waiting_files.remove(&jid) else {
            return false;
        };
        self.photo_quality = waiting.quality;
        let reply = self.reply_to.clone();
        self.waiting_files_changed(cx);
        self.queue_files(jid, reply, waiting, caption, cx);
        true
    }

    /// Give the caret back to the message box after a click on a tool, so
    /// Enter sends rather than presses the tool again.
    pub(crate) fn focus_after_file_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picture_view().is_some_and(|view| view.crop.is_some()) {
            window.focus(&self.crop_focus, cx);
        } else if self.keyboard_surfaces.composer {
            self.focus_composer(window, cx);
        }
    }

    /// Draw the small copies that are missing, one at a time.
    fn draw_waiting_files(&mut self, cx: &mut Context<Self>) {
        if self.drawing_waiting_file {
            return;
        }
        let next = self.waiting_files.values_mut().find_map(|waiting| {
            let edge = if waiting.files.len() == 1 {
                ALONE
            } else {
                AMONG
            };
            let file = waiting.files.iter_mut().find(|file| file.stale)?;
            file.stale = false;
            Some((file.id, file.file.clone(), file.edit, edge))
        });
        let Some((id, source, edit, edge)) = next else {
            return;
        };
        self.drawing_waiting_file = true;
        let task = cx
            .background_executor()
            .spawn(async move { draw(&source, edit, edge) });
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let drawn = task.await;
            let _ = entity.update(cx, |app, cx| {
                app.drawing_waiting_file = false;
                // Found by its own number: it may be in a chat that is not
                // open, or gone.
                let file = app
                    .waiting_files
                    .values_mut()
                    .flat_map(|waiting| &mut waiting.files)
                    .find(|file| file.id == id);
                if let Some(file) = file {
                    match drawn {
                        Ok(drawn) => {
                            file.size = file.size.or(drawn.size);
                            file.length = drawn.length;
                            if let Some(turns) = turns_since(edit, file.edit)
                                && let Some(image) = drawn.image
                            {
                                file.image = Some(turned(&image, turns));
                            }
                        }
                        Err(error) => {
                            warn!("a waiting file cannot be shown: {error}");
                            file.drawable = false;
                        }
                    }
                    cx.notify();
                }
                app.draw_waiting_files(cx);
            });
        })
        .detach();
    }

    /// Show a waiting picture at the size of the conversation.
    pub(crate) fn open_picture(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(jid) = self.selected_chat.clone() else {
            return;
        };
        if self.waiting_file(id).is_none_or(|file| !file.drawable) {
            return;
        }
        self.picture_view = Some(PictureView {
            jid,
            file: id,
            picture: None,
            crop: None,
            crop_only: false,
        });
        self.keyboard_intent = ChatOpen::ToCompose;
        self.tell_message_box(cx);
        self.draw_open_picture(cx);
        cx.notify();
    }

    /// Back to the conversation, or from a crop to where it began. What
    /// waits stays waiting, and an unfinished crop changes nothing.
    pub(crate) fn close_picture(&mut self, cx: &mut Context<Self>) -> bool {
        if self.picture_view().is_none() {
            return false;
        }
        let Some(mut view) = self.picture_view.take() else {
            return false;
        };
        if view.crop.take().is_some() && !view.crop_only {
            let redraw = view.picture.is_none();
            self.picture_view = Some(view);
            if redraw {
                self.draw_open_picture(cx);
            }
        }
        self.keyboard_intent = ChatOpen::ToCompose;
        self.tell_message_box(cx);
        cx.notify();
        true
    }

    /// Whether the open picture covers the conversation.
    pub(crate) fn picture_showing(&self) -> bool {
        self.picture_view().is_some()
    }

    pub(crate) fn open_crop(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(jid) = self.selected_chat.clone() else {
            return;
        };
        let Some(file) = self.waiting_file(id).filter(|file| file.editable()) else {
            return;
        };
        let edit = file.edit;
        let small = file.image.clone();
        let view = self.picture_view.take().filter(|view| view.file == id);
        let view = self
            .picture_view
            .insert(view.unwrap_or_else(|| PictureView {
                jid,
                file: id,
                picture: None,
                crop: None,
                crop_only: true,
            }));
        // Without a crop so far, what is drawn is the whole picture.
        let whole = view
            .picture
            .clone()
            .or(small)
            .filter(|_| edit.area.is_none());
        view.crop = Some(CropDraft::new(edit, whole));
        self.tell_message_box(cx);
        self.draw_open_picture(cx);
        cx.notify();
    }

    /// Draw the open picture large, or the whole of it while it is cropped.
    fn draw_open_picture(&mut self, cx: &mut Context<Self>) {
        let Some((id, crop)) = self
            .picture_view()
            .map(|view| (view.file, view.crop.as_ref().map(|crop| crop.edit)))
        else {
            return;
        };
        let Some(file) = self.waiting_file(id) else {
            return;
        };
        let source = file.file.clone();
        let edit = match crop {
            Some(edit) => PhotoEdit { area: None, ..edit },
            None => file.edit,
        };
        let task = cx
            .background_executor()
            .spawn(async move { draw(&source, edit, LARGE) });
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let Ok(drawn) = task.await else {
                return;
            };
            let Some(picture) = drawn.image else {
                return;
            };
            let _ = entity.update(cx, |app, cx| {
                let now = app.waiting_file(id).map(|file| file.edit);
                let Some(view) = app.picture_view.as_mut().filter(|view| view.file == id) else {
                    return;
                };
                match &mut view.crop {
                    Some(draft) => {
                        let whole = PhotoEdit {
                            area: None,
                            ..draft.edit
                        };
                        if crop.is_some()
                            && let Some(turns) = turns_since(edit, whole)
                        {
                            draft.picture = Some(turned(&picture, turns));
                        }
                    }
                    None => {
                        if let Some(turns) = now.and_then(|now| turns_since(edit, now)) {
                            view.picture = Some(turned(&picture, turns));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn crop_draft(&mut self) -> Option<&mut CropDraft> {
        self.picture_view.as_mut()?.crop.as_mut()
    }

    pub(crate) fn shape_crop(&mut self, shape: CropShape, cx: &mut Context<Self>) {
        if let Some(crop) = self.crop_draft() {
            crop.choose(shape);
            cx.notify();
        }
    }

    pub(crate) fn rotate_crop(&mut self, cx: &mut Context<Self>) {
        if let Some(crop) = self.crop_draft() {
            crop.turn();
            cx.notify();
        }
    }

    pub(crate) fn grab_crop(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        reach: gpui::Pixels,
        cx: &mut Context<Self>,
    ) {
        if self.crop_draft().is_some_and(|crop| crop.grab(at, reach)) {
            cx.notify();
        }
    }

    pub(crate) fn drag_crop(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        smallest: gpui::Pixels,
        cx: &mut Context<Self>,
    ) {
        if let Some(crop) = self.crop_draft() {
            crop.drag(at, smallest);
            cx.notify();
        }
    }

    pub(crate) fn release_crop(&mut self, cx: &mut Context<Self>) {
        if self
            .crop_draft()
            .is_some_and(|crop| crop.grab.take().is_some())
        {
            cx.notify();
        }
    }

    /// Move the frame with the arrow keys, or its far corner with Shift.
    pub(crate) fn nudge_crop(
        &mut self,
        by: gpui::Point<gpui::Pixels>,
        resize: bool,
        smallest: gpui::Pixels,
        cx: &mut Context<Self>,
    ) {
        if let Some(crop) = self.crop_draft() {
            let handle = resize.then(|| CropHandle {
                x: i8::from(by.x != gpui::Pixels::ZERO),
                y: i8::from(by.y != gpui::Pixels::ZERO),
            });
            crop.nudge(handle, by, smallest);
            cx.notify();
        }
    }

    /// Done: keep the frame, and go back to where the crop began.
    pub(crate) fn finish_crop(&mut self, cx: &mut Context<Self>) {
        // Not drawn yet, so nothing can have been chosen.
        if self.crop_draft().is_none_or(|crop| crop.picture.is_none()) {
            self.close_picture(cx);
            return;
        }
        let Some(view) = self.picture_view.as_mut() else {
            return;
        };
        let Some(crop) = view.crop.take() else {
            return;
        };
        let id = view.file;
        let area = crop.area();
        let edit = PhotoEdit {
            area: (!area.is_full()).then_some(area),
            ..crop.edit
        };
        // Shown at once from what is on screen, then drawn sharp.
        let shown = crop
            .picture
            .map(|whole| edit.area.map_or(whole.clone(), |area| cut(&whole, area)));
        view.picture = shown.clone();
        if view.crop_only {
            self.picture_view = None;
        }
        if let Some(file) = self.waiting_file(id) {
            file.edit = edit;
            file.image = shown.or(file.image.take());
            file.stale = true;
        }
        self.keyboard_intent = ChatOpen::ToCompose;
        self.tell_message_box(cx);
        self.draw_open_picture(cx);
        self.draw_waiting_files(cx);
        cx.notify();
    }
}

/// How many quarter turns lead from one edit to another, if only turns were
/// made since: a picture drawn for the first then only has to be turned.
fn turns_since(drawn: PhotoEdit, now: PhotoEdit) -> Option<u8> {
    let close = |a: Option<CropArea>, b: Option<CropArea>| match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
            .into_iter()
            .all(|(a, b)| (a - b).abs() < 0.001),
        _ => false,
    };
    let mut edit = drawn;
    for turns in 0..4 {
        if edit.turns % 4 == now.turns % 4 && close(edit.area, now.area) {
            return Some(turns);
        }
        edit = edit.rotated();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::body::tests::connected_app_fixture;
    use crate::platform::picker::{Chosen, Picked};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    const PEER: &str = "peer@example.invalid";
    const OTHER: &str = "other@example.invalid";

    /// Wider than it is tall, red on the left and blue on the right.
    fn photo() -> Vec<u8> {
        let picture = image::RgbImage::from_fn(80, 40, |x, _| {
            image::Rgb(if x < 40 { [255, 0, 0] } else { [0, 0, 255] })
        });
        let mut bytes = std::io::Cursor::new(Vec::new());
        picture
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    fn picked(name: &str) -> Picked {
        let mime = match name.rsplit_once('.').unwrap().1 {
            "png" => "image/png",
            "mp4" => "video/mp4",
            _ => "text/plain",
        };
        let bytes = if mime == "image/png" {
            photo()
        } else {
            b"not really that".to_vec()
        };
        Picked::automatic(name.into(), mime.into(), bytes)
    }

    fn chosen(names: &[&str]) -> Chosen {
        Chosen {
            files: names.iter().map(|name| picked(name)).collect(),
            refused: Vec::new(),
        }
    }

    fn settle(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// Two chats, the first open with these files waiting.
    fn waiting(
        cx: &mut TestAppContext,
        names: &[&str],
    ) -> (VisualTestContext, Entity<WhatsAppApp>) {
        let (mut cx, app) = connected_app_fixture(cx);
        app.update(&mut cx, |app, cx| {
            app.chats.push(Arc::new(Chat::new(OTHER.into())));
            app.invalidate_chat_cache();
            app.add_waiting_files(PEER.into(), None, chosen(names), cx);
        });
        settle(&mut cx);
        (cx, app)
    }

    fn open(cx: &mut VisualTestContext, app: &Entity<WhatsAppApp>, jid: &str) {
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.select_chat(jid.into(), ChatOpen::ToCompose, window, cx);
            });
        });
        settle(cx);
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let at = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"))
            .center();
        cx.simulate_click(at, Modifiers::default());
        settle(cx);
    }

    fn names(app: &WhatsAppApp, jid: &str) -> Vec<String> {
        app.waiting_files.get(jid).map_or_else(Vec::new, |waiting| {
            waiting
                .files
                .iter()
                .map(|file| file.file.file_name.clone())
                .collect()
        })
    }

    fn sent(app: &WhatsAppApp) -> Vec<(String, String, Option<String>)> {
        app.attachment_attempts
            .iter()
            .zip(&app.attachment_edits)
            .map(|((file, caption), (jid, _))| {
                (jid.clone(), file.file_name.clone(), caption.clone())
            })
            .collect()
    }

    #[gpui::test]
    fn a_paste_waits_above_the_message_box_and_enter_sends_it_with_the_text(
        cx: &mut TestAppContext,
    ) {
        let (mut cx, app) = connected_app_fixture(cx);
        let paste = if cfg!(target_os = "macos") {
            "cmd-v"
        } else {
            "ctrl-v"
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image {
            format: gpui::ImageFormat::Png,
            bytes: photo(),
            id: 0,
        }));
        cx.simulate_keystrokes(paste);
        settle(&mut cx);
        cx.read(|cx| {
            let app = app.read(cx);
            assert_eq!(names(app, PEER), ["pasted.png"]);
            assert!(sent(app).is_empty(), "nothing goes before Send");
            assert_eq!(app.keyboard_owner, Some(KeyboardOwner::Composer));
            assert_eq!(
                app.visible_chat.as_deref(),
                Some(PEER),
                "the conversation stays in view"
            );
        });
        assert!(cx.debug_bounds("waiting-files").is_some());

        // A second paste is added to it.
        cx.simulate_keystrokes(paste);
        settle(&mut cx);
        cx.read(|cx| assert_eq!(names(app.read(cx), PEER).len(), 2));

        cx.simulate_keystrokes("l o o k backspace backspace backspace backspace backspace");
        cx.read(|cx| {
            assert_eq!(
                names(app.read(cx), PEER).len(),
                2,
                "Backspace in an empty box leaves the pictures"
            );
        });
        cx.simulate_keystrokes("h i enter");
        settle(&mut cx);
        cx.simulate_keystrokes("enter");
        settle(&mut cx);
        cx.read(|cx| {
            let app = app.read(cx);
            assert_eq!(
                sent(app),
                [
                    (PEER.into(), "pasted.png".into(), Some("hi".into())),
                    (PEER.into(), "pasted.png".into(), None),
                ],
                "sent once, the text on the first"
            );
            assert!(app.waiting_files.is_empty());
        });
        assert!(cx.debug_bounds("waiting-files").is_none());
        assert_eq!(typed(&mut cx, &app), "");
    }

    #[gpui::test]
    fn a_picture_of_any_shape_stays_in_its_tile(cx: &mut TestAppContext) {
        let shapes = [(20, 400), (400, 20), (80, 40)].map(|(width, height)| {
            let picture = image::RgbImage::from_pixel(width, height, image::Rgb([90, 120, 160]));
            let mut bytes = std::io::Cursor::new(Vec::new());
            picture
                .write_to(&mut bytes, image::ImageFormat::Png)
                .unwrap();
            Picked::automatic("photo.png".into(), "image/png".into(), bytes.into_inner())
        });
        let (mut cx, app) = connected_app_fixture(cx);
        let put = |cx: &mut VisualTestContext, files: Vec<Picked>| {
            app.update(cx, |app, cx| {
                app.waiting_files.clear();
                let refused = Vec::new();
                app.add_waiting_files(PEER.into(), None, Chosen { files, refused }, cx);
            });
            settle(cx);
            let ids = cx.read(|cx| {
                let files = &app.read(cx).waiting_files[PEER].files;
                assert!(files.iter().all(|file| file.image.is_some()), "drawn");
                files.iter().map(|file| file.id).collect::<Vec<_>>()
            });
            for id in ids {
                let mut of = |what: &str| cx.debug_bounds(format!("{what}-{id}").leak()).unwrap();
                assert_eq!(of("waiting-picture"), of("waiting-file"));
            }
        };
        for shape in shapes.clone() {
            put(&mut cx, vec![shape]);
        }
        put(&mut cx, shapes.to_vec());
    }

    fn typed(cx: &mut VisualTestContext, app: &Entity<WhatsAppApp>) -> String {
        cx.update(|window, cx| {
            let input = app.read(cx).input_area().unwrap();
            input.update(cx, |input, cx| {
                let text = input.swap_text("", window, cx);
                input.swap_text(&text, window, cx);
                text
            })
        })
    }

    #[gpui::test]
    fn a_tag_in_the_line_under_files_tags_the_person(cx: &mut TestAppContext) {
        const WALK: &str = "walk@g.us";
        let (mut cx, app) = waiting(cx, &["clip.mp4", "b.png"]);
        app.update(&mut cx, |app, cx| {
            let mut group = Chat::new(WALK.into());
            group.is_group = true;
            app.chats.push(Arc::new(group));
            app.invalidate_chat_cache();
            app.group_rosters.insert(
                WALK.into(),
                velo_core::GroupRoster {
                    jid: WALK.into(),
                    members: vec![velo_core::GroupMember {
                        jid: "559900000002@s.whatsapp.net".into(),
                        name: Some("Ana Maria".into()),
                        phone: None,
                        is_admin: false,
                        is_self: false,
                    }],
                    posting_known: true,
                    posting_blocked: None,
                    details: None,
                },
            );
            app.add_waiting_files(WALK.into(), None, chosen(&["clip.mp4", "b.png"]), cx);
        });
        open(&mut cx, &app, WALK);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.sync_composer_mentions(cx);
                let input = app.input_area().unwrap();
                input.update(cx, |input, cx| input.swap_text("@Ana Ma", window, cx));
            })
        });
        settle(&mut cx);
        // The first picks the name, the second sends.
        cx.simulate_keystrokes("enter l o o k enter");
        settle(&mut cx);
        cx.read(|cx| {
            let app = app.read(cx);
            assert_eq!(
                sent(app),
                [
                    (
                        WALK.into(),
                        "clip.mp4".into(),
                        Some("@559900000002 look".into())
                    ),
                    (WALK.into(), "b.png".into(), None),
                ]
            );
            let tagged = app.uploads.tagged();
            assert_eq!(tagged[0].members, ["559900000002@s.whatsapp.net"]);
            assert!(tagged[1].is_empty());
            let chat = app.find_chat(WALK).unwrap();
            let bubble = chat
                .messages
                .iter()
                .find(|message| !message.content.is_empty())
                .unwrap();
            assert_eq!(bubble.content, "@Ana Maria look", "read with the name");
            let tags = bubble.mentions.as_ref().unwrap();
            assert_eq!((tags.len(), tags[0].clone()), (1, 0..10));
        });
    }

    #[gpui::test]
    fn files_and_their_caption_stay_with_their_chat(cx: &mut TestAppContext) {
        let (mut cx, app) = waiting(cx, &["a.png", "b.txt"]);
        cx.simulate_keystrokes("m i n e");
        open(&mut cx, &app, OTHER);
        assert!(cx.debug_bounds("waiting-files").is_none());
        assert_eq!(typed(&mut cx, &app), "");
        // Enter here has nothing to send, with or without text.
        cx.simulate_keystrokes("enter t e x t enter");
        settle(&mut cx);
        cx.read(|cx| {
            let app = app.read(cx);
            assert!(sent(app).is_empty(), "never sent to another chat");
            assert_eq!(names(app, PEER), ["a.png", "b.txt"]);
            assert_eq!(app.unsent_label(PEER), Some("mine"));
        });
        open(&mut cx, &app, PEER);
        assert!(cx.debug_bounds("waiting-files").is_some());
        assert_eq!(typed(&mut cx, &app), "mine");
        click(&mut cx, "composer-send");
        cx.read(|cx| {
            let sent = sent(app.read(cx));
            assert_eq!(sent.len(), 2);
            assert!(sent.iter().all(|(jid, ..)| jid == PEER));
            assert_eq!(sent[0].2.as_deref(), Some("mine"));
        });
    }

    #[gpui::test]
    fn a_read_that_ends_after_switching_lands_in_the_chat_it_began_in(cx: &mut TestAppContext) {
        let (mut cx, app) = waiting(cx, &[]);
        let (jid, reply, epoch) = app.update(&mut cx, |app, cx| {
            let read = app.prepare_incoming_files(cx).expect("visible chat");
            assert!(app.incoming_files_busy(), "one read at a time");
            assert!(app.prepare_incoming_files(cx).is_none());
            read
        });
        open(&mut cx, &app, OTHER);
        app.update(&mut cx, |app, cx| {
            app.finish_attaching(jid, reply, epoch, Ok(chosen(&["a.png"])), cx);
            assert_eq!(names(app, PEER), ["a.png"]);
            assert!(names(app, OTHER).is_empty());
            assert!(!app.send_waiting_files(Caption::default(), cx));
            assert!(sent(app).is_empty());
            assert_eq!(app.unsent_label(PEER), Some(crate::tr!(Photo)));
        });
    }

    #[gpui::test]
    fn another_account_never_gets_the_files(cx: &mut TestAppContext) {
        let (mut cx, app) = waiting(cx, &["a.png"]);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                let id = app.waiting_files[PEER].files[0].id;
                app.open_picture(id, cx);
                app.visible_chat = Some(PEER.into());
                let (jid, reply, epoch) = app.prepare_incoming_files(cx).expect("visible chat");
                app.clear_account_view(window, cx);
                assert!(app.waiting_files.is_empty());
                assert!(app.picture_view.is_none());
                // The same people can be in the next account.
                app.chats.push(Arc::new(Chat::new(PEER.into())));
                app.finish_attaching(jid, reply, epoch, Ok(chosen(&["late.png"])), cx);
                assert!(app.waiting_files.is_empty());
            });
        });
    }

    #[gpui::test]
    fn a_hidden_or_departed_chat_takes_no_files(cx: &mut TestAppContext) {
        let (mut cx, app) = waiting(cx, &[]);
        app.update(&mut cx, |app, cx| {
            app.visible_chat = None;
            assert!(app.prepare_incoming_files(cx).is_none());
            assert!(!app.add_waiting_files(
                "gone@example.invalid".into(),
                None,
                chosen(&["a.png"]),
                cx
            ));
            assert!(app.waiting_files.is_empty());
        });
    }

    #[gpui::test]
    fn each_picture_keeps_its_own_edits(cx: &mut TestAppContext) {
        let (mut cx, app) = waiting(cx, &["a.png", "b.png", "c.png"]);
        app.update(&mut cx, |app, cx| {
            let ids = app.waiting_files[PEER]
                .files
                .iter()
                .map(|file| file.id)
                .collect::<Vec<_>>();
            let size = |app: &WhatsAppApp, index: usize| {
                let image = app.waiting_files[PEER].files[index].image.clone().unwrap();
                (
                    u32::from(image.size(0).width),
                    u32::from(image.size(0).height),
                )
            };
            assert_eq!(size(app, 1), (80, 40));
            app.rotate_waiting_photo(ids[1], cx);
            assert_eq!(size(app, 1), (40, 80), "turned in place, at once");
            assert_eq!(size(app, 0), (80, 40));

            app.open_crop(ids[2], cx);
            app.shape_crop(CropShape::Square, cx);
            app.finish_crop(cx);
            assert!(app.picture_view.is_none(), "back beside the message box");
            assert_eq!(size(app, 2), (40, 40));
            app.rotate_waiting_photo(ids[2], cx);
            app.remove_waiting_file(ids[0], cx);
            assert!(app.send_waiting_files(Caption::default(), cx));
            let edits = app
                .attachment_edits
                .iter()
                .map(|(_, edit)| *edit)
                .collect::<Vec<_>>();
            assert_eq!(names(app, PEER), Vec::<String>::new());
            assert_eq!((edits[0].turns, edits[0].area), (1, None));
            assert_eq!(edits[1].turns, 1);
            assert_eq!(edits[1].size((80, 40)), (40, 40));
        });
    }

    #[gpui::test]
    fn a_crop_applies_on_done_and_escape_leaves_the_picture_as_it_was(cx: &mut TestAppContext) {
        let (mut cx, app) = waiting(cx, &["a.png"]);
        let edit = |cx: &mut VisualTestContext| {
            cx.read(|cx| app.read(cx).waiting_files[PEER].files[0].edit)
        };
        click(&mut cx, "waiting-crop");
        assert!(cx.debug_bounds("crop-area").is_some());
        assert!(
            cx.debug_bounds("composer-send").is_none(),
            "the crop takes the place of the conversation"
        );
        cx.read(|cx| {
            assert_eq!(app.read(cx).keyboard_owner, Some(KeyboardOwner::Crop));
        });
        click(&mut cx, "crop-Square");
        click(&mut cx, "crop-rotate");
        cx.simulate_keystrokes("escape");
        settle(&mut cx);
        assert!(edit(&mut cx).is_identity());
        assert!(cx.debug_bounds("waiting-files").is_some());

        click(&mut cx, "waiting-crop");
        click(&mut cx, "crop-Square");
        cx.simulate_keystrokes("left left left left left left left left enter");
        settle(&mut cx);
        let area = edit(&mut cx).area.expect("cropped");
        assert!(area.x < 0.25 && (area.w - 0.5).abs() < 0.01, "{area:?}");
        cx.read(|cx| {
            let app = app.read(cx);
            assert!(app.picture_view.is_none());
            assert_eq!(app.keyboard_owner, Some(KeyboardOwner::Composer));
        });
    }

    #[gpui::test]
    fn the_crop_frame_follows_the_mouse_past_the_picture(cx: &mut TestAppContext) {
        let (mut cx, app) = waiting(cx, &["a.png"]);
        click(&mut cx, "waiting-crop");
        let frame = app.update(&mut cx, |app, _| app.crop_draft().unwrap().frame.get());
        assert!(frame.size.width > gpui::px(100.));
        let left = gpui::MouseButton::Left;
        let none = Modifiers::default();
        cx.simulate_mouse_down(
            frame.bottom_right() - gpui::point(gpui::px(3.), gpui::px(3.)),
            left,
            none,
        );
        settle(&mut cx);
        cx.simulate_mouse_move(frame.center(), left, none);
        settle(&mut cx);
        let area = app.update(&mut cx, |app, _| app.crop_draft().unwrap().area());
        assert!(
            (area.w - 0.5).abs() < 0.03 && (area.h - 0.5).abs() < 0.03,
            "{area:?}"
        );
        cx.simulate_mouse_move(gpui::point(gpui::px(2.), gpui::px(2.)), left, none);
        settle(&mut cx);
        cx.simulate_mouse_up(gpui::point(gpui::px(2.), gpui::px(2.)), left, none);
        settle(&mut cx);
        app.update(&mut cx, |app, _| {
            let crop = app.crop_draft().unwrap();
            assert!(crop.grab.is_none(), "let go outside the picture");
            assert!(crop.area().w > 0.0 && crop.area().w < 0.5);
        });
    }

    #[gpui::test]
    fn the_large_view_shares_the_text_and_leaves_the_files_waiting(cx: &mut TestAppContext) {
        let (mut cx, app) = waiting(cx, &["a.png", "b.png"]);
        cx.simulate_keystrokes("h e y");
        let ids = cx.read(|cx| {
            app.read(cx).waiting_files[PEER]
                .files
                .iter()
                .map(|file| file.id)
                .collect::<Vec<_>>()
        });
        app.update(&mut cx, |app, cx| app.open_picture(ids[0], cx));
        settle(&mut cx);
        assert!(cx.debug_bounds("picture-view").is_some());
        assert!(cx.debug_bounds("picture-strip").is_some());
        cx.read(|cx| {
            let app = app.read(cx);
            assert!(app.keyboard_surfaces.chat_list, "the list stays in use");
            assert!(app.visible_chat.is_none(), "covered messages are not read");
        });
        cx.simulate_keystrokes("a");
        assert_eq!(typed(&mut cx, &app), "heya");
        app.update(&mut cx, |app, cx| {
            app.open_picture(ids[1], cx);
            app.rotate_waiting_photo(ids[1], cx);
            // A file added now joins them.
            assert!(app.prepare_incoming_files(cx).is_some());
            app.incoming_file_reading = false;
        });
        settle(&mut cx);
        cx.simulate_keystrokes("escape");
        settle(&mut cx);
        assert!(cx.debug_bounds("picture-view").is_none());
        cx.read(|cx| assert_eq!(names(app.read(cx), PEER).len(), 2));

        app.update(&mut cx, |app, cx| app.open_picture(ids[1], cx));
        settle(&mut cx);
        open(&mut cx, &app, OTHER);
        assert!(cx.debug_bounds("picture-view").is_none());
        open(&mut cx, &app, PEER);
        assert!(cx.debug_bounds("picture-view").is_none());
        app.update(&mut cx, |app, cx| app.open_picture(ids[1], cx));
        settle(&mut cx);
        cx.simulate_keystrokes("enter");
        settle(&mut cx);
        cx.read(|cx| {
            let app = app.read(cx);
            assert_eq!(sent(app)[0].2.as_deref(), Some("heya"));
            assert_eq!(app.attachment_edits[1].1.turns, 1);
            assert!(app.picture_view.is_none());
        });
    }

    #[gpui::test]
    fn offline_keeps_the_files_and_the_text(cx: &mut TestAppContext) {
        let (mut cx, app) = waiting(cx, &["a.png"]);
        cx.simulate_keystrokes("k e e p");
        app.update(&mut cx, |app, cx| {
            app.app_state = AppState::Offline;
            assert!(!app.send_waiting_files(Caption::plain("keep"), cx));
            cx.notify();
        });
        settle(&mut cx);
        cx.read(|cx| {
            let app = app.read(cx);
            assert!(sent(app).is_empty());
            assert_eq!(names(app, PEER), ["a.png"]);
        });
        assert!(cx.debug_bounds("waiting-offline").is_some());
        assert_eq!(typed(&mut cx, &app), "keep");
    }

    #[gpui::test]
    fn what_the_files_answer_waits_with_them(cx: &mut TestAppContext) {
        let (mut cx, app) = waiting(cx, &["a.png"]);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                Arc::make_mut(&mut app.chats[0])
                    .messages
                    .push(ChatMessage::new_incoming(
                        "ASKED".into(),
                        PEER.into(),
                        "which one?".into(),
                    ));
                app.begin_reply("ASKED", window, cx);
            });
        });
        open(&mut cx, &app, OTHER);
        cx.read(|cx| assert!(app.read(cx).reply_to.is_none()));
        open(&mut cx, &app, PEER);
        app.update(&mut cx, |app, cx| {
            assert_eq!(app.reply_to.as_ref().unwrap().message_id, "ASKED");
            assert!(app.send_waiting_files(Caption::default(), cx));
            assert!(app.reply_to.is_none(), "answered once");
            let last = app.chats[0].messages.last().unwrap();
            assert_eq!(last.quoted.as_ref().unwrap().message_id, "ASKED");
        });
    }

    #[gpui::test]
    fn a_document_and_a_broken_video_are_cards_and_can_be_taken_out(cx: &mut TestAppContext) {
        let (mut cx, app) = waiting(cx, &["a.txt", "clip.mp4", "b.png"]);
        cx.read(|cx| {
            let files = &app.read(cx).waiting_files[PEER].files;
            assert!(!files[0].drawable);
            assert!(!files[1].drawable, "no picture can be read from it");
            assert!(files[2].drawable && files[2].image.is_some());
        });
        app.update(&mut cx, |app, cx| {
            for id in app.waiting_files[PEER]
                .files
                .iter()
                .map(|file| file.id)
                .collect::<Vec<_>>()
            {
                app.remove_waiting_file(id, cx);
            }
            assert!(app.waiting_files.is_empty());
            assert!(sent(app).is_empty());
        });
        settle(&mut cx);
        assert!(cx.debug_bounds("composer-send").is_none());
    }
}
