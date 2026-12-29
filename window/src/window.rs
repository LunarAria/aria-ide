use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use gpui::{
    App, AppContext as _, Bounds, ClipboardItem, Context, Entity, ExternalPaths, IntoElement, KeyBinding,
    PathPromptOptions, PromptLevel, Render, Subscription, Window, WindowBounds, WindowOptions,
    actions, div, prelude::*, px, size,
};
use gpui_component::{
    ActiveTheme as _, Root, Sizable as _, Theme, ThemeMode, TitleBar,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Editor, EditorState, InputEvent, Rope, RopeExt as _},
    status_bar::StatusBar,
    v_flex,
};

use crate::{
    claude::{self, Outcome},
    document::Document,
    perf,
};

actions!(aria, [New, Open, Save, SaveAs]);

pub fn run(file: Option<PathBuf>) {
    gpui_platform::application()
        .with_assets(gpui_kit_assets::Assets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            cx.bind_keys([
                KeyBinding::new("ctrl-n", New, None),
                KeyBinding::new("ctrl-o", Open, None),
                KeyBinding::new("ctrl-s", Save, None),
                KeyBinding::new("ctrl-shift-s", SaveAs, None),
            ]);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1100.), px(750.)),
                    cx,
                ))),
                window_min_size: Some(size(px(480.), px(320.))),
                ..TitleBar::window_options()
            };
            let opened = cx.open_window(options, |window, cx| {
                let view = cx.new(|cx| Aria::new(window, cx));
                if let Some(file) = file {
                    view.update(cx, |this, cx| this.load(&file, window, cx));
                }
                cx.new(|cx| Root::new(view, window, cx))
            });
            cx.spawn(async move |cx| {
                opened.await.expect("could not open the window");
                cx.update(|cx| cx.activate(true));
            })
            .detach();
        });
}

struct Aria {
    editor: Entity<EditorState>,
    document: Document,
    /// The text as last read or saved.
    saved: Rope,
    dirty: bool,
    /// A question or file dialog is open, so another must not start.
    asking: bool,
    started_ms: Option<u64>,
    memory_mb: Option<usize>,
    /// The core in WSL, started when it is first needed.
    core: Arc<Mutex<claude::Core>>,
    testing_claude: bool,
    _subscriptions: Vec<Subscription>,
}

