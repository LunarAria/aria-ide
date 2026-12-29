use std::{
    io::{self, BufRead, Write},
    process::Child,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

use aria_core::{CLAUDE_STATUS, CLAUDE_TEST, DONE, ERR, READY};

use crate::claude;

/// Set once the window is gone.
pub static STOPPING: AtomicBool = AtomicBool::new(false);
/// The program running for the current request, so it can be stopped.
pub static RUNNING: Mutex<Option<Child>> = Mutex::new(None);

pub fn say(kind: &str, text: &str) {
    let mut out = io::stdout().lock();
    // If the window is gone, its closed input stops us.
    let _ = writeln!(out, "{kind} {}", text.replace(['\r', '\n'], " "));
    let _ = out.flush();
}

pub fn run() {
    remove_own_file();
    say(READY, &std::env::var("WSL_DISTRO_NAME").unwrap_or_default());

    let (send, requests) = mpsc::channel::<String>();
    let worker = std::thread::spawn(move || {
        for request in requests {
            if STOPPING.load(Ordering::SeqCst) {
                break;
            }
            match request.as_str() {
                CLAUDE_STATUS => claude::status(),
                CLAUDE_TEST => claude::test(),
                _ => say(ERR, "The core does not know this request."),
            }
            say(DONE, "");
        }
    });

    // The window holds our input open. When it closes, stop what is running.
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let _ = send.send(line);
    }
    STOPPING.store(true, Ordering::SeqCst);
    drop(send);
    if let Some(child) = RUNNING.lock().unwrap().as_mut() {
        let _ = child.kill();
    }
    let _ = worker.join();
}

/// The window sends a fresh copy each time, so this one is not needed again.
fn remove_own_file() {
    if let Ok(path) = std::env::current_exe()
        && path
            .parent()
            .is_some_and(|dir| dir.ends_with(".cache/aria"))
        && path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("core."))
    {
        let _ = std::fs::remove_file(path);
    }
}
