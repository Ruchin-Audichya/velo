//! The sender's picture beside a run of messages, in the window.

use std::collections::BTreeMap;

use gpui::{Bounds, Pixels, VisualTestContext, point, px};

use super::*;
use velo_core::fixtures;

const ANA: &str = "111@example.invalid";
const BEN: &str = "222@example.invalid";
const ME: &str = "";

/// A message: who wrote it, and how many lines it has. None is a voice note.
type Line = (&'static str, usize);

struct Chatting {
    cx: VisualTestContext,
    app: Entity<WhatsAppApp>,
    lines: Vec<Line>,
}

fn message(ix: usize, (who, lines): Line) -> ChatMessage {
    let id = format!("m{ix}");
    let text = vec!["words"; lines.max(1)].join("\n");
    let mut message = if who == ME {
        fixtures::outgoing(&id, &text)
    } else {
        fixtures::message(&id, who, &text)
    };
    if lines == 0 {
        let mut voice = fixtures::media(velo_core::MediaType::Audio);
        voice.is_voice_note = true;
        message.content.clear();
        message.media = Some(voice);
    }
    message.timestamp = fixtures::at(ix as i64);
    message
}

fn picture_of(jid: &str) -> String {
    format!("run-test-{jid}")
}

/// A window on a chat with these messages, resting at the last.
fn open(cx: &mut gpui::TestAppContext, group: bool, lines: &[Line]) -> Chatting {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::theme::init(cx);
        init_app_bindings(cx);
    });
    let jid = if group {
        fixtures::GROUP
    } else {
        fixtures::PEER
    };
    let mut app_entity = None;
    let window = cx.open_window(gpui::size(px(1000.), px(700.)), |window, cx| {
        let app = cx.new(|cx| {
            let mut app = WhatsAppApp::new(cx);
            app.app_state = AppState::Connected;
            app.destination = Destination::Chats;
            let mut chat = Chat::new(jid.into());
            chat.is_group = group;
            chat.messages = lines
                .iter()
                .enumerate()
                .map(|(ix, line)| message(ix, *line))
                .collect();
            app.chats.push(Arc::new(chat));
            for person in [ANA, BEN] {
                app.people_pictures.keep(person, picture_of(person));
            }
            app
        });
        app_entity = Some(app.clone());
        gpui_component::Root::new(app, window, cx)
    });
    let app = app_entity.unwrap();
    let mut chatting = Chatting {
        cx: VisualTestContext::from_window(window.into(), cx),
        app: app.clone(),
        lines: lines.to_vec(),
    };
    chatting.settle();
    chatting.cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.select_chat(jid.into(), ChatOpen::ToCompose, window, cx);
        });
    });
    chatting.settle();
    chatting
}

impl Chatting {
    fn settle(&mut self) {
        for _ in 0..3 {
            self.cx.run_until_parked();
            self.draw();
        }
        self.cx.run_until_parked();
    }

