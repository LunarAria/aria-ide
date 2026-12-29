//! Asks the core to try Claude Code, and turns its answers into plain words.

use std::{
    os::windows::process::CommandExt as _,
    path::PathBuf,
    process::Command,
    time::Duration,
};

use aria_core::{
    CLAUDE_STATUS, CLAUDE_TEST, ERR, EXIT, IGNORED, MISSING, OUT, STATUS, TIMEOUT,
    link::{Line, Link, wsl_args},
};
use serde_json::Value;

/// The Linux program that runs in WSL. Build it first, in the `core` folder.
const CORE: &[u8] =
    include_bytes!("../../core/target/x86_64-unknown-linux-musl/release/aria-core");

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub type Core = Option<Link>;

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Works { reply: String, detail: String },
    Failed { reason: String, fix: Option<String> },
}

fn failed(reason: impl Into<String>, fix: &str) -> Outcome {
    Outcome::Failed {
        reason: reason.into(),
        fix: Some(fix.into()),
    }
}

/// Ask Claude for one short reply and report whether your plan was used.
pub fn test(core: &mut Core) -> Outcome {
    let result = connect(core).and_then(|link| {
        let distro = link.distro.clone();
        let status = link.ask(CLAUDE_STATUS, Duration::from_secs(40))?;
        let account = match read_status(&status) {
            Ok(account) => account,
            Err(outcome) => return Ok(outcome),
        };
        let answer = link.ask(CLAUDE_TEST, Duration::from_secs(100))?;
        Ok(read_answer(&answer, &account, &distro))
    });
    result.unwrap_or_else(|error| {
        // Start afresh next time.
        *core = None;
        Outcome::Failed {
            reason: error.to_string(),
            fix: None,
        }
    })
}

fn connect(core: &mut Core) -> std::io::Result<&mut Link> {
    if core.is_none() {
        let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()));
        let mut command = Command::new(windows.join("System32").join("wsl.exe"));
        command
            .args(wsl_args(CORE.len()))
            .current_dir(&windows)
            .env("WSL_UTF8", "1")
            .creation_flags(CREATE_NO_WINDOW);
        // The first start of WSL can be slow.
        *core = Some(Link::start(command, CORE, Duration::from_secs(60))?);
    }
    Ok(core.as_mut().expect("just connected"))
}

#[derive(Debug, PartialEq)]
struct Account {
    plan: String,
    ignored: Vec<String>,
}

fn all(lines: &[Line], kind: &str, between: &str) -> String {
    let texts: Vec<_> = lines
        .iter()
        .filter(|line| line.0 == kind)
        .map(|line| line.1.as_str())
        .collect();
    texts.join(between).trim().to_string()
}

fn has(lines: &[Line], kind: &str) -> bool {
    lines.iter().any(|line| line.0 == kind)
}

fn text(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().trim().to_string()
}

fn or_unknown(text: String) -> String {
    if text.is_empty() {
        "not reported".into()
    } else {
        text
    }
}

fn read_status(lines: &[Line]) -> Result<Account, Outcome> {
    if has(lines, MISSING) {
        return Err(failed(
            "Claude Code is not installed in WSL.",
            "curl -fsSL https://claude.ai/install.sh | bash",
        ));
    }
    let Ok(status) = serde_json::from_str::<Value>(&all(lines, STATUS, "\n")) else {
        return Err(failed(
            "Couldn't read Claude Code's sign-in status.",
            "claude doctor",
        ));
    };
    if status["loggedIn"] != true {
        return Err(failed("Claude Code is not signed in.", "claude auth login"));
    }
    let method = text(&status, "authMethod");
    if method != "claude.ai" && method != "oauth_token" {
        return Err(failed(
            format!("Claude Code is signed in with \"{method}\", not your Claude plan."),
            "claude auth logout && claude auth login",
        ));
    }
    Ok(Account {
        plan: or_unknown(text(&status, "subscriptionType")),
        ignored: lines
            .iter()
            .filter(|line| line.0 == IGNORED)
            .map(|line| line.1.clone())
            .collect(),
    })
}

