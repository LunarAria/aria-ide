//! The window's side: starts the core and sends it requests.

use std::{
    ffi::OsString,
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

use crate::{DONE, READY};

/// One line of an answer: its kind, then its text.
pub type Line = (String, String);

pub struct Link {
    child: Child,
    input: Option<ChildStdin>,
    lines: Receiver<String>,
    pub distro: String,
}

/// Arguments for `wsl.exe` that run the `size` bytes sent as input.
///
/// The core is sent fresh each time, so it always matches the window and
/// nothing has to be installed. It deletes its own file once it is running.
/// The script has no quotes or backslashes, because Windows and WSL disagree
/// on those. An empty `IFS` keeps folder names with spaces whole.
pub fn wsl_args(size: usize) -> Vec<OsString> {
    let script = format!(
        "IFS=;umask 077;d=${{HOME:-/tmp}}/.cache/aria;mkdir -p $d&&f=$(mktemp $d/core.XXXXXX)\
         &&head -c {size} >$f&&chmod 700 $f&&exec $f serve"
    );
    ["--exec", "/bin/sh", "-c", &script]
        .map(OsString::from)
        .into()
}

impl Link {
    /// Run `command`, send it the core, and wait until the core is ready.
    pub fn start(mut command: Command, core: &[u8], wait: Duration) -> io::Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take().expect("input is piped");
        let output = child.stdout.take().expect("output is piped");
        let errors = child.stderr.take().expect("errors are piped");

        let (send, lines) = mpsc::channel();
        std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            let mut line = Vec::new();
            while matches!(output.read_until(b'\n', &mut line), Ok(n) if n > 0) {
                let text = String::from_utf8_lossy(&line).trim_end().to_string();
                if send.send(text).is_err() {
                    break;
                }
                line.clear();
            }
        });
        // Keep draining errors so the core never blocks, but only keep the start.
        let said = Arc::new(Mutex::new(String::new()));
        let keep = said.clone();
        std::thread::spawn(move || {
            let mut errors = errors;
            let mut chunk = [0; 1024];
            while let Ok(n @ 1..) = errors.read(&mut chunk) {
                let mut said = keep.lock().unwrap();
                if said.len() < 4096 {
                    said.push_str(&String::from_utf8_lossy(&chunk[..n]));
                }
            }
        });

        // Sending can block while WSL starts, so the deadline is kept elsewhere.
        let core = core.to_vec();
        let (sent, input_back) = mpsc::channel();
        std::thread::spawn(move || {
            let result = input.write_all(&core).and_then(|()| input.flush());
            let _ = sent.send(result.map(|()| input));
        });

        let deadline = Instant::now() + wait;
        // `wsl.exe` prints its own problems as ordinary output.
        let mut other = String::new();
        let distro = loop {
            match lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(line) => match line.strip_prefix(READY) {
                    Some(distro) => break distro.trim().to_string(),
                    None if other.len() < 4096 => {
                        other.push_str(&line);
                        other.push('\n');
                    }
                    None => {}
                },
                Err(why) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    // Give the last error text a moment to arrive.
                    std::thread::sleep(Duration::from_millis(50));
                    other.push_str(&said.lock().unwrap());
                    let what = match why {
                        RecvTimeoutError::Timeout => "WSL did not answer in time.",
                        RecvTimeoutError::Disconnected => "WSL stopped before it was ready.",
                    };
                    return Err(io::Error::other(
                        format!("{what}\n\n{}", other.trim()).trim_end().to_string(),
                    ));
                }
            }
        };
        let input = input_back
            .recv()
            .map_err(|_| io::Error::other("The core could not be sent to WSL."))??;
        Ok(Self {
            child,
            input: Some(input),
            lines,
            distro,
        })
    }

    /// Send one request and collect its answer. After an error, drop the link.
    pub fn ask(&mut self, request: &str, wait: Duration) -> io::Result<Vec<Line>> {
        let input = self.input.as_mut().expect("open until dropped");
        writeln!(input, "{request}")?;
        input.flush()?;
        let deadline = Instant::now() + wait;
        let mut answer = Vec::new();
        loop {
            let line = self
                .lines
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| io::Error::other("The connection to WSL was lost."))?;
            let (kind, text) = line.split_once(' ').unwrap_or((&line, ""));
            if kind == DONE {
                return Ok(answer);
            }
            answer.push((kind.into(), text.into()));
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // The core stops when its input closes. Only force it if it doesn't.
        drop(self.input.take());
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