    fn draw(&mut self) {
        self.cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn bounds(&mut self, name: String) -> Option<Bounds<Pixels>> {
        self.cx.debug_bounds(Box::leak(name.into_boxed_str()))
    }

    /// Turn the wheel, and draw the very next frame.
    fn wheel(&mut self, by: f32) {
        self.cx.simulate_event(gpui::ScrollEvent {
            position: point(px(700.), px(350.)),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(by))),
            ..Default::default()
        });
        self.draw();
    }

    fn pictures(&mut self) -> Vec<Bounds<Pixels>> {
        (0..)
            .map_while(|place| self.bounds(format!("run-picture-{place}")))
            .collect()
    }

    /// The rows of messages on screen, as this frame laid them out.
    fn rows(&mut self) -> BTreeMap<usize, Bounds<Pixels>> {
        self.cx.read(|cx| {
            let app = self.app.read(cx);
            let jid = app.selected_chat_jid().expect("an open chat");
            let cache = app.message_list_cache.borrow();
            let items = &cache.get(&jid).expect("its rows").items;
            app.message_list
                .placed_items()
                .into_iter()
                .filter_map(|(row, bounds)| match items[row] {
                    TimelineItem::Message { ix, .. } => Some((ix, bounds)),
                    _ => None,
                })
                .collect()
        })
    }

    /// Where each picture belongs, from the bubbles' own places. The rows have
    /// to be laid out in this frame.
    fn expected(&mut self, line: Pixels, size: Pixels) -> Vec<Bounds<Pixels>> {
        let shown: Vec<usize> = self.rows().into_keys().collect();
        let mut expected = Vec::new();
        let mut from = 0;
        while from < self.lines.len() {
            let who = self.lines[from].0;
            let to = (from..self.lines.len())
                .find(|ix| self.lines[*ix].0 != who)
                .unwrap_or(self.lines.len());
            let beside: Vec<usize> = (from..to).filter(|ix| self.lines[*ix].1 > 0).collect();
            let run = from..to;
            from = to;
            let (Some(first), Some(last)) = (beside.first(), beside.last()) else {
                continue;
            };
            let on_screen: Vec<usize> = shown
                .iter()
                .copied()
                .filter(|ix| run.contains(ix))
                .collect();
            if who == ME
                || on_screen.is_empty()
                || on_screen.last().unwrap() < first
                || on_screen.first().unwrap() > last
            {
                continue;
            }
            let mut top = line - size;
            if on_screen.contains(first) {
                top = top.max(self.bounds(format!("msg-m{first}")).unwrap().top());
            }
            if on_screen.contains(last) {
                top = top.min(self.bounds(format!("msg-m{last}")).unwrap().bottom() - size);
            }
            let left = self
                .bounds(format!("msg-m{}", on_screen[0]))
                .unwrap()
                .left();
            let gap = self.cx.read(|cx| cx.product().metrics.space_md());
            expected.push(Bounds::new(
                point(left - gap - size, top),
                gpui::size(size, size),
            ));
        }
        expected
    }

    /// Where the last row's bubble rests, and the size of a picture.
    fn resting(&mut self) -> (Pixels, Pixels) {
        let last = self.lines.len() - 1;
        let line = self
            .bounds(format!("msg-m{last}"))
            .expect("the last message")
            .bottom();
        (
            line,
            self.cx.read(|cx| cx.product().metrics.avatar_inline()),
        )
    }

    fn layers(&mut self, on: bool) {
        self.cx.update(|window, _| window.set_scroll_layers(on));
        self.settle();
    }
}

/// Rows may rest between the screen's pixels, the pictures do not.
fn is_near(a: Pixels, b: Pixels) -> bool {
    (f32::from(a) - f32::from(b)).abs() <= 0.5
}

#[track_caller]
fn same(found: &[Bounds<Pixels>], expected: &[Bounds<Pixels>], at: &str) {
    let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() <= 1.;
    assert!(
        found.len() == expected.len()
            && found
                .iter()
                .zip(expected)
                .all(|(a, b)| near(a.top(), b.top()) && near(a.left(), b.left())),
        "{at}: {found:?} is not {expected:?}"
    );
}

/// Runs of every kind, long enough to scroll through.
fn mixed() -> Vec<Line> {
    let mut lines = vec![(BEN, 2), (ANA, 1)];
    lines.extend([(BEN, 4); 9]);
    lines.extend([(ME, 3), (ME, 1), (ANA, 1), (BEN, 0), (BEN, 0), (ANA, 2)]);
    // Voice notes at the start, between and at the end.
    lines.extend([(BEN, 0), (BEN, 3), (BEN, 0), (BEN, 0), (BEN, 5), (BEN, 0)]);
    lines.extend([(ANA, 6); 5]);
    lines
}

#[gpui::test]
fn the_picture_of_several_messages_in_a_row_is_found(cx: &mut gpui::TestAppContext) {
    let mut chat = open(cx, true, &[(BEN, 1), (ANA, 1), (ANA, 2), (ANA, 1)]);
    let ana = chat.bounds(format!("run-picture-of-{}", picture_of(ANA)));
    let ben = chat.bounds(format!("run-picture-of-{}", picture_of(BEN)));
    let last = chat.bounds("msg-m3".into()).unwrap();
    assert_eq!(ana.expect("Ana's picture").bottom(), last.bottom());
    assert!(ben.expect("Ben's picture").bottom() < last.top());
    assert_eq!(chat.pictures().len(), 2);
}

