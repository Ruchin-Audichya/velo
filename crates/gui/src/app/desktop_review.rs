//! Desktop rendering fixture with synthetic chats. No daemon connection.
use super::*;
use crate::theme::{self, Preset, ThemeSettings};
use gpui::{Bounds, WindowBounds, WindowOptions, px, size};

#[test]
#[ignore = "interactive GPUI review using synthetic chats"]
fn synthetic_desktop() {
    assert_eq!(
        std::env::var("VELO_VISUAL_REVIEW").as_deref(),
        Ok("synthetic")
    );
    let application = crate::platform::application().with_assets(crate::assets::Assets);
    crate::platform::run(application, |cx| {
        crate::platform::fonts(cx);
        gpui_component::init(cx);
        theme::init(cx);
        init_app_bindings(cx);
        let preset = if std::env::var_os("VELO_REVIEW_LIGHT").is_some() {
            Preset::ClassicLight
        } else {
            Preset::ClassicDark
        };
        theme::install(
            ThemeSettings {
                preset,
                palette: preset.palette(),
                ..Default::default()
            },
            cx,
        );
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1140.), px(704.)),
                cx,
            ))),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("Velo synthetic review".into()),
                ..gpui_component::TitleBar::title_bar_options()
            }),
            ..Default::default()
        };
        cx.open_window(options, |window,cx| {
            let app=cx.new(WhatsAppApp::new);
            app.update(cx,|app,cx| {
                app.app_state=AppState::Connected;
                app.destination=Destination::Chats;
                app.set_modal_window(window.window_handle());
                let now=wacore::time::now_utc();
                for (i,(name,last)) in [("Mira","See you at the studio!"),("North Loop","The map looks good."),("Studio Eight","New sketches are ready."),("Kai","Can you bring the camera?"),("Weekend hikes","Two more seats left"),("Arun","Sent the guest list"),("Design notes","Try the blue version"),("Book club","Saturday works for me.")].into_iter().enumerate(){
                    let jid=format!("fixture{i}@example.invalid");
                    let mut chat=Chat::new(jid.clone());
                    chat.name=name.to_owned();
                    let texts=if i==0 {vec!["How is the exhibition coming along?", "Almost ready! We finished hanging the prints this morning.", "I can help with the lighting. What time should I arrive?", "Around four would be perfect. The sun comes through the west windows just before five.", "Great, I’ll bring the small tripod.", "Thank you! I’ll leave the side door open.",last]}else{vec![last]};
                    for (j,body) in texts.into_iter().enumerate(){
                        let id=format!("review-{i}-{j}");
                        let mut msg=if j%2==0{ChatMessage::new_incoming(id,jid.clone(),body.into())}else{ChatMessage::new_outgoing(id,body.into())};
                        msg.timestamp=now-chrono::TimeDelta::minutes(8+i as i64*15-j as i64);
                        chat.add_message(msg);
                    }
                    chat.unread_count=if i==1||i==4{2}else{0};
                    app.chats.push(Arc::new(chat));
                }
                app.select_chat("fixture0@example.invalid".into(),ChatOpen::ToCompose,window,cx);
            });
            window.activate_window();
            cx.new(|cx| gpui_component::Root::new(app,window,cx))
        }).expect("review window");
        cx.activate(true);
    });
}
