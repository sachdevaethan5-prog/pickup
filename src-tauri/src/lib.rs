mod album_art;
mod allowed;
mod ams;
mod ancs;
mod ancs_queue;
mod app_icons;
mod authenticator;
mod autostart;
mod backup;
#[cfg(windows)]
mod bar;
mod ble;
mod bt_inventory;
mod cache_trim;
mod callback;
#[cfg(windows)]
mod calls;
mod clipboard;
mod code_fill;
mod codes;
mod commands;
mod contact_photos;
mod corner_window;
#[cfg(windows)]
mod desktop;
mod device_info;
mod device_kind;
mod devtools;
mod diagnostics;
mod focus_mode;
mod forgotten;
mod frontend_log;
mod groups;
pub mod hfp;
mod link_policy;
pub mod map;
mod media_keys;
mod messages;
mod network_access;
mod pc_audio;
mod pc_media;
#[cfg(test)]
mod perf;
mod phone_calls;
mod phone_link;
mod pin_confirm;
mod quick_actions;
mod quick_text;
mod report;
mod return_call;
mod session_end;
mod share_privacy;
mod sign_in;
mod startup;
mod state;
mod store;
mod text;
pub mod toast;
mod tray;
mod tugboat;
mod updater;
mod voice;
mod wake;
mod webview_watch;
mod wedge;

use std::sync::Arc;

use tauri::webview::PageLoadEvent;
use tauri::{Emitter, Listener, Manager};

#[cfg(windows)]
pub use calls::run_install_step as run_calls_step;
pub use network_access::run_step as run_network_step;

use commands::AppState;
use state::Shared;
use store::Store;

/// Passed to tug by the autostart entry (and usable by hand). It means "come up hidden in
/// the tray", so starting with Windows doesn't throw the window in the user's face at login.
pub const MINIMIZED_ARG: &str = "--minimized";

/// This launch's command line (the program path first), never panicking: `std::env::args()`
/// panics on an argument that isn't valid Unicode (a lone UTF-16 surrogate from a shortcut or
/// another program), and the release build aborts on a panic, so tug would vanish at launch. Such
/// an argument is read lossily (U+FFFD for what can't be decoded); none of tug's own flags can
/// contain one, so it simply matches nothing.
pub fn launch_args() -> impl Iterator<Item = String> {
    lossy_args(std::env::args_os())
}

fn lossy_args(args: impl IntoIterator<Item = std::ffi::OsString>) -> impl Iterator<Item = String> {
    args.into_iter().map(|a| a.to_string_lossy().into_owned())
}

/// Whether this launch asked to start minimized (autostart adds `MINIMIZED_ARG`).
fn launched_minimized() -> bool {
    launch_args().any(|a| a == MINIMIZED_ARG)
}

/// Run by the uninstaller (windows/hooks.nsh) before tug's files are removed: takes this tug's
/// own `bin` folder off the user's PATH, however long PATH is (NSIS can only handle 1023
/// characters). It takes no path from the caller, touches only the user's own PATH, and does
/// nothing when the folder isn't on it, so running it by hand can't do anything Settings ›
/// Developer tools › Remove from PATH couldn't.
pub const REMOVE_FROM_PATH_ARG: &str = "--remove-from-path";

/// The app's identifier (tauri.conf.json), for the uninstaller's step, which runs without the app.
const IDENTIFIER: &str = "io.github.sachdevaethan5-prog.pickup";

/// The uninstaller's step, if that's what this launch is for: `Some(exit code)`, and the app
/// doesn't start. `None` for every other launch.
pub fn run_uninstall_step(args: impl Iterator<Item = String>) -> Option<i32> {
    if !is_uninstall_step(args) {
        return None;
    }
    #[cfg(windows)]
    calls::tidy_before_uninstall();
    // The iPhone's sound on this PC, if Pickup was closed in the middle of it.
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        pc_audio::finish_leftover(&std::path::Path::new(&local).join(IDENTIFIER));
    }
    let dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join("bin")));
    // Never fall through to starting the app from the uninstaller.
    let Some(dir) = dir else { return Some(1) };
    Some(match devtools::path_env::remove(&dir.to_string_lossy()) {
        Ok(()) => 0,
        Err(_) => 1,
    })
}

