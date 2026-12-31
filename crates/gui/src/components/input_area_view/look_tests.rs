//! Where the parts of the message box stand, in each of its states.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Bounds, Entity, Focusable as _, ImageSource, Modifiers, Pixels, VisualTestContext, px, size,
};

use super::tests::{VisualComposerFixture, visual_setup};
use super::{InputAreaEvent, InputAreaView, ReplyDraft, ReplyPicture, ReplyTarget};

/// Narrow, and high enough for the box at its tallest.
const WIDTH: f32 = 460.;

struct Look {
    input: Entity<InputAreaView>,
    cx: VisualTestContext,
    events: Rc<RefCell<Vec<InputAreaEvent>>>,
    _subscriptions: [gpui::Subscription; 2],
}

impl Look {
    fn new(cx: &mut gpui::TestAppContext) -> Self {
        let VisualComposerFixture {
            input,
            mut cx,
            _events,
            ..
        } = visual_setup(cx);
        let events = Rc::new(RefCell::new(Vec::new()));
        let seen = events.clone();
        let own = cx.update(|_, cx| {
            // Everything is where it belongs in the first frame.
            cx.set_reduce_motion(true);
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                seen.borrow_mut().push(event.clone())
            })
        });
        cx.simulate_resize(size(px(WIDTH), px(400.)));
        let mut look = Self {
            input,
            cx,
            events,
            _subscriptions: [_events, own],
        };
        look.draw();
        look
    }

    fn draw(&mut self) {
        for _ in 0..2 {
            self.cx.run_until_parked();
            self.cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        self.cx.run_until_parked();
    }

    fn with(
        &mut self,
        act: impl FnOnce(&mut InputAreaView, &mut gpui::Window, &mut gpui::Context<InputAreaView>),
    ) {
        let input = self.input.clone();
        self.cx
            .update(|window, cx| input.update(cx, |view, cx| act(view, window, cx)));
        self.draw();
    }

    fn write(&mut self, text: &str) {
        self.with(|view, window, cx| {
            view.swap_text(text, window, cx);
        });
    }

    fn answer(&mut self, target: ReplyTarget) {
        self.with(|view, _, cx| view.set_reply(Some((draft(), target)), cx));
    }

    fn has(&mut self, name: &'static str) -> bool {
        self.cx.debug_bounds(name).is_some()
    }

    fn of(&mut self, name: &'static str) -> Bounds<Pixels> {
        self.cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("{name} is not drawn"))
    }

    fn click(&mut self, name: &'static str) {
        let at = self.of(name).center();
        self.cx.simulate_click(at, Modifiers::default());
        self.draw();
    }
}

fn draft() -> ReplyDraft {
    ReplyDraft {
        message_id: "synthetic".into(),
        sender: "mira@example.invalid".into(),
        sender_name: "Mira".into(),
        sender_is_self: false,
        preview: "When do you come?".into(),
        kind: None,
        from_chat: None,
    }
}

fn words(line: &str) -> ReplyTarget {
    ReplyTarget {
        line: line.to_owned().into(),
        ..Default::default()
    }
}

#[track_caller]
fn near(one: Pixels, other: Pixels) {
    let apart = (f32::from(one) - f32::from(other)).abs();
    assert!(apart <= 0.5, "{one:?} is not {other:?}");
}

#[gpui::test]
fn the_tools_are_as_far_from_every_edge(cx: &mut gpui::TestAppContext) {
    let mut look = Look::new(cx);
    let bar = look.of("message-box");
    near(bar.size.height, px(60.));
    near(bar.size.width, px(WIDTH));
    let (clip, main) = (look.of("attach-trigger"), look.of("composer-main"));
    for cell in [clip, main] {
        near(cell.size.width, px(40.));
        near(cell.size.height, px(40.));
        near(cell.top() - bar.top(), px(10.));
        near(bar.bottom() - cell.bottom(), px(10.));
    }
    near(clip.left() - bar.left(), px(10.));
    near(bar.right() - main.right(), px(10.));
    near(look.of("composer-words").left(), clip.right());
}

