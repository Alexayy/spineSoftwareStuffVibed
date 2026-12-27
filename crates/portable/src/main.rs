//! Native portable shell using the same document, evaluator and file formats as GTK.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(any(windows, test))]
mod artwork;
#[cfg(any(windows, test))]
mod graph;
#[cfg(any(windows, test))]
mod model;
#[cfg(any(windows, test))]
mod publish;
#[cfg(any(windows, test))]
mod recovery;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    if std::env::args().any(|s| matches!(s.as_str(), "--workspace" | "--stdio" | "--codex-config"))
    {
        if let Err(e) = luma_automation::run_mcp() {
            eprintln!("{e}");
            std::process::exit(1);
        }
    } else if let Err(e) = win::run() {
        if std::env::args_os().any(|a| a == "--check-window") {
            eprintln!("{e}")
        } else {
            win::error(&e)
        }
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Use cargo run -p luma-studio for the Linux desktop.");
}
