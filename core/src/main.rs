//! The core. On Windows it runs inside WSL, where the window starts it.

#[cfg(unix)]
mod claude;
#[cfg(unix)]
mod serve;

#[cfg(unix)]
fn main() {
    if std::env::args().nth(1).as_deref() == Some("serve") {
        serve::run();
    } else {
        eprintln!("Aria IDE starts this program itself.");
        std::process::exit(2);
    }
}

#[cfg(not(unix))]
fn main() {
    eprintln!("This program runs on Linux.");
    std::process::exit(2);
}
