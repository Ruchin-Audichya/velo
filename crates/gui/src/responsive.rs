use gpui::{Pixels, Size};

use crate::theme::Metrics;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Breakpoint {
    Mobile,
    Tablet,
    Desktop,
}

impl Breakpoint {
    /// Which layout a window this wide can carry.
    ///
    /// The thresholds come from [`Metrics`] rather than from device pixels,
    /// because "is there room for two panes" is a question about the content:
    /// the same 700px window holds two at the reference base and one at
    /// double it. That also means the viewport fit moves them — a handheld
    /// that shrank the design to fit is a window with proportionally *more*
    /// room, not less, and a fixed threshold would have denied it the layout
    /// its own scale had just made room for.
    pub fn from_width(width: Pixels, metrics: &Metrics) -> Self {
        if width < metrics.breakpoint_mobile() {
            Self::Mobile
        } else if width < metrics.breakpoint_tablet() {
            Self::Tablet
        } else {
            Self::Desktop
        }
    }

    pub fn is_mobile(&self) -> bool {
        matches!(self, Self::Mobile)
    }

    #[expect(dead_code, reason = "the vocabulary is the point; see the note above")]
    pub fn is_tablet(&self) -> bool {
        matches!(self, Self::Tablet)
    }

    #[expect(dead_code, reason = "the vocabulary is the point; see the note above")]
    pub fn is_desktop(&self) -> bool {
        matches!(self, Self::Desktop)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MobilePanel {
    #[default]
    ChatList,
    Chat,
}

impl MobilePanel {
    pub fn is_chat_list(&self) -> bool {
        matches!(self, Self::ChatList)
    }

    pub fn is_chat(&self) -> bool {
        matches!(self, Self::Chat)
    }
}

/// The viewport facts and the resolved design scale, together.
///
/// Render helpers are already threaded this value, so carrying [`Metrics`]
/// here is what lets a component read a density- and zoom-aware dimension
/// without every signature growing a second parameter. The two stay separately
/// *defined*: this type answers "how wide is the window", `Metrics` answers
/// "how big is a row".
#[derive(Debug, Clone, Copy)]
pub struct ResponsiveLayout {
    breakpoint: Breakpoint,
    mobile_panel: MobilePanel,
    /// The whole window, not just its width: anything positioned against the
    /// window's edges — a card floating over the conversation — needs both.
    viewport: Size<Pixels>,
    metrics: Metrics,
    sidebar_preference_rem: Option<f32>,
    show_details: bool,
    rail_expanded: bool,
    rail_fraction: f32,
    /// Room kept free beside every bubble, while messages are being chosen.
    bubble_inset: Pixels,
    beside_avatar: bool,
}

impl ResponsiveLayout {
    /// How much of a phone's width one bubble, or one picture, may take.
    ///
    /// The two ratios are the only dimensions here that are a share of the
    /// window rather than a size: where the conversation *is* the window,
    /// "not the full width" is the whole requirement, and a fixed number
    /// would either crowd a wide phone or overflow a narrow one.
    const MAX_BUBBLE_WIDTH_MOBILE_RATIO: f32 = 0.85;
    const MAX_MEDIA_SIZE_MOBILE_RATIO: f32 = 0.75;

    pub fn new(viewport: Size<Pixels>, mobile_panel: MobilePanel, metrics: Metrics) -> Self {
        Self {
            breakpoint: Breakpoint::from_width(viewport.width, &metrics),
            mobile_panel,
            viewport,
            metrics,
            sidebar_preference_rem: None,
            show_details: false,
            rail_expanded: false,
            rail_fraction: 0.,
            bubble_inset: Pixels::ZERO,
            beside_avatar: false,
        }
    }

    /// The layout of a bubble that shares its row with its sender's picture.
    pub fn with_sender_avatar(mut self) -> Self {
        self.beside_avatar = true;
        self
    }

    /// The side rail is expanded, labels and all.
    pub fn with_rail(mut self, expanded: bool) -> Self {
        self.rail_expanded = expanded;
        self.rail_fraction = if expanded { 1. } else { 0. };
        self
    }

    pub fn with_rail_fraction(mut self, fraction: f32) -> Self {
        self.rail_fraction = fraction.clamp(0., 1.);
        self
    }

    /// Whether the side rail is showing labels.
    pub fn rail_expanded(&self) -> bool {
        self.rail_expanded && !self.is_mobile()
    }

    pub fn with_panes(mut self, sidebar_preference_rem: Option<f32>, show_details: bool) -> Self {
        self.sidebar_preference_rem = sidebar_preference_rem;
        self.show_details = show_details;
        self
    }

    /// The same conversation with the check circles in front of its messages.
    pub fn with_selection_marks(mut self) -> Self {
        self.bubble_inset = self.metrics.selection_mark() + self.metrics.space_md();
        self
    }

    /// The window this layout describes.
    pub fn viewport(&self) -> Size<Pixels> {
        self.viewport
    }

    /// The active design scale: spacing, radii, type steps and control frames.
    pub fn metrics(&self) -> &Metrics {
        &self.metrics
    }

    #[expect(
        dead_code,
        reason = "one vocabulary for the layout, whether or not every word is spoken today"
    )]
    pub fn breakpoint(&self) -> Breakpoint {
        self.breakpoint
    }

