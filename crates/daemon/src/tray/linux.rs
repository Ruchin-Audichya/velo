//! StatusNotifierItem tray, via ksni.

use std::sync::{Arc, LazyLock};

use anyhow::{Context, Result};
use ksni::{
    Category, Handle, Icon, MenuItem, Status, ToolTip, Tray as KsniTray, TrayMethods,
    menu::StandardItem,
};

use super::TrayHub;
use crate::state::TrayState;

mod messages;
pub(crate) use messages::deliver;

// A named icon takes precedence over a pixmap on some hosts. Advertise
// only the actual artwork so the portable build also has a logo without
// requiring an installed icon theme. Decode and resize once per process.
static LOGO: LazyLock<Icon> = LazyLock::new(|| {
    let png = include_bytes!("../../../../packaging/linux/io.github.RuchinAudichya.Velo.png");
    let mut data = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .expect("the packaged Velo logo is a PNG")
        .resize_exact(48, 48, image::imageops::FilterType::Lanczos3)
        .into_rgba8()
        .into_raw();
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1); // SNI uses network-order ARGB.
    }
    Icon {
        width: 48,
        height: 48,
        data,
    }
});

fn logo(state: &TrayState) -> Icon {
    let mut icon = LOGO.clone();
    if !state.connected {
        for pixel in icon.data.as_chunks_mut::<4>().0 {
            let grey = (u16::from(pixel[1]) + 2 * u16::from(pixel[2]) + u16::from(pixel[3])) / 4;
            pixel[1..].fill(grey as u8);
        }
    } else if state.shown_unread() > 0 {
        // Keyline keeps the unread marker visible over a custom panel.
        for (i, pixel) in icon.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let dx = (i % 48) as i32 - 38;
            let dy = (i / 48) as i32 - 9;
            match dx * dx + dy * dy {
                0..=49 => pixel.copy_from_slice(&[255, 232, 64, 82]),
                50..=81 => pixel.copy_from_slice(&[255; 4]),
                _ => {}
            }
        }
    }
    icon
}

/// The icon's model. ksni renders from this; the daemon updates it.
struct Item {
    state: TrayState,
    /// Held so the menu and the icon can publish. The tray is otherwise a
    /// pure observer; its menu items and a click on it are the one place it
    /// speaks back — and the one thing it asks, whether a window is
    /// attached, is what the first item is named from.
    hub: Arc<TrayHub>,
    /// What a click on the icon does, and when the last one was: a double
    /// click arrives as two, and the second must not undo the first.
    click: crate::window::Toggle,
}

impl Item {
    /// The count the icon and the tooltip both speak from: [`TrayState`]'s
    /// own answer, so this tray cannot disagree with any other about what is
    /// unread.
    fn unread(&self) -> u32 {
        self.state.shown_unread()
    }
}

impl KsniTray for Item {
    /// What kind of thing the icon is. Hosts group by this and some only
    /// honour an attention state for a communications item, which is exactly
    /// the state below.
    fn category(&self) -> Category {
        Category::Communications
    }

    fn id(&self) -> String {
        // Stable across restarts so the host can keep the icon's position.
        "velo".into()
    }

    fn title(&self) -> String {
        "Velo".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![logo(&self.state)]
    }

    /// Unread mail is what the status is for: a host is asked to emphasise
    /// the icon, and one that hides passive items keeps this one visible.
    fn status(&self) -> Status {
        if self.unread() > 0 {
            Status::NeedsAttention
        } else {
            Status::Active
        }
    }

    /// The icon a host swaps to under [`Status::NeedsAttention`]. Read only
    /// in that state, so it can be unconditional.
    fn attention_icon_pixmap(&self) -> Vec<Icon> {
        self.icon_pixmap()
    }

    /// A click on the icon. The host sends this for a left click, and what
    /// it means depends on what is up: away if there is a window, up if
    /// there is not. The daemon has no window, so both are requests — see
    /// `crate::window::Toggle`, which is also what keeps a double click,
    /// which arrives as two of these, from hiding and then reopening.
    fn activate(&mut self, _x: i32, _y: i32) {
        self.click.click_every(self.hub.hubs());
    }

