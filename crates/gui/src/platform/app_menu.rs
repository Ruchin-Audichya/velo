//! The menu bar at the top of a Mac's screen.
//!
//! macOS looks a shortcut such as Command-M up in the menus, and System
//! Settings can only change shortcuts that are in one. Elsewhere there is no
//! such bar, and the window's own title strip has these buttons.

use gpui::{App, Menu, MenuItem};

gpui::actions!(app_menu, [HideVelo, MinimizeWindow, QuitVelo]);

/// Put Velo's menus in the bar, in the language shown now.
#[cfg(target_os = "macos")]
pub fn install(cx: &mut App) {
    use gpui::KeyBinding;

    cx.bind_keys([
        KeyBinding::new("cmd-h", HideVelo, None),
        KeyBinding::new("cmd-m", MinimizeWindow, None),
        KeyBinding::new("cmd-q", QuitVelo, None),
    ]);
    listen(cx);
    cx.set_menus(menus());
}

#[cfg(not(target_os = "macos"))]
pub fn install(_: &mut App) {}

/// Write the menus again after the language changed.
pub fn retitle(cx: &mut App) {
    if cfg!(target_os = "macos") {
        cx.set_menus(menus());
    }
}

#[cfg(any(target_os = "macos", test))]
fn listen(cx: &mut App) {
    cx.on_action(|_: &HideVelo, cx| cx.hide());
    cx.on_action(|_: &MinimizeWindow, cx| {
        if let Some(window) = cx.active_window() {
            let _ = window.update(cx, |_, window, _| window.minimize_window());
        }
    });
    // The window only. The background service keeps receiving messages, and
    // its own icon in the menu bar is what ends it.
    cx.on_action(|_: &QuitVelo, cx| cx.quit());
}

fn menus() -> Vec<Menu> {
    vec![
        Menu::new("Velo").items([
            MenuItem::action(crate::tr!(MenuHideVelo), HideVelo),
            MenuItem::separator(),
            MenuItem::action(crate::tr!(MenuQuitVelo), QuitVelo),
        ]),
        Menu::new(crate::tr!(MenuWindow))
            .items([MenuItem::action(crate::tr!(MenuMinimize), MinimizeWindow)]),
    ]
}

#[cfg(test)]
mod tests {
    use super::{MinimizeWindow, listen, menus};

    #[test]
    fn the_bar_offers_quit_and_minimize() {
        let names: Vec<String> = menus()
            .into_iter()
            .flat_map(|menu| menu.items)
            .filter_map(|item| match item {
                gpui::MenuItem::Action { name, .. } => Some(name.to_string()),
                _ => None,
            })
            .collect();
        assert!(names.contains(&crate::tr!(MenuQuitVelo).to_string()));
        assert!(names.contains(&crate::tr!(MenuMinimize).to_string()));
    }

    #[gpui::test]
    fn minimizing_without_a_window_is_quiet(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            listen(cx);
            cx.dispatch_action(&MinimizeWindow);
        });
    }
}
