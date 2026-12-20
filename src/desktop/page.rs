use super::*;
use super::{
    engine::{Model, Source, Tag},
    grid::{Data, Grid},
    surface::{Alignment, Colors},
};
use crate::mergeview::Resolution;
use gpui_kit::component::input::{
    Editor, EditorState, Input, InputEvent, InputState, LineDecorationCollection, Position,
    RopeExt, TextDecoration, TextDecorationCollection,
};
use std::{rc::Rc, time::Duration};

#[path = "advanced.rs"]
mod advanced;
#[path = "operations.rs"]
mod operations;

enum Loaded {
    Text(Box<([Source; 2], Model)>),
    Grid(Kind, Box<Data>),
}
fn read(spec: &Spec) -> anyhow::Result<Loaded> {
    if let Some(text) = &spec.initial_text {
        let sources = text.each_ref().map(|s| Source::decode(s.as_bytes()));
        return Ok(Loaded::Text(Box::new((
            sources,
            engine::compare_aligned(text.clone(), &spec.opts, &[])?,
        ))));
    }
    match spec.kind {
        Kind::Diff | Kind::Edit | Kind::Patch => {
            let [a, b] = [0, 1].map(|side| {
                if !spec.member[side].is_empty() {
                    Ok(Source::decode(&spec.read_bytes(side)?))
                } else {
                    Source::read(spec.paths()[side])
                }
            });
            let mut sources = [a?, b?];
            if sources.iter().any(|s| s.file.is_binary) {
                return Ok(Loaded::Grid(
                    Kind::Hex,
                    Box::new(Data::load(&Spec {
                        kind: Kind::Hex,
                        ..spec.clone()
                    })?),
                ));
            }
            if spec.kind == Kind::Patch {
                let patch = crate::patchview::parse_patch(&sources[0].file.text)
                    .ok_or_else(|| anyhow::anyhow!("不是有效的 unified diff 补丁"))?;
                sources[0].file.text = patch.left;
                sources[1].file.text = patch.right;
            }
            let text = sources.each_ref().map(|s| s.file.text.clone());
            let model = engine::compare_aligned(text, &spec.opts, &[])?;
            Ok(Loaded::Text(Box::new((sources, model))))
        }
        kind => Ok(Loaded::Grid(kind, Box::new(Data::load(spec)?))),
    }
}