    /// The host is about to open the menu.
    ///
    /// Nothing to do, and the method exists to say so: ksni re-reads
    /// [`Self::menu`] before showing it only when this is implemented, and
    /// the first item below is named from whether a window is attached — a
    /// fact the tray is otherwise told nothing about, since it follows the
    /// hub's `TrayState` and a window attaching moves none of it. Without
    /// this the label would be whatever was true at the last unread count.
    fn menu_about_to_show(&mut self) {}

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            icon_pixmap: self.icon_pixmap(),
            // The words are the hub's, shared with every other tray: the
            // count rides in the title too, since a host that renders only
            // the first line of a tooltip is otherwise told nothing.
            title: self.state.title(),
            description: self.state.description(),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        // One item, named for what it would do rather than a fixed pair: the
        // menu is read when the host opens it (`menu_about_to_show`), so the
        // label follows the window. Each label does only what it says — Open
        // raises, Hide asks to go — rather than both toggling, so a label a
        // host showed stale can at worst do nothing, never the opposite.
        let window = if self.hub.windows_attached() {
            StandardItem {
                label: "Hide".into(),
                // A request, like Open: the daemon owns no window, and the
                // front end decides what going away means for it. See
                // `crate::window::hide`.
                activate: Box::new(|item: &mut Self| {
                    item.hub.hide();
                }),
                ..Default::default()
            }
        } else {
            StandardItem {
                label: "Open".into(),
                // The daemon has no window, so this is a request passed
                // through to whoever has one — and a front end started for it
                // when nobody is attached, which is the state the tray is
                // most often clicked in. See `crate::window::show`.
                activate: Box::new(|item: &mut Self| {
                    item.hub.show();
                }),
                ..Default::default()
            }
        };
        vec![
            window.into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                // The daemon owns shutdown, so the menu asks rather than
                // exits: tearing the process down from a D-Bus callback would
                // skip the session teardown.
                activate: Box::new(|_: &mut Self| {
                    // Asks; `main` is what acts. Stopping the process from a
                    // D-Bus callback would skip the session teardown.
                    crate::shutdown::request("tray menu");
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

/// A live ksni item, updated through its handle.
struct LinuxTray {
    handle: Handle<Item>,
}

#[async_trait::async_trait]
impl super::Tray for LinuxTray {
    async fn update(&mut self, state: &TrayState) {
        let state = state.clone();
        // Awaited rather than spawned: the watcher calls this in order, and
        // letting each D-Bus update race the next allows an older state to
        // land last and stick.
        self.handle
            .update(move |item: &mut Item| item.state = state)
            .await;
    }
}

pub async fn start(hub: Arc<TrayHub>) -> Result<Box<dyn super::Tray>> {
    messages::start();
    let item = Item {
        state: TrayState {
            connected: false,
            unread: 0,
        },
        hub,
        click: crate::window::Toggle::default(),
    };
    // Login can launch velod before GNOME's indicator extension. Keep
    // the watcher subscription alive so ksni registers when it appears.
    let handle = item
        .assume_sni_available(true)
        .spawn()
        .await
        .context("registering a StatusNotifierItem (is a tray host running?)")?;
    Ok(Box::new(LinuxTray { handle }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An icon over a state, with the two things the tray speaks back
    /// through left at their defaults — nothing below asks them anything.
    fn item(connected: bool, unread: u32) -> Item {
        Item {
            state: TrayState { connected, unread },
            hub: TrayHub::new(crate::account::AccountRegistry::new()),
            click: crate::window::Toggle::default(),
        }
    }

    /// The report this comes from: messages waiting, and an icon that looked
    /// exactly like an idle one. The tooltip knew; nothing a glance reaches
    /// did.
    #[test]
    fn unread_reaches_the_icon_itself() {
        let idle = item(true, 0);
        let waiting = item(true, 3);

        assert_ne!(
            waiting.icon_pixmap()[0].data,
            idle.icon_pixmap()[0].data,
            "an icon with something to read must not look like one without"
        );
        assert_eq!(idle.icon_pixmap()[0].data, LOGO.data);
        assert_eq!(LOGO.data.len(), 48 * 48 * 4);
        assert_eq!(waiting.status(), Status::NeedsAttention);
        assert_eq!(
            waiting.attention_icon_pixmap()[0].data,
            waiting.icon_pixmap()[0].data,
            "a host honouring the status and one ignoring it must show the same icon"
        );
        assert_eq!(idle.status(), Status::Active);
    }

    /// A count nothing is refreshing is not news. The connection is what the
    /// icon has to say then, and the tooltip already agreed.
    #[test]
    fn a_disconnected_icon_says_the_connection_and_not_a_stale_count() {
        let offline = item(false, 3);

        assert_eq!(
            offline.icon_pixmap()[0].data,
            item(false, 0).icon_pixmap()[0].data
        );
        assert_ne!(offline.icon_pixmap()[0].data, LOGO.data);
        assert_eq!(offline.status(), Status::Active);
        assert_eq!(offline.tool_tip().description, "Disconnected");
        assert_eq!(offline.tool_tip().title, "Velo");
    }

    /// The number itself has nowhere on the icon to live: SNI carries no
    /// badge, so the tooltip is where it is said — in the title as well as
    /// the description, since a host may render only the first line.
    #[test]
    fn the_tooltip_carries_the_count() {
        assert_eq!(item(true, 0).tool_tip().title, "Velo");
        assert_eq!(item(true, 1).tool_tip().title, "Velo (1)");
        assert_eq!(item(true, 1).tool_tip().description, "1 unread message");
        assert_eq!(item(true, 4).tool_tip().description, "4 unread messages");
        assert_eq!(
            item(true, 4).tool_tip().icon_pixmap[0].data,
            item(true, 4).icon_pixmap()[0].data,
            "a tooltip that draws an icon draws the one being shown"
        );
    }
}