#[gpui::test]
fn the_tools_stay_on_the_last_line(cx: &mut gpui::TestAppContext) {
    let mut look = Look::new(cx);
    look.write("one\ntwo\nthree");
    let bar = look.of("message-box");
    near(bar.size.height, px(100.));
    for name in ["attach-trigger", "composer-emoji", "composer-main"] {
        near(bar.bottom() - look.of(name).bottom(), px(10.));
    }
}

#[gpui::test]
fn scheduling_is_in_the_menu_once_there_are_words(cx: &mut gpui::TestAppContext) {
    let mut look = Look::new(cx);
    let field = look.of("composer-words").size.width;
    look.click("attach-trigger");
    assert!(!look.has("attach-8"));
    look.with(|view, _, cx| {
        view.attach_open = false;
        cx.notify();
    });

    look.write("Around four");
    // The words do not get another width by the first letter.
    near(look.of("composer-words").size.width, field);
    look.click("attach-trigger");
    look.click("attach-8");
    assert!(matches!(
        look.events.borrow().last(),
        Some(InputAreaEvent::ScheduleText(text)) if text == "Around four"
    ));

    look.events.borrow_mut().clear();
    let send = look.of("composer-main").center();
    look.cx
        .simulate_mouse_down(send, gpui::MouseButton::Right, Default::default());
    assert!(matches!(
        look.events.borrow().last(),
        Some(InputAreaEvent::ScheduleText(text)) if text == "Around four"
    ));
}

#[gpui::test]
fn what_is_answered_stands_above_the_box(cx: &mut gpui::TestAppContext) {
    let mut look = Look::new(cx);
    look.answer(words("When do you come?"));
    let (part, bar) = (look.of("reply-part"), look.of("message-box"));
    near(part.size.height, px(60.));
    near(bar.size.height, px(60.));
    near(bar.top() - part.bottom(), px(3.));
    near(part.size.width, bar.size.width);
    let clip = look.of("attach-trigger");
    near(look.of("reply-part-front").center().x, clip.center().x);
    near(
        look.of("reply-part-words").left() - look.of("composer-words").left(),
        px(11.),
    );
    let main = look.of("composer-main");
    near(look.of("reply-part-close").center().x, main.center().x);

    look.click("reply-part-close");
    assert!(!look.has("reply-part"));
    assert!(matches!(
        look.events.borrow().last(),
        Some(InputAreaEvent::CancelReply)
    ));
}

#[gpui::test]
fn a_picture_of_any_shape_stays_in_its_square(cx: &mut gpui::TestAppContext) {
    let mut look = Look::new(cx);
    for (width, height) in [(20, 400), (400, 20), (64, 64)] {
        let pixels = image::RgbaImage::from_pixel(width, height, image::Rgba([90, 120, 160, 255]));
        let picture =
            ImageSource::Render(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
                pixels,
            )])));
        for picture in [
            ReplyPicture::Photo(Some(picture.clone())),
            ReplyPicture::Video(Some(picture.clone())),
            ReplyPicture::Link(Some(picture.clone())),
            ReplyPicture::Location(Some(picture)),
        ] {
            look.answer(ReplyTarget {
                picture,
                line: "Photo".into(),
            });
            let (square, drawn) = (look.of("reply-part-front"), look.of("reply-part-picture"));
            near(drawn.size.width, px(40.));
            near(drawn.size.height, px(40.));
            near(drawn.center().y, square.center().y);
        }
    }
}

