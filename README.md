# Workbench starter

A Windows window, a core service in WSL 2, and Claude running on your own plan. Written in Go, using only its standard library: no Node, no npm and no third-party packages.

## Set up (in Ubuntu)

You need Go 1.22 or newer, and Claude Code signed in with your Claude account.

```bash
sudo apt install -y git golang-go
git clone https://github.com/LunarAria/aria-ide.git ~/projects/aria-ide
cd ~/projects/aria-ide
./install.sh
./bin/workbench check-claude
```

`install.sh` runs the tests, builds both programs from this source, and copies the window to a `Workbench` folder in your Windows user folder. It downloads nothing. Run it again after any change or `git pull`, with the window closed.

`PASS` means Claude answered using your plan login. The test sends one short message, which uses a little of your allowance.

Then open `Workbench.exe` in that Windows folder and click **Test Claude**.

## What's here

| Folder | Purpose |
| --- | --- |
| `cmd/window` | Windows program: starts the core, opens an Edge app window |
| `cmd/workbench` | The core, plus the `check-claude` command |
| `internal/slot` | What a plugin can provide |
| `internal/core` | Local web server and access checks |
| `plugins/claude` | Fills the `agent` slot |
| `ui/static` | The page you see |

`workbench.json` picks the plugin for each slot.

## The native window (in progress)

`window/` is the Rust and GPUI window that will replace the Edge one. For now it opens, edits and saves one file, and doesn't talk to the core yet.

| Do this | How |
| --- | --- |
| Open | Ctrl+O, drop a file on the window, or `aria.exe path\to\file` |
| Save, Save as | Ctrl+S, Ctrl+Shift+S |
| New file | Ctrl+N |
| Find, replace | Ctrl+F, Ctrl+H |

GitHub builds and tries out `aria.exe` on Windows for each change to `window/`. To build it yourself you need Rust, Microsoft's C++ build tools and the Windows SDK, then run `cargo build --release --locked` in `window` from Windows.

Package versions are fixed in `window/Cargo.lock` and were checked against the package safety rules. Don't run `cargo update` or add a package without repeating those checks.

## How it's protected

- The core listens on `127.0.0.1` only. The window opens it with a link that works once and expires in a minute.
- Requests from other websites are refused.
- The app never reads or stores your Claude login.
- The Claude test runs with no file, shell or connected-tool access.

Programs already running under your Windows or Linux account are trusted. This app does not defend against malware on your PC.

## Not built yet

- Editor, chat, Trello and GitHub.
- Separate processes for plugins. For now they are compiled into the core.

Keep this app personal. If you share it, it needs to use Anthropic API keys instead of a Claude plan login.
