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

#[path = "child_rules.rs"]
mod child_rules;
pub(super) use child_rules::ChildRule;
#[path = "advanced.rs"]
mod advanced;
#[path = "edit_commands.rs"]
mod edit_commands;
#[path = "file_picker.rs"]
mod file_picker;
#[path = "hex_edit.rs"]
mod hex_edit;
#[path = "locations.rs"]
mod locations;
#[path = "operations.rs"]
mod operations;
#[path = "registry_tree.rs"]
mod registry_tree;
#[path = "rules.rs"]
mod rules;
#[path = "text_history.rs"]
mod text_history;

enum Loaded {
    Text(Box<([Source; 2], Model)>),
    Grid(Kind, Box<Data>),
}
pub(super) fn load_sources(
    spec: &Spec,
    read_bytes: impl Fn(usize) -> anyhow::Result<Vec<u8>>,
) -> anyhow::Result<[Source; 2]> {
    let inspection = spec.inspection();
    let [a, b] = [0, 1].map(|side| {
        let path = spec.file_name(side);
        if spec.kind == Kind::Diff && spec.member[side].is_empty() {
            if let Some(rule) = spec
                .file_format(path)
                .filter(|rule| !rule.converter.is_empty())
            {
                crate::encoding::check_size(path)?;
                let original = blake3::hash(&std::fs::read(path)?);
                let mut source = super::file_formats::convert(path, rule)?;
                source.digest = Some(original);
                return Ok(source);
            }
        }
        #[cfg(windows)]
        if matches!(inspection, Some(super::inspect::Format::Registry))
            && path.starts_with(super::registry::SCHEME)
        {
            let text = super::registry::read(path)?;
            let mut source = Source::decode(text.as_bytes());
            source.writable = false;
            return Ok(source);
        }
        let document = spec.kind != Kind::Patch && super::document_import::supports(path);
        if !path.is_empty() && (inspection.is_some() || document) {
            if spec.member[side].is_empty() {
                crate::encoding::check_size(path)?;
            }
            let bytes = read_bytes(side)?;
            let text = match inspection {
                Some(format) => format.text(&bytes)?,
                None => super::document_import::text(path, &bytes)?,
            };
            let mut source = Source::decode(text.as_bytes());
            source.writable = false;
            return Ok(source);
        }
        if !spec.member[side].is_empty() {
            Ok(Source::decode(&read_bytes(side)?))
        } else {
            Source::read(spec.paths()[side])
        }
    });
    Ok([a?, b?])
}
fn read(spec: &Spec) -> anyhow::Result<Loaded> {
    if let Some(text) = &spec.initial_text {
        let sources = text.each_ref().map(|s| Source::decode(s.as_bytes()));
        return Ok(Loaded::Text(Box::new((
            sources,
            spec.compare_text(text.clone())?,
        ))));
    }
    match spec.kind {
        Kind::Diff | Kind::Edit | Kind::Patch => {
            let mut sources = load_sources(spec, |side| spec.read_bytes(side))?;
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
            let model = spec.compare_text(text)?;
            Ok(Loaded::Text(Box::new((sources, model))))
        }
        kind => Ok(Loaded::Grid(kind, Box::new(Data::load(spec)?))),
    }
}

impl Spec {
    fn for_disk(&self, cx: &App) -> Self {
        let mut spec = self.clone();
        spec.protection = settings::Settings::protection(cx);
        spec
    }
    fn inspection(&self) -> Option<super::inspect::Format> {
        if self.kind == Kind::Diff {
            return super::inspect::Format::pair([self.file_name(0), self.file_name(1)]);
        }
        None
    }

    fn file_name(&self, side: usize) -> &str {
        if self.member[side].is_empty() {
            self.paths()[side]
        } else {
            &self.member[side]
        }
    }

    pub(super) fn file_format(&self, path: &str) -> Option<&file_formats::FileFormat> {
        file_formats::matching(&self.formats, path)
    }

    pub(super) fn compare_text_files(
        &self,
        text: [String; 2],
        manual: &[[usize; 2]],
        paths: [&str; 2],
    ) -> anyhow::Result<Model> {
        let rules = paths.map(|path| self.file_format(path));
        let alignment = if manual.is_empty() {
            file_formats::anchors(
                &text,
                rules.map(|rule| rule.map_or("", |rule| rule.anchor.as_str())),
            )?
        } else {
            Vec::new()
        };
        let syntax = std::array::from_fn::<_, 2, _>(|side| {
            rules[side].map_or_else(|| paths[side].to_owned(), |rule| rule.grammar(paths[side]))
        });
        let mut importance = self.importance.clone();
        importance.format_patterns = rules.map(|rule| {
            let Some(rule) = rule else { return Vec::new() };
            let mut patterns = vec![rule.ignored.clone()];
            patterns.extend(
                importance
                    .ignored_elements
                    .iter()
                    .filter_map(|name| rule.elements.get(name).cloned()),
            );
            patterns
        });
        engine::compare_aligned(
            text,
            &self.opts,
            if manual.is_empty() {
                &alignment
            } else {
                manual
            },
            &self.replacements,
            &importance,
            syntax.each_ref().map(String::as_str),
        )
    }

    fn compare_text(&self, text: [String; 2]) -> anyhow::Result<Model> {
        self.compare_text_files(text, &[], [0, 1].map(|side| self.file_name(side)))
    }
}

