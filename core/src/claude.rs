//! Runs the Claude Code installed on this Linux system. It never reads, copies
//! or stores the Claude login: Claude Code handles that itself.

use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::Ordering,
        mpsc::{self, RecvTimeoutError},
    },
    time::{Duration, Instant, SystemTime},
};

use aria_core::{ERR, EXIT, IGNORED, MISSING, OUT, STATUS, TIMEOUT};

use crate::serve::{RUNNING, STOPPING, say};

/// Any of these would take priority over the plan login, and could bill you separately.
const OVERRIDES: [&str; 9] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_PROFILE",
    "ANTHROPIC_FEDERATION_RULE_ID",
    "ANTHROPIC_ORGANIZATION_ID",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
];

pub fn status() {
    let Some(program) = find() else {
        return say(MISSING, "");
    };
    for name in OVERRIDES {
        if env::var_os(name).is_some_and(|value| !value.is_empty()) {
            say(IGNORED, name);
        }
    }
    // This exits with an error when signed out, but still prints its answer.
    let mut command = Command::new(program);
    command.current_dir("/").args(["auth", "status", "--json"]);
    run(command, "", STATUS, limit(30));
}

pub fn test() {
    let Some(program) = find() else {
        return say(MISSING, "");
    };
    let dir = match empty_dir() {
        Ok(dir) => dir,
        Err(error) => {
            say(ERR, &format!("Couldn't create a temporary folder: {error}"));
            return say(EXIT, "1");
        }
    };
    let mut command = Command::new(program);
    command.current_dir(&dir).args([
        "--print",
        "--output-format",
        "stream-json",
        "--verbose",
        // No file or shell access for this test, and no connected tools.
        "--tools",
        "",
        "--strict-mcp-config",
        // Ignore settings files, which could supply an API key.
        "--setting-sources",
        "",
        "--no-session-persistence",
    ]);
    run(
        command,
        "Reply with exactly these two words: aria ready",
        OUT,
        limit(90),
    );
    let _ = fs::remove_dir_all(dir);
}

/// Tests shorten the wait.
fn limit(seconds: u64) -> Duration {
    env::var("ARIA_CORE_TEST_LIMIT_MS")
        .ok()
        .and_then(|ms| ms.parse().ok())
        .map_or(Duration::from_secs(seconds), Duration::from_millis)
}

fn find() -> Option<PathBuf> {
    // Claude Code's installer uses this folder, which may not be on PATH when
    // Windows starts us.
    let home = env::var_os("HOME").map(|home| Path::new(&home).join(".local/bin"));
    let path = env::var_os("PATH").unwrap_or_default();
    home.into_iter()
        .chain(env::split_paths(&path))
        // Skip Windows programs that WSL adds to PATH: we want the Linux install.
        .filter(|dir| dir.is_absolute() && !dir.starts_with("/mnt"))
        .map(|dir| dir.join("claude"))
        .find(|file| {
            fs::metadata(file).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

fn empty_dir() -> std::io::Result<PathBuf> {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let name = format!("aria-test-{}-{}", std::process::id(), now.as_nanos());
    let dir = env::temp_dir().join(name);
    // Fails if the folder exists, so nobody can prepare it for us.
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    Ok(dir)
}

/// Run a program, passing on each line it prints and then how it ended.
fn run(mut command: Command, input: &str, out_kind: &'static str, limit: Duration) {
    for name in OVERRIDES {
        command.env_remove(name);
    }
    let child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(error) => {
            say(ERR, &format!("Couldn't start Claude Code: {error}"));
            return say(EXIT, "1");
        }
    };
    let (send, lines) = mpsc::channel();
    forward(child.stdout.take().unwrap(), out_kind, send.clone());
    forward(child.stderr.take().unwrap(), ERR, send);
    // The input is short enough to fit in the pipe, so this can't block.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());

    *RUNNING.lock().unwrap() = Some(child);
    if STOPPING.load(Ordering::SeqCst)
        && let Some(child) = RUNNING.lock().unwrap().as_mut()
    {
        let _ = child.kill();
    }

    let deadline = Instant::now() + limit;
    let mut ended: Option<(Instant, i32)> = None;
    let mut timed_out = false;
    loop {
        let quiet = match lines.recv_timeout(Duration::from_millis(50)) {
            Ok((kind, line)) => {
                say(kind, &line);
                false
            }
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => {
                // Both outputs are closed, but the program may still be ending.
                std::thread::sleep(Duration::from_millis(10));
                true
            }
        };
        if ended.is_none()
            && let Some(child) = RUNNING.lock().unwrap().as_mut()
        {
            if let Ok(Some(status)) = child.try_wait() {
                ended = Some((Instant::now(), status.code().unwrap_or(-1)));
            } else if !timed_out && Instant::now() > deadline {
                timed_out = true;
                let _ = child.kill();
            }
        }
        // Something it started can hold the output open, so don't wait forever.
        if ended.is_some_and(|(at, _)| quiet || at.elapsed() > Duration::from_secs(2)) {
            break;
        }
    }
    *RUNNING.lock().unwrap() = None;
    if timed_out {
        say(TIMEOUT, "");
    }
    say(EXIT, &ended.map_or(-1, |(_, code)| code).to_string());
}

fn forward(
    from: impl Read + Send + 'static,
    kind: &'static str,
    to: mpsc::Sender<(&'static str, String)>,
) {
    std::thread::spawn(move || {
        let mut from = BufReader::new(from);
        let mut line = Vec::new();
        while matches!(from.read_until(b'\n', &mut line), Ok(n) if n > 0) {
            let text = String::from_utf8_lossy(&line).trim_end().to_string();
            if to.send((kind, text)).is_err() {
                break;
            }
            line.clear();
        }
    });
}