    pub fn is_mobile(&self) -> bool {
        self.breakpoint.is_mobile()
    }

    #[expect(
        dead_code,
        reason = "one vocabulary for the layout, whether or not every word is spoken today"
    )]
    pub fn is_tablet(&self) -> bool {
        self.breakpoint.is_tablet()
    }

    #[expect(
        dead_code,
        reason = "one vocabulary for the layout, whether or not every word is spoken today"
    )]
    pub fn is_desktop(&self) -> bool {
        self.breakpoint.is_desktop()
    }

    #[expect(
        dead_code,
        reason = "one vocabulary for the layout, whether or not every word is spoken today"
    )]
    pub fn is_compact(&self) -> bool {
        self.is_mobile() || self.is_tablet()
    }

    #[expect(
        dead_code,
        reason = "one vocabulary for the layout, whether or not every word is spoken today"
    )]
    pub fn mobile_panel(&self) -> MobilePanel {
        self.mobile_panel
    }

    pub fn show_sidebar(&self) -> bool {
        match self.breakpoint {
            Breakpoint::Desktop | Breakpoint::Tablet => true,
            Breakpoint::Mobile => self.mobile_panel.is_chat_list(),
        }
    }

    pub fn show_chat_area(&self) -> bool {
        match self.breakpoint {
            Breakpoint::Desktop | Breakpoint::Tablet => true,
            Breakpoint::Mobile => self.mobile_panel.is_chat(),
        }
    }

    pub fn show_back_button(&self) -> bool {
        self.is_mobile() && self.mobile_panel.is_chat()
    }

    /// Whether the header has room to show its actions as buttons.
    ///
    /// Below this they are still reachable — the overflow menu carries every
    /// one of them — so this decides presentation, never availability.
    pub fn show_call_buttons(&self) -> bool {
        self.conversation_width() >= self.metrics.breakpoint_header_actions()
    }

    pub fn sidebar_width(&self) -> Pixels {
        let default = match self.breakpoint {
            Breakpoint::Desktop => self.metrics.sidebar_width(),
            Breakpoint::Tablet => (self.viewport.width * 0.35).clamp(
                self.metrics.sidebar_width_min(),
                self.metrics.sidebar_width_compact(),
            ),
            Breakpoint::Mobile => return self.viewport.width,
        };
        let minimum = self.metrics.sidebar_width_min();
        let maximum = (self.viewport.width
            - self.rail_width()
            - self.window_edges()
            - self.metrics.breakpoint_header_actions())
        .min(self.metrics.sidebar_width() * 1.45)
        .max(minimum);
        self.sidebar_preference_rem
            .map(|width| gpui::px(width * self.metrics.rem_size()))
            .unwrap_or(default)
            .clamp(minimum, maximum)
    }

    /// The list's width in rems once its edge is dragged to `width`: the one
    /// this window can draw, so a pointer that went on past the limit is not
    /// remembered as a wish for more.
    pub fn dragged_sidebar_rem(self, width: Pixels) -> f32 {
        let rem = self.metrics.rem_size();
        let show_details = self.show_details;
        let drawn = self.with_panes(Some(f32::from(width) / rem), show_details);
        f32::from(drawn.sidebar_width()) / rem
    }

    /// What the side rail takes from the window's width: its capsule and the
    /// gap before it.
    pub fn rail_width(&self) -> Pixels {
        if self.is_mobile() {
            Pixels::ZERO
        } else {
            self.frame_gap() + self.rail_capsule_width()
        }
    }

    /// The capsule while it shows icons alone.
    fn rail_capsule_compact(&self) -> Pixels {
        self.metrics.rail_target() + self.metrics.space_sm() * 2. + self.metrics.hairline() * 2.
    }

    pub fn rail_capsule_width(&self) -> Pixels {
        let compact = self.rail_capsule_compact();
        compact + (self.metrics.rail_expanded_width() - compact) * self.rail_fraction
    }

    /// The rail itself, inside the capsule's outline.
    pub fn rail_strip_width(&self) -> Pixels {
        self.rail_capsule_width() - self.metrics.hairline() * 2.
    }

    /// Between a phone's tabs, and beside the first and the last.
    pub fn tab_gap(&self) -> Pixels {
        self.metrics.space_xs()
    }

    /// How wide each of a phone's `items` tabs is, so that all of them fit.
    pub fn tab_target(&self, items: usize) -> Pixels {
        let count = items.max(1) as f32;
        self.metrics
            .touch_target()
            .min((self.viewport.width - self.tab_gap() * (count + 1.)) / count)
    }

    /// Between the rail's items, of which there are `items`. A window too low
    /// for all of them has them closer together, and below that the places
    /// scroll.
    pub fn rail_gap(&self, items: usize) -> Pixels {
        let gap = self.metrics.space_md();
        let room = self.viewport.height
            - self.title_row_height()
            - self.frame_top()
            - self.frame_gap()
            - self.metrics.hairline() * 2.;
        let needed = self.metrics.rail_target() * items as f32
            + gap * items.saturating_sub(1) as f32
            + self.metrics.space_sm() * 2.;
        if needed <= room {
            gap
        } else {
            self.metrics.space_xxs()
        }
    }

    /// Round ends when it is narrow, and the same corners when it is not.
    pub fn rail_radius(&self) -> Pixels {
        self.rail_capsule_compact() / 2.
    }

    /// Between the window's edge and what floats on its ground.
    pub fn frame_gap(&self) -> Pixels {
        if self.is_mobile() {
            Pixels::ZERO
        } else {
            self.metrics.space_md()
        }
    }

    /// The same at the top, where the title row already keeps the distance.
    pub fn frame_top(&self) -> Pixels {
        if self.title_row_height() > Pixels::ZERO {
            Pixels::ZERO
        } else {
            self.frame_gap()
        }
    }

    /// The corners of the window a conversation is in: around the corners of
    /// the message box that floats inside it.
    pub fn window_radius(&self) -> Pixels {
        self.metrics.composer_radius() + self.metrics.space_md()
    }

    /// What that window spends of the width on its margins and its outline.
    fn window_edges(&self) -> Pixels {
        if self.is_mobile() {
            Pixels::ZERO
        } else {
            (self.frame_gap() + self.metrics.hairline()) * 2.
        }
    }

    /// The title row, which a browser draws for itself.
    pub fn title_row_height(&self) -> Pixels {
        if cfg!(target_family = "wasm") {
            Pixels::ZERO
        } else if self.is_mobile() {
            self.metrics.title_row_height_compact()
        } else {
            self.metrics.title_row_height()
        }
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn title_logo_size(&self) -> Pixels {
        if self.is_mobile() {
            self.metrics.title_logo_compact()
        } else {
            self.metrics.title_logo()
        }
    }

    /// Before the logo: what centres it over the rail's icons.
    #[cfg(not(target_family = "wasm"))]
    pub fn title_logo_inset(&self) -> Pixels {
        if self.is_mobile() {
            self.metrics.space_lg()
        } else {
            self.frame_gap() + (self.rail_capsule_compact() - self.title_logo_size()) / 2.
        }
    }

    /// Where a card floating in the top right corner starts: below the title
    /// row, whose buttons stay in reach.
    pub fn card_top(&self) -> Pixels {
        self.metrics
            .space_xxl()
            .max(self.title_row_height() + self.metrics.space_md())
    }

    pub fn can_show_details(&self) -> bool {
        !self.is_mobile()
            && self.viewport.width - self.rail_width() - self.sidebar_width() - self.window_edges()
                >= self.metrics.details_width() + self.metrics.breakpoint_header_actions()
    }

    fn conversation_width(&self) -> Pixels {
        if self.is_mobile() {
            return self.viewport.width;
        }
        let details = if self.show_details && self.can_show_details() {
            self.metrics.details_width()
        } else {
            Pixels::ZERO
        };
        self.viewport.width
            - self.sidebar_width()
            - self.rail_width()
            - self.window_edges()
            - details
    }

    /// The conversation header. Taller than the sidebar's own header because
    /// it carries a subtitle — presence, member count, who is typing.
    pub fn header_height(&self) -> Pixels {
        if self.is_mobile() {
            self.metrics.mobile_header_height()
        } else {
            self.metrics.header_height()
        }
    }

    pub fn chat_item_height(&self) -> Pixels {
        self.metrics.chat_row_height()
    }

    pub fn avatar_size(&self) -> Pixels {
        self.metrics.avatar_row()
    }

    /// The composer's height.
    ///
    /// `InputAreaView` reads this rather than a constant of its own. The two
    /// used to disagree by 6px on mobile, and the composer drew itself into a
    /// shorter slot than it claimed.
    pub fn input_area_height(&self) -> Pixels {
        if self.is_mobile() {
            self.metrics.composer_height_mobile()
        } else {
            self.metrics.composer_height()
        }
    }

    pub fn max_bubble_width(&self) -> Pixels {
        let upper = match self.breakpoint {
            Breakpoint::Desktop => self.metrics.bubble_max_width(),
            Breakpoint::Tablet => self.metrics.bubble_max_width_compact(),
            Breakpoint::Mobile => (self.viewport.width * Self::MAX_BUBBLE_WIDTH_MOBILE_RATIO)
                .min(self.metrics.bubble_max_width_phone()),
        };
        let avatar = if self.beside_avatar {
            self.metrics.avatar_inline() + self.metrics.space_md()
        } else {
            Pixels::ZERO
        };
        upper.min(
            (self.conversation_width()
                - self.conversation_padding() * 2.0
                - self.bubble_inset
                - avatar)
                .max(Pixels::ZERO),
        )
    }

    pub fn max_media_size(&self) -> f32 {
        let upper = match self.breakpoint {
            Breakpoint::Desktop => self.metrics.media_max_size(),
            Breakpoint::Tablet => self.metrics.media_max_size_compact(),
            Breakpoint::Mobile => (self.viewport.width * Self::MAX_MEDIA_SIZE_MOBILE_RATIO)
                .min(self.metrics.media_max_size_compact()),
        };
        f32::from(upper.min(self.picture_room()))
    }

    /// The hover actions beside a bubble: the icons, or on a phone the largest
    /// strip of buttons.
    fn hover_actions_width(&self) -> Pixels {
        if self.is_mobile() {
            self.metrics.icon_button() * 3.0 + self.metrics.space_xxs() * 2.0
        } else {
            crate::components::message_bubble::gutter_width(self.metrics)
        }
    }

    /// The widest picture whose bubble fits its row. Words wrap when a narrow
    /// row squeezes their bubble; a picture would be cut off at the edge.
    fn picture_room(&self) -> Pixels {
        let metrics = &self.metrics;
        let avatar = if self.beside_avatar {
            metrics.avatar_inline() + metrics.space_md()
        } else {
            Pixels::ZERO
        };
        let row = self.conversation_width()
            - self.conversation_padding() * 2.0
            - self.hover_actions_width()
            - metrics.space_md()
            - avatar;
        let edges = (metrics.media_inset() + metrics.hairline()) * 2.0;
        (row.min(self.max_bubble_width()) - edges).max(Pixels::ZERO)
    }

    /// Inline video uses the conversation bubble, not the smaller photo tile.
    ///
    /// Photos stay at [`Self::max_media_size`]. A clip is the message, so it
    /// may grow to the padded bubble as long as that still fits the chat.
    pub fn max_video_size(&self) -> f32 {
        let padded = (self.max_bubble_width() - self.metrics.bubble_padding_x() * 2.0)
            .min(self.picture_room())
            .max(Pixels::ZERO);
        f32::from(padded).max(self.max_media_size())
    }

    /// A fixed sticker canvas, capped to the space beside the hover actions.
    /// Reserve the largest action strip so captions do not resize stickers.
    pub fn sticker_size(&self) -> f32 {
        let metrics = &self.metrics;
        let available = self.chat_area_width()
            - f32::from(
                self.conversation_padding() * 2.0 + self.hover_actions_width() + metrics.space_md(),
            );
        let content = available.min(f32::from(self.max_bubble_width()))
            - f32::from(metrics.bubble_padding_x() * 2.0);
        f32::from(metrics.sticker_size()).min(content.max(0.0))
    }

    pub fn chat_area_width(&self) -> f32 {
        f32::from(self.conversation_width())
    }

    pub fn message_list_width(&self) -> f32 {
        self.chat_area_width() - f32::from(self.padding()) * 2.0 - f32::from(self.gap())
    }

    /// The smallest comfortable pointer target. Touch needs more room than a
    /// mouse, so this is the floor every action in a header or composer is
    /// sized against.
    pub fn min_touch_target(&self) -> Pixels {
        if self.is_mobile() {
            self.metrics.touch_target()
        } else {
            self.metrics.icon_button()
        }
    }

    pub fn icon_button_size(&self) -> Pixels {
        if self.is_mobile() {
            self.metrics.touch_target()
        } else {
            self.metrics.icon_button()
        }
    }

    pub fn padding(&self) -> Pixels {
        if self.is_mobile() {
            self.metrics.space_lg()
        } else {
            self.metrics.space_xl()
        }
    }

    /// The conversation's own gutter, which is wider than a panel's padding.
    ///
    /// A bubble is a shape with an edge, and an edge sitting 16px from the
    /// window reads as clipped rather than placed. The timeline gets room on
    /// both sides for the same reason it gets room above the composer: this
    /// is the surface the reader spends their time in.
    pub fn conversation_padding(&self) -> Pixels {
        if self.is_mobile() {
            self.metrics.space_lg()
        } else {
            self.metrics.space_xxxl()
        }
    }

    /// Breathing room at the head and foot of the timeline.
    ///
    /// Without it the newest message sits on the composer and the oldest
    /// under the header, which is what made the whole pane read as crowded.
    pub fn conversation_gap(&self) -> Pixels {
        self.metrics.space_xl()
    }

    #[expect(
        dead_code,
        reason = "one vocabulary for the layout, whether or not every word is spoken today"
    )]
    pub fn padding_small(&self) -> Pixels {
        if self.is_mobile() {
            self.metrics.space_md()
        } else {
            self.metrics.space_lg()
        }
    }

    pub fn gap(&self) -> Pixels {
        if self.is_mobile() {
            self.metrics.space_md()
        } else {
            self.metrics.space_lg()
        }
    }
}