#[gpui::test]
fn every_kind_has_the_same_height(cx: &mut gpui::TestAppContext) {
    let picture = || {
        let pixels = image::RgbaImage::from_pixel(64, 36, image::Rgba([90, 120, 160, 255]));
        let frame = vec![image::Frame::new(pixels)];
        ImageSource::Render(Arc::new(gpui::RenderImage::new(frame)))
    };
    let kinds = [
        ReplyPicture::Words,
        ReplyPicture::Photo(Some(picture())),
        ReplyPicture::Photo(None),
        ReplyPicture::Album {
            front: picture(),
            back: picture(),
        },
        ReplyPicture::Video(Some(picture())),
        ReplyPicture::Video(None),
        ReplyPicture::Voice(vec![0, 40, 100]),
        ReplyPicture::Sound,
        ReplyPicture::Sticker(Some(picture())),
        ReplyPicture::Sticker(None),
        ReplyPicture::Poll(vec![0.75, 0., 0.5]),
        ReplyPicture::Document(Some("PDF".into())),
        ReplyPicture::Document(None),
        ReplyPicture::Link(Some(picture())),
        ReplyPicture::Link(None),
        ReplyPicture::Contact {
            identity: "9995550100@s.whatsapp.net".into(),
            name: "Omar".into(),
            picture: None,
        },
        ReplyPicture::Location(Some(picture())),
        ReplyPicture::Location(None),
    ];
    let mut look = Look::new(cx);
    let long = "a line that is much longer than any narrow window has room for ".repeat(4);
    for (at, picture) in kinds.into_iter().enumerate() {
        for line in ["", &long] {
            look.answer(ReplyTarget {
                picture: picture.clone(),
                line: line.to_owned().into(),
            });
            let part = look.of("reply-part");
            near(part.size.height, px(60.));
            near(look.of("reply-part-front").size.width, px(40.));
            let close = look.of("reply-part-close");
            assert!(
                (f32::from(part.right() - close.right()) - 10.).abs() <= 0.5,
                "kind {at} pushes its button away"
            );
        }
    }
}

#[gpui::test]
fn editing_has_the_place_of_a_reply(cx: &mut gpui::TestAppContext) {
    let mut look = Look::new(cx);
    look.answer(words("When do you come?"));
    look.with(|view, window, cx| {
        view.begin_edit("Around *four*", cx);
        assert_eq!(&*view.original, "Around four");
        view.swap_text("Around five", window, cx);
    });
    near(look.of("reply-part").size.height, px(60.));

    // Sent and not answered yet: there is nothing left to cancel.
    look.with(|view, _, cx| view.set_edit_state(true, true, cx));
    look.click("reply-part-close");
    assert!(
        !look
            .events
            .borrow()
            .iter()
            .any(|event| matches!(event, InputAreaEvent::CancelEdit))
    );

    look.with(|view, _, cx| view.set_edit_state(true, false, cx));
    look.click("reply-part-close");
    assert!(matches!(
        look.events.borrow().last(),
        Some(InputAreaEvent::CancelEdit)
    ));
    // The reply it was begun over is there again.
    look.with(|view, _, cx| view.set_edit_state(false, false, cx));
    assert!(look.has("reply-part"));
    look.with(|view, _, cx| view.set_reply(None, cx));
    assert!(!look.has("reply-part"));
}

#[gpui::test]
fn recording_takes_the_same_place(cx: &mut gpui::TestAppContext) {
    let mut look = Look::new(cx);
    look.answer(words("When do you come?"));
    look.with(|view, _, cx| view.set_recording(true, cx));
    near(look.of("message-box").size.height, px(60.));
    assert!(look.has("reply-part"), "a voice note answers as well");
}

#[gpui::test]
fn waiting_messages_are_a_row_of_the_box(cx: &mut gpui::TestAppContext) {
    let mut look = Look::new(cx);
    look.with(|view, _, cx| view.set_scheduled(Some((2, 0)), cx));
    let (bar, strip) = (look.of("message-box"), look.of("scheduled-strip"));
    assert!(strip.top() >= bar.top() && strip.bottom() <= look.of("composer-main").top());
    look.click("scheduled-strip");
    assert!(matches!(
        look.events.borrow().last(),
        Some(InputAreaEvent::OpenScheduled)
    ));
}

#[gpui::test]
fn only_the_keyboard_draws_a_line_around_the_box(cx: &mut gpui::TestAppContext) {
    let mut look = Look::new(cx);
    look.cx.update(|window, _| window.activate_window());
    look.draw();
    look.click("composer-words");
    assert!(!look.has("composer-focus-line"));

    look.cx.update(|window, cx| window.blur(cx));
    look.draw();
    look.cx.simulate_keystrokes("tab");
    look.with(|view, window, cx| {
        assert!(window.last_input_was_keyboard());
        window.focus(&view.input.read(cx).focus_handle(cx), cx);
    });
    let (line, bar) = (look.of("composer-focus-line"), look.of("message-box"));
    near(line.size.width, bar.size.width);
    near(line.size.height, bar.size.height);

    look.click("composer-words");
    assert!(!look.has("composer-focus-line"));
}
