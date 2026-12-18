#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard;
mod commands;
mod config;
mod discover;
mod everything;
mod launch;
mod notes;
mod paths;
mod qr;
mod shell;
mod skill_layout;
mod skills;
mod storage;
mod sys_cmd;
mod win;
mod win_clip;

use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;

use tauri::{Emitter, Manager, RunEvent};

use config::Store;
use launch::IconCache;

/// Path of the rolling diagnostic log, set once during setup.
pub static LOG_DIR: OnceLock<std::path::PathBuf> = OnceLock::new();



pub const RESTART_FLAG: &str = "--quicklaunch-restart";

pub struct RestartState {
    pub portable: bool,
    pub pending: AtomicBool,
}

fn main() {
    // Portable mode keeps everything next to the executable; used for testing
    // and for running from a USB stick. It also gets its own instance name so
    // it can run beside the installed copy. When the folder is not writable
    // the app falls back to AppData.
    let portable = std::env::var_os("QL_PORTABLE").and_then(|_| {
        let exe = std::env::current_exe().ok()?;
        match paths::AppPaths::for_portable_exe(&exe) {
            Ok(found) => Some(found),
            Err(e) => {
                eprintln!("portable folder is not usable ({e}); using AppData");
                None
            }
        }
    });

    let instance_name = if portable.is_some() {
        "QuickLaunch.SingleInstance.Portable"
    } else {
        "QuickLaunch.SingleInstance"
    };

    // Keep the mutex through Tauri exit, which releases the global hotkeys.
    // Only a replacement process waits for the previous instance to go away.
    let replacement = std::env::args_os().nth(1).is_some_and(|arg| arg == RESTART_FLAG);
    let Some(_instance) = win::acquire_instance_for_start(instance_name, replacement) else {
        return;
    };

    // Diagnostics go to launcher.log next to the config.
    {
        let log_file = portable.as_ref().map(|found| found.log.clone()).or_else(|| {
            std::env::var_os("APPDATA")
                .map(std::path::PathBuf::from)
                .map(|dir| dir.join("dev.local.quicklaunch").join("launcher.log"))
        });
        if let Some(path) = log_file {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&path, "");
            let _ = LOG_DIR.set(path);
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // The plugin owns the OS hotkey manager; registration is driven by
        // `shell::HotkeyState` so the config hotkey is the single source of truth.
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _, event| shell::on_hotkey_event(app, event))
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .on_window_event(|window, event| shell::on_window_event(window, event))
        .invoke_handler(tauri::generate_handler![
            commands::load_config,
            commands::save_config,
            commands::reset_config,
            commands::list_config_backups,
            commands::restore_config_backup,
            commands::launch_entry,
            commands::load_icons,
            commands::rescan_entries,
            commands::hide_window,
            commands::set_view_height,
            commands::set_panel_open,
            commands::set_interacting,
            commands::autostart_status,
            commands::system_theme,
            commands::hotkey_status,
            commands::set_autostart,
            commands::pick_path,
            commands::log_event,
            commands::clipboard_view,
            commands::clipboard_current,
            commands::clip_thumbnail,
            commands::set_clipboard_paused,
            commands::set_clipboard_privacy_pause,
            commands::set_clipboard_history,
            commands::toggle_clip_pin,
            commands::delete_clip,
            commands::clear_clip_history,
            commands::copy_clip,
            commands::paste_clip,
            commands::paste_text,
            commands::clipboard_actions,
            commands::clip_image_file,
            commands::notes_view,
            commands::upsert_note,
            commands::toggle_note_pin,
            commands::delete_note,
            commands::copy_note,
            commands::paste_note,
            commands::capture_note,
            commands::clip_to_note,
            commands::toggle_note_checkbox,
            commands::everything_search,
            commands::open_file,
            commands::build_qr,
            commands::build_note_qr,
            commands::copy_qr_text,
            commands::copy_qr_image,
            commands::save_qr_png,
            commands::advanced_launch,
            commands::open_clip_target,
            commands::reveal_clip_files,
            commands::data_info,
            commands::restart_app,
            commands::run_system_command,
            commands::skills_view,
            commands::open_skill_layout,
            commands::open_skill,
            commands::search_fallback,
            commands::set_search_fallback,
            commands::web_search,
            commands::app_settings,
            commands::set_app_settings,
        ])
        .setup(move |app| {
            app.manage(RestartState { portable: portable.is_some(), pending: AtomicBool::new(false) });
            // Setup runs on its own thread: a panic there (a corrupt config,
            // COM failing, an unwritable folder) is logged instead of killing
            // the process, which would leave no window and no tray at all.
            setup_isolated(app.handle().clone(), portable.clone(), run_setup);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build Tauri app")
        .run(|app, event| match event {
            RunEvent::ExitRequested { api, code, .. } if code.is_none() => {
                // No windows are visible most of the time; keep the tray app alive.
                api.prevent_exit();
            }
            RunEvent::Exit => {
                if let Some(state) = app.try_state::<std::sync::Arc<shell::HotkeyState>>() {
                    state.release();
                }
            }
            _ => {}
        });
}

/// Runs `job` (the setup closure) on its own thread. A panic inside it is
/// logged instead of taking the process down: release builds compile with
/// panic = abort, and a bad config or a COM failure at startup must not
/// leave the user with an invisible, dead app.
fn setup_isolated(
    handle: tauri::AppHandle,
    portable: Option<paths::AppPaths>,
    job: impl FnOnce(tauri::AppHandle, Option<paths::AppPaths>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> + Send + 'static,
) {
    let spawn = std::thread::Builder::new()
        .name("quicklaunch-setup".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(handle, portable)));
            match result {
                Ok(Ok(())) => {}
                Ok(Err(e)) => eprintln!("setup failed: {e}"),
                Err(_) => eprintln!("setup panicked; the app keeps running"),
            }
        });
    if let Err(e) = spawn {
        eprintln!("cannot start setup thread: {e}");
    }
}

