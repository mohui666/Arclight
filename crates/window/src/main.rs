//! Runs inside the current Wine desktop. Only sees a target's public window
//! geometry. Never reads or writes its registry, memory, save files or titles.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod windows;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    windows::run().map_or_else(std::process::ExitCode::from, |()| {
        std::process::ExitCode::SUCCESS
    })
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Compile for x86_64-pc-windows-gnu or aarch64-pc-windows-gnullvm.");
}