pub(super) struct Page {
    pub spec: Spec,
    pub focus: FocusHandle,
    pub editors: [Entity<EditorState>; 2],
    sources: [Source; 2],
    pub model: Option<Rc<Model>>,
    spans: Vec<TextDecorationCollection>,
    decorations: Vec<LineDecorationCollection>,
    _subscriptions: Vec<Subscription>,
    pending: Option<Task<()>>,
    pub current: Option<usize>,
    side: usize,
    modified: [bool; 2],
    loading: bool,
    picking: bool,
    stale: bool,
    wrap: bool,
    status: String,
    observed_scroll: [f64; 2],
    observed_wrap: [usize; 2],
    last_viewport: Size<Pixels>,
    sync_check_pending: bool,
    search: Entity<InputState>,
    replacement: Entity<InputState>,
    line: Entity<InputState>,
    find: bool,
    filter: usize,
    grid: Grid,
    operations: bool,
    option: Entity<InputState>,
    pub busy: bool,
    output: Entity<EditorState>,
    merge_preview: bool,
    one_merge_line: bool,
    cell: Option<(usize, usize, usize)>,
    directory_back: Vec<[String; 2]>,
    directory_forward: Vec<[String; 2]>,
    bookmarks: [Option<Position>; 2],
    anchors: Vec<[usize; 2]>,
    anchor_start: Option<(usize, usize)>,
    show_space: bool,
    show_syntax: bool,
    show_info: bool,
    vertical: bool,
    locked: bool,
    line_numbers: bool,
}
impl EventEmitter<Spec> for Page {}
impl Page {
    pub fn dirty(&self) -> bool {
        self.busy || self.modified.contains(&true)
    }
    fn text(&self) -> bool {
        matches!(self.spec.kind, Kind::Diff | Kind::Edit | Kind::Patch)
    }
    fn editable(&self) -> bool {
        matches!(self.spec.kind, Kind::Diff | Kind::Edit)
            && self.spec.member.iter().all(String::is_empty)
    }
    pub fn new(spec: Spec, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self::shell(spec, w, cx);
        p.reload(w, cx);
        p
    }
    pub fn shell(spec: Spec, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("查找")));
        let replacement = cx.new(|cx| InputState::new(window, cx).placeholder("替换为"));
        let line = cx.new(|cx| InputState::new(window, cx).placeholder(tr("行号")));
        let option = cx.new(|cx| InputState::new(window, cx).placeholder("参数"));
        let output = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(true)
                .soft_wrap(false)
                .folding(false)
        });
        let editors = [0, 1].map(|_| {
            cx.new(|cx| {
                EditorState::new(window, cx)
                    .line_number(true)
                    .soft_wrap(false)
                    .folding(false)
                    .searchable(false)
                    .undo_group_interval(Duration::ZERO)
            })
        });
        let mut subs = vec![cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, e: &InputEvent, w, cx| match e {
                InputEvent::PressEnter { shift, .. } => this.find_next(*shift, w, cx),
                InputEvent::Change if !this.text() => this.apply_filter(cx),
                _ => {}
            },
        )];
        subs.push(cx.subscribe_in(
            &line,
            window,
            |this: &mut Self, _, e: &InputEvent, w, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    this.jump(w, cx)
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &replacement,
            window,
            |this: &mut Self, _, e: &InputEvent, w, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    this.replace_match(w, cx)
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &option,
            window,
            |this: &mut Self, _, e: &InputEvent, _, cx| {
                if this.cell.is_some() && matches!(e, InputEvent::PressEnter { .. }) {
                    this.grid_edit(operations::EditGrid::SetCell, cx);
                }
            },
        ));
        for (side, editor) in editors.iter().enumerate() {
            subs.push(
                cx.observe_in(editor, window, move |this: &mut Self, _, window, cx| {
                    if this.spec.kind != Kind::Edit {
                        this.coordinate(side, cx);
                        this.check_sync_next_frame(window, cx);
                    }
                }),
            );
            let handle = editor.read(cx).focus_handle(cx);
            subs.push(cx.on_focus(&handle, window, move |this, _, cx| {
                this.side = side;
                cx.notify()
            }));
            subs.push(cx.subscribe_in(
                editor,
                window,
                move |this: &mut Self, _, e: &InputEvent, w, cx| {
                    if matches!(e, InputEvent::Change) {
                        this.side = side;
                        this.changed(side, w, cx)
                    }
                },
            ));
        }
        Self {
            spec,
            focus,
            editors,
            sources: [Source::blank(), Source::blank()],
            model: None,
            spans: vec![],
            decorations: vec![],
            _subscriptions: subs,
            pending: None,
            current: None,
            side: 0,
            modified: [false; 2],
            loading: false,
            picking: false,
            stale: false,
            wrap: false,
            status: String::new(),
            observed_scroll: [0.; 2],
            observed_wrap: [0; 2],
            last_viewport: Size::default(),
            sync_check_pending: false,
            search,
            replacement,
            line,
            find: false,
            filter: 0,
            grid: Grid::default(),
            operations: false,
            option,
            busy: false,
            output,
            merge_preview: true,
            one_merge_line: false,
            cell: None,
            directory_back: vec![],
            directory_forward: vec![],
            bookmarks: [None; 2],
            anchors: vec![],
            anchor_start: None,
            show_space: false,
            show_syntax: true,
            show_info: true,
            vertical: false,
            locked: false,
            line_numbers: true,
        }
    }
    fn reload(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.pending = None;
        self.loading = false;
        self.stale = false;
        self.model = None;
        self.grid = Grid::default();
        self.cell = None;
        self.current = None;
        self.filter = 0;
        self.modified = [false; 2];
        self.status.clear();
        self.bookmarks = [None; 2];
        self.anchors.clear();
        self.anchor_start = None;
        self.focus.focus(w, cx);
        if self.spec.kind == Kind::FindFiles
            && (self.spec.left.is_empty() || self.spec.needle.is_empty())
        {
            cx.notify();
            return;
        }
        if !matches!(self.spec.kind, Kind::FindFiles)
            && self.spec.kind != Kind::Diff
            && self.spec.kind != Kind::Edit
            && self.spec.kind != Kind::Patch
            && self.spec.paths().contains(&"")
        {
            cx.notify();
            return;
        }
        self.loading = true;
        let spec = self.spec.clone();
        let job = cx.background_spawn(async move { read(&spec) });
        self.pending = Some(cx.spawn_in(w, async move |page, cx| {
            let result = job.await;
            let _ = page.update_in(cx, |this, w, cx| {
                this.loading = false;
                match result {
                    Ok(Loaded::Text(pair)) => {
                        let (sources, model) = *pair;
                        this.sources = sources;
                        this.install(model, true, w, cx);
                        if let Some(line) = this.spec.opening_line {
                            let editor = this.editors[0].clone();
                            w.on_next_frame(move |w, cx| {
                                editor.update(cx, |s, cx| {
                                    s.set_cursor_position(Position::new(line, 0), w, cx)
                                })
                            });
                        }
                    }
                    Ok(Loaded::Grid(kind, data)) => {
                        this.spec.kind = kind;
                        this.grid.data = *data;
                        this.update_merge_preview(w, cx);
                        this.apply_filter(cx)
                    }
                    Err(e) => this.status = format!("无法打开 · {e:#}"),
                }
                cx.notify()
            });
        }));
        cx.notify()
    }
    fn changed(&mut self, side: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.modified[side] =
            self.editors[side].read(cx).text() != self.sources[side].file.text.as_str();
        self.status.clear();
        if self.spec.kind == Kind::Diff {
            self.anchors.clear();
            self.anchor_start = None;
            self.recompare(true, w, cx)
        }
        cx.notify()
    }
    fn recompare(&mut self, debounce: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.model.is_none() {
            return;
        }
        if !self.stale {
            self.stale = true;
            self.current = None;
            for e in &self.editors {
                e.update(cx, |s, cx| {
                    s.set_spacer_provider(None, cx);
                })
            }
            for d in &self.spans {
                d.clear(cx)
            }
            for d in self.decorations.drain(..) {
                d.dispose(cx)
            }
        }
        let opts = self.spec.opts.clone();
        let anchors = self.anchors.clone();
        // Dropping the previous task cancels its continuation, including any pending install.
        self.pending = Some(cx.spawn_in(w, async move |page, cx| {
            if debounce {
                cx.background_executor()
                    .timer(Duration::from_millis(240))
                    .await;
            }
            let Ok(text) = page.update(cx, |this, cx| {
                this.editors
                    .each_ref()
                    .map(|e| e.read(cx).text().to_string())
            }) else {
                return;
            };
            let result = cx
                .background_spawn(async move { engine::compare_aligned(text, &opts, &anchors) })
                .await;
            let _ = page.update_in(cx, |this, w, cx| match result {
                Ok(m) => this.install(m, false, w, cx),
                Err(e) => {
                    this.status = e.to_string();
                    cx.notify()
                }
            });
        }));
        cx.notify()
    }
    pub fn install(&mut self, model: Model, replace: bool, w: &mut Window, cx: &mut Context<Self>) {
        let model = Rc::new(model);
        self.current = None;
        self.stale = false;
        self.loading = false;

        for d in self.decorations.drain(..) {
            d.dispose(cx)
        }
        for side in 0..2 {
            let peers = self.editors.each_ref().map(|e| e.downgrade());
            let d = self.editors[side].update(cx, |s, cx| {
                if replace {
                    s.set_value(model.text[side].clone(), w, cx);
                    let suffix = ext(self.spec.paths()[side]);
                    let language = match suffix.as_str() {
                        "rs" => "rust",
                        "py" => "python",
                        "ts" => "typescript",
                        "js" => "javascript",
                        "md" => "markdown",
                        v => v,
                    };
                    s.set_highlighter(
                        if self.show_syntax {
                            language.to_owned()
                        } else {
                            "text".into()
                        },
                        cx,
                    );
                }
                if self.spec.kind != Kind::Edit {
                    s.set_spacer_provider(
                        Some(Rc::new(Alignment {
                            model: model.clone(),
                            side,
                            editors: peers,
                        })),
                        cx,
                    );
                    if self.spans.len() <= side {
                        self.spans.push(s.create_decorations_collection(vec![], cx));
                    }
                }
                s.create_line_decorations_collection(
                    Rc::new(Colors {
                        model: model.clone(),
                        side,
                        current: None,
                    }),
                    cx,
                )
            });
            if let Some(spans) = self.spans.get(side) {
                let style = HighlightStyle {
                    background_color: Some(
                        rgb(if side == 0 { 0xec6758 } else { 0x36b47a })
                            .opacity(0.34)
                            .into(),
                    ),
                    ..Default::default()
                };
                spans.set(
                    model.highlights[side]
                        .iter()
                        .map(|r| TextDecoration::new(r.clone(), style))
                        .collect(),
                    cx,
                );
            }
            if self.spec.kind == Kind::Edit {
                d.clear(cx)
            }
            self.decorations.push(d)
        }
        self.model = Some(model);
        if self.filter != 0 {
            self.apply_filter(cx)
        }
        self.refresh_alignment_next_frame(w, cx);
        cx.notify()
    }
    fn coordinate(&mut self, side: usize, cx: &mut Context<Self>) {
        let source = self.editors[side].read(cx);
        let y = source.scroll_y_f64();
        let wraps = source.display_map().wrap_row_count();
        if (y - self.observed_scroll[side]).abs() > 0.1 {
            cx.notify();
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
            cx.notify();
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
                cx.notify();
            });
        });
    }
    fn mark(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        if self.stale || self.current == index {
            return;
        }
        self.current = index;
        if let Some(model) = &self.model {
            for (side, c) in self.decorations.iter().enumerate() {
                c.set_provider(
                    Rc::new(Colors {
                        model: model.clone(),
                        side,
                        current: index,
                    }),
                    cx,
                )
            }
        }
        cx.notify()
    }
    fn seek(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(m) = &self.model else { return };
        let Some(b) = m.changes.get(index) else {
            return;
        };
        if self.filter != 0 {
            if let Ok(i) = self.grid.visible.binary_search(&b.row) {
                self.grid.select(i, false, false);
                self.grid.scroll.scroll_to_item(i, ScrollStrategy::Center)
            }
        } else {
            let side = usize::from(b.lines[0].is_empty());
            let state = self.editors[side].read(cx);
            let row = state
                .display_map()
                .buffer_line_to_display_row(b.lines[side].start);
            let height = state.line_height().map_or(20., |h| f64::from(f32::from(h)));
            let target = -(row as f64 * height - 80.).max(0.);
            self.editors[side].update(cx, |s, cx| s.scroll_by_y_f64(target - s.scroll_y_f64(), cx));
        }
        self.mark(Some(index), cx)
    }
    fn navigate(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.text() {
            self.grid.navigate(forward, true, false);
            cx.notify();
            return;
        }
        if self.stale || self.filter == 2 {
            return;
        }
        let Some(model) = &self.model else { return };
        let n = model.changes.len();
        if n == 0 {
            return;
        }
        let next = if let Some(i) = self.current {
            if forward {
                (i + 1) % n
            } else {
                (i + n - 1) % n
            }
        } else {
            // In context view, navigate from the selected unchanged row.
            let insertion = self
                .grid
                .cursor
                .and_then(|i| self.grid.visible.get(i))
                .map_or(0, |&row| model.changes.partition_point(|b| b.row < row));
            if forward {
                insertion % n
            } else {
                (insertion + n - 1) % n
            }
        };
        self.seek(next, cx)
    }
    fn transfer(&mut self, to: usize, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.spec.kind, Kind::Csv | Kind::Hex) {
            if self.grid.cursor.is_some() && self.spec.member.iter().all(String::is_empty) {
                self.grid_edit(operations::EditGrid::CopyRow(to), cx);
            }
            return;
        }
        if self.spec.kind == Kind::Dir {
            if self.grid.selected.is_empty() || self.spec.paths().contains(&"") {
                return;
            }
            match self.grid.copy(&self.spec, to) {
                Ok(0) => {}
                Ok(n) => {
                    self.reload(w, cx);
                    self.status = format!("已复制 {n} 个文件")
                }
                Err(e) => error(e),
            }
            return;
        }
        if !self.editable()
            || self.locked
            || self.spec.kind != Kind::Diff
            || self.stale
            || self.filter == 2
        {
            return;
        }
        let (Some(m), Some(i)) = (&self.model, self.current) else {
            return;
        };
        let (range, value) = m.transfer(i, to);
        self.filter = 0;
        self.grid = Grid::default();
        self.editors[to].update(cx, |s, cx| {
            s.set_selected_range(range, cx);
            s.replace(value, w, cx);
            s.focus(w, cx)
        });
        self.side = to;
        self.changed(to, w, cx)
    }
    fn save(&mut self, side: usize, ask: bool, cx: &mut Context<Self>) {
        if matches!(self.spec.kind, Kind::Csv | Kind::Hex) {
            self.save_grid(side, ask, cx);
            return;
        }
        if self.spec.kind == Kind::Merge {
            self.save_merge(cx);
            return;
        }
        if !self.editable() || self.model.is_none() {
            return;
        }
        let path = self.spec.paths()[side];
        let Some(target) = (if ask || path.is_empty() || !self.sources[side].writable {
            rfd::FileDialog::new().save_file()
        } else {
            Some(path.into())
        }) else {
            return;
        };
        let same = target == Path::new(path)
            || (!path.is_empty()
                && target.exists()
                && target.canonicalize().ok() == Path::new(path).canonicalize().ok());
        let value = self.editors[side].read(cx).value().to_string();
        match self.sources[side].save(&target, value, same) {
            Ok(()) => {
                let p = target.to_string_lossy().into_owned();
                if side == 0 {
                    self.spec.left = p
                } else {
                    self.spec.right = p
                }
                self.modified[side] = false;
                self.status = format!("已保存 {}", target.display())
            }
            Err(e) => error(e),
        }
        cx.notify()
    }
    fn jump(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let editor = &self.editors[self.side];
        let max = editor.read(cx).text().lines_len();
        if let Some(row) = self
            .line
            .read(cx)
            .value()
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|v| (1..=max).contains(v))
        {
            editor.update(cx, |s, cx| {
                s.set_cursor_position(Position::new(row as u32 - 1, 0), w, cx)
            });
            self.status = format!("第 {row} 行")
        } else {
            self.status = format!("请输入 1 到 {max} 之间的行号")
        }
        cx.notify()
    }
    fn replace_match(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() || self.locked || self.model.is_none() {
            return;
        }
        let query = self.search.read(cx).value();
        if query.is_empty() {
            return;
        }
        let editor = &self.editors[self.side];
        if editor.read(cx).selected_value() == query {
            let replacement = self.replacement.read(cx).value();
            editor.update(cx, |s, cx| s.replace(replacement, w, cx));
            self.changed(self.side, w, cx);
        }
        self.find_next(false, w, cx)
    }
    fn find_next(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.text() {
            self.grid.navigate(!back, false, false);
            cx.notify();
            return;
        }
        let query = self.search.read(cx).value();
        if query.is_empty() {
            return;
        }
        let e = &self.editors[self.side];
        let state = e.read(cx);
        let text = state.value();
        let r = state.selected_range();
        let pos = if back {
            text[..r.start]
                .rfind(query.as_ref())
                .or_else(|| text.rfind(query.as_ref()))
        } else {
            text[r.end..]
                .find(query.as_ref())
                .map(|i| i + r.end)
                .or_else(|| text.find(query.as_ref()))
        };
        if let Some(pos) = pos {
            e.update(cx, |s, cx| s.set_selected_range(pos..pos + query.len(), cx));
            self.status = format!("第 {} 行", e.read(cx).cursor_position().line + 1)
        } else {
            self.status = "未找到匹配项".into()
        }
        self.search.update(cx, |s, cx| s.focus(w, cx));
        cx.notify()
    }
    fn remember_pane(&mut self, w: &Window, cx: &App) {
        if let Some(side) = self
            .editors
            .iter()
            .position(|e| e.read(cx).focus_handle(cx).is_focused(w))
        {
            self.side = side;
        }
    }
    fn toggle_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.remember_pane(w, cx);
        self.find = !self.find;
        if self.find {
            if self.text() {
                self.filter = 0;
            }
            self.apply_filter(cx);
            self.search.update(cx, |s, cx| s.focus(w, cx))
        } else if self.text() {
            self.editors[self.side].update(cx, |s, cx| s.focus(w, cx))
        } else {
            self.focus.focus(w, cx);
            self.apply_filter(cx)
        }
        cx.notify()
    }
    fn set_filter(&mut self, filter: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.stale || self.loading {
            return;
        }
        if self.text() {
            self.find = false;
        }
        let current = self.current;
        self.mark(None, cx);
        self.filter = filter;
        self.apply_filter(cx);
        if self.text() && filter != 2 {
            if let Some(index) = current {
                self.seek(index, cx);
            }
        }
        self.focus.focus(w, cx)
    }

    fn mark_filtered_row(&mut self, cx: &mut Context<Self>) {
        let block = self
            .grid
            .cursor
            .and_then(|i| self.grid.visible.get(i))
            .and_then(|&row| self.model.as_ref()?.block_at(row));
        self.mark(block, cx);
    }

    fn apply_filter(&mut self, cx: &mut Context<Self>) {
        if self.text() {
            // Retain only aligned row indices. Fetch text from the editor for visible lines.
            self.grid = Grid::default();
            if let Some(m) = &self.model {
                self.grid.visible = match self.filter {
                    1 => m.changed_rows(0),
                    2 => m
                        .pairs
                        .iter()
                        .enumerate()
                        .filter_map(|(i, p)| (m.tags[0][p.left?] == Tag::Equal).then_some(i))
                        .collect(),
                    3 => m.changed_rows(3),
                    _ => vec![],
                };
            }
            cx.notify();
            return;
        }
        let q = if self.find {
            self.search.read(cx).value()
        } else {
            SharedString::default()
        };
        self.grid.filter(self.filter, &q);
        cx.notify()
    }
    fn pick_side(&mut self, side: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.picking {
            return;
        }
        self.picking = true;
        let response = pick(
            matches!(self.spec.kind, Kind::Dir | Kind::Sync | Kind::FindFiles),
            "选择路径",
            cx,
        );
        cx.spawn_in(w, async move |owner, cx| {
            let selected = response.await;
            // Ask after selection, so cancel leaves both buffers and paths intact.
            let Ok(dirty) = owner.update(cx, |p, _| p.dirty()) else {
                return;
            };
            let mut accepted = true;
            if selected.is_some() && dirty {
                let Ok(prompt) = cx.update(|w, cx| {
                    w.prompt(
                        PromptLevel::Warning,
                        "重新打开将放弃未保存的修改。继续？",
                        None,
                        &["取消", "继续"],
                        cx,
                    )
                }) else {
                    return;
                };
                accepted = prompt.await.ok() == Some(1);
            }
            let _ = owner.update_in(cx, |p, w, cx| {
                p.picking = false;
                if p.busy || !accepted {
                    return;
                }
                let Some(path) = selected else { return };
                p.set_side_path(side, path, w, cx);
            });
        })
        .detach();
    }

    fn set_side_path(&mut self, side: usize, path: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.spec.kind == Kind::Dir {
            self.directory_back
                .push([self.spec.left.clone(), self.spec.right.clone()]);
            self.directory_forward.clear();
        }
        if side == 0 {
            self.spec.left = path
        } else {
            self.spec.right = path
        }
        self.spec.member[side].clear();
        self.spec.initial_text = None;
        self.reload(w, cx);
    }
    fn open_row(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(&index) = self.grid.visible.get(i) else {
            return;
        };
        if self.text() {
            if self.stale {
                return;
            }
            let Some(pair) = self
                .model
                .as_ref()
                .and_then(|m| m.pairs.get(index))
                .copied()
            else {
                return;
            };
            let lines = [pair.left, pair.right];
            let side = if lines[self.side].is_some() {
                self.side
            } else {
                1 - self.side
            };
            let Some(row) = lines[side] else { return };
            self.filter = 0;
            self.apply_filter(cx);
            self.editors[side].update(cx, |s, cx| {
                s.set_cursor_position(Position::new(row as u32, 0), w, cx);
                s.focus(w, cx);
            });
            return;
        }
        let r = &self.grid.data.rows[index];
        if let Some((path, line)) = self.grid.data.hits.get(index) {
            cx.emit(Spec {
                kind: Kind::Edit,
                left: path.clone(),
                opening_line: Some(*line),
                ..Default::default()
            });
            return;
        }
        if let Some(g) = &r.group {
            if !self.grid.collapsed.remove(g) {
                self.grid.collapsed.insert(g.clone());
            }
            self.apply_filter(cx);
        } else if let Some(f) = &r.file {
            let [l, r] = self
                .spec
                .paths()
                .map(|root| Path::new(root).join(&f.rel).to_string_lossy().into_owned());
            if !self.spec.paths().iter().all(|p| Path::new(p).is_dir()) {
                let mut spec = Spec {
                    opts: self.spec.opts.clone(),
                    ..Default::default()
                };
                if f.left.is_some() {
                    spec.left = self.spec.left.clone();
                    spec.member[0] = f.rel.clone();
                }
                if f.right.is_some() || f.moved_to.is_some() {
                    spec.right = self.spec.right.clone();
                    spec.member[1] = f.moved_to.clone().unwrap_or_else(|| f.rel.clone());
                }
                cx.emit(spec);
                return;
            }
            if f.moved_to.is_some() || f.left.is_some() && f.right.is_some() {
                let r = f.moved_to.as_ref().map_or(r, |path| {
                    Path::new(&self.spec.right)
                        .join(path)
                        .to_string_lossy()
                        .into_owned()
                });
                let mut spec = Spec::pair(l, r);
                spec.opts = self.spec.opts.clone();
                cx.emit(spec)
            } else {
                cx.emit(Spec {
                    kind: Kind::Edit,
                    left: if f.left.is_some() { l } else { r },
                    ..Default::default()
                })
            }
        }
    }
    fn keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.remember_pane(w, cx);
        let k = &e.keystroke;
        let m = k.modifiers;
        let cmd = m.platform || m.control;
        let grid = !self.text() || self.filter != 0;
        match k.key.as_str() {
            "z" if cmd && self.spec.kind == Kind::Merge && !self.find => {
                self.restore_merge(m.shift, w, cx)
            }
            "c" if cmd
                && matches!(self.spec.kind, Kind::Hex | Kind::Csv)
                && !self.find
                && !self.operations =>
            {
                self.grid_edit(operations::EditGrid::Clipboard, cx)
            }
            "s" if cmd && self.spec.kind == Kind::Merge => self.save_merge(cx),
            "s" if cmd => self.save(self.side, m.shift, cx),
            "l" if cmd && self.text() => {
                if !self.find {
                    self.toggle_search(w, cx)
                }
                self.line.update(cx, |s, cx| s.focus(w, cx))
            }
            "f" if cmd => self.toggle_search(w, cx),
            "escape" if self.find => self.toggle_search(w, cx),
            "f7" | "g" if cmd || k.key == "f7" => self.navigate(!m.shift, cx),
            "down" | "up" if m.control => self.navigate(k.key == "down", cx),
            "left" | "right" if m.control && m.shift => {
                self.transfer(usize::from(k.key == "right"), w, cx)
            }
            "up" | "down" if grid && !self.find => {
                self.grid.navigate(k.key == "down", false, m.shift);
                if self.text() {
                    self.mark_filtered_row(cx)
                }
            }
            "enter" if grid && !self.find => {
                if let Some(i) = self.grid.cursor {
                    self.open_row(i, w, cx)
                }
            }
            "a" if grid && cmd && !self.find => {
                self.grid.selected = (0..self.grid.visible.len()).collect()
            }
            "1" | "2" | "3" | "4" | "5"
                if cmd && !matches!(self.spec.kind, Kind::Edit | Kind::Image) =>
            {
                let filter = k.key.parse::<usize>().unwrap() - 1;
                if filter > 2 && self.spec.kind != Kind::Dir && !(filter == 3 && self.text()) {
                    return;
                }
                self.set_filter(filter, w, cx);
            }
            "r" if cmd => self.refresh(w, cx),
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify()
    }
    fn refresh(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.dirty() {
            if self.spec.kind == Kind::Diff {
                self.recompare(false, w, cx)
            }
        } else {
            self.reload(w, cx)
        }
    }
}
#[path = "view.rs"]
mod view;