#[cfg(test)]
mod sticker_tests {
    use super::*;
    use crate::theme::metrics::Density;
    use gpui::{px, size};

    #[test]
    fn intermediate_rail_width_is_used_for_wrapping_and_sidebar_constraints() {
        for width in [880., 1140., 1440.] {
            let base = ResponsiveLayout::new(
                size(px(width), px(704.)),
                MobilePanel::Chat,
                Metrics::default(),
            );
            for expanded in [true, false] {
                for fraction in [0., 0.2, 0.5, 0.85, 1.] {
                    let layout = base.with_rail(expanded).with_rail_fraction(fraction);
                    let occupied = layout.sidebar_width()
                        + layout.rail_width()
                        + layout.window_edges()
                        + px(layout.message_list_width())
                        + layout.padding() * 2.
                        + layout.gap();
                    assert!((f32::from(occupied) - width).abs() < 0.01);
                    assert_eq!(
                        layout.rail_width(),
                        base.with_rail(!expanded)
                            .with_rail_fraction(fraction)
                            .rail_width()
                    );
                }
            }
        }
    }

    #[test]
    fn every_tab_of_a_phone_fits() {
        for width in [320., 390., 444., 700.] {
            for items in [8, 9, 11] {
                let layout = ResponsiveLayout::new(
                    size(px(width), px(800.)),
                    MobilePanel::ChatList,
                    Metrics::default(),
                );
                let used =
                    layout.tab_target(items) * items as f32 + layout.tab_gap() * (items + 1) as f32;
                assert!(
                    used <= px(width + 0.5),
                    "{items} tabs take {used:?} of {width}"
                );
            }
        }
    }