fn read_answer(lines: &[Line], account: &Account, distro: &str) -> Outcome {
    if has(lines, TIMEOUT) {
        return failed("Claude did not answer in time.", "claude doctor");
    }
    let (mut model, mut reply, mut problem) = (String::new(), String::new(), String::new());
    let mut ok = false;
    for line in lines.iter().filter(|line| line.0 == OUT) {
        let Ok(message) = serde_json::from_str::<Value>(&line.1) else {
            continue;
        };
        if message["type"] == "system" && message["subtype"] == "init" {
            model = text(&message, "model");
        }
        if message["type"] == "result" {
            ok = message["subtype"] == "success" && message["is_error"] != true;
            reply = text(&message, "result");
            let errors = message["errors"].as_array().into_iter().flatten();
            problem = errors
                .filter_map(Value::as_str)
                .chain([reply.as_str()])
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_string();
        }
    }
    if !ok || all(lines, EXIT, "") != "0" {
        if problem.is_empty() {
            problem = all(lines, ERR, "\n");
        }
        if problem.is_empty() {
            problem = "no reply arrived".into();
        }
        return failed(format!("Claude returned an error: {problem}"), "claude doctor");
    }
    let mut detail = format!(
        "Plan: {}\nModel: {}\nRunning in: {}",
        account.plan,
        or_unknown(model),
        if distro.is_empty() { "WSL" } else { distro },
    );
    if !account.ignored.is_empty() {
        detail += &format!("\nIgnored for this app: {}", account.ignored.join(", "));
    }
    Outcome::Works { reply, detail }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(lines: &[(&str, &str)]) -> Vec<Line> {
        lines.iter().map(|l| (l.0.into(), l.1.into())).collect()
    }

    fn reason(outcome: Outcome) -> String {
        match outcome {
            Outcome::Failed { reason, fix } => {
                assert!(fix.is_some());
                reason
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn reads_the_sign_in() {
        // Claude Code prints this over several lines.
        let account = read_status(&lines(&[
            ("ignored", "ANTHROPIC_API_KEY"),
            ("status", "{"),
            ("status", " \"loggedIn\": true, \"authMethod\": \"claude.ai\","),
            ("status", " \"subscriptionType\": \"pro\" }"),
            ("exit", "0"),
        ]));
        let expected = Account {
            plan: "pro".into(),
            ignored: vec!["ANTHROPIC_API_KEY".into()],
        };
        assert_eq!(account, Ok(expected));

        for (kind, text, expected) in [
            ("missing", "", "not installed"),
            ("status", "oops", "sign-in status"),
            ("status", r#"{"loggedIn":false,"authMethod":"none"}"#, "not signed in"),
            ("status", r#"{"loggedIn":true,"authMethod":"api_key"}"#, "not your Claude plan"),
        ] {
            let outcome = read_status(&lines(&[(kind, text), ("exit", "1")])).unwrap_err();
            assert!(reason(outcome).contains(expected));
        }
    }

    #[test]
    fn reads_the_reply() {
        let account = Account {
            plan: "pro".into(),
            ignored: vec![],
        };
        let good = r#"{"type":"result","subtype":"success","is_error":false,"result":"aria ready"}"#;
        let answer = lines(&[
            ("out", r#"{"type":"system","subtype":"init","model":"m"}"#),
            ("out", good),
            ("exit", "0"),
        ]);
        assert_eq!(
            read_answer(&answer, &account, "Ubuntu"),
            Outcome::Works {
                reply: "aria ready".into(),
                detail: "Plan: pro\nModel: m\nRunning in: Ubuntu".into(),
            }
        );

        let limit = r#"{"type":"result","subtype":"success","is_error":true,"result":"Limit reached"}"#;
        for (answer, expected) in [
            (vec![("out", limit), ("exit", "1")], "Limit reached"),
            (vec![("err", "broken"), ("exit", "2")], "broken"),
            (vec![("out", good), ("err", "late crash"), ("exit", "2")], "aria ready"),
            (vec![("exit", "0")], "no reply"),
            (vec![("timeout", ""), ("exit", "-1")], "in time"),
        ] {
            assert!(reason(read_answer(&lines(&answer), &account, "")).contains(expected));
        }
    }
}
