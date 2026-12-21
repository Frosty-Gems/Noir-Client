// Hide the console window on Windows release builds. Debug builds keep it for errors.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    if let Err(error) = noir_launcher::gui::run() {
        eprintln!("Noir Launcher could not start: {error}");
        std::process::exit(1);
    }
}