    #[test]
    fn the_rail_closes_up_in_a_low_window() {
        let metrics = Metrics::default();
        let step = |height: f32, items| {
            let layout =
                ResponsiveLayout::new(size(px(1000.), px(height)), MobilePanel::ChatList, metrics);
            metrics.rail_target() + layout.rail_gap(items)
        };
        assert_eq!(step(860., 10), metrics.scaled(52.));
        assert_eq!(step(650., 10), metrics.scaled(52.));
        assert_eq!(step(480., 10), metrics.scaled(46.));
        // One more item needs one more step.
        assert_eq!(step(650., 12), metrics.scaled(46.));
    }

    #[test]
    fn snapped_layout_preserves_the_conversation_and_hides_details_before_it_clips() {
        let metrics = Metrics::default();
        let wide = ResponsiveLayout::new(size(px(1440.0), px(850.0)), MobilePanel::Chat, metrics)
            .with_panes(Some(28.0), true);
        assert!(wide.can_show_details());
        assert_eq!(wide.sidebar_width(), px(28.0 * metrics.rem_size()));
        assert_eq!(
            px(wide.chat_area_width())
                + wide.sidebar_width()
                + wide.rail_width()
                + wide.window_edges()
                + metrics.details_width(),
            wide.viewport().width
        );

        let snapped = ResponsiveLayout::new(size(px(740.0), px(450.0)), MobilePanel::Chat, metrics)
            .with_panes(Some(28.0), true);
        assert!(!snapped.can_show_details());
        assert!(snapped.show_sidebar() && snapped.show_chat_area());
        assert!(px(snapped.chat_area_width()) >= metrics.breakpoint_header_actions());

        let narrow = ResponsiveLayout::new(size(px(320.0), px(280.0)), MobilePanel::Chat, metrics)
            .with_panes(Some(28.0), true);
        assert!(narrow.show_back_button());
        assert!(!narrow.show_sidebar());
        assert_eq!(narrow.chat_area_width(), 320.0);
        assert!(narrow.max_media_size() <= narrow.message_list_width());
        assert!(narrow.max_video_size() >= narrow.max_media_size());
        assert!(narrow.max_video_size() <= f32::from(narrow.max_bubble_width()));
    }

