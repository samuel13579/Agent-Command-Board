//! Tray icon: shows how many things wait for the user; click to open the window.

use crate::state::AppState;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Open Agent Command Board", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit (asks first if agents are running)", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let mut b = TrayIconBuilder::with_id("main").tooltip(acb_core::APP_NAME).menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.on_menu_event(|app, e| match e.id.as_ref() {
        "show" => show_main(app),
        "quit" => crate::request_quit(app),
        _ => {}
    })
    .on_tray_icon_event(|tray, e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            show_main(tray.app_handle());
        }
    })
    .build(app)?;
    Ok(())
}

pub fn update(app: &AppHandle) {
    let st = app.state::<AppState>();
    let s = st.settings();
    let n: usize = s.home().boards().iter().map(|b| crate::boards::summary_of(&st, b).attention).sum::<usize>() + crate::pty::attention_count(&st);
    if let Some(t) = app.tray_by_id("main") {
        let tip = if n == 0 { acb_core::APP_NAME.to_string() } else { format!("{} - {n} waiting for you", acb_core::APP_NAME) };
        let _ = t.set_tooltip(Some(tip));
    }
}