/// Only exactly `tug.exe --remove-from-path` (nothing before it) is the uninstaller's step.
fn is_uninstall_step(mut args: impl Iterator<Item = String>) -> bool {
    args.next().as_deref() == Some(REMOVE_FROM_PATH_ARG)
}

const DATABASE: &str = "pickup.db";

/// Open tug.db. When it won't open (corrupt, locked by a sync app, read-only, a failed upgrade),
/// say so on screen and offer to set it aside and start fresh, or quit — never just vanish.
fn open_store(dir: &std::path::Path, log_dir: Option<&std::path::Path>) -> Store {
    let path = dir.join(DATABASE);
    loop {
        let err = match Store::open(&path) {
            Ok(store) => return store,
            Err(e) => e.to_string(),
        };
        log::error!("couldn't open {}: {err}", path.display());
        if !startup::ask_start_fresh(&path, &err, log_dir) {
            log::logger().flush();
            std::process::exit(1);
        }
        match startup::set_aside(&path) {
            Ok(to) => log::warn!("set the database aside as {}; starting fresh", to.display()),
            // Shown again with the open error on the next try (the file is still there).
            Err(e) => log::error!("couldn't set the database aside: {e}"),
        }
    }
}

/// Offer to start fresh when the database turns out damaged while Pickup runs. Asked once: the store
/// is in memory from then on. On its own thread, so everything else goes on under the question.
fn offer_start_fresh(
    app: tauri::AppHandle,
    store: Arc<Store>,
    path: std::path::PathBuf,
    logs: Option<std::path::PathBuf>,
) {
    std::thread::spawn(move || {
        store.wait_for_damage();
        if !startup::ask_start_fresh_running(&path, logs.as_deref()) {
            return log::warn!("the database is damaged; carrying on without saving");
        }
        match startup::set_aside(&path) {
            Ok(to) => {
                log::warn!("set the database aside as {}; starting fresh", to.display());
                log::logger().flush();
                app.restart();
            }
            Err(e) => {
                log::error!("couldn't set the database aside: {e}");
                startup::show_not_set_aside(&path, &e);
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    let log_dir = startup::log_dir(&context.config().identifier);
    startup::install_panic_hook(log_dir.clone());
    let setup_log_dir = log_dir.clone();
    // Before any window exists, so tug's taskbar button carries the id its jump list is under.
    quick_actions::init(&context.config().identifier);
    let built = tauri::Builder::default()
        // Must be first: a second launch focuses the running window instead of
        // starting a rival that can't advertise (Windows allows one provider per service).
        // A jump-list task is such a launch: its `--action` is carried out here.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            #[cfg(windows)]
            if calls::opened_by_link(app, &args) {
                return;
            }
            match quick_actions::parse_args(&args) {
                Some(action) => quick_actions::receive(app, action),
                None => tray::show(app),
            }
        }))
        // Start with Windows (Settings › General) is tug's own HKCU Run entry (autostart.rs),
        // carrying `--minimized` so an automatic launch comes up hidden in the tray.
        .plugin(
            // Logs land in %LOCALAPPDATA%\dev.davejames.tug\logs for hardware debugging.
            // Keep a few rotated files: the default (one 40 KB file) had already thrown away
            // the minutes before a failure by the time anyone looked.
            tauri_plugin_log::Builder::new()
                .max_file_size(2_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(5))
                .level(log::LevelFilter::Info)
                .level_for("tug_lib", log::LevelFilter::Debug)
                .build(),
        )
        // Tugboat's "Choose files" picker (opened from Rust; the page never sees it).
        .plugin(tauri_plugin_dialog::init())
        // Automatic updates (updater/): the check, download and signature check run in Rust. It
        // does nothing until tauri.conf.json carries a real public key (docs/RELEASING.md).
        .plugin(updater::plugin())
        .setup(move |app| {
            // Running elevated: move an old all-users Start with Windows entry back to this user.
            std::thread::spawn(autostart::tidy_at_startup);
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store = Arc::new(open_store(&dir, setup_log_dir.as_deref()));
            offer_start_fresh(
                app.handle().clone(),
                store.clone(),
                dir.join(DATABASE),
                setup_log_dir.clone(),
            );
            // Coming back from an update restart: show the window (even from a `--minimized`
            // start) so the person sees tug back on the screen they left.
            let resuming = updater::resume_pending(&store);
            // Taskbar quick actions: a task clicked while tug wasn't running started this launch;
            // the UI carries it out once it has loaded (never again after an update restart,
            // which relaunches with the old arguments). Then (re)build the jump list itself.
            if let Some(action) = quick_actions::launch_action(launch_args(), resuming) {
                quick_actions::queue(action);
            }
            quick_actions::install();
            // Bring in your full history: decrypted scratch files an import didn't get to delete
            // (tug crashed, or the PC lost power mid-import) go now, before an import could start.
            // Deleting a handful of files: quick, and done before the window can ask for one.
            let local_dir = app.path().app_local_data_dir()?;
            // How the last run ended (Settings offers a report if it didn't close normally).
            report::start(&local_dir, &app.package_info().version.to_string());
            if backup::files::sweep_temp(&local_dir) {
                log::info!("backup: removed scratch files a previous import left behind");
            }
            let backup = backup::BackupService::new(app.handle().clone(), store.clone(), local_dir.clone());
            let shared = Arc::new(Shared::new(app.handle().clone(), store.clone()));
            let ble = ble::start(shared.clone());
            let _ = shared.map.set(map::service::start(shared.clone()));
            media_keys::start(shared.clone(), ble.clone());
            // Tugboat: idle until the panel opens it.
            let tugboat = tugboat::TugboatService::new(app.handle().clone());
            // Developer tools: off unless switched on in Settings. The bridge only waits for a
            // connection (no thread, no polling); while off it answers "off" and nothing else.
            // The phone's screen, through a separate program: not started until something needs it.
            let phone = phone_link::PhoneLink::new(shared.store.clone(), &app.path().app_local_data_dir()?);
            // Pairing with it without a cable: nothing until the owner asks. Not part of `phone`, which
            // the AI tools have.
            let window = app.handle().clone();
            let air_pair = phone_link::air_pair::AirPair::new(
                phone.clone(),
                Box::new(move |s| {
                    let _ = window.emit_to("main", phone_link::air_pair::EVENT, s);
                }),
            );
            // The owner's own way to it, in a window. Not part of `phone` either.
            app.manage(phone_link::live::LivePhone::new(phone.clone(), shared.store.clone()));
            // What its status bar shows, and which group a text is from.
            let texts = shared.clone();
            let bar = phone_link::status::PhoneStatusBar::start(phone.clone(), move |at, line| {
                groups::from_log(&texts, at, line);
            });
            app.manage(bar.clone());
            app.listen(state::events::DEVICE_STATUS, move |e| {
                let status: Option<serde_json::Value> = serde_json::from_str(e.payload()).ok();
                bar.bluetooth(
                    status
                        .and_then(|s| s["battery"].as_u64())
                        .and_then(|b| b.try_into().ok()),
                );
            });
            let devtools = devtools::DevTools::new(
                app.handle().clone(),
                shared.clone(),
                ble.clone(),
                tugboat.clone(),
                phone.clone(),
            );
            #[cfg(windows)]
            desktop::hear_questions(app.handle());
            devtools.start();
            #[cfg(debug_assertions)]
            sign_in::pretend(app.handle());
            #[cfg(all(windows, debug_assertions))]
            calls::pretend::start(app.handle());
            #[cfg(all(windows, debug_assertions))]
            toast::pretend::start(app.handle());
            // Play iPhone audio on this PC: off until asked for (or the owner's automatic switch).
            let pc_audio = pc_audio::PcAudio::new(shared.clone(), &local_dir);
            pc_audio.start();
            // Code fill's type-the-code shortcut: registered now (on unless switched off), so it
            // works from a tray-only start too.
            code_fill::start(app.handle(), &shared.store);
            // Quick text's shortcut, on the same hotkey thread: only if the owner switched it on.
            quick_text::start(&shared.store);
            // Hide previews while sharing or presenting: a thread that sleeps until the window is
            // on screen or a pop-up finds something to hide.
            #[cfg(windows)]
            share_privacy::start(app.handle(), &shared.store);
            // The bar at the top of the screen: drawn when something in it changes.
            #[cfg(windows)]
            bar::start(app.handle(), shared.clone());
            // Focus mode: a thread that sleeps until the owner turns Focus mode on.
            #[cfg(windows)]
            focus_mode::start(app.handle(), &shared.store);
            // Voice typing: off by default; when the owner turned it on, its shortcut is back now.
            voice::start(app.handle(), &shared.store);
            // The owner's own authenticator codes. Without a saved account nothing is watched.
            app.manage(authenticator::Authenticator::start(
                app.handle().clone(),
                shared.clone(),
                &local_dir,
            ));
            #[cfg(windows)]
            {
                app.manage(calls::Calls::start(shared.clone(), ble.clone(), &local_dir));
                calls::opened_by_link(app.handle(), &launch_args().collect::<Vec<_>>());
            }
            app.manage(AppState {
                shared,
                ble,
                tugboat,
                devtools,
                phone,
                air_pair,
                pc_audio,
                backup,
            });
            // Automatic updates: a first check shortly after startup, then every 6 hours, only
            // when set up (a public key in tauri.conf.json) and switched on.
            let updates = updater::Updater::new(app.handle().clone());
            app.manage(updates.clone());
            updates.start();
            // Keep the purely-cached image folders (album art/covers, app icons) from growing without
            // limit: drop the least-recently-used beyond the cap. Off the main thread so a big folder
            // scan never delays the window. Contact photos aren't capped here — they can't be
            // re-fetched, and are pruned by reference instead.
            let icons_dir = dir.join("icons");
            let album_dir = dir.join(album_art::DIR);
            std::thread::spawn(move || {
                cache_trim::APP_ICONS_TRIM.trim_now(&icons_dir, cache_trim::APP_ICONS_CAP);
                cache_trim::ALBUM_ART_TRIM.trim_now(&album_dir, cache_trim::ALBUM_ART_CAP);
                album_art::sweep_misses(&album_dir, std::time::SystemTime::now());
            });
            // Nice to have, never a reason not to start.
            if let Err(e) = tray::install(app.handle()) {
                log::warn!("tray icon unavailable: {e}");
            }
            // Watch WebView2 for a failed process: log which one truthfully, and reload the page or
            // rebuild the window when that brings it back. Registered whether or not the window is
            // shown now.
            if let Some(window) = app.get_webview_window("main") {
                webview_watch::watch(&window);
                // Notice Windows signing out or shutting down, so exit doesn't hold it up.
                session_end::watch(&window);
            }
            // The window is created hidden (see tauri.conf.json). Start in the tray only when
            // asked to (autostart adds `--minimized`) AND there's a tray to come back from;
            // otherwise show normally, so a `--minimized` launch with no tray isn't stranded.
            // Fit the window on screens smaller than its default size (a 1366×768 laptop, or a
            // small screen at 150%) before it's first shown.
            if let Some(window) = app.get_webview_window("main") {
                startup::fit_window(&window);
            }
            // A call from the CRM shows in the call window, and leaves this one where it is.
            #[cfg(windows)]
            let hidden = launched_minimized() || calls::from_the_crm(&launch_args().collect::<Vec<_>>());
            #[cfg(not(windows))]
            let hidden = launched_minimized();
            if resuming || !(hidden && tray::installed()) {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            Ok(())
        })
        // A page that showed a pairing with the iPhone is gone once it loads again.
        .on_page_load(|webview, page| {
            if webview.label() == "main" && page.event() == PageLoadEvent::Started {
                if let Some(state) = webview.try_state::<AppState>() {
                    state.air_pair.stop();
                }
            }
        })
        // Closing the window hides tug to the tray instead of quitting (Quit is in the tray
        // menu), so the phone stays mirrored and notifications keep arriving.
        .on_window_event(|window, event| {
            // The call window makes way for Pickup's own, and is back when you go elsewhere.
            #[cfg(windows)]
            if let (true, tauri::WindowEvent::Focused(_)) = (window.label() == "main", event) {
                desktop::look_again(window.app_handle());
            }
            // The phone's own window: a file dropped there isn't offered to it, and it isn't Pickup
            // coming to the front.
            if window.label() == phone_link::live::LABEL {
                return phone_link::live::window_event(window, event);
            }
            // Tugboat: files dropped onto tug's window are offered to the phone from here, so the
            // page script never gets to name a path to offer.
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                if let Some(state) = window.app_handle().try_state::<AppState>() {
                    if !paths.is_empty() {
                        state.tugboat.offer_dropped(paths.clone());
                    }
                }
                return;
            }
            if let tauri::WindowEvent::Focused(true) = event {
                if let Some(state) = window.app_handle().try_state::<AppState>() {
                    state.tugboat.window_shown();
                }
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() != "main" || !tray::installed() {
                    return;
                }
                let state = window.app_handle().try_state::<AppState>();
                // Settings › General › Keep running when closed (on unless switched off).
                let keep = state
                    .as_ref()
                    .and_then(|s| s.shared.store.setting("ui.closeToTray").ok().flatten())
                    .as_deref()
                    != Some("false");
                if keep {
                    api.prevent_close();
                    let _ = window.hide();
                    if let Some(state) = state {
                        tray::hint_once(window.app_handle(), &state.shared.store);
                        // Nothing on screen would show Tugboat still listening: stop it (after any
                        // transfer in progress).
                        state.tugboat.window_hidden();
                        state.air_pair.stop();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::get_now_playing,
            commands::list_notifications,
            commands::search_notifications,
            commands::search_all,
            commands::clear_history,
            commands::perform_action,
            commands::call_back,
            commands::media_command,
            commands::start_discovery,
            commands::stop_discovery,
            commands::rescan_discovery,
            commands::pair_device,
            commands::remove_pairing,
            commands::confirm_pairing,
            commands::use_device,
            commands::forget_device,
            commands::pc_audio_status,
            commands::pc_audio_set,
            commands::pc_audio_set_auto,
            #[cfg(windows)]
            calls::calls_status,
            #[cfg(windows)]
            calls::calls_record,
            #[cfg(windows)]
            calls::calls_stop,
            #[cfg(windows)]
            #[cfg(windows)]
            calls::calls_note,
            #[cfg(windows)]
            calls::calls_end,
            #[cfg(windows)]
            #[cfg(windows)]
            calls::calls_open_crm,
            #[cfg(windows)]
            calls::calls_here,
            #[cfg(windows)]
            calls::calls_mute,
            #[cfg(windows)]
            calls::calls_card,
            #[cfg(windows)]
            calls::calls_settings,
            #[cfg(windows)]
            calls::calls_set,
            #[cfg(windows)]
            calls::calls_connect_crm,
            #[cfg(windows)]
            calls::calls_install,
            commands::pc_media_pause,
            commands::pc_media_resume,
            commands::pc_media_release,
            commands::pair_texts,
            commands::set_advertising,
            commands::get_settings,
            commands::set_setting,
            commands::get_autostart,
            commands::set_autostart,
            commands::pc_region,
            commands::list_messages,
            commands::get_contacts,
            commands::send_message,
            commands::retry_message,
            commands::text_groups,
            commands::group_messages,
            commands::set_group_hidden,
            commands::name_text_group,
            commands::reads_group,
            commands::read_text_group,
            commands::send_to_group,
            commands::dont_send_to_group,
            commands::retry_to_group,
            commands::refresh_messages,
            commands::copy_text,
            commands::copy_code,
            #[cfg(windows)]
            desktop::desktop_showing,
            #[cfg(windows)]
            desktop::desktop_size,
            desktop::desktop_drawn,
            #[cfg(windows)]
            desktop::desktop_drag,
            #[cfg(windows)]
            desktop::desktop_note,
            #[cfg(windows)]
            desktop::desktop_ask,
            #[cfg(windows)]
            desktop::desktop_dismiss,
            #[cfg(windows)]
            desktop::desktop_press,
            #[cfg(windows)]
            desktop::desktop_typing,
            #[cfg(windows)]
            desktop::desktop_keyboard,
            commands::sign_in_showing,
            commands::sign_in_dismiss,
            commands::sign_in_answer,
            commands::code_hotkey_status,
            commands::take_quick_actions,
            commands::set_code_hotkey,
            commands::quick_text_hotkey_status,
            commands::set_quick_text_hotkey,
            commands::quick_text_done,
            commands::voice_status,
            commands::set_voice_typing,
            commands::set_voice_engine,
            commands::voice_model_download,
            commands::voice_model_cancel,
            commands::voice_models_delete,
            commands::set_voice_spoken_language,
            commands::set_voice_contact_hints,
            commands::voice_dictionary,
            commands::set_voice_dictionary,
            commands::voice_ready_prompt_shown,
            commands::set_conversation_hidden,
            commands::set_unread,
            commands::phone_lines,
            commands::open_windows_settings,
            commands::open_url,
            commands::optional_apps,
            commands::app_icon,
            commands::app_website,
            commands::album_art,
            commands::contact_photo,
            commands::mark_read,
            commands::set_watching,
            commands::check_switches,
            commands::set_switches_visible,
            commands::warm_texts,
            commands::get_calls,
            commands::refresh_calls,
            commands::dial,
            commands::show_toast,
            commands::screen_share_watch,
            commands::focus_state,
            commands::copy_diagnostics,
            commands::report_problem,
            commands::unclean_exit,
            commands::bt_inventory,
            commands::open_logs_folder,
            commands::log_frontend_error,
            commands::tugboat_start,
            commands::tugboat_stop,
            commands::tugboat_status,
            commands::tugboat_copy_link,
            commands::tugboat_pick_files,
            commands::tugboat_remove_offer,
            commands::tugboat_send_text,
            commands::tugboat_send_clipboard,
            commands::tugboat_open_folder,
            commands::devtools_status,
            commands::devtools_set_enabled,
            commands::devtools_set_permission,
            commands::devtools_revoke,
            commands::devtools_confirm,
            commands::devtools_set_on_path,
            phone_link::live::open_live_phone,
            phone_link::live::live_phone_start,
            phone_link::live::live_phone_stop,
            phone_link::live::live_phone_why,
            phone_link::live::live_phone_settings,
            authenticator::authenticator_status,
            authenticator::authenticator_codes,
            authenticator::authenticator_read,
            authenticator::authenticator_sites,
            authenticator::authenticator_add,
            authenticator::authenticator_set_fill,
            authenticator::authenticator_set_sites,
            authenticator::authenticator_remove,
            authenticator::authenticator_start_over,
            authenticator::authenticator_copy,
            authenticator::authenticator_use,
            commands::phone_link_status,
            commands::phone_link_check,
            commands::phone_link_pick,
            commands::phone_link_pick_tools,
            commands::phone_link_set_host,
            commands::phone_link_find,
            commands::air_pair_start,
            commands::air_pair_stop,
            commands::network_access,
            commands::allow_network,
            updater::update_status,
            updater::update_check,
            updater::update_download,
            updater::update_set_auto,
            updater::update_apply,
            updater::update_open_release_page,
            updater::update_take_resume,
            commands::conversation_heads,
            commands::conversation_messages,
            commands::attachment_preview,
            commands::open_attachment,
            commands::backup_list,
            commands::backup_pick_folder,
            commands::backup_status,
            commands::backup_open,
            commands::backup_import,
            commands::backup_cancel,
            commands::backup_imported,
            commands::backup_remove_imported,
        ])
        .build(context);
    // A setup or WebView failure: say what failed and where the log is, instead of exiting
    // with no window.
    let app = match built {
        Ok(app) => app,
        Err(e) => {
            log::error!("Pickup couldn't start: {e}");
            log::logger().flush();
            startup::show_fatal(&e.to_string(), log_dir.as_deref());
            std::process::exit(1);
        }
    };
    app.run(|app, event| {
        // Rebuilding the main window after WebView2's browser process died briefly leaves no
        // window at all; that isn't the user closing tug.
        if let tauri::RunEvent::ExitRequested { code: None, api, .. } = &event {
            if webview_watch::recreating_window() {
                api.prevent_exit();
                return;
            }
        }
        if let tauri::RunEvent::Exit = event {
            let ending = session_end::ending();
            tidy_before_exit(app, ending);
            // Quit with an update downloaded: install it now, without starting tug again (the
            // tray's item said "Quit and update tug"). Never while Windows is ending the session.
            if let Some(updates) = app.try_state::<updater::Updater>() {
                updates.apply_on_quit(ending);
            }
        }
    });
}

/// What tug does on its way out, once, however it leaves: Quit, Windows ending the session, or an
/// update's installer about to start (`updater`, from the plugin's `on_before_exit`).
/// Windows signing out or shutting down runs this from WM_ENDSESSION and waits for it: then only
/// what can't wait is done, and the rest is left to the next start.
pub(crate) fn tidy_before_exit(app: &tauri::AppHandle, ending: bool) {
    if !updater::first_tidy() {
        return;
    }
    let started = std::time::Instant::now();
    let plan = session_end::ExitPlan::for_exit(ending);
    // Nothing hears a press once tug is gone.
    if plan.withdraw_toasts {
        toast::withdraw_all(app);
    }
    // Tugboat never outlives tug: stop listening (and remove unfinished uploads).
    if let Some(state) = app.try_state::<AppState>() {
        state.tugboat.shutdown_now(plan.clean_tugboat);
        // Hand the phone's audio back to the phone rather than leave it routed to a PC
        // that stopped listening.
        if !plan.audio_wait.is_zero() && state.pc_audio.busy() {
            // That takes up to `AUDIO_QUIT_WAIT`: Quit looks finished meanwhile.
            for window in app.webview_windows().into_values() {
                let _ = window.hide();
            }
        }
        state.pc_audio.shutdown_now(plan.audio_wait);
        state.air_pair.stop();
        state.phone.shutdown_now();
    }
    // This run closed normally (nothing to offer a report about at the next start).
    if let Ok(dir) = app.path().app_local_data_dir() {
        report::end_run(&dir);
    }
    log::info!(
        "exit: tidied up in {} ms{}",
        started.elapsed().as_millis(),
        if ending { " (Windows is ending the session)" } else { "" }
    );
}

#[cfg(test)]
mod uninstall_step_tests {
    use super::*;

    #[test]
    fn the_identifier_is_the_apps() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], IDENTIFIER);
    }

    #[test]
    fn only_the_exact_flag_is_the_uninstall_step() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>().into_iter();
        assert!(is_uninstall_step(args(&["--remove-from-path"])));
        assert!(!is_uninstall_step(args(&[])));
        assert!(!is_uninstall_step(args(&[MINIMIZED_ARG])));
        assert!(!is_uninstall_step(args(&[MINIMIZED_ARG, "--remove-from-path"])));
        assert!(!is_uninstall_step(args(&["--REMOVE-FROM-PATH"])));
        // Every ordinary launch starts the app.
        assert_eq!(run_uninstall_step(args(&[MINIMIZED_ARG])), None);
    }
}