    #[test]
    fn a_narrow_window_limits_the_list_but_not_the_width_it_was_given() {
        let metrics = Metrics::default();
        let at = |width: f32, wish| {
            ResponsiveLayout::new(size(px(width), px(850.0)), MobilePanel::Chat, metrics)
                .with_panes(Some(wish), false)
        };
        let wide = at(1600.0, 20.0);
        let wish = wide.dragged_sidebar_rem(px(500.0));
        assert_eq!(at(1600.0, wish).sidebar_width(), px(500.0));
        assert!(at(740.0, wish).sidebar_width() < px(500.0));
        assert_eq!(at(1600.0, wish).sidebar_width(), px(500.0));

        // Dragged past either end, it is the width on screen that counts.
        for beyond in [-300.0, 3000.0] {
            let wish = at(900.0, 20.0).dragged_sidebar_rem(px(beyond));
            let shown = at(900.0, wish).sidebar_width();
            assert!((f32::from(shown) / metrics.rem_size() - wish).abs() < 0.001);
        }
    }

    #[test]
    fn a_bubble_beside_an_avatar_stays_inside_the_gutter() {
        let metrics = Metrics::default();
        for width in [320., 400., 700., 900., 960., 1400.] {
            let layout =
                ResponsiveLayout::new(size(px(width), px(900.0)), MobilePanel::Chat, metrics);
            let beside = layout.with_sender_avatar();
            assert!(beside.max_bubble_width() <= layout.max_bubble_width());
            let row = beside.max_bubble_width() + metrics.avatar_inline() + metrics.space_md();
            let room = px(layout.chat_area_width()) - layout.conversation_padding() * 2.0;
            assert!(row <= room + px(0.01), "{row:?} in {room:?} at {width}");
        }
    }

