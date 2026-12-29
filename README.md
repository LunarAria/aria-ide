# Aria IDE

A personal workbench: a native Windows window for editing, with Claude, Trello and GitHub to follow. Written in Rust, with no Node, no npm and no browser engine.

## Get it

Open the newest green run on the [Actions page](https://github.com/LunarAria/aria-ide/actions), download `aria-windows` and run `aria.exe`. It's unsigned, so Windows may warn you.

There is nothing to install in Ubuntu except Claude Code, signed in with your Claude account:

```bash
curl -fsSL https://claude.ai/install.sh | bash
claude auth login
```

**Test Claude** in the title bar asks for a two-word reply, which uses a little of your plan's allowance.

| Do this | How |
| --- | --- |
| Open | Ctrl+O, drop a file on the window, or `aria.exe path\to\file` |
| Save, Save as | Ctrl+S, Ctrl+Shift+S |
| New file | Ctrl+N |
| Find, replace | Ctrl+F, Ctrl+H |

## What's here

| Folder | Purpose |
| --- | --- |
| `window` | The Windows program, drawn with GPUI |
| `core` | The background service. It runs Claude Code inside WSL, and uses only Rust's standard library |

`aria.exe` carries the core inside it. When you first use Claude, it starts the core in your default WSL distribution, and the core deletes its own file once it's running. Closing the window stops it.

## How it's protected

- The window and the core talk over the core's own input and output. No network port is opened.
- The app never reads or stores your Claude login.
- API keys set in your environment are hidden from Claude Code, so your plan is used.
- The Claude test runs with no file, shell or connected-tool access.
- Package versions are fixed in `window/Cargo.lock` and were checked against the package safety rules. Don't run `cargo update` or add a package without repeating those checks.

Programs already running under your Windows or Linux account are trusted. This app does not defend against malware on your PC.

## Build it yourself

You need Windows with Rust, Microsoft's C++ build tools and the Windows SDK. Build the core first, because the window includes it:

```powershell
cd core; cargo build --release --locked --target x86_64-unknown-linux-musl
cd ../window; cargo build --release --locked
```

## Not built yet

- File tree, tabs, syntax colors, chat, Trello and GitHub.
- Plugins. They will be WASM files, starting with Trello.

Keep this app personal. If you share it, it needs to use Anthropic API keys instead of a Claude plan login.
