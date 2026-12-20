use crate::{
    Config,
    bench::Benchmark,
    engine::{self, Model},
    surface::{Alignment, Colors},
};
use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        input::{Editor, EditorState, InputEvent, LineDecorationCollection},
        theme::{Theme, ThemeMode},
    },
    *,
};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

pub struct Probe {
    pub config: Config,
    pub editors: [Entity<EditorState>; 2],
    pub model: Option<Rc<Model>>,
    decorations: Vec<LineDecorationCollection>,
    _subscriptions: Vec<Subscription>,
    revision: u64,
    pub loading: bool,
    pub dirty: bool,
    pub wrap: bool,
    current: Option<usize>,
    pub status: String,
    pub install_ms: f64,
    load_started: Instant,
    pub ready_ms: f64,
    observed_scroll: [f64; 2],
    observed_wrap: [usize; 2],
    last_width: Pixels,
    sync_check_pending: bool,
    pub benchmark: Option<Benchmark>,
    pending: Option<Task<()>>,
}

impl Probe {
    pub fn new(config: Config, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut probe = Self::shell(config, window, cx);
        probe.load(false, window, cx);
        probe
    }

    pub fn shell(config: Config, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editors = [0, 1].map(|_| {
            cx.new(|cx| {
                EditorState::new(window, cx)
                    .line_number(true)
                    .soft_wrap(false)
                    .folding(false)
                    .undo_group_interval(Duration::ZERO)
            })
        });
        let mut subscriptions = Vec::new();
        for (side, editor) in editors.iter().enumerate() {
            subscriptions.push(cx.observe_in(
                editor,
                window,
                move |this: &mut Self, _, window, cx| {
                    this.coordinate(side, cx);
                    this.check_sync_next_frame(window, cx);
                },
            ));
            subscriptions.push(cx.subscribe(
                editor,
                |this: &mut Self, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.revision += 1;
                        this.dirty = true;
                        for editor in &this.editors {
                            editor.update(cx, |s, cx| s.set_spacer_provider(None, cx));
                        }
                        for collection in &this.decorations {
                            collection.clear(cx);
                        }
                        this.status = "内容已修改 · 重新比较更新差异；原文件不会被覆盖".into();
                        cx.notify();
                    }
                },
            ));
        }
        Self {
            config,
            editors,
            model: None,
            decorations: vec![],
            _subscriptions: subscriptions,
            revision: 0,
            loading: false,
            dirty: false,
            wrap: false,
            current: None,
            status: "正在后台加载并比较…".into(),
            install_ms: 0.,
            load_started: Instant::now(),
            ready_ms: 0.,
            observed_scroll: [0.; 2],
            observed_wrap: [0; 2],
            last_width: px(0.),
            sync_check_pending: false,
            benchmark: None,
            pending: None,
        }
    }

    fn coordinate(&mut self, side: usize, cx: &mut Context<Self>) {
        let source = self.editors[side].read(cx);
        let y = source.scroll_y_f64();
        let wraps = source.display_map().wrap_row_count();
        if (y - self.observed_scroll[side]).abs() > 0.1 {
            self.observed_scroll[side] = y;
            let other = 1 - side;
            let peer_y = self.editors[other].read(cx).scroll_y_f64();
            if (peer_y - y).abs() > 0.1 {
                // Use the immediate delta API: deferred setters still report the old
                // position until layout, which otherwise creates observer feedback.
                self.editors[other].update(cx, |s, cx| s.scroll_by_y_f64(y - peer_y, cx));
            }
            self.observed_scroll[other] = self.editors[other].read(cx).scroll_y_f64();
        }
        if wraps != self.observed_wrap[side] {
            self.observed_wrap[side] = wraps;
            self.editors[1 - side].update(cx, |s, cx| s.refresh_spacers(cx));
        }
    }

    fn check_sync_next_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sync_check_pending {
            return;
        }
        self.sync_check_pending = true;
        let view = cx.entity().downgrade();
        window.on_next_frame(move |_, cx| {
            let _ = view.update(cx, |this, cx| {
                this.sync_check_pending = false;
                this.coordinate(0, cx);
                this.coordinate(1, cx);
            });
        });
    }

    pub fn load(&mut self, edited: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.load_started = Instant::now();
        self.status = "正在后台运行 bcr diff 引擎…".into();
        let revision = self.revision;
        let texts = edited.then(|| {
            (
                self.editors[0].read(cx).value().to_string(),
                self.editors[1].read(cx).value().to_string(),
            )
        });
        let config = self.config.clone();
        let job = cx.background_spawn(async move {
            let (left, right) = if let Some(texts) = texts {
                texts
            } else if let Some((l, r)) = config.files {
                (std::fs::read_to_string(l)?, std::fs::read_to_string(r)?)
            } else {
                engine::fixture(config.lines)
            };
            engine::compare(left, right, &engine::default_binary())
        });
        self.pending = Some(cx.spawn_in(window, async move |view, cx| {
            let result: anyhow::Result<Model> = job.await;
            let _ = view.update_in(cx, |this, window, cx| {
                this.loading = false;
                if this.revision != revision {
                    this.status = "比较期间内容已变化，请重新比较".into();
                    cx.notify();
                    return;
                }
                match result {
                    Ok(model) => this.install(model, !edited, window, cx),
                    Err(error) => {
                        this.status = format!("加载失败：{error:#}");
                        eprintln!("{}", this.status);
                        cx.notify();
                    }
                }
            });
        }));
        cx.notify();
    }

    pub fn install(
        &mut self,
        model: Model,
        replace_text: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = Instant::now();
        self.loading = true;
        let model = Rc::new(model);
        for collection in self.decorations.drain(..) {
            collection.dispose(cx);
        }
        for side in 0..2 {
            let value = if side == 0 { &model.left } else { &model.right };
            let peers = self.editors.each_ref().map(|e| e.downgrade());
            self.editors[side].update(cx, |s, cx| {
                if replace_text {
                    s.set_value(value.clone(), window, cx);
                }
                s.set_spacer_provider(
                    Some(Rc::new(Alignment {
                        model: model.clone(),
                        side,
                        editors: peers,
                    })),
                    cx,
                );
                if self.config.highlight {
                    s.set_highlighter("rust", cx);
                }
            });
            let collection = self.editors[side].update(cx, |s, cx| {
                s.create_line_decorations_collection(
                    Rc::new(Colors {
                        model: model.clone(),
                        side,
                    }),
                    cx,
                )
            });
            self.decorations.push(collection);
        }
        self.install_ms = start.elapsed().as_secs_f64() * 1000.;
        self.model = Some(model);
        self.dirty = false;
        self.loading = false;
        self.status = "就绪 · 可选择复制、编辑、⌘Z 撤销、⌘F 搜索 · 修改仅保留在内存".into();
        self.ready_ms = self.load_started.elapsed().as_secs_f64() * 1000.;
        self.current = None;
        if self.config.benchmark {
            self.start_benchmark(window, cx);
        }
        cx.notify();
    }

    fn navigate(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(model) = &self.model else {
            return;
        };
        let n = model.changes.len();
        if n == 0 || self.dirty {
            return;
        }
        let current = match (self.current, forward) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        self.current = Some(current);
        let pair = model.pairs[model.changes[current]];
        let (side, line) = match (pair.left, pair.right) {
            (Some(line), _) => (0, line),
            (_, Some(line)) => (1, line),
            _ => return,
        };
        let row = self.editors[side]
            .read(cx)
            .display_map()
            .buffer_line_to_display_row(line);
        let height = self.editors[side]
            .read(cx)
            .line_height()
            .map_or(20., |h| f64::from(f32::from(h)));
        self.editors[side].update(cx, |s, cx| {
            let target = -(row as f64 * height - 80.).max(0.);
            s.scroll_by_y_f64(target - s.scroll_y_f64(), cx)
        });
        cx.notify();
    }

    pub fn toggle_wrap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wrap = !self.wrap;
        for editor in &self.editors {
            editor.update(cx, |s, cx| s.set_soft_wrap(self.wrap, window, cx));
        }
        self.refresh_alignment_next_frame(window, cx);
        cx.notify();
    }

    fn refresh_alignment_next_frame(&self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        window.on_next_frame(move |_, cx| {
            let _ = view.update(cx, |this, cx| {
                for editor in &this.editors {
                    editor.update(cx, |s, cx| s.refresh_spacers(cx));
                }
            });
        });
    }
}

