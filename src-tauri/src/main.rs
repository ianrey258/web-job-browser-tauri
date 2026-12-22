// Stops a console window from appearing alongside the app on Windows release
// builds, while leaving it attached for `tauri dev`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    app_lib::run()
}