/// Everything setup needs to do, kept apart from `tauri::Builder` so a panic
/// in it can be caught (see `setup_isolated`).
fn run_setup(
    app: tauri::AppHandle,
    portable: Option<paths::AppPaths>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {

    let handle = app.clone();
    let paths = match portable {
        Some(found) => found,
        None => paths::AppPaths::installed(
            app.path().app_config_dir()?,
            app.path().app_local_data_dir().ok(),
            app.path().app_cache_dir().ok(),
        ),
    };
    std::fs::create_dir_all(&paths.config)?;
    shell::log_line("setup start");

    app.manage(IconCache::new(paths.icons.clone()));
    app.manage(Store::new(&paths.config));
    app.manage(paths.clone());

    // The hotkey is registered before the window exists so a fast
    // press right after launch cannot land on a missing window.
    let hotkey = shell::HotkeyState::new(&handle);
    let store = app.state::<Store>();
    let spec = store.snapshot().hotkey;
    match hotkey.apply(&spec) {
        Ok(h) => {
            shell::log_line(&format!("hotkey '{spec}' registered id={}", h.id()));

        }
        Err(e) => {
            shell::log_line(&format!("initial hotkey '{spec}' failed: {e}"));
            hotkey.register_fallback();

        }
    }
    hotkey.sync_directs();
    app.manage(std::sync::Arc::new(hotkey));
    app.manage(skills::SkillCache::new());

    // Clipboard history lives in the local data dir (not the config
    // dir) so a broken launcher.json can never take the history with
    // it. It records from the first launch: that is why the feature
    // exists.
    {
        let store = app.state::<Store>();
        clipboard::init(&paths.data);
        notes::init(&paths.data);
        notes::set_markdown_dir(&store.snapshot().clipboard.notes_dir);
        if clipboard::store().is_broken() {
            shell::log_line("clipboard history file was unreadable; kept as .broken");
        }
        let settings = store.snapshot().clipboard;
        if settings.enabled {
            let handle = app.clone();
            shell::log_line("clipboard history recording started");
            clipboard::start_poller(handle);
        }
    }

    build_main_window(&handle)?;

    // Mainstream launchers are useful from the first launch: scan in the
    // background so the window is never blocked, then tell the UI to
    // reload. Existing entries are never touched.
    {
        let import_handle = handle.clone();
        std::thread::spawn(move || {
            let store = import_handle.state::<Store>();
            // A day-old cache is refreshed once in the background, so
            // apps installed since the last scan appear without a click.
            let stale = commands::discovery_cache_is_stale(&import_handle);
            match commands::auto_import(&import_handle, &store, stale) {
                Ok(added) if added > 0 => {
                    let _ = import_handle.emit_to(shell::MAIN_WINDOW, "launcher://entries-imported", added);
                }
                Ok(_) => {}
                Err(e) => shell::log_line(&format!("auto-import failed: {e}")),
            }
        });
    }
    shell::build_tray(&handle)?;
    shell::log_line("startup complete");
    Ok(())
}

fn build_main_window(app: &tauri::AppHandle) -> tauri::Result<()> {
    tauri::WebviewWindowBuilder::new(app, shell::MAIN_WINDOW, tauri::WebviewUrl::App("index.html".into()))
        .title("QuickLaunch")
        .inner_size(shell::MAIN_WIDTH, shell::SEARCH_HEIGHT)
        .decorations(false)
        .transparent(false)
        .shadow(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        // Tray-only: the launcher must not clutter the taskbar or Alt+Tab.
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .focused(false)
        .build()?;
    Ok(())
}
