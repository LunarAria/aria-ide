//! Aria IDE's native window. This first version opens, edits and saves one file.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod claude;
#[cfg_attr(not(windows), allow(dead_code))]
mod document;
#[cfg(windows)]
mod perf;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    window::run(std::env::args_os().nth(1).map(Into::into));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Only Windows is supported for now.");
    std::process::exit(1);
}