#[cfg(test)]
mod grid_tests {
    use super::{grid::Row, Kind, Page, Spec, Tag};
    use gpui_kit::{base::Root, test::TestWindowExt};
    use gpui_kit::{px, size, AppContext, Modifiers, TestAppContext};
    #[gpui_kit::test]
    fn row_width_and_right_click_selection(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut page = None;
        let handle = cx.open_window(size(px(1200.), px(740.)), |w, cx| {
            let entity = cx.new(|cx| {
                let mut p = Page::shell(
                    Spec {
                        kind: Kind::Dir,
                        left: "a".into(),
                        right: "b".into(),
                        ..Default::default()
                    },
                    w,
                    cx,
                );
                p.grid.data.summary = "2 项".into();
                p.grid.data.rows = vec![
                    Row::new(vec!["short".into(), String::new()], Tag::Delete),
                    Row::new(vec![String::new(), "file".into()], Tag::Insert),
                ];
                p.apply_filter(cx);
                p
            });
            page = Some(entity.clone());
            Root::new(entity, w, cx)
        });
        let page = page.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            for _ in 0..3 {
                w.render_frame(cx)
            }
            let row = ("row", 0usize);
            assert_eq!(w.find(row).bounds().size.width, w.viewport_size().width);
            w.click(row, cx);
            w.click_with_modifiers(
                ("row", 1usize),
                Modifiers {
                    shift: true,
                    ..Default::default()
                },
                cx,
            );
            assert_eq!(page.read(cx).grid.selected.len(), 2);
            w.right_click(row, cx);
            assert_eq!(page.read(cx).grid.selected.len(), 2);
        })
        .unwrap();
    }
}

