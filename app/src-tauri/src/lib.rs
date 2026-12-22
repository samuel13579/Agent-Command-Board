//! Agent Command Board desktop app: a Tauri shell around `acb-core`.

mod boards;
mod chat;
mod config;
mod dispatching;
mod library_cmds;
mod pasted;
mod plan;
mod poller;
mod preview;
mod pty;
mod state;
mod tray;

use boards::{err, Res};
use state::AppState;
use tauri::{Manager, WindowEvent};

/// Opens the OS terminal in a folder (for people who prefer their own terminal).
#[tauri::command]
fn open_os_terminal(cwd: String) -> Res<String> {
    let (program, args) = pty::shell();
    acb_core::terminal::open_external(std::path::Path::new(&cwd), &program, &args, &Default::default(), "shell").map_err(err)
}

#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    request_quit(&app);
}

/// One close question at a time (clicking X twice must not stack dialogs).
static ASKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const MOVE: &str = "Move them to terminal windows";
const STOP: &str = "Stop them and quit";

/// Quitting stops every terminal tab. With agents still running, ask first: move them to their own terminal
/// windows (they pick up the same conversation there), stop them, or don't quit.
pub fn request_quit(app: &tauri::AppHandle) {
    use std::sync::atomic::Ordering;
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult};
    let agents = pty::running_agents(&app.state::<AppState>());
    if agents.is_empty() {
        pty::kill_all(&app.state::<AppState>());
        app.exit(0);
        return;
    }
    if ASKING.swap(true, Ordering::SeqCst) {
        return;
    }
    tray::show_main(app);
    let names: Vec<String> = agents.iter().map(|a| format!("  - {} ({})", a.title, a.cwd)).collect();
    let msg = format!(
        "{} agent{} still working in the app's terminal tabs:\n\n{}\n\nClosing the app stops them.\n\n\
         {MOVE}: each one is saved and started again in its own terminal window, picking up the same conversation.\n\
         {STOP}: end them now.\nCancel: keep the app open.",
        agents.len(),
        if agents.len() == 1 { " is" } else { "s are" },
        names.join("\n")
    );
    let app2 = app.clone();
    let mut d = app.dialog().message(msg).title("Agents are still running").kind(MessageDialogKind::Warning).buttons(MessageDialogButtons::YesNoCancelCustom(MOVE.into(), STOP.into(), "Cancel".into()));
    if let Some(w) = app.get_webview_window("main") {
        d = d.parent(&w);
    }
    d.show_with_result(move |r| {
        ASKING.store(false, Ordering::SeqCst);
        let st = app2.state::<AppState>();
        let choice = match r {
            MessageDialogResult::Yes => MOVE,
            MessageDialogResult::No => STOP,
            MessageDialogResult::Custom(ref c) if c == MOVE || c == STOP => if c == MOVE { MOVE } else { STOP },
            _ => return,
        };
        if choice == MOVE {
            for line in pty::pop_out_all(&st) {
                eprintln!("{line}");
            }
        }
        pty::kill_all(&st);
        app2.exit(0);
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show_main(app)))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .register_uri_scheme_protocol("preview", |ctx, req| preview::handle(ctx.app_handle(), req))
        .manage(AppState::new())
        .setup(|app| {
            let h = app.handle().clone();
            if let Some(message) = &app.state::<AppState>().settings_warning {
                use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
                app.dialog().message(message.clone()).title("Settings recovery").kind(MessageDialogKind::Warning).show(|_| {});
            }
            if let Err(e) = tray::create(&h) {
                eprintln!("tray: {e}");
            }
            let s = app.state::<AppState>().settings();
            if s.start_minimized && std::env::args().any(|a| a == "--minimized") {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
            // Board tools that call a program that has moved or was renamed get the right one again.
            for b in s.home().boards() {
                let _ = dispatching::ensure_tool(&s, &b);
            }
            // Detection runs in the background so the window opens at once.
            let h2 = h.clone();
            std::thread::spawn(move || {
                h2.state::<AppState>().detect(false);
                let _ = tauri::Emitter::emit(&h2, "detected", ());
            });
            poller::start(h);
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                let st = w.state::<AppState>();
                api.prevent_close();
                if st.settings().close_to_tray && w.app_handle().tray_by_id("main").is_some() {
                    // Agents keep running: the app lives on in the tray.
                    let _ = w.hide();
                } else {
                    request_quit(w.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            open_os_terminal,
            quit_app,
            boards::list_boards,
            boards::board_view,
            boards::post,
            boards::rate,
            boards::new_board,
            boards::save_board_config,
            boards::new_sub_board,
            boards::track_record,
            boards::claim_summary,
            config::app_info,
            config::get_settings,
            config::save_settings,
            config::detect,
            config::last_detect,
            config::list_adapters,
            config::list_models,
            config::test_server,
            config::link_server,
            config::remove_adapter,
            config::adapter_text,
            config::save_adapter_text,
            config::paid_lines,
            dispatching::preview_prompt,
            dispatching::paid_check,
            dispatching::dispatch,
            dispatching::cancel_plan,
            dispatching::run_request,
            dispatching::demo_setup,
            library_cmds::list_skills,
            library_cmds::read_skill,
            library_cmds::save_skill,
            library_cmds::delete_skill,
            library_cmds::import_skill,
            library_cmds::install_skill,
            library_cmds::list_notes,
            library_cmds::save_note,
            library_cmds::delete_note,
            library_cmds::list_templates,
            library_cmds::get_template,
            library_cmds::save_template,
            library_cmds::reset_template,
            library_cmds::save_rule,
            library_cmds::render_template,
            library_cmds::resolve_board_links,
            library_cmds::preview_file,
            pasted::save_pasted_image,
            pasted::take_screenshot,
            pty::pty_spawn,
            pty::pty_shell,
            pty::pty_write,
            pty::pty_resize,
            pty::pty_kill,
            pty::pty_pop_out,
            pty::pty_list,
            pty::pty_scrollback,
            chat::chat_send,
            plan::plan_ask,
            chat::chat_stop,
            chat::chat_save,
            chat::chat_list,
            chat::chat_load,
            chat::chat_delete,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Agent Command Board");
}
