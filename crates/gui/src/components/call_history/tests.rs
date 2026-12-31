// Named, not `super::*`: the glob brings gpui's own `test` macro along, which
// shadows the standard one.
use super::{CallHistory, CallHistoryEntry, Filter, day_label, rows_for};
use gpui::{
    AppContext as _, Bounds, Entity, KeyUpEvent, Keystroke, Modifiers, Pixels, VisualTestContext,
    px, size,
};

#[test]
fn days_are_named_like_the_phone_names_them() {
    let day = |month, day| chrono::NaiveDate::from_ymd_opt(2026, month, day).unwrap();
    let today = day(11, 19);
    for (then, label) in [
        (today, "Today"),
        (day(11, 18), "Yesterday"),
        (day(11, 16), "Monday"),
        (day(10, 2), "2 October 2026"),
    ] {
        assert_eq!(day_label(then, today), label);
    }
}

/// A call `minute` minutes past noon today.
fn call(id: &str, who: &str, minute: i64, outcome: &str) -> CallHistoryEntry {
    let noon = velo_core::clock::now_utc()
        .with_timezone(&chrono::Local)
        .date_naive()
        .and_hms_opt(12, 0, 0)
        .and_then(|noon| noon.and_local_timezone(chrono::Local).earliest())
        .expect("a day has a noon");
    CallHistoryEntry {
        id: id.into(),
        chat_jid: Some(format!("{who}@s.whatsapp.net")),
        caller_jid: None,
        started_ms: Some(noon.timestamp_millis() + minute * 60_000),
        from_me: Some(false),
        video: Some(false),
        group: false,
        duration_seconds: (outcome == "connected").then_some(60),
        outcome: Some(outcome.into()),
        synced: true,
    }
}

/// Eight calls with 1, before that one with 2, and before that two with 1.
fn calls() -> Vec<CallHistoryEntry> {
    let mut calls: Vec<_> = (0..8)
        .rev()
        .map(|n| {
            let outcome = if n % 4 == 0 { "missed" } else { "connected" };
            call(&format!("many{n}"), "1", 20 + n, outcome)
        })
        .collect();
    calls.push(call("other", "2", 15, "connected"));
    calls.push(call("pair1", "1", 10, "missed"));
    calls.push(call("pair0", "1", 5, "connected"));
    calls
}

