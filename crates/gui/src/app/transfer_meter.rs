//! Each transfer attempt owns its own meter. Replacing a row drops its
//! subscription. Neither a late write nor a failed CDN retry can update a
//! different attempt. Only this small view redraws on progress.
use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    Task, WeakEntity, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::{ActiveTheme as _, progress::ProgressCircle};
use wacore::time::Instant;

use crate::{
    components::parts, session::ByteSender, theme::ActiveProductTheme as _, utils::format_size,
};

#[derive(Default)]
struct Readout {
    attempt: u32,
    bytes: u64,
    first: Option<(u64, u64)>,
    rate: Option<u64>,
}

impl Readout {
    fn update(&mut self, attempt: u32, bytes: u64, elapsed_ms: u64) -> bool {
        if attempt < self.attempt || (attempt == self.attempt && bytes <= self.bytes) {
            return false;
        }
        if attempt != self.attempt {
            *self = Self {
                attempt,
                ..Self::default()
            };
        }
        self.bytes = bytes;
        let (base, start) = *self.first.get_or_insert((bytes, elapsed_ms));
        let elapsed = elapsed_ms.saturating_sub(start);
        if elapsed >= 1000 {
            let rate = bytes.saturating_sub(base).saturating_mul(1000) / elapsed;
            self.rate = (rate > 0).then_some(rate);
        }
        true
    }

    fn percent(&self, total: u64) -> Option<u8> {
        (self.bytes > 0 && self.bytes <= total)
            .then(|| ((u128::from(self.bytes) * 100) / u128::from(total)) as u8)
    }

    fn label(&self, total: u64) -> String {
        let mut text = format_size(self.bytes);
        if let Some(percent) = self.percent(total) {
            text = format!("{percent}%  {text} / {}", format_size(total));
        }
        if let Some(rate) = self.rate
            && self.bytes != total
        {
            text.push_str(&format!(" · {}/s", format_size(rate)));
            if total > self.bytes {
                let seconds = (total - self.bytes).div_ceil(rate);
                text.push_str(&format!(" · ~{}:{:02}", seconds / 60, seconds % 60));
            }
        }
        text
    }
}

pub(super) struct Meter {
    total: u64,
    readout: Readout,
    _subscription: Task<()>,
}

impl Meter {
    pub(super) fn subscribe(total: u64, cx: &mut App) -> (Entity<Self>, ByteSender) {
        let (tx, mut rx) = tokio::sync::watch::channel((0, 0));
        let entity = cx.new(|cx: &mut Context<Self>| {
            let start = Instant::now();
            let task = cx.spawn(async move |entity: WeakEntity<Self>, cx| {
                while rx.changed().await.is_ok() {
                    let (attempt, bytes) = *rx.borrow_and_update();
                    if entity
                        .update(cx, |this, cx| {
                            if this.readout.update(
                                attempt,
                                bytes,
                                start.elapsed().as_millis() as u64,
                            ) {
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            });
            Self {
                total,
                readout: Readout::default(),
                _subscription: task,
            }
        });
        (entity, tx)
    }
}

impl Render for Meter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = cx.product().metrics;
        let readout = &self.readout;
        let label = readout.label(self.total);
        let ring = if let Some(percent) = readout.percent(self.total) {
            // A different identity snaps a retry or reduced-motion update to
            // its current value, instead of animating backwards.
            let id = if cx.reduce_motion() || !crate::motion::continuous(crate::motion::level()) {
                ("bytes-discrete", usize::from(percent))
            } else {
                ("bytes", readout.attempt as usize)
            };
            ProgressCircle::new(id)
                .value(f32::from(percent))
                .accessibility_label(label.clone())
                .color(cx.theme().primary)
                .size(metrics.text_body())
                .into_any_element()
        } else {
            parts::transfer_ring("byte-activity".into(), cx)
        };
        div()
            .flex()
            .items_center()
            .gap(metrics.space_xs())
            .min_w_0()
            .text_size(metrics.text_small())
            .font_features(parts::tabular())
            .child(ring)
            .when(readout.bytes > 0, |el| {
                el.child(div().min_w_0().truncate().child(label))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_rejects_stale_samples_and_never_invents_a_total() {
        let mut r = Readout::default();
        assert_eq!(r.percent(0), None);
        assert!(r.update(0, 100, 20));
        assert_eq!(r.percent(0), None);
        assert_eq!(r.percent(99), None);
        assert_eq!(r.percent(500), Some(20));
        assert!(r.update(0, 300, 1020));
        assert_eq!(r.rate, Some(200));
        assert!(r.label(500).contains("~0:01"));
        assert!(!r.update(0, 299, 1100));
        assert!(r.update(1, 50, 1200));
        assert_eq!(r.rate, None);
        assert!(!r.update(0, 500, 1300));
        assert_eq!(r.percent(500), Some(10));
        assert!(r.update(1, 500, 2000));
        assert_eq!(r.percent(500), Some(100));
        assert!(r.update(2, 0, 2200));
        assert_eq!(r.percent(500), None);
    }
}
