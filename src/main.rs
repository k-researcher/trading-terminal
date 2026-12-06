#[cfg(target_os = "macos")]
mod desktop;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    desktop::run()
}

#[cfg(not(target_os = "macos"))]
fn main() -> std::process::ExitCode {
    eprintln!("The terminal UI requires macOS. The UI-independent library can be tested here.");
    std::process::ExitCode::FAILURE
}