impl Aria {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(true)
                .searchable(true)
                .soft_wrap(false)
                // A pause in typing starts a new undo step. Without this, one
                // undo removes everything typed in a row.
                .undo_group_interval(Duration::from_millis(500))
        });
        editor.update(cx, |editor, cx| editor.focus(window, cx));

        let subscriptions = vec![
            cx.subscribe_in(&editor, window, |this, editor, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = editor.read(cx).text();
                    // Comparing lengths first keeps typing cheap in large files.
                    let dirty = text.len() != this.saved.len() || *text != this.saved;
                    this.set_dirty(dirty, window, cx);
                }
            }),
            // The cursor position in the status bar follows the editor.
            cx.observe(&editor, |_, _, cx| cx.notify()),
        ];

        let view = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            view.update(cx, |this, cx| {
                if this.dirty {
                    this.unless_unsaved(window, cx, |_, window, _| window.remove_window());
                }
                !this.dirty
            })
            .unwrap_or(true)
        });

        // The first frame is on screen when the next one starts.
        cx.on_next_frame(window, |_, window, cx| {
            cx.on_next_frame(window, |this, _, cx| {
                this.started_ms = perf::since_launch_ms();
                this.memory_mb = perf::memory_mb();
                cx.notify();
            });
            window.refresh();
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let memory = perf::memory_mb();
                let alive = this.update(cx, |this, cx| {
                    if this.memory_mb != memory {
                        this.memory_mb = memory;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        let this = Self {
            editor,
            document: Document::default(),
            saved: Rope::new(),
            dirty: false,
            asking: false,
            started_ms: None,
            memory_mb: None,
            core: Arc::default(),
            testing_claude: false,
            _subscriptions: subscriptions,
        };
        this.update_title(window);
        this
    }

    fn update_title(&self, window: &mut Window) {
        let mark = if self.dirty { "\u{2022} " } else { "" };
        window.set_window_title(&format!("{mark}{} - Aria IDE", self.document.name()));
    }

    fn set_dirty(&mut self, dirty: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.dirty != dirty {
            self.dirty = dirty;
            self.update_title(window);
            cx.notify();
        }
    }

    fn show(
        &mut self,
        document: Document,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.update(cx, |editor, cx| {
            editor.set_value(text, window, cx);
            editor.focus(window, cx);
        });
        self.saved = self.editor.read(cx).text().clone();
        self.document = document;
        self.dirty = false;
        self.update_title(window);
        cx.notify();
    }

    fn load(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        match Document::open(path) {
            Ok((document, text)) => self.show(document, text, window, cx),
            Err(error) => self.report("Could not open the file", path, &error, window, cx),
        }
    }

    fn report(
        &mut self,
        what: &str,
        path: &Path,
        error: &std::io::Error,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.alert(what, &format!("{}\n\n{error}", path.display()), window, cx);
    }

    fn alert(&mut self, what: &str, detail: &str, window: &mut Window, cx: &mut Context<Self>) {
        let answer = window.prompt(PromptLevel::Critical, what, Some(detail), &["OK"], cx);
        cx.spawn(async move |_, _| {
            let _ = answer.await;
        })
        .detach();
    }

    /// Run `then` at once, or after the user agrees to save or drop their edits.
    fn unless_unsaved(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.asking {
            return;
        }
        if !self.dirty {
            return then(self, window, cx);
        }
        self.asking = true;
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Save changes to {}?", self.document.name()),
            Some("Your changes will be lost if you don't save them."),
            &["Save", "Don't save", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking = false;
                match answer {
                    Ok(0) => this.save(false, window, cx, then),
                    Ok(1) => then(this, window, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    /// Save, asking for a name if there is none, then run `then` if it worked.
    fn save(
        &mut self,
        ask_name: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.asking {
            return;
        }
        let known = self.document.path.clone();
        match known {
            Some(path) if !ask_name => {
                if !self.document.changed_on_disk() {
                    if self.write(&path, window, cx) {
                        then(self, window, cx);
                    }
                    return;
                }
                self.asking = true;
                let answer = window.prompt(
                    PromptLevel::Warning,
                    &format!("{} was changed by another program", self.document.name()),
                    Some("Saving now replaces that version with yours."),
                    &["Replace it", "Cancel"],
                    cx,
                );
                cx.spawn_in(window, async move |this, cx| {
                    let answer = answer.await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.asking = false;
                        if answer == Ok(0) && this.write(&path, window, cx) {
                            then(this, window, cx);
                        }
                    });
                })
                .detach();
            }
            known => {
                self.asking = true;
                let folder = known
                    .as_deref()
                    .and_then(Path::parent)
                    .map(Path::to_path_buf)
                    .or_else(std::env::home_dir)
                    .unwrap_or_default();
                let name = known.as_ref().map(|_| self.document.name());
                let choice = cx.prompt_for_new_path(&folder, name.as_deref());
                cx.spawn_in(window, async move |this, cx| {
                    let choice = choice.await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.asking = false;
                        match choice {
                            Ok(Ok(Some(path))) => {
                                if this.write(&path, window, cx) {
                                    then(this, window, cx);
                                }
                            }
                            Ok(Err(error)) => this.alert(
                                "Could not show the file picker",
                                &format!("{error:#}"),
                                window,
                                cx,
                            ),
                            _ => {}
                        }
                    });
                })
                .detach();
            }
        }
    }

    fn write(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let text = self.editor.read(cx).text().clone();
        match self.document.save(path, &text.to_string()) {
            Ok(()) => {
                self.saved = text;
                self.dirty = false;
                self.update_title(window);
                cx.notify();
                true
            }
            Err(error) => {
                self.report("Could not save the file", path, &error, window, cx);
                false
            }
        }
    }

    fn test_claude(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.testing_claude {
            return;
        }
        self.testing_claude = true;
        cx.notify();
        let core = self.core.clone();
        // This waits for WSL and Claude, so it must not run on the window's thread.
        let outcome = cx.background_spawn(async move {
            let mut core = core.lock().unwrap_or_else(|broken| broken.into_inner());
            claude::test(&mut core)
        });
        cx.spawn_in(window, async move |this, cx| {
            let outcome = outcome.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.testing_claude = false;
                cx.notify();
                this.show_outcome(outcome, window, cx);
            });
        })
        .detach();
    }

    fn show_outcome(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        let (level, title, detail, fix) = match outcome {
            Outcome::Works { reply, detail } => (
                PromptLevel::Info,
                format!("Claude replied: {reply}"),
                detail,
                None,
            ),
            Outcome::Failed { reason, fix } => (
                PromptLevel::Warning,
                "Claude isn't ready yet".to_string(),
                match fix {
                    Some(ref fix) => format!("{reason}\n\nIn Ubuntu, run:\n{fix}"),
                    None => reason,
                },
                fix,
            ),
        };
        let buttons: &[&str] = match fix {
            Some(_) => &["Copy command", "Close"],
            None => &["OK"],
        };
        let answer = window.prompt(level, &title, Some(&detail), buttons, cx);
        cx.spawn(async move |_, cx| {
            if let (Ok(0), Some(fix)) = (answer.await, fix) {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(fix.into())));
            }
        })
        .detach();
    }

    fn on_new(&mut self, _: &New, window: &mut Window, cx: &mut Context<Self>) {
        self.unless_unsaved(window, cx, |this, window, cx| {
            this.show(Document::default(), String::new(), window, cx);
        });
    }

    fn on_open(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        self.unless_unsaved(window, cx, |this, window, cx| {
            this.asking = true;
            let choice = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            });
            cx.spawn_in(window, async move |this, cx| {
                let choice = choice.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.asking = false;
                    match choice {
                        Ok(Ok(Some(paths))) => {
                            if let Some(path) = paths.first() {
                                this.load(path, window, cx);
                            }
                        }
                        Ok(Err(error)) => this.alert(
                            "Could not show the file picker",
                            &format!("{error:#}"),
                            window,
                            cx,
                        ),
                        _ => {}
                    }
                });
            })
            .detach();
        });
    }

    fn on_save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        self.save(false, window, cx, |_, _, _| {});
    }

    fn on_save_as(&mut self, _: &SaveAs, window: &mut Window, cx: &mut Context<Self>) {
        self.save(true, window, cx, |_, _, _| {});
    }

    fn on_drop(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = paths.paths().first().cloned() {
            self.unless_unsaved(window, cx, move |this, window, cx| {
                this.load(&path, window, cx)
            });
        }
    }
}