#[cfg(test)]
mod launch_args_tests {
    use std::ffi::OsString;

    use super::*;

    /// An argument that isn't valid Unicode: a lone UTF-16 surrogate on Windows, a stray byte
    /// elsewhere. `std::env::args()` panics on one.
    fn not_unicode() -> OsString {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            OsString::from_wide(&[0x0041, 0xD800, 0x0042])
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            OsString::from_vec(vec![b'A', 0xFF, b'B'])
        }
    }

    #[test]
    fn a_non_unicode_argument_is_read_lossily_not_a_panic() {
        assert!(
            not_unicode().to_str().is_none(),
            "the test argument really isn't Unicode"
        );
        let args: Vec<String> = lossy_args([
            OsString::from(r"C:\Pickup\pickup.exe"),
            not_unicode(),
            OsString::from("--action"),
            OsString::from("settings"),
        ])
        .collect();
        assert_eq!(args[1], "A\u{FFFD}B");
        // tug's own flags still read normally around it.
        assert_eq!(
            quick_actions::parse_args(&args),
            Some(quick_actions::QuickAction::Settings)
        );
        assert!(!args.iter().any(|a| a == MINIMIZED_ARG));
        assert_eq!(run_uninstall_step(args.into_iter().skip(1)), None);
        // This process's own command line reads without panicking.
        assert!(launch_args().count() >= 1);
    }
}