    #[test]
    fn a_picture_and_its_bubble_fit_the_row_beside_the_actions() {
        for rem in [12.0, 16.0, 24.0] {
            let metrics = Metrics::new(rem, Density::Comfortable);
            for width in [320., 400., 620., 700., 900., 1400.] {
                let direct =
                    ResponsiveLayout::new(size(px(width), px(900.0)), MobilePanel::Chat, metrics);
                for (layout, avatar) in [
                    (direct, Pixels::ZERO),
                    (
                        direct.with_sender_avatar(),
                        metrics.avatar_inline() + metrics.space_md(),
                    ),
                ] {
                    let widest = layout.max_video_size().max(layout.max_media_size());
                    if widest == 0.0 {
                        continue;
                    }
                    let bubble = px(widest) + metrics.media_inset() * 2.0;
                    assert!(bubble <= layout.max_bubble_width());
                    let row = bubble + avatar + metrics.space_md() + layout.hover_actions_width();
                    let room = px(layout.chat_area_width()) - layout.conversation_padding() * 2.0;
                    assert!(row <= room, "{row:?} in {room:?} at {width}, rem {rem}");
                }
            }
        }
    }

    #[test]
    fn inline_video_uses_the_bubble_and_stays_inside_the_chat() {
        let metrics = Metrics::new(16.0, Density::Comfortable);
        let wide = ResponsiveLayout::new(size(px(1400.0), px(900.0)), MobilePanel::Chat, metrics);
        assert!(wide.max_video_size() > wide.max_media_size());
        assert!(wide.max_video_size() <= f32::from(wide.max_bubble_width()));
        assert!(wide.max_video_size() <= wide.message_list_width());
    }

