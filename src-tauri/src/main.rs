// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The uninstaller's one-shot: take tug's own `bin` folder off the user's PATH, then exit
    // without starting the app. (`launch_args`, not `std::env::args`: a non-Unicode argument
    // must not abort tug before it starts.)
    if let Some(code) = tug_lib::run_uninstall_step(tug_lib::launch_args().skip(1)) {
        std::process::exit(code);
    }
    // The two steps that need an administrator, each started by a button in Pickup, before anything else
    // starts: `network_access.rs`, and `calls/helper.rs`.
    if let Some(code) = tug_lib::run_network_step(tug_lib::launch_args().skip(1)) {
        std::process::exit(code);
    }
    #[cfg(windows)]
    if let Some(code) = tug_lib::run_calls_step(tug_lib::launch_args().skip(1)) {
        std::process::exit(code);
    }
    tug_lib::run()
}
