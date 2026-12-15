// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    // `albas mcp`: serve AI assistants over stdio instead of opening a window.
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        return albas_lib::mcp::stdio();
    }
    albas_lib::run();
    std::process::ExitCode::SUCCESS
}