pub(super) struct Page {
    pub spec: Spec,
    pub focus: FocusHandle,
    pub editors: [Entity<EditorState>; 2],
    text_history: text_history::TextHistory,
    sources: [Source; 2],
    registry_tree: registry_tree::Tree,
    pub model: Option<Rc<Model>>,
    spans: Vec<TextDecorationCollection>,
    decorations: Vec<LineDecorationCollection>,
    _subscriptions: Vec<Subscription>,
    pending: Option<Task<()>>,
    pending_copy: Option<Task<()>>,
    pub current: Option<usize>,
    side: usize,
    modified: [bool; 2],
    loading: bool,
    picking: bool,
    path_inputs: [Entity<InputState>; 2],
    file_picker_bounds: [Bounds<Pixels>; 2],
    file_history_menu: Option<(usize, Entity<gpui_kit::component::menu::PopupMenu>)>,
    stale: bool,
    wrap: bool,
    rules_open: bool,
    pattern_flags: [bool; 5],
    patterns: [Entity<InputState>; 2],
    folder_fields: [Entity<InputState>; 9],
    importance_pattern: Entity<InputState>,
    status: String,
    observed_scroll: [f64; 2],
    observed_wrap: [usize; 2],
    observed_selection: [bool; 2],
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
    sync_pause: Option<operations::SyncPause>,
    sync_failures: Vec<String>,
    pub(super) output: Entity<EditorState>,
    generated_output: String,
    saved_output: Option<String>,
    merge_preview: bool,
    one_merge_line: bool,
    cell: Option<(usize, usize, usize)>,
    selected_cell: Option<(usize, usize, usize)>,
    edit_history: edit_commands::History,
    directory_back: Vec<[String; 2]>,
    directory_forward: Vec<[String; 2]>,
    bookmarks: [Option<Position>; 2],
    anchors: Vec<[usize; 2]>,
    anchor_start: Option<(usize, usize)>,
    merge_anchor: Option<[usize; 3]>,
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
            && self.spec.inspection().is_none()
            && (0..2).all(|side| match &self.sources[side].conversion {
                Some(rule) => !rule.save_converter.is_empty(),
                None => !super::document_import::supports(self.spec.file_name(side)),
            })
    }
    pub fn new(spec: Spec, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self::shell(spec, w, cx);
        p.reload(w, cx);
        p
    }
    pub fn shell(spec: Spec, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let path_inputs = [0, 1].map(|_| cx.new(|cx| InputState::new(window, cx)));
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
        let settings = cx
            .try_global::<settings::Settings>()
            .cloned()
            .unwrap_or_default();
        let patterns = ["*.rs, *.toml", "target/**, *.log"]
            .map(|example| cx.new(|cx| InputState::new(window, cx).placeholder(example)));
        let folder_fields = [
            "txt=md; jpg=png",
            "字节",
            "字节",
            "天",
            "Apples*=Bananas*",
            "UID",
            "GID",
            "file / link",
            "0x1000",
        ]
        .map(|example| cx.new(|cx| InputState::new(window, cx).placeholder(example)));
        let importance_pattern = cx.new(|cx| InputState::new(window, cx));
        let editors = [0, 1].map(|_| {
            cx.new(|cx| {
                EditorState::new(window, cx)
                    .line_number(!settings.hide_numbers)
                    .show_whitespaces(settings.show_spaces)
                    .soft_wrap(settings.wrap_text)
                    .scroll_beyond_last_line(Some(0))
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
        subs.push(cx.subscribe_in(
            &importance_pattern,
            window,
            |p, _, event: &InputEvent, w, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    p.apply_importance_pattern(w, cx);
                }
            },
        ));
        for input in [
            &search,
            &replacement,
            &line,
            &option,
            &patterns[0],
            &patterns[1],
            &importance_pattern,
        ]
        .into_iter()
        .chain(folder_fields.iter())
        {
            let handle = input.read(cx).focus_handle(cx).clone();
            subs.push(cx.on_focus(&handle, window, |_, _, cx| cx.notify()));
            subs.push(cx.observe_in(input, window, |_, _, _, cx| cx.notify()));
        }
        for (side, input) in path_inputs.iter().enumerate() {
            let handle = input.read(cx).focus_handle(cx);
            subs.push(cx.on_focus(&handle, window, move |page, w, cx| {
                page.edit_file_path(side, w, cx);
            }));
            subs.push(cx.on_blur(&handle, window, |_, _, cx| cx.notify()));
            subs.push(cx.subscribe_in(
                input,
                window,
                move |page, input, event: &InputEvent, w, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        let path = input.read(cx).value();
                        page.submit_file_path(side, &path, w, cx);
                    }
                },
            ));
        }
        subs.push(cx.observe_in(&output, window, |_, _, _, cx| cx.notify()));
        subs.push(
            cx.subscribe_in(&output, window, |p, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) && p.spec.kind == Kind::Merge {
                    p.recheck_output(cx);
                    cx.notify();
                }
            }),
        );
        for (side, editor) in editors.iter().enumerate() {
            subs.push(
                cx.observe_in(editor, window, move |this: &mut Self, _, window, cx| {
                    let editor = this.editors[side].read(cx);
                    let selected = editor.is_copyable();
                    if this.spec.kind == Kind::Diff && !editor.is_editable() {
                        // GPUI clears a pane's history when it becomes read-only.
                        this.text_history.forget_pane(side);
                    }
                    if selected != this.observed_selection[side] {
                        this.observed_selection[side] = selected;
                        cx.notify();
                    }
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
            subs.push(cx.subscribe(
                editor,
                move |page, _, edits: &gpui_kit::component::input::InputEditsEvent, cx| {
                    if page.spec.kind == Kind::Diff {
                        page.text_history.record(side, edits);
                        cx.notify();
                    }
                },
            ));
        }
        Self {
            spec,
            focus,
            editors,
            text_history: Default::default(),
            sources: [Source::blank(), Source::blank()],
            registry_tree: Default::default(),
            model: None,
            spans: vec![],
            decorations: vec![],
            _subscriptions: subs,
            pending: None,
            pending_copy: None,
            current: None,
            side: 0,
            modified: [false; 2],
            loading: false,
            picking: false,
            path_inputs,
            file_picker_bounds: Default::default(),
            file_history_menu: None,
            stale: false,
            wrap: settings.wrap_text,
            rules_open: false,
            patterns,
            folder_fields,
            importance_pattern,
            pattern_flags: [true, false, false, false, false],
            status: String::new(),
            observed_scroll: [0.; 2],
            observed_wrap: [0; 2],
            observed_selection: [false; 2],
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
            sync_pause: None,
            sync_failures: Vec::new(),
            output,
            generated_output: String::new(),
            saved_output: None,
            merge_preview: true,
            one_merge_line: false,
            cell: None,
            selected_cell: None,
            edit_history: edit_commands::History::default(),
            directory_back: vec![],
            directory_forward: vec![],
            bookmarks: [None; 2],
            anchors: vec![],
            anchor_start: None,
            merge_anchor: None,
            show_space: settings.show_spaces,
            show_syntax: !settings.plain_text,
            show_info: true,
            vertical: settings.stacked,
            locked: false,
            line_numbers: !settings.hide_numbers,
        }
    }
    fn reload(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.reset_view(w, cx);
        self.load_comparison(None, w, cx);
    }

    fn reset_view(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.file_history_menu = None;
        self.pending = None;
        self.pending_copy = None;
        self.rules_open = false;
        self.generated_output.clear();
        self.saved_output = None;
        self.loading = false;
        self.stale = false;
        self.model = None;
        self.registry_tree = Default::default();
        self.grid = Grid::default();
        self.cell = None;
        self.selected_cell = None;
        self.edit_history = edit_commands::History::default();
        self.text_history = Default::default();
        self.current = None;
        self.filter = 0;
        self.modified = [false; 2];
        self.status.clear();
        self.sync_failures.clear();
        self.bookmarks = [None; 2];
        self.anchors.clear();
        self.anchor_start = None;
        self.merge_anchor = None;
        if self.spec.kind == Kind::Merge && self.spec.base.is_empty() && self.side == 1 {
            self.side = 0;
        }
        self.focus.focus(w, cx);
    }

    // A replacement from a file picker becomes the active session only after
    // decoding and comparison have succeeded. Keep the old edits on failure.
    fn load_comparison(
        &mut self,
        mut replacement: Option<Spec>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spec = replacement.as_mut().unwrap_or(&mut self.spec);
        spec.formats = cx
            .try_global::<settings::Settings>()
            .map_or_else(Default::default, |settings| settings.file_formats.clone());
        let incomplete = match spec.kind {
            Kind::FindFiles => spec.left.is_empty() || spec.needle.is_empty(),
            Kind::Diff | Kind::Edit | Kind::Patch => false,
            _ => spec.paths().contains(&"") && !spec.single_member_hex(),
        };
        if incomplete {
            if let Some(spec) = replacement {
                self.spec = spec;
                self.reset_view(w, cx);
            }
            cx.notify();
            return;
        }
        self.loading = true;
        let spec = spec.clone();
        let job = cx.background_spawn(async move { read(&spec) });
        self.pending = Some(cx.spawn_in(w, async move |page, cx| {
            let result = job.await;
            let _ = page.update_in(cx, |this, w, cx| {
                this.loading = false;
                let loaded = match result {
                    Ok(loaded) => loaded,
                    Err(e) => {
                        this.status = format!("无法打开 · {e:#}");
                        if this.stale {
                            this.recompare(false, w, cx);
                        }
                        cx.notify();
                        return;
                    }
                };
                if let Some(spec) = replacement {
                    this.spec = spec;
                    this.reset_view(w, cx);
                }
                match loaded {
                    Loaded::Text(pair) => {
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
                    Loaded::Grid(kind, data) => {
                        this.spec.kind = kind;
                        if let Some(table) = &data.table {
                            this.spec.table_parts = table.initial_parts;
                        }
                        this.grid.data = *data;
                        this.update_merge_preview(w, cx);
                        this.apply_filter(cx)
                    }
                }
                this.remember_files(cx);
                cx.notify()
            });
        }));
        cx.notify()
    }
    fn changed(&mut self, side: usize, w: &mut Window, cx: &mut Context<Self>) {
        let text = self.editors[side].read(cx).text();
        self.modified[side] = text != self.sources[side].file.text.as_str();
        self.status.clear();
        // A block copy installs the matching model in the same update as the edit.
        if self.spec.kind == Kind::Diff
            && (self.stale
                || self
                    .model
                    .as_ref()
                    .is_some_and(|m| text != m.text[side].as_str()))
        {
            self.anchors.clear();
            self.anchor_start = None;
            self.recompare(true, w, cx)
        }
        cx.notify()
    }
    fn recompare(&mut self, debounce: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.pending_copy = None;
        if self.model.is_none() {
            return;
        }
        // Keep the displayed diff until install can replace its spacers and highlights together.
        self.stale = true;
        let spec = self.spec.clone();
        let anchors = self.anchors.clone();
        let paths = [0, 1].map(|side| self.spec.file_name(side).to_owned());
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
                .background_spawn(async move {
                    spec.compare_text_files(text, &anchors, paths.each_ref().map(String::as_str))
                })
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
        if replace && self.spec.inspection() == Some(super::inspect::Format::Registry) {
            self.registry_tree = registry_tree::Tree::build(&model.text);
        }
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
                    let path = self.spec.file_name(side);
                    let suffix = self
                        .spec
                        .file_format(path)
                        .map_or_else(|| ext(path), |rule| ext(&rule.grammar(path)));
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
                let mut decorations = model.highlights[side]
                    .iter()
                    .map(|r| TextDecoration::new(r.clone(), style))
                    .collect::<Vec<_>>();
                if !model.hide_unimportant {
                    let minor = HighlightStyle {
                        background_color: Some(rgb(0x4586c6).opacity(0.25).into()),
                        ..Default::default()
                    };
                    decorations.extend(
                        model.unimportant_highlights[side]
                            .iter()
                            .map(|r| TextDecoration::new(r.clone(), minor)),
                    );
                }
                spans.set(decorations, cx);
            }
            if self.spec.kind == Kind::Edit {
                d.clear(cx)
            }
            self.decorations.push(d)
        }
        self.model = Some(model);
        if replace {
            self.text_history.reset(
                self.editors
                    .each_ref()
                    .map(|editor| editor.read(cx).text().clone()),
            );
        }
        if self.filter != 0 {
            self.apply_filter(cx)
        }
        self.refresh_alignment_next_frame(w, cx);
        if replace
            && self.spec.kind != Kind::Edit
            && self.spec.opening_line.is_none()
            && cx
                .try_global::<settings::Settings>()
                .is_some_and(|s| s.first_diff)
        {
            self.seek_after_layout(0, w, cx);
        }
        cx.notify()
    }
    fn seek_after_layout(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.filter == 2 {
            return;
        }
        self.seek(index, cx);
        // The initial layout has no line height until the first paint.
        let weak = cx.entity().downgrade();
        w.on_next_frame(move |_, cx| {
            let _ = weak.update(cx, |p, cx| {
                if p.current == Some(index) {
                    p.seek(index, cx)
                }
            });
        });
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
        if self.stale {
            return;
        }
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
        let cycle = !cx
            .try_global::<settings::Settings>()
            .is_some_and(|s| s.stop_at_end);
        if !self.text() {
            self.grid.navigate(forward, true, false, cycle);
            cx.notify();
            return;
        }
        if self.stale || self.filter == 2 || self.spec.kind == Kind::Edit {
            return;
        }
        let Some(model) = &self.model else { return };
        let n = model.changes.len();
        if n == 0 {
            return;
        }
        // For unchanged rows, start on the correct side of the insertion point.
        let pos = if let Some(i) = self.current {
            i + usize::from(forward)
        } else if let Some(row) = self.grid.cursor.and_then(|i| self.grid.visible.get(i)) {
            model.changes.partition_point(|b| b.row < *row)
        } else if forward {
            0
        } else {
            n
        };
        let next = if forward {
            (pos < n).then_some(pos)
        } else {
            pos.checked_sub(1)
        };
        if let Some(i) = next.or_else(|| cycle.then_some(if forward { 0 } else { n - 1 })) {
            self.seek(i, cx);
        }
    }
    fn transfer(&mut self, to: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.loading {
            return;
        }
        if matches!(self.spec.kind, Kind::Csv | Kind::Hex) {
            if self.grid.cursor.is_some()
                && (self.spec.kind == Kind::Hex || self.spec.member.iter().all(String::is_empty))
            {
                self.grid_edit(operations::EditGrid::CopyRow(to), cx);
            }
            return;
        }
        if self.spec.kind == Kind::Dir {
            if self.grid.selected.is_empty() || self.spec.paths().contains(&"") {
                return;
            }
            let query = if self.find {
                self.search.read(cx).value()
            } else {
                SharedString::default()
            };
            let files = self.grid.selected_files(1 - to, self.filter, &query);
            if files.is_empty() {
                self.status = tr("请选中源侧存在的文件").into();
                cx.notify();
                return;
            }
            if confirm(&format!(
                "复制 {} 个文件到 {}？目标文件将被覆盖。",
                files.len(),
                self.spec.paths()[to]
            )) {
                let spec = self.spec.for_disk(cx);
                self.run_disk_job(w, cx, "正在复制…", true, move || {
                    let count = super::grid::copy_folder_files(&spec, to, &files)?;
                    Ok(format!("已复制 {count} 个文件"))
                });
            }
            return;
        }
        if !self.editable()
            || self.locked
            || self.spec.kind != Kind::Diff
            || self.stale
            || self.pending_copy.is_some()
            || self.filter == 2
        {
            return;
        }
        let (Some(m), Some(i)) = (&self.model, self.current) else {
            return;
        };
        let (range, value) = m.transfer(i, to);
        let source = 1 - to;
        let source_end = m.changes[i].bytes[source].end;
        let previous = m.clone();
        let mut text = m.text.clone();
        let spec = self.spec.clone();
        let paths = [0, 1].map(|side| self.spec.file_name(side).to_owned());
        let copied_range = range.clone();
        // Prepare the new alignment before changing the editors so every frame
        // has matching text, spacers, and highlights.
        let job = cx.background_spawn(async move {
            text[to].replace_range(copied_range, &value);
            (
                spec.compare_text_files(text, &[], paths.each_ref().map(String::as_str)),
                value,
            )
        });
        self.pending_copy = Some(cx.spawn_in(w, async move |page, cx| {
            let (result, value) = job.await;
            let _ = page.update_in(cx, |this, w, cx| {
                this.pending_copy = None;
                // The editors can contain IME preedit text that hasn't emitted Change.
                if this
                    .editors
                    .iter()
                    .zip(&previous.text)
                    .any(|(editor, text)| editor.read(cx).text() != text.as_str())
                {
                    return;
                }
                let model = match result {
                    Ok(model) => model,
                    Err(e) => {
                        this.status = e.to_string();
                        cx.notify();
                        return;
                    }
                };
                let next = cx.try_global::<settings::Settings>().and_then(|s| {
                    if !s.advance_after_copy || model.changes.is_empty() {
                        return None;
                    }
                    let index = model
                        .changes
                        .partition_point(|b| b.bytes[source].start < source_end);
                    if index < model.changes.len() {
                        Some(index)
                    } else {
                        (!s.stop_at_end).then_some(0)
                    }
                });
                this.filter = 0;
                this.grid = Grid::default();
                this.anchors.clear();
                this.anchor_start = None;
                let focused = this.focus.contains_focused(w, cx);
                this.editors[to].update(cx, |s, cx| {
                    s.set_selected_range(range, cx);
                    s.replace(value, w, cx);
                    if focused {
                        s.focus(w, cx);
                    }
                });
                this.side = to;
                this.install(model, false, w, cx);
                if let Some(i) = next {
                    this.seek_after_layout(i, w, cx);
                }
            });
        }));
    }
    fn save_external(
        &mut self,
        side: usize,
        rule: Option<file_formats::FileFormat>,
        cx: &mut Context<Self>,
    ) {
        let (bytes, expected, text) = if let Some(hex) = &self.grid.data.hex {
            (hex.bytes[side].clone(), hex.saved[side], None)
        } else {
            let text = self.editors[side].read(cx).value().to_string();
            let source = &self.sources[side];
            let bytes = match source.encode(&text) {
                Ok(bytes) => bytes,
                Err(e) => {
                    error(e);
                    return;
                }
            };
            (bytes, source.digest, Some(text))
        };
        let Some(expected) = expected else { return };
        let spec = self.spec.for_disk(cx);
        self.busy = true;
        self.status = "正在保存并校验…".into();
        cx.notify();
        let job = cx.background_spawn(async move {
            if let Some(rule) = rule {
                file_formats::save_converted(
                    Path::new(spec.paths()[side]),
                    &rule,
                    &bytes,
                    expected,
                    &spec.protection,
                )
            } else {
                spec.write_member(side, expected, &bytes)
            }
        });
        cx.spawn(async move |page, cx| {
            let result = job.await;
            let _ = page.update(cx, |p, cx| {
                p.busy = false;
                match result {
                    Ok(digest) => {
                        if let Some(text) = text {
                            p.sources[side].digest = Some(digest);
                            p.modified[side] = p.editors[side].read(cx).value().as_ref() != text;
                            p.sources[side].file.text = text;
                        } else if let Some(hex) = p.grid.data.hex.as_mut() {
                            hex.saved[side] = Some(digest);
                            p.modified[side] = hex.is_modified(side);
                        }
                        p.status = format!("已保存 {}", p.spec.file_name(side));
                        p.refresh_parent(cx);
                    }
                    Err(e) => p.status = format!("保存失败 · {e:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, side: usize, ask: bool, cx: &mut Context<Self>) {
        if self.busy || self.loading {
            return;
        }
        let member = !self.spec.member[side].is_empty();
        let ask = ask || (member && !self.spec.can_write_member(side));
        if !ask && member && self.spec.kind == Kind::Hex {
            if self.modified[side] {
                self.save_external(side, None, cx);
            }
            return;
        }
        if matches!(self.spec.kind, Kind::Csv | Kind::Hex) {
            self.save_grid(side, ask, cx);
            return;
        }
        if !self.editable() || self.model.is_none() {
            return;
        }
        let path = self.spec.paths()[side];
        // Only a source actually opened through a converter may invoke its reverse.
        let rule = self.sources[side].conversion.as_deref().cloned();
        if !ask && self.sources[side].writable && (member || rule.is_some()) {
            if self.modified[side] {
                self.save_external(side, rule, cx);
            }
            return;
        }
        let Some(target) = (if ask || path.is_empty() || !self.sources[side].writable {
            rfd::FileDialog::new().save_file()
        } else {
            Some(path.into())
        }) else {
            return;
        };
        if self.spec.is_container_path(&target) {
            error("不能用单个文件覆盖归档");
            return;
        }
        let same = !member
            && (target == Path::new(path)
                || (!path.is_empty()
                    && target.exists()
                    && target.canonicalize().ok() == Path::new(path).canonicalize().ok()));
        if same && self.sources[side].writable && rule.is_some() {
            self.save_external(side, rule, cx);
            return;
        }
        let value = self.editors[side].read(cx).value().to_string();
        match self.sources[side].save(&target, value, same, &settings::Settings::protection(cx)) {
            Ok(()) => {
                if !same {
                    self.spec.folder_review = None;
                    self.spec.member[side].clear();
                }
                let p = target.to_string_lossy().into_owned();
                if side == 0 {
                    self.spec.left = p
                } else {
                    self.spec.right = p
                }
                self.modified[side] = false;
                self.status = format!("已保存 {}", target.display());
                self.remember_files(cx);
                self.refresh_parent(cx);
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
            self.grid.navigate(!back, false, false, true);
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
    fn show_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.remember_pane(w, cx);
        if !self.find {
            self.toggle_search(w, cx);
        }
        self.search.update(cx, |s, cx| {
            s.focus(w, cx);
            s.select_all(w, cx);
        });
    }

    fn repeat_search(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.find {
            self.toggle_search(w, cx);
        }
        if !self.search.read(cx).value().is_empty() {
            self.find_next(back, w, cx);
        }
    }
    fn toggle_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.remember_pane(w, cx);
        self.find = !self.find;
        if self.find {
            self.rules_open = false;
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
                    3 => m.changed_rows(
                        cx.try_global::<settings::Settings>()
                            .and_then(|s| s.context_lines)
                            .unwrap_or(3),
                    ),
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
        let response = pick(
            matches!(
                self.spec.kind,
                Kind::Dir | Kind::Sync | Kind::FindFiles | Kind::FolderMerge
            ),
            if self.spec.has_file_pickers() {
                file_picker::label(side)
            } else {
                "选择路径"
            },
            cx,
        );
        self.choose_path(side, response, w, cx);
    }

    fn choose_path(
        &mut self,
        side: usize,
        response: Task<Option<String>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.picking {
            return;
        }
        self.picking = true;
        let file = self.spec.has_file_pickers();
        cx.notify();
        cx.spawn_in(w, async move |owner, cx| {
            let selected = response.await;
            if file {
                if let Some(path) = selected.as_ref() {
                    let candidate = std::path::PathBuf::from(path);
                    let result = cx
                        .background_spawn(async move { candidate.metadata() })
                        .await;
                    let problem = match result {
                        Ok(meta) if meta.is_file() => None,
                        Ok(_) => Some("请选择普通文件".to_owned()),
                        Err(e) => Some(e.to_string()),
                    };
                    if let Some(problem) = problem {
                        let _ = owner.update(cx, |p, cx| {
                            p.picking = false;
                            p.status = format!("无法打开 {path} · {problem}");
                            cx.notify();
                        });
                        return;
                    }
                }
            }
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
                cx.notify();
                if p.busy || !accepted {
                    return;
                }
                let Some(path) = selected else { return };
                if side == 2 {
                    p.spec.base = path;
                    p.reload(w, cx);
                } else {
                    p.set_side_path(side, path, w, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn set_side_path(
        &mut self,
        side: usize,
        path: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.spec.kind == Kind::Dir {
            self.directory_back
                .push([self.spec.left.clone(), self.spec.right.clone()]);
            self.directory_forward.clear();
        }
        let mut spec = self.spec.clone();
        if spec.paths()[side] != path {
            spec.folder_review = None;
            spec.folder.pairs.clear();
            spec.child_rules.clear();
            spec.table_parts = [0, 0];
            spec.manual_parts = false;
            spec.missing_part = [false, false];
        }
        if side == 0 {
            spec.left = path
        } else {
            spec.right = path
        }
        spec.member[side].clear();
        spec.initial_text = None;
        if spec.has_file_pickers() {
            self.load_comparison(Some(spec), w, cx);
        } else {
            self.spec = spec;
            self.reload(w, cx);
        }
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
        } else if let Some(file) = &r.file {
            if let Some(mut spec) = self.folder_child(file, cx) {
                if self.spec.kind == Kind::Dir {
                    spec.folder_review = Some(FolderReview {
                        parent: cx.entity().downgrade(),
                        roots: self.spec.paths().map(str::to_owned),
                        file: file.rel.clone(),
                    });
                }
                cx.emit(spec);
            } else {
                self.status = tr("目录快照只包含元数据").into();
                cx.notify();
            }
        }
    }

    fn folder_child(&self, file: &crate::compare::FileEntry, cx: &App) -> Option<Spec> {
        let paths = self.spec.paths();
        let rel = [0, 1].map(|side| {
            if crate::vfs::snapshot::source_path(paths[side]).is_some() {
                None
            } else {
                file.side_path(side)
            }
        });
        if rel.iter().all(Option::is_none) {
            return None;
        }
        let formats = cx
            .try_global::<settings::Settings>()
            .map_or(&self.spec.formats, |s| &s.file_formats);
        let mut spec = self.spec.child_spec(rel, formats);
        if let [Some(l), Some(r)] = rel {
            self.spec.apply_child_rule(&mut spec, [l, r]);
        }
        Some(spec)
    }
    fn keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .file_history_menu
            .as_ref()
            .is_some_and(|(_, menu)| menu.focus_handle(cx).contains_focused(w, cx))
        {
            return;
        }
        self.remember_pane(w, cx);
        let k = &e.keystroke;
        let m = k.modifiers;
        let cmd = m.platform || m.control;
        if self
            .path_inputs
            .iter()
            .any(|field| field.read(cx).focus_handle(cx).is_focused(w))
        {
            if k.key == "escape" {
                self.focus.focus(w, cx);
                w.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        let grid = !self.text() || self.filter != 0;
        if self.rules_open {
            match k.key.as_str() {
                "escape" => self.toggle_rules(w, cx),
                "enter" if self.spec.kind == Kind::Diff && !self.focus.is_focused(w) => return,
                "enter" if self.spec.kind == Kind::Diff => self.toggle_rules(w, cx),
                "enter" => self.apply_patterns(w, cx),
                _ if self
                    .importance_pattern
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(w)
                    || self
                        .patterns
                        .iter()
                        .any(|p| p.read(cx).focus_handle(cx).is_focused(w)) =>
                {
                    return
                }
                _ => {}
            }
            if matches!(k.key.as_str(), "escape" | "enter") {
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
        }
        if grid
            && !self.find
            && !self.option.read(cx).focus_handle(cx).is_focused(w)
            && !self
                .patterns
                .iter()
                .any(|p| p.read(cx).focus_handle(cx).is_focused(w))
            && !self.output.read(cx).focus_handle(cx).is_focused(w)
        {
            if !cmd && !m.alt && self.focus.is_focused(w) && self.hex_key(&k.key, cx) {
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            use edit_menu::Command::*;
            let op = match k.key.as_str() {
                "a" if cmd && !m.shift => Some(SelectAll),
                "c" if cmd => Some(Copy),
                "v" if cmd => Some(Paste),
                "x" if cmd => Some(Cut),
                "delete" | "backspace" if !cmd => Some(Delete),
                _ => None,
            };
            if let Some(op) = op.filter(|&op| self.edit_enabled(op, w, cx)) {
                self.run_edit(op, w, cx);
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
        }
        match k.key.as_str() {
            "s" if cmd && self.spec.kind == Kind::Merge => self.save_merge(w, cx),
            "s" if cmd => self.save(self.side, m.shift, cx),
            "l" if cmd && self.text() => {
                if !self.find {
                    self.toggle_search(w, cx)
                }
                self.line.update(cx, |s, cx| s.focus(w, cx))
            }
            "f" if cmd && self.spec.kind != Kind::Image => self.show_search(w, cx),
            "escape" if self.find => self.toggle_search(w, cx),
            "g" if cmd && self.text() => self.repeat_search(m.shift, w, cx),
            "f7" => self.navigate(!m.shift, cx),
            "down" | "up" if m.control && !m.alt && !m.shift => self.navigate(k.key == "down", cx),
            "left" | "right" if m.control && m.shift => self.run_edit(
                edit_menu::Command::CopyBlock(usize::from(k.key == "right")),
                w,
                cx,
            ),
            "up" | "down" if grid && !self.find && !cmd && !m.alt => {
                self.grid.navigate(k.key == "down", false, m.shift, false);
                if self.text() {
                    self.mark_filtered_row(cx)
                }
            }
            "enter" if grid && !self.find && !cmd && !m.alt && !m.shift => {
                if let Some(i) = self.grid.cursor {
                    self.open_row(i, w, cx)
                }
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
            "r" if cmd
                && !m.shift
                && matches!(self.spec.kind, Kind::Dir | Kind::Sync | Kind::FolderMerge) =>
            {
                self.run_edit(edit_menu::Command::Refresh, w, cx)
            }
            "r" if cmd && !m.shift => self.refresh(w, cx),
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
    fn zip_text_save_updates_digest_and_preserves_unsaved_conflicts(cx: &mut TestAppContext) {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("review.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        zip.start_file("a.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"old\n").unwrap();
        drop(zip.finish().unwrap());
        let spec = Spec {
            kind: Kind::Diff,
            left: crate::vfs::archive_spec(path.to_str().unwrap()).unwrap(),
            member: ["a.txt".into(), String::new()],
            ..Default::default()
        };
        assert!(spec.is_container_path(&path));
        let (window, page) = crate::gui::tests::open_spec(cx, spec.clone());
        for content in ["one\n", "two\n", "local\n"] {
            if content == "local\n" {
                spec.write_member(0, blake3::hash(b"two\n"), b"external\n")
                    .unwrap();
            }
            cx.update_window(window.into(), |_, w, cx| {
                page.update(cx, |p, cx| {
                    assert!(p.editable());
                    p.editors[0].update(cx, |e, cx| e.set_value(content, w, cx));
                    p.changed(0, w, cx);
                    p.save(0, false, cx);
                })
            })
            .unwrap();
            crate::gui::tests::settle(cx, window);
            let conflict = content == "local\n";
            assert_eq!(page.read_with(cx, |p, _| p.dirty()), conflict);
            assert_eq!(
                spec.read_bytes(0).unwrap(),
                if conflict { "external\n" } else { content }.as_bytes()
            );
        }
    }

    #[gpui_kit::test]
    fn registry_sidebar_selects_explicit_keys(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let [left, right] =
            ["a.reg", "b.reg"].map(|name| dir.path().join(name).display().to_string());
        for path in [&left, &right] {
            std::fs::write(path, "REGEDIT4\n\n[HKEY_CURRENT_USER\\Child]\n@=\"test\"\n").unwrap();
        }
        let (window, page) = crate::gui::tests::open_spec(
            cx,
            Spec {
                kind: Kind::Diff,
                left,
                right,
                ..Default::default()
            },
        );
        cx.update_window(window.into(), |_, w, cx| {
            w.click(("registry-key", 1usize), cx);
        })
        .unwrap();
        crate::gui::tests::settle(cx, window);
        page.read_with(cx, |p, cx| {
            assert_eq!(p.status, "Child");
            assert_eq!(p.editors[0].read(cx).cursor_position().line, 2);
            assert!(!p.editable());
        });
    }

    #[gpui_kit::test]
    fn hex_byte_edit_crosses_rows_and_undo_restores_the_original(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        use crate::gui::tests::open_spec;
        let path = dir.path().join("bytes.bin");
        std::fs::write(&path, [0u8; 17]).unwrap();
        let (window, page) = open_spec(
            cx,
            Spec {
                kind: Kind::Hex,
                left: path.display().to_string(),
                right: path.display().to_string(),
                ..Default::default()
            },
        );
        cx.update_window(window.into(), |_, w, cx| {
            w.click(("hex-byte", 30usize), cx);
            w.press("a", cx);
            assert_eq!(page.read(cx).grid.byte_cursor.unwrap().high, Some(10));
            assert!(!page.read(cx).modified[0]);
            w.press("f", cx);
            let p = page.read(cx);
            assert_eq!(p.grid.data.hex.as_ref().unwrap().bytes[0][15], 0xaf);
            assert_eq!(p.grid.byte_cursor.unwrap().offset, 16);
            assert_eq!(p.grid.data.rows[0].tag, Tag::Replace);
            assert_eq!(p.grid.data.hex.as_ref().unwrap().bytes[1][15], 0);
            w.press("left", cx);
            w.press("b", cx);
            w.press("backspace", cx);
            assert_eq!(page.read(cx).grid.byte_cursor.unwrap().high, None);
            w.press("delete", cx);
            assert_eq!(
                page.read(cx).grid.data.hex.as_ref().unwrap().bytes[0],
                [0; 16]
            );
            page.update(cx, |p, cx| {
                p.restore_grid(false, cx);
                assert_eq!(p.grid.data.hex.as_ref().unwrap().bytes[0][15], 0xaf);
                p.restore_grid(false, cx);
                assert!(!p.modified[0]);
                assert_eq!(p.grid.data.rows[0].tag, Tag::Equal);
                p.restore_grid(true, cx);
                assert_eq!(p.grid.data.hex.as_ref().unwrap().bytes[0][15], 0xaf);
            });
        })
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), [0; 17]);
    }

    #[gpui_kit::test]
    fn hex_find_replace_across_rows_and_undo(cx: &mut TestAppContext) {
        use super::operations::EditGrid::*;
        let dir = tempfile::tempdir().unwrap();
        let [left, right] =
            ["left.bin", "right.bin"].map(|name| dir.path().join(name).display().to_string());
        let mut bytes = vec![0; 15];
        bytes.extend([0xaa, 0xbb, 0, 0xaa, 0xbb]);
        std::fs::write(&left, &bytes).unwrap();
        std::fs::write(&right, &bytes).unwrap();
        let (window, page) = crate::gui::tests::open_spec(
            cx,
            Spec {
                kind: Kind::Hex,
                left,
                right,
                ..Default::default()
            },
        );
        cx.update_window(window.into(), |_, w, cx| {
            page.update(cx, |p, cx| {
                p.side = 0;
                p.option.update(cx, |s, cx| s.set_value("AA BB=CC", w, cx));
                for (back, index) in [(false, 15), (false, 18), (true, 15)] {
                    p.apply_grid_edit(HexFind(back), cx).unwrap();
                    assert_eq!(
                        p.grid
                            .data
                            .hex
                            .as_ref()
                            .unwrap()
                            .found
                            .as_ref()
                            .unwrap()
                            .offset,
                        index
                    );
                }
                p.apply_grid_edit(HexSubstitute(false), cx).unwrap();
                assert_eq!(
                    &p.grid.data.hex.as_ref().unwrap().bytes[0][15..],
                    &[0xcc, 0, 0xaa, 0xbb]
                );
                p.restore_grid(false, cx);
                p.apply_grid_edit(HexSubstitute(true), cx).unwrap();
                assert_eq!(
                    &p.grid.data.hex.as_ref().unwrap().bytes[0][15..],
                    &[0xcc, 0, 0xcc]
                );
                p.restore_grid(false, cx);
                assert_eq!(p.grid.data.hex.as_ref().unwrap().bytes[0], bytes);
                assert!(!p.modified[0]);
                p.restore_grid(true, cx);
                assert_eq!(
                    &p.grid.data.hex.as_ref().unwrap().bytes[0][15..],
                    &[0xcc, 0, 0xcc]
                );
                assert_eq!(p.grid.data.hex.as_ref().unwrap().bytes[1], bytes);
            })
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn sheet_tabs_pair_reordered_and_missing_tables(cx: &mut TestAppContext) {
        use super::operations::EditGrid::CsvSheet;
        let dir = tempfile::tempdir().unwrap();
        let [left, right] =
            ["left.html", "right.html"].map(|name| dir.path().join(name).display().to_string());
        let sheet = |key: &str, val: u8| {
            format!("<table><caption>{key}</caption><tr><th>id</th></tr><tr><td>{val}</td></tr></table>")
        };
        std::fs::write(&left, sheet("A", 1) + &sheet("B", 2) + &sheet("C", 3)).unwrap();
        std::fs::write(&right, sheet("B", 5) + &sheet("A", 1) + &sheet("D", 4)).unwrap();
        let (window, page) = crate::gui::tests::open_spec(
            cx,
            Spec {
                kind: Kind::Csv,
                left,
                right,
                ..Default::default()
            },
        );
        cx.update_window(window.into(), |_, _, cx| {
            page.update(cx, |p, cx| {
                let table = p.grid.data.table.as_ref().unwrap();
                assert_eq!(p.spec.table_parts, [0, 1]);
                assert_eq!(
                    table.sheets.iter().map(|s| s.changed).collect::<Vec<_>>(),
                    [false, true, true, true]
                );
                let indices = table.sheets[2].indices;
                assert_eq!(indices, [Some(2), None]);
                p.apply_grid_edit(CsvSheet(indices), cx).unwrap();
                let table = p.grid.data.table.as_mut().unwrap();
                assert!(table.tables[1].rows.is_empty());
                assert!(table
                    .rows(Some("bad-key"), &p.spec.table_rules)
                    .1
                    .contains("按行比较"));
            })
        })
        .unwrap();
    }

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
    use super::Spec;
    use crate::gui::Desktop;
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
        let paths = ["left-", "right-"].map(|name| {
            folder
                .path()
                .join(format!("{name}{}.txt", "long".repeat(24)))
        });
        std::fs::write(&paths[0], "旧值\n尾\n").unwrap();
        std::fs::write(&paths[1], "新值🦀\n尾\n").unwrap();
        let mut desktop = None;
        let handle = cx.open_window(size(px(1000.), px(720.)), |w, cx| {
            let view = cx.new(|cx| Desktop::new(vec![Spec::default()], w, cx));
            desktop = Some(view.clone());
            Root::new(view, w, cx)
        });
        let desktop = desktop.unwrap();
        let page = desktop.read_with(cx, |view, _| view.tabs[0].clone());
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
            cx.update_window(handle.into(), |_, w, cx| {
                assert!(!page.read(cx).dirty());
                assert!(w.try_find(("tab-dirty", 0usize)).is_none());
                assert_eq!(w.find(("close", 0usize)).bounds().size.width, px(20.));
            })
            .unwrap();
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
            assert!(w.try_find(("tab-dirty", 0usize)).is_some());
            assert_eq!(w.find(("close", 0usize)).bounds().size.width, px(20.));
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
        cx.update_window(handle.into(), |_, w, cx| {
            let editor = page.read(cx).editors[0].clone();
            editor.update(cx, |s, cx| s.focus(w, cx));
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-z"
                } else {
                    "ctrl-z"
                },
                cx,
            );
        })
        .unwrap();
        settle(cx, handle);
        cx.update_window(handle.into(), |_, w, cx| {
            assert!(!page.read(cx).dirty());
            w.click(("close", 0usize), cx);
            assert!(desktop.read(cx).tabs.is_empty());
        })
        .unwrap();
    }
}
