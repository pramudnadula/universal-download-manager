#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

use tauri::{
    Emitter, Manager, RunEvent, WindowEvent,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};
use udm_core::DownloadState;
use udm_engine::Tuning;
use udm_link::server::Link;
use udm_service::{Service, Store};

fn show(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn is_busy(s: &Service) -> bool {
    s.list().is_ok_and(|l| l.iter().any(|d| matches!(d.state, DownloadState::Running | DownloadState::Processing)))
}

fn main() {
    let app = tauri::Builder::default()
        // Must be first: two copies must never write to one database.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // Tests can use a separate folder, so they never touch real data.
            let data = match std::env::var_os("UDM_DATA_DIR") {
                Some(d) => d.into(),
                // The browser's host program uses the same function to find the app.
                None => udm_link::data_dir().map_or_else(|| app.path().app_data_dir(), Ok)?,
            };
            std::fs::create_dir_all(&data)?;
            let downloads = match std::env::var_os("UDM_DOWNLOAD_DIR") {
                Some(d) => d.into(),
                None => app.path().download_dir()?,
            };
            let store = Store::open(&data.join("udm.db"))?;
            let service =
                tauri::async_runtime::block_on(async { Service::start(store, &downloads, Tuning::default()) })?;
            service.use_tools(&data.join("tools"))?;
            let mut events = service.events();
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                use tokio::sync::broadcast::error::RecvError;
                loop {
                    let sent = match events.recv().await {
                        Ok(e) => handle.emit("udm", e),
                        // The window missed events, so it must load the list again.
                        Err(RecvError::Lagged(_)) => handle.emit("udm-reload", ()),
                        Err(RecvError::Closed) => return,
                    };
                    if let Err(e) = sent {
                        eprintln!("could not update the window: {e}");
                    }
                }
            });
            // Without the browser link, the rest of the app still works.
            let link = tauri::async_runtime::block_on(async { Link::start(service.clone(), &data.join("link.sock")) });
            let link = link.inspect_err(|e| eprintln!("the browser link is off: {e}")).ok();
            if let Some(l) = &link {
                let mut changes = l.changes();
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    while !matches!(changes.recv().await, Err(tokio::sync::broadcast::error::RecvError::Closed)) {
                        let _ = handle.emit("udm-link", ());
                    }
                });
            }
            app.manage(commands::Browsers(link));
            app.manage(commands::PendingRules::default());
            app.manage(service);

            let open = MenuItem::with_id(app, "open", "Open", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let mut tray =
                TrayIconBuilder::new().menu(&Menu::with_items(app, &[&open, &quit])?).on_menu_event(|app, e| {
                    match e.id().as_ref() {
                        "open" => show(app),
                        "quit" => app.exit(0),
                        _ => {}
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps running downloads alive in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event
                && is_busy(&window.state::<Service>())
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_downloads,
            commands::add_download,
            commands::list_options,
            commands::describe_site,
            commands::open_official,
            commands::pause_download,
            commands::resume_download,
            commands::cancel_download,
            commands::remove_download,
            commands::replace_link,
            commands::set_priority,
            commands::set_download_schedule,
            commands::open_download,
            commands::reveal_download,
            commands::open_library_item,
            commands::get_settings,
            commands::save_settings,
            commands::list_destinations,
            commands::choose_destination,
            commands::list_library,
            commands::list_schedules,
            commands::save_schedule,
            commands::delete_schedule,
            commands::list_category_rules,
            commands::save_category_rules,
            commands::browser_state,
            commands::connect_browser,
            commands::disconnect_browser,
            commands::decide_extension,
            commands::revoke_extension,
            commands::list_rules,
            commands::choose_rules,
            commands::install_rules,
            commands::enable_rules,
            commands::remove_rules,
            commands::get_assistant,
            commands::set_assistant,
            commands::remove_assistant,
            commands::allow_assistant_data,
            commands::explain_failure,
            commands::suggest_name,
            commands::website_tools,
            commands::turn_website_tools,
            commands::update_website_tools,
        ])
        .build(tauri::generate_context!())
        .expect("the app could not start");

    app.run(|app, event| match event {
        // Save every running download before the process ends.
        RunEvent::Exit => {
            let service = app.state::<Service>().inner().clone();
            tauri::async_runtime::block_on(async move { service.shutdown().await });
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show(app),
        _ => {}
    });
}