impl Render for Aria {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = self.editor.read(cx);
        let cursor = editor.cursor_position();
        let lines = editor.text().lines_len();
        let place = match &self.document.path {
            Some(path) => path.display().to_string(),
            None => "Not saved yet".into(),
        };
        let name = self.document.name();
        let title = if self.dirty {
            format!("{name} \u{2022}")
        } else {
            name
        };

        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_action(cx.listener(Self::on_new))
            .on_action(cx.listener(Self::on_open))
            .on_action(cx.listener(Self::on_save))
            .on_action(cx.listener(Self::on_save_as))
            .on_drop(cx.listener(Self::on_drop))
            .child(
                TitleBar::new().child(
                    h_flex()
                        .items_center()
                        .child(
                            // Without `occlude`, Windows takes a press here as the
                            // start of dragging the title bar and drops the click.
                            h_flex()
                                .occlude()
                                .gap_1()
                                .child(
                                    Button::new("open")
                                        .ghost()
                                        .small()
                                        .label("Open")
                                        .tooltip("Open a file (Ctrl+O)")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.on_open(&Open, window, cx)
                                        })),
                                )
                                .child(
                                    Button::new("save")
                                        .ghost()
                                        .small()
                                        .label("Save")
                                        .tooltip("Save (Ctrl+S)")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.on_save(&Save, window, cx)
                                        })),
                                )
                                .child(
                                    Button::new("claude")
                                        .ghost()
                                        .small()
                                        .label(if self.testing_claude {
                                            "Asking Claude\u{2026}"
                                        } else {
                                            "Test Claude"
                                        })
                                        .tooltip("Ask Claude for a two-word reply on your plan")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.test_claude(window, cx)
                                        })),
                                ),
                        )
                        .child(div().pl_3().text_sm().child(title)),
                ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    Editor::new(&self.editor)
                        .appearance(false)
                        .bordered(false)
                        .h(gpui::relative(1.))
                        .font_family("Consolas")
                        .text_size(px(14.)),
                ),
            )
            .child(
                StatusBar::new()
                    .left(place)
                    .right(format!(
                        "Ln {}, Col {}",
                        cursor.line + 1,
                        cursor.character + 1
                    ))
                    .right(if lines == 1 {
                        "1 line".into()
                    } else {
                        format!("{lines} lines")
                    })
                    .right(self.document.line_ending.label())
                    .when_some(self.started_ms, |bar, ms| {
                        bar.right(format!("Opened in {ms} ms"))
                    })
                    .when_some(self.memory_mb, |bar, mb| bar.right(format!("{mb} MB"))),
            )
    }
}