impl Render for Probe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.last_width != window.viewport_size().width {
            self.last_width = window.viewport_size().width;
            self.refresh_alignment_next_frame(window, cx);
        }
        let t = cx.theme();
        let (bg, fg, muted, border, toolbar) = (
            t.background,
            t.foreground,
            t.muted_foreground,
            t.border,
            t.secondary,
        );
        let summary = self
            .model
            .as_ref()
            .map(|m| {
                format!(
                    "{} / {} 行 · {} 处差异",
                    m.tags[0].len(),
                    m.tags[1].len(),
                    m.changes.len()
                )
            })
            .unwrap_or_else(|| "后台加载中".into());
        div()
            .id("probe")
            .size_full()
            .flex()
            .flex_col()
            .bg(bg)
            .text_color(fg)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_5()
                    .py_3()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("bcr"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(muted)
                                    .child("文本比较 / GPUI 验证"),
                            ),
                    )
                    .child(div().text_sm().text_color(muted).child(summary)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_2()
                    .bg(toolbar)
                    .border_b_1()
                    .border_color(border)
                    .child(
                        Button::new("prev-diff")
                            .label("上一差异")
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.navigate(false, cx))),
                    )
                    .child(
                        Button::new("next-diff")
                            .label("下一差异")
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.navigate(true, cx))),
                    )
                    .child(
                        Button::new("wrap")
                            .label(if self.wrap {
                                "关闭换行"
                            } else {
                                "自动换行"
                            })
                            .ghost()
                            .small()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.toggle_wrap(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("theme")
                            .label("切换主题")
                            .ghost()
                            .small()
                            .on_click(|_, window, cx| {
                                let mode = if cx.theme().is_dark() {
                                    ThemeMode::Light
                                } else {
                                    ThemeMode::Dark
                                };
                                Theme::change(mode, Some(window), cx);
                            }),
                    )
                    .child(
                        Button::new("recompare")
                            .label("重新比较")
                            .primary()
                            .small()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.load(true, window, cx)),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("benchmark")
                            .label("运行性能验证")
                            .ghost()
                            .small()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.start_benchmark(window, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .children((0..2).map(|side| {
                        let label = if side == 0 {
                            "left-editor"
                        } else {
                            "right-editor"
                        };
                        div()
                            .id(if side == 0 { "left-pane" } else { "right-pane" })
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .border_r_1()
                            .border_color(border)
                            .child(
                                div()
                                    .h(px(38.))
                                    .flex()
                                    .items_center()
                                    .px_4()
                                    .border_b_1()
                                    .border_color(border)
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(
                                        if side == 0 {
                                            "LEFT · 原始版本"
                                        } else {
                                            "RIGHT · 修改版本"
                                        },
                                    )),
                            )
                            .child(
                                div().id(label).flex_1().min_h_0().child(
                                    Editor::new(&self.editors[side])
                                        .h_full()
                                        .w_full()
                                        .bordered(false)
                                        .text_size(px(13.))
                                        .aria_label(label),
                                ),
                            )
                    })),
            )
            .child(
                div()
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .px_4()
                    .border_t_1()
                    .border_color(border)
                    .text_xs()
                    .text_color(muted)
                    .child(self.status.clone()),
            )
    }
}