fn fixture(cx: &mut gpui::TestAppContext) -> (VisualTestContext, Entity<CallHistory>) {
    let (mut cx, app) = crate::app::connected_app_fixture(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let view = app.update(&mut cx, |app, cx| {
        let rows = rows_for(app, calls());
        let owner = cx.entity().downgrade();
        let view = cx.new(|_| CallHistory::new(owner));
        view.update(cx, |view, cx| view.show(rows, cx));
        app.calls_open = true;
        app.call_history_view = Some(view.clone());
        cx.notify();
        view
    });
    settle(&mut cx);
    (cx, view)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// Drawn, and once more with the width the list has told by then.
fn settle(cx: &mut VisualTestContext) {
    draw(cx);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    draw(cx);
}

fn at(cx: &mut VisualTestContext, id: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(id).unwrap_or_else(|| panic!("no {id}"))
}

fn click(cx: &mut VisualTestContext, place: gpui::Point<Pixels>) {
    cx.simulate_click(place, Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn the_missed_filter_keeps_an_entry_with_its_missed_calls_only(cx: &mut gpui::TestAppContext) {
    let (mut cx, view) = fixture(cx);
    fn ids(view: &CallHistory) -> Vec<Vec<&str>> {
        view.filtered()
            .into_iter()
            .map(|(_, calls)| {
                calls
                    .into_iter()
                    .map(|at| view.calls[at].call.id.as_str())
                    .collect()
            })
            .collect()
    }
    view.update(&mut cx, |view, _| {
        assert_eq!(
            ids(view).iter().map(Vec::len).collect::<Vec<_>>(),
            [8, 1, 2]
        );
        view.filter = Filter::Missed;
        assert_eq!(ids(view), [vec!["many4", "many0"], vec!["pair1"]]);
    });
}

#[gpui::test]
fn an_entry_opens_in_place_and_shows_the_earlier_calls_when_asked(cx: &mut gpui::TestAppContext) {
    let (mut cx, view) = fixture(cx);
    let near = |a: Pixels, b: Pixels| assert!((a - b).abs() <= px(1.5), "{a} is not {b}");
    for width in [1000., 1400.] {
        cx.simulate_resize(size(px(width), px(800.)));
        settle(&mut cx);
        let closed = at(&mut cx, "call-entry-many0");
        let below = at(&mut cx, "call-entry-other");
        let button = at(&mut cx, "call-back-many0");
        let newest = at(&mut cx, "call-arrow-many7");
        let before = at(&mut cx, "call-arrow-many6");
        assert!(cx.debug_bounds("call-arrow-many3").is_none());
        near(newest.top(), before.top());
        assert!(before.right() < newest.left() && newest.right() < button.left());

        // On the name, away from the button.
        let on_name = closed.origin + gpui::point(px(90.), px(20.));
        click(&mut cx, on_name);
        let open = at(&mut cx, "call-entry-many0");
        assert_eq!(open.origin, closed.origin);
        assert!(open.size.height > closed.size.height);
        near(
            at(&mut cx, "call-entry-other").top() - below.top(),
            open.size.height - closed.size.height,
        );
        near(at(&mut cx, "call-back-many0").top(), button.top());
        // One under the other now, the newest where it was sideways.
        let last = at(&mut cx, "call-arrow-many7");
        let one_up = at(&mut cx, "call-arrow-many6");
        near(last.right(), newest.right());
        near(one_up.right(), newest.right());
        assert!(one_up.bottom() <= last.top() && last.bottom() <= open.bottom());

        let more = at(&mut cx, "call-earlier-many0").center();
        click(&mut cx, more);
        let all = at(&mut cx, "call-entry-many0");
        assert!(all.size.height > open.size.height);
        assert!(cx.debug_bounds("call-earlier-many0").is_none());
        let oldest = at(&mut cx, "call-arrow-many0");
        assert!(all.contains(&oldest.origin) && oldest.top() < one_up.top());

        // Closing it forgets that.
        for height in [closed.size.height, open.size.height, closed.size.height] {
            click(&mut cx, on_name);
            near(at(&mut cx, "call-entry-many0").size.height, height);
        }
    }
    view.update(&mut cx, |view, _| {
        assert_eq!(view.selected.as_deref(), Some("many0"));
    });
}

#[gpui::test]
fn the_keyboard_goes_from_entry_to_entry_and_opens_them(cx: &mut gpui::TestAppContext) {
    let (mut cx, view) = fixture(cx);
    cx.update(|window, cx| {
        let first = view.read(cx).focus["many0"].clone();
        window.focus(&first, cx);
    });
    draw(&mut cx);
    for (key, focused, open) in [
        ("right", "many0", true),
        ("left", "many0", false),
        ("enter", "many0", true),
        ("up", "many0", true),
        ("down", "other", false),
        // A single call has nothing to open.
        ("right", "other", false),
        ("down", "pair0", false),
        ("right", "pair0", true),
    ] {
        cx.simulate_keystrokes(key);
        cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse(key).unwrap(),
        });
        draw(&mut cx);
        cx.update(|window, cx| {
            let view = view.read(cx);
            assert!(view.focus[focused].is_focused(window), "after {key}");
            let is_open = view.folds.get(focused).is_some_and(|f| f.open.is_open());
            assert_eq!(is_open, open, "after {key}");
        });
    }
}

#[gpui::test]
fn a_new_call_leaves_the_entry_open(cx: &mut gpui::TestAppContext) {
    let (mut cx, view) = fixture(cx);
    view.update(&mut cx, |view, cx| view.set_open("many0", true, true, cx));
    view.update(&mut cx, |view, cx| {
        let mut newer = calls();
        newer.insert(0, call("many8", "1", 30, "missed"));
        let rows = view
            .owner
            .read_with(cx, |app, _| rows_for(app, newer))
            .expect("the app is there");
        view.show(rows, cx);
        assert_eq!(view.entries[0].calls.len(), 9);
        assert!(view.folds["many0"].open.is_open());
    });
}
