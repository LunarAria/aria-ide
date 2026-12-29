//! Starts the real core the way the window does, with a stand-in for Claude Code.
#![cfg(unix)]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

use aria_core::{
    CLAUDE_STATUS, CLAUDE_TEST,
    link::{Line, Link, wsl_args},
};

const WAIT: Duration = Duration::from_secs(10);

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        // The space checks that folder names stay whole.
        let dir = std::env::temp_dir().join(format!("aria home {name} {}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".local/bin")).unwrap();
        fs::create_dir_all(dir.join("tmp")).unwrap();
        Self(dir)
    }

    fn claude(self, test: &str) -> Self {
        let file = self.0.join(".local/bin/claude");
        let script = format!(
            "#!/bin/sh\nif [ \"$1\" = auth ]; then printf '{{\\n \"loggedIn\": true\\n}}\\n'; exit 0; fi\n\
             cat > \"$HOME/prompt\"; env > \"$HOME/env\"; pwd > \"$HOME/dir\"; printf '%s|' \"$@\" > \"$HOME/args\"\n{test}\n"
        );
        fs::write(&file, script).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        self
    }

    fn start(&self) -> Link {
        let core = fs::read(env!("CARGO_BIN_EXE_aria-core")).unwrap();
        // The same arguments as on Windows, minus `wsl.exe` and `--exec`.
        let args = wsl_args(core.len());
        let mut command = Command::new(&args[1]);
        command
            .args(&args[2..])
            .env_clear()
            .env("HOME", &self.0)
            .env("TMPDIR", self.0.join("tmp"))
            .env("PATH", "/mnt/c/fake:/usr/bin:/bin")
            .env("WSL_DISTRO_NAME", "Ubuntu")
            .env("ANTHROPIC_API_KEY", "test-only")
            .env("ARIA_CORE_TEST_LIMIT_MS", "3000");
        Link::start(command, &core, WAIT).unwrap()
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }

    fn entries(&self, name: &str) -> usize {
        fs::read_dir(self.0.join(name)).unwrap().count()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn line(kind: &str, text: &str) -> Line {
    (kind.into(), text.into())
}

#[test]
fn answers_and_leaves_nothing_behind() {
    let home = Home::new("ok").claude("echo '{\"a\":1}'; echo warning >&2; exit 3");
    let mut link = home.start();
    assert_eq!(link.distro, "Ubuntu");
    assert_eq!(home.entries(".cache/aria"), 0, "the core deletes its file");

    assert_eq!(
        link.ask(CLAUDE_STATUS, WAIT).unwrap(),
        [
            line("ignored", "ANTHROPIC_API_KEY"),
            line("status", "{"),
            line("status", " \"loggedIn\": true"),
            line("status", "}"),
            line("exit", "0"),
        ]
    );
    let answer = link.ask(CLAUDE_TEST, WAIT).unwrap();
    assert!(answer.contains(&line("out", "{\"a\":1}")), "{answer:?}");
    assert!(answer.contains(&line("err", "warning")), "{answer:?}");
    assert_eq!(answer.last(), Some(&line("exit", "3")));

    assert!(!home.read("env").contains("test-only"), "the key is hidden");
    assert!(home.read("prompt").contains("aria ready"));
    assert!(
        home.read("args")
            .contains("--tools||--strict-mcp-config|--setting-sources||")
    );
    assert_eq!(home.entries("tmp"), 0, "the temporary folder is removed");

    assert_eq!(link.ask("other", WAIT).unwrap()[0].0, "err");
}

#[test]
fn says_when_claude_is_missing() {
    // The fake PATH entry under /mnt must not count either.
    let home = Home::new("missing");
    assert_eq!(
        home.start().ask(CLAUDE_STATUS, WAIT).unwrap(),
        [line("missing", "")]
    );
}

#[test]
fn stops_claude_when_it_takes_too_long() {
    let home = Home::new("slow").claude("exec sleep 60");
    let answer = home.start().ask(CLAUDE_TEST, WAIT).unwrap();
    assert_eq!(answer, [line("timeout", ""), line("exit", "-1")]);
}

#[test]
fn stops_claude_when_the_window_closes() {
    let home = Home::new("closed").claude("echo $$ > \"$HOME/pid\"; echo started; exec sleep 60");
    let mut link = home.start();
    // Give up on the answer early, as a closing window does.
    assert!(link.ask(CLAUDE_TEST, Duration::from_millis(800)).is_err());
    let pid = home.read("pid");
    let closing = Instant::now();
    drop(link);
    assert!(
        closing.elapsed() < Duration::from_secs(3),
        "stopped by itself"
    );
    let gone = !PathBuf::from(format!("/proc/{}", pid.trim())).exists();
    assert!(gone, "Claude is still running");
    assert_eq!(home.entries("tmp"), 0);
}

#[test]
fn explains_a_failed_start() {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "echo no distribution; echo details >&2; exit 1"]);
    let error = Link::start(command, b"core", WAIT)
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("no distribution") && error.contains("details"),
        "{error}"
    );
}