#[cfg(test)]
mod file_prompt_tests {
    use super::{Page, Spec};
    use gpui_kit::{base::Root, test::TestWindowExt};
    use gpui_kit::{px, size, AppContext, TestAppContext, WindowHandle};

    fn settle(cx: &mut TestAppContext, handle: WindowHandle<Root>) {
        cx.run_until_parked();
        for _ in 0..4 {
            cx.update_window(handle.into(), |_, w, cx| {
                w.simulate_next_frame(cx);
                w.render_frame(cx)
            })
            .unwrap();
            cx.run_until_parked();
        }
    }

    #[gpui_kit::test]
    fn importing_both_sides_and_cancelling_preserves_loaded_text(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let folder = tempfile::tempdir().unwrap();
        let paths = [folder.path().join("左.txt"), folder.path().join("右.txt")];
        std::fs::write(&paths[0], "旧值\n尾\n").unwrap();
        std::fs::write(&paths[1], "新值🦀\n尾\n").unwrap();
        let mut page = None;
        let handle = cx.open_window(size(px(1000.), px(720.)), |w, cx| {
            let p = cx.new(|cx| Page::new(Spec::default(), w, cx));
            page = Some(p.clone());
            Root::new(p, w, cx)
        });
        let page = page.unwrap();
        settle(cx, handle);
        for (side, path) in paths.iter().enumerate() {
            cx.update_window(handle.into(), |_, w, cx| {
                page.update(cx, |p, cx| p.pick_side(side, w, cx))
            })
            .unwrap();
            assert!(cx.did_prompt_for_paths());
            // A second click must not open another panel while the first is pending.
            cx.update_window(handle.into(), |_, w, cx| {
                page.update(cx, |p, cx| p.pick_side(side, w, cx))
            })
            .unwrap();
            cx.simulate_path_prompt_response(|options| {
                assert!(options.files && !options.directories && !options.multiple);
                Some(vec![path.clone()])
            });
            settle(cx, handle);
            assert!(!cx.did_prompt_for_paths());
        }
        cx.update_window(handle.into(), |_, w, cx| {
            assert_eq!(page.read(cx).model.as_ref().unwrap().changes.len(), 1);
            assert_eq!(
                page.read(cx).editors[1].read(cx).value().as_ref(),
                "新值🦀\n尾\n"
            );
            page.update(cx, |p, cx| p.pick_side(0, w, cx));
        })
        .unwrap();
        cx.simulate_path_prompt_response(|_| None);
        settle(cx, handle);
        page.read_with(cx, |p, cx| {
            assert!(!p.picking);
            assert_eq!(p.spec.left, paths[0].to_string_lossy());
            assert_eq!(p.editors[0].read(cx).value().as_ref(), "旧值\n尾\n");
        });
        cx.update_window(handle.into(), |_, w, cx| {
            page.update(cx, |p, cx| {
                p.editors[0].update(cx, |e, cx| e.replace_all("未保存的编辑", w, cx));
                p.changed(0, w, cx);
            })
        })
        .unwrap();
        settle(cx, handle);
        cx.update_window(handle.into(), |_, w, cx| {
            page.update(cx, |p, cx| p.pick_side(0, w, cx))
        })
        .unwrap();
        cx.simulate_path_prompt_response(|_| Some(vec![paths[1].clone()]));
        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("取消");
        settle(cx, handle);
        page.read_with(cx, |p, cx| {
            assert!(!p.picking);
            assert!(p.dirty());
            assert_eq!(p.spec.left, paths[0].to_string_lossy());
            assert_eq!(p.editors[0].read(cx).value().as_ref(), "未保存的编辑");
        });
    }
}