    #[test]
    fn choosing_messages_leaves_room_for_the_check_circle() {
        let metrics = Metrics::new(16.0, Density::Comfortable);
        let mark = metrics.selection_mark() + metrics.space_md();
        for width in [340.0, 820.0] {
            let layout =
                ResponsiveLayout::new(size(px(width), px(800.0)), MobilePanel::Chat, metrics);
            let room = px(layout.chat_area_width()) - layout.conversation_padding() * 2.0;
            assert!(layout.with_selection_marks().max_bubble_width() + mark <= room);
        }

        // Where the pane is wide the bubbles do not change width.
        let wide = ResponsiveLayout::new(size(px(1400.0), px(900.0)), MobilePanel::Chat, metrics);
        assert_eq!(
            wide.with_selection_marks().max_bubble_width(),
            wide.max_bubble_width()
        );
    }

    #[test]
    fn sticker_canvas_follows_zoom_and_fits_narrow_conversations() {
        for rem in [10.0, 16.0, 24.0, 32.0] {
            for density in Density::ALL {
                let metrics = Metrics::new(rem, density);
                let wide =
                    ResponsiveLayout::new(size(px(2400.0), px(1600.0)), MobilePanel::Chat, metrics);
                assert_eq!(wide.sticker_size(), 160.0 * rem / 16.0);
                for width in [280.0, 400.0, 600.0, 700.0, 900.0, 1200.0] {
                    let layout = ResponsiveLayout::new(
                        size(px(width), px(800.0)),
                        MobilePanel::Chat,
                        metrics,
                    );
                    let canvas = layout.sticker_size();
                    assert!(canvas.is_finite() && canvas >= 0.0);
                    assert!(canvas <= f32::from(metrics.sticker_size()));
                    assert!(canvas <= f32::from(layout.max_bubble_width()));
                    if canvas > 0.0 {
                        assert!(
                            canvas
                                + f32::from(
                                    metrics.bubble_padding_x() * 2.0
                                        + layout.conversation_padding() * 2.0
                                        + layout.hover_actions_width()
                                        + metrics.space_md(),
                                )
                                <= layout.chat_area_width() + 0.001
                        );
                    }
                }
            }
        }
    }
}