#[gpui::test]
fn pictures_follow_the_scrolling_in_the_same_frame(cx: &mut gpui::TestAppContext) {
    let mut chat = open(cx, true, &mixed());
    chat.layers(false);
    let (line, size) = chat.resting();
    let mut turns = vec![37.; 90];
    turns.extend([-23.; 160]);
    let mut seen = Vec::new();
    let (mut followed, mut stopped) = (0, 0);
    for (turn, by) in turns.iter().enumerate() {
        chat.wheel(*by);
        let found = chat.pictures();
        let expected = chat.expected(line, size);
        same(&found, &expected, &format!("turn {turn}"));
        for pair in found.windows(2) {
            assert!(pair[0].bottom() <= pair[1].top(), "{pair:?} overlap");
        }
        followed += usize::from(found.iter().any(|at| at.bottom() == line));
        stopped += usize::from(found.iter().any(|at| at.bottom() > line));
        seen.push(found);
    }
    assert!(followed > 50 && stopped > 5, "{followed} and {stopped}");

    // The same while the list paints rows again that it already holds.
    chat.layers(true);
    for (turn, by) in turns.iter().enumerate() {
        chat.wheel(*by);
        assert_eq!(chat.pictures(), seen[turn], "turn {turn}");
    }
}

#[gpui::test]
fn a_run_of_thousands_has_its_picture_everywhere(cx: &mut gpui::TestAppContext) {
    let mut chat = open(cx, true, &[(ANA, 1); 3000]);
    let (line, _) = chat.resting();
    for _ in 0..30 {
        chat.wheel(400.);
        let found = chat.pictures();
        assert_eq!(found.len(), 1);
        assert!(is_near(found[0].bottom(), line), "{found:?} {line:?}");
    }
}

#[gpui::test]
fn a_direct_chat_has_no_pictures(cx: &mut gpui::TestAppContext) {
    let mut chat = open(cx, false, &[(ANA, 1), (ANA, 2), (ME, 1)]);
    assert!(chat.pictures().is_empty());
}

#[gpui::test]
fn own_messages_and_voice_notes_have_no_picture_beside_them(cx: &mut gpui::TestAppContext) {
    let mut chat = open(cx, true, &[(ME, 1), (ANA, 0), (ANA, 0), (ME, 2)]);
    assert!(chat.pictures().is_empty());
}

#[gpui::test]
fn the_picture_stays_while_a_message_arrives(cx: &mut gpui::TestAppContext) {
    let mut chat = open(cx, true, &[(BEN, 1), (ANA, 1), (ANA, 2)]);
    let before = *chat.pictures().last().unwrap();
    let app = chat.app.clone();
    app.update(&mut chat.cx, |app, cx| {
        assert!(app.add_message_to_chat(fixtures::GROUP, message(3, (ANA, 3)), cx));
        cx.notify();
    });
    for _ in 0..12 {
        chat.draw();
        let now = chat.pictures().last().unwrap().top();
        assert!(is_near(now, before.top()), "{now:?} {before:?}");
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    chat.settle();
    assert!(chat.bounds("msg-m3".into()).is_some());
    assert!(is_near(chat.pictures().last().unwrap().top(), before.top()));
}

#[gpui::test]
fn a_row_that_grows_and_a_smaller_window_move_it_at_once(cx: &mut gpui::TestAppContext) {
    let mut chat = open(cx, true, &mixed());
    chat.layers(false);
    let (line, size) = chat.resting();
    for by in [260., 90., 450., 300.] {
        chat.wheel(by);
        let grown: Vec<String> = chat.rows().keys().map(|ix| format!("m{ix}")).collect();
        let app = chat.app.clone();
        app.update(&mut chat.cx, |app, cx| {
            let chat = app.find_chat_mut(fixtures::GROUP).unwrap();
            for message in &mut chat.messages {
                if grown.contains(&message.id) && message.media.is_none() {
                    message.content.push_str("\none more line");
                }
            }
            app.invalidate_message_cache(fixtures::GROUP, cx);
            cx.notify();
        });
        chat.draw();
        let expected = chat.expected(line, size);
        same(&chat.pictures(), &expected, "grown");
    }

    chat.cx.simulate_resize(gpui::size(px(820.), px(600.)));
    chat.draw();
    let at_once = chat.pictures();
    assert!(!at_once.is_empty());
    chat.settle();
    assert_eq!(at_once, chat.pictures());
}

#[gpui::test]
fn selecting_leaves_the_picture_at_its_messages(cx: &mut gpui::TestAppContext) {
    let mut chat = open(cx, true, &[(BEN, 1), (ANA, 1), (ANA, 2)]);
    let before = *chat.pictures().last().unwrap();
    let original = chat.bounds("msg-m2".into()).unwrap();
    let app = chat.app.clone();
    app.update(&mut chat.cx, |app, cx| {
        app.toggle_selection(fixtures::GROUP, "m1", cx)
    });
    chat.settle();
    let after = *chat.pictures().last().unwrap();
    let bubble = chat.bounds("msg-m2".into()).unwrap();
    // The selection circle takes a column on the left. The picture must
    // follow the bubble horizontally without changing its vertical anchor.
    assert_eq!(after.size, before.size);
    assert_eq!(after.top(), before.top());
    assert!(after.left() > before.left());
    assert!(is_near(
        after.left() - before.left(),
        bubble.left() - original.left()
    ));
    assert!(after.right() < bubble.left());
    assert_eq!(after.bottom(), bubble.bottom());
    app.update(&mut chat.cx, |app, cx| assert!(app.cancel_selection(cx)));
    chat.settle();
    assert_eq!(*chat.pictures().last().unwrap(), before);
    assert_eq!(chat.bounds("msg-m2".into()).unwrap(), original);
}

#[gpui::test]
fn the_typing_bubble_becomes_the_message_in_place(cx: &mut gpui::TestAppContext) {
    for (group, before) in [(true, BEN), (true, ANA), (false, ANA), (true, ME)] {
        for kind in [
            velo_core::ComposingKind::Text,
            velo_core::ComposingKind::Audio,
        ] {
            let mut chat = open(cx, group, &[(BEN, 2), (before, 1)]);
            let app = chat.app.clone();
            let jid = if group {
                fixtures::GROUP
            } else {
                fixtures::PEER
            };
            app.update(&mut chat.cx, |app, cx| {
                for message in &mut app.find_chat_mut(jid).unwrap().messages {
                    message.timestamp = velo_core::clock::now_utc();
                }
                app.presence
                    .set_composing(jid.into(), ANA.into(), "Ana".into(), kind);
                app.invalidate_message_cache(jid, cx);
                cx.notify();
            });
            chat.settle();
            let bubble = chat.bounds("typing-bubble".into()).expect("a bubble");
            let photo = chat.bounds("typing-picture-0".into());
            assert_eq!(photo.is_some(), group);
            // The photo of the same person is not there twice.
            assert_eq!(chat.pictures().len(), usize::from(group));

            app.update(&mut chat.cx, |app, cx| {
                app.presence = Default::default();
                let mut message = message(2, (ANA, 1));
                message.timestamp = velo_core::clock::now_utc();
                assert!(app.add_message_to_chat(jid, message, cx));
                cx.notify();
            });
            chat.settle();
            // It slides in, and is drawn anew after that.
            std::thread::sleep(std::time::Duration::from_millis(400));
            app.update(&mut chat.cx, |_, cx| cx.notify());
            chat.settle();
            let real = chat.bounds("msg-m2".into()).expect("the message");
            let near = |a, b| assert!(is_near(a, b), "{group} {before}: {bubble:?} {real:?}");
            near(bubble.left(), real.left());
            // The first message of a run in a group has a name over it.
            if !group || before == ANA {
                near(bubble.top(), real.top());
            }
            near(bubble.bottom(), real.bottom());
            if let Some(photo) = photo {
                let real = *chat.pictures().last().unwrap();
                near(photo.left(), real.left());
                near(photo.top(), real.top());
            }
        }
    }
}
