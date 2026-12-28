use super::*;
use crate::i18n::Lang;
use gpui_kit::base::Selectable;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu, PopupMenuItem},
    radio::Radio,
};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    theme: String,
    pub(super) editor_size: Option<u8>,
    pub(super) blue_orange: bool,
    lang: String,
    startup: Option<Kind>,
    startup_workspace: Option<String>,
    pub(super) adjacent_tabs: bool,
    pub(super) child_window: bool,
    pub(super) close_last: bool,
    pub(super) wrap_text: bool,
    pub(super) hide_numbers: bool,
    pub(super) show_spaces: bool,
    pub(super) plain_text: bool,
    pub(super) stacked: bool,
    pub(super) first_diff: bool,
    pub(super) advance_after_copy: bool,
    pub(super) stop_at_end: bool,
    pub(super) context_lines: Option<usize>,
    quick_compare: bool,
    detect_moves: bool,
    window_size: Option<[f32; 2]>,
    encoding: String,
    max_size: Option<u64>,
    backup_before_write: bool,
    recycle_files: bool,
    ignore_whitespace: bool,
    ignore_trailing: bool,
    ignore_case: bool,
    ignore_crlf: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    shortcuts: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) remote_profiles: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) file_formats: BTreeMap<String, file_formats::FileFormat>,
    #[serde(flatten)]
    other: BTreeMap<String, toml::Value>,
}
impl Global for Settings {}

const SHORTCUTS: &[(&str, &str)] = &[
    ("next_difference", "下一差异"),
    ("previous_difference", "上一差异"),
    ("find", "查找"),
    ("find_next", "查找下一项"),
    ("find_previous", "查找上一项"),
    ("go_to_line", "转到行…"),
    ("copy_left", "复制到左侧"),
    ("copy_right", "复制到右侧"),
    ("session_rules", "会话设置"),
    ("swap_sides", "交换两侧"),
    ("refresh", "重新比较"),
    ("open_files", "打开文件…"),
    ("save_file", "保存文件"),
    ("save_as", "另存为…"),
    ("save_session", "保存会话"),
    ("export_report", "导出报告…"),
    ("new_tab", "新建标签页"),
    ("close_tab", "关闭标签页"),
    ("next_tab", "选择下一个标签页"),
    ("previous_tab", "选择上一个标签页"),
    ("new_window", "新建窗口"),
    ("move_tab", "移动标签页到新窗口"),
    ("merge_windows", "合并所有窗口"),
    ("open_workspace", "打开工作空间…"),
    ("save_workspace", "保存工作空间…"),
];

impl Settings {
    pub(super) fn backup_dir() -> PathBuf {
        Self::path().with_file_name(".duetdiff-backups")
    }
    pub(super) fn protection(cx: &App) -> crate::vfs::Protection {
        cx.try_global::<Self>()
            .map_or_else(Default::default, |s| crate::vfs::Protection {
                backup_dir: s.backup_before_write.then(Self::backup_dir),
                recycle: s.recycle_files,
            })
    }
    fn path() -> PathBuf {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".bcr-gui.toml")
    }
    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub(super) fn save(&self) -> anyhow::Result<()> {
        use std::io::Write as _;
        let path = Self::path();
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(toml::to_string_pretty(self)?.as_bytes())?;
        file.persist(path)?;
        Ok(())
    }
    pub fn set_startup_options(&self) {
        if let Some(lang) = Lang::parse(&self.lang) {
            crate::i18n::set_lang(lang);
        }
        if !self.encoding.is_empty() && std::env::var_os("BCR_ENCODING").is_none() {
            std::env::set_var("BCR_ENCODING", &self.encoding)
        }
        if let Some(size) = self
            .max_size
            .filter(|_| std::env::var_os("BCR_MAX_SIZE").is_none())
        {
            std::env::set_var("BCR_MAX_SIZE", size.to_string())
        }
    }
    pub fn apply_defaults(&self, s: &mut Spec) {
        self.apply_file_viewer(s);
        if matches!(s.kind, Kind::Dir | Kind::Sync) {
            s.compare_content.get_or_insert(!self.quick_compare);
            s.detect_moves.get_or_insert(self.detect_moves);
        }
        s.opts.ignore_whitespace |= self.ignore_whitespace;
        s.opts.ignore_trailing |= self.ignore_trailing;
        s.opts.ignore_case |= self.ignore_case;
        s.opts.ignore_crlf |= self.ignore_crlf;
    }

    pub(super) fn apply_file_viewer(&self, s: &mut Spec) {
        Self::select_viewer(&self.file_formats, s)
    }

    pub(super) fn select_viewer(
        formats: &std::collections::BTreeMap<String, file_formats::FileFormat>,
        s: &mut Spec,
    ) {
        if !matches!(
            s.kind,
            Kind::Diff | Kind::Csv | Kind::Hex | Kind::Image | Kind::Media
        ) {
            return;
        }
        let [left, right] = s.paths().map(|path| {
            file_formats::matching(formats, path).and_then(|rule| {
                rule.kind()
                    .or_else(|| (!rule.converter.is_empty()).then_some(Kind::Diff))
            })
        });
        match (left, right) {
            (Some(a), Some(b)) if a == b => s.kind = a,
            (Some(kind), None) | (None, Some(kind)) => s.kind = kind,
            _ => {}
        }
    }
    const STARTUP_TYPES: [Option<Kind>; 7] = [
        None,
        Some(Kind::Dir),
        Some(Kind::Sync),
        Some(Kind::Diff),
        Some(Kind::Csv),
        Some(Kind::Image),
        Some(Kind::Hex),
    ];

    pub(super) fn initial_workspace(&self, args: &GuiArgs) -> anyhow::Result<Workspace> {
        if let Some(path) = &args.workspace {
            return load_workspace(path);
        }
        let mut specs = command_line_specs(args);
        if specs.is_empty() {
            if let Some(path) = self.startup_workspace.as_deref() {
                return load_workspace(path);
            }
            if let Some(kind) = self
                .startup
                .filter(|k| Self::STARTUP_TYPES.contains(&Some(*k)))
            {
                specs.push(Spec {
                    kind,
                    ..Default::default()
                });
            }
        }
        for spec in &mut specs {
            self.apply_defaults(spec);
        }
        Ok(Workspace {
            main: specs.into(),
            ..Default::default()
        })
    }

    pub(super) fn has_startup_workspace(&self) -> bool {
        self.startup_workspace.is_some()
    }

    pub(super) fn bind_shortcuts(cx: &mut App) {
        let shortcuts = cx.global::<Settings>().shortcuts.clone();
        for (name, chord) in shortcuts {
            match Self::shortcut_binding(&name, chord.trim(), cx) {
                Ok(binding) => cx.bind_keys([binding]),
                Err(error) => eprintln!("duetdiff: {name} · {error}"),
            }
        }
    }

    fn shortcut_binding(name: &str, chord: &str, cx: &App) -> anyhow::Result<KeyBinding> {
        let action: Box<dyn Action> = match name {
            "next_difference" => Box::new(NextDiff),
            "previous_difference" => Box::new(PreviousDiff),
            "export_report" => Box::new(ExportReport),
            "open_workspace" => Box::new(OpenWorkspace),
            "save_workspace" => Box::new(SaveWorkspace),
            "find" => Box::new(FindInPage),
            "find_next" => Box::new(FindNext),
            "find_previous" => Box::new(FindPrevious),
            "go_to_line" => Box::new(GoToLine),
            "copy_left" => Box::new(CopyLeft),
            "copy_right" => Box::new(CopyRight),
            "session_rules" => Box::new(SessionRules),
            "swap_sides" => Box::new(SwapSides),
            "refresh" => Box::new(RefreshView),
            "open_files" => Box::new(OpenFiles),
            "save_file" => Box::new(SaveFile),
            "save_as" => Box::new(SaveAs),
            "save_session" => Box::new(SaveSession),
            "new_tab" => Box::new(NewTab),
            "close_tab" => Box::new(CloseTab),
            "next_tab" => Box::new(NextTab),
            "previous_tab" => Box::new(PreviousTab),
            "new_window" => Box::new(NewWindow),
            "move_tab" => Box::new(MoveTab),
            "merge_windows" => Box::new(MergeWindows),
            _ => anyhow::bail!("未知的快捷键命令"),
        };
        anyhow::ensure!(chord.split_whitespace().count() == 1, "请输入一个组合键");
        let key = Keystroke::parse_with_os(chord, cx.platform_info().os)?;
        let function_key = key
            .key
            .strip_prefix('f')
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (1..=24).contains(&n));
        anyhow::ensure!(
            function_key || key.modifiers.platform || key.modifiers.control,
            "请使用功能键或包含 Ctrl / Command 的组合键"
        );
        anyhow::ensure!(
            cx.all_bindings_for_input(&[key]).is_empty(),
            "组合键已使用 · {chord}"
        );
        Ok(KeyBinding::load(chord, action, None, false, None, cx)?)
    }

    pub fn dimensions(&self) -> Size<Pixels> {
        let [w, h] = self.window_size.unwrap_or([1320., 830.]);
        size(px(w.clamp(700., 2600.)), px(h.clamp(480., 1800.)))
    }
    pub fn apply_theme(&self, w: &mut Window, cx: &mut App) {
        match self.theme.as_str() {
            "light" => Theme::change(ThemeMode::Light, Some(w), cx),
            "dark" => Theme::change(ThemeMode::Dark, Some(w), cx),
            _ => Theme::sync_system_appearance(Some(w), cx),
        }
    }
    pub fn persist_dimensions(w: &Window, cx: &mut App) {
        let Some(settings) = cx.try_global::<Settings>() else {
            return;
        };
        let mut settings = settings.clone();
        if let WindowBounds::Windowed(b) = w.window_bounds() {
            settings.window_size = Some([b.size.width.into(), b.size.height.into()]);
        }
        if let Err(e) = settings.save() {
            eprintln!("duetdiff: {e}")
        }
        cx.set_global(settings);
    }
}

/// Keep the CLI / environment language to restore an empty language preference.
pub(super) struct StartupLanguage(pub Lang);
impl Global for StartupLanguage {}

fn section(label: &'static str) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .child(tr(label).trim_end_matches(':').trim_end())
}

fn option_button(
    id: impl Into<ElementId>,
    label: &'static str,
    selected: bool,
    cx: &App,
) -> Button {
    let accent = rgb(if cx.theme().is_dark() {
        0x89bbff
    } else {
        0x1767bc
    });
    Button::new(id)
        .small()
        .ghost()
        .flex_1()
        .min_w_0()
        .px_1()
        .h(px(32.))
        .border_1()
        .border_color(cx.theme().border)
        .accessibility_label(label)
        .aria_selected(selected)
        .when(selected, |b| {
            b.bg(accent.opacity(0.12))
                .border_color(accent)
                .text_color(accent)
        })
}

// Miniature side-by-side panes show the palette without changing the global theme.
fn preview(mode: &str) -> Div {
    div()
        .flex()
        .w_full()
        .h(px(42.))
        .rounded_md()
        .overflow_hidden()
        .children([false, true].map(|right| {
            let dark = mode == "dark" || mode == "system" && right;
            let (bg, line, highlight) = match (dark, right) {
                (false, false) => (0xf1f4f8, 0x99a6b6, 0xf6aaa6),
                (false, true) => (0xf1f4f8, 0x99a6b6, 0x81c8aa),
                (true, false) => (0x283342, 0x8999ad, 0xc37478),
                (true, true) => (0x283342, 0x8999ad, 0x63ad91),
            };
            div()
                .flex_1()
                .bg(rgb(bg))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(4.))
                .px_2()
                .when(right, |d| {
                    d.border_l_1().border_color(rgb(line).opacity(0.4))
                })
                .children(
                    [(0.68, line), (0.92, highlight), (0.48, line)].map(|(width, c)| {
                        div().rounded_sm().w(relative(width)).h(px(4.)).bg(rgb(c))
                    }),
                )
        }))
}

impl Settings {
    pub(super) fn follows_system(&self) -> bool {
        self.theme_mode() == "system"
    }

    fn theme_mode(&self) -> &'static str {
        match self.theme.as_str() {
            "light" => "light",
            "dark" => "dark",
            _ => "system",
        }
    }

    pub(super) fn open(w: &mut Window, cx: &mut App) {
        let state = cx.default_global::<PanelState>();
        if state.opening {
            return;
        }
        if let Some(handle) = state.window {
            if handle == w.window_handle()
                || handle.update(cx, |_, w, _| w.activate_window()).is_ok()
            {
                return;
            }
        }
        cx.default_global::<PanelState>().opening = true;
        let mut bounds = Bounds::centered_at(w.bounds().center(), size(px(760.), px(530.)));
        if let Some(screen) = w.display(cx) {
            let visible = screen.visible_bounds();
            bounds.size = bounds.size.min(&visible.size);
            bounds.origin = bounds.origin.clamp(
                &visible.origin,
                &(visible.bottom_right() - point(bounds.size.width, bounds.size.height)),
            );
        }
        let task = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(620.), px(390.))),
                titlebar: Some(TitlebarOptions {
                    title: Some(tr("偏好设置").into()),
                    ..Default::default()
                }),
                is_minimizable: false,
                ..windows::window_options()
            },
            cx,
            |w, cx| {
                cx.default_global::<PanelState>().window = Some(w.window_handle());
                cx.new(|cx| Panel::new(w, cx))
            },
        );
        cx.spawn(async move |cx| {
            let result = task.await;
            cx.update(|cx| cx.default_global::<PanelState>().opening = false);
            if let Err(e) = result {
                eprintln!("duetdiff: {e}");
            }
        })
        .detach();
    }

    fn change(w: &mut Window, cx: &mut App, edit: impl FnOnce(&mut Settings)) {
        let mut settings = cx.global::<Settings>().clone();
        edit(&mut settings);
        if let Err(e) = settings.save() {
            drop(w.prompt(
                PromptLevel::Critical,
                &e.to_string(),
                None,
                &[tr("关闭")],
                cx,
            ));
            return;
        }
        let lang = Lang::parse(&settings.lang).unwrap_or_else(|| {
            cx.try_global::<StartupLanguage>()
                .map_or_else(crate::i18n::current, |l| l.0)
        });
        if lang != crate::i18n::current() {
            crate::i18n::set_lang(lang);
        }
        if settings.theme_mode() != cx.global::<Settings>().theme_mode() {
            settings.apply_theme(w, cx);
        }
        cx.set_global(settings);
        cx.refresh_windows();
    }
}

impl Desktop {
    pub(super) fn switch_theme(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mode = if cx.theme().is_dark() {
            "light"
        } else {
            "dark"
        };
        Settings::change(w, cx, |s| s.theme = mode.into());
    }

    pub(super) fn settings_button(&self) -> impl IntoElement {
        Button::new("settings")
            .icon(icon("settings"))
            .label(tr("偏好设置"))
            .ghost()
            .small()
            .on_click(|_, w, cx| Settings::open(w, cx))
    }
}

#[derive(Default)]
struct PanelState {
    opening: bool,
    window: Option<AnyWindowHandle>,
    last: Category,
}
impl Global for PanelState {}

#[derive(Copy, Clone, Default, PartialEq, Eq)]
enum Category {
    #[default]
    Startup,
    Tabs,
    Appearance,
    Editor,
    Navigation,
    Rules,
    FileFormats,
    Files,
    Shortcuts,
    Config,
}

type Toggle = (&'static str, fn(&mut Settings) -> &mut bool, bool);

impl Category {
    const ALL: [Self; 10] = [
        Self::Startup,
        Self::Tabs,
        Self::Appearance,
        Self::Editor,
        Self::Navigation,
        Self::Rules,
        Self::FileFormats,
        Self::Files,
        Self::Shortcuts,
        Self::Config,
    ];

    fn info(self) -> (&'static str, &'static str, u32) {
        match self {
            Self::Startup => ("启动", "power", 0x269383),
            Self::Tabs => ("标签页", "panels-top-left", 0xcd8322),
            Self::Appearance => ("外观", "palette", 0xc46a36),
            Self::Editor => ("文本编辑", "file-pen-line", 0x3986d8),
            Self::Navigation => ("下一差异", "circle-arrow-down", 0x3888ce),
            Self::Rules => ("比较规则", "list-filter", 0x318e79),
            Self::FileFormats => ("文件格式", "file-code", 0x318e79),
            Self::Files => ("文件操作", "folder-open", 0xc3852f),
            Self::Shortcuts => ("快捷键", "keyboard", 0x7762b5),
            Self::Config => ("配置管理", "settings", 0x808797),
        }
    }

    fn toggles(self) -> &'static [Toggle] {
        match self {
            Self::Tabs => &[
                (
                    "在活动标签页旁打开新标签页",
                    |s| &mut s.adjacent_tabs,
                    false,
                ),
                ("在新窗口打开子会话", |s| &mut s.child_window, false),
                ("关闭最后一个标签页时关闭窗口", |s| &mut s.close_last, false),
            ],
            Self::Editor => &[
                ("行号", |s| &mut s.hide_numbers, true),
                ("自动换行", |s| &mut s.wrap_text, false),
                ("显示空白符", |s| &mut s.show_spaces, false),
                ("语法高亮", |s| &mut s.plain_text, true),
                ("上下布局", |s| &mut s.stacked, false),
            ],
            Self::Navigation => &[
                ("打开文件时定位到首个差异", |s| &mut s.first_diff, false),
                (
                    "复制差异块后跳到下一差异",
                    |s| &mut s.advance_after_copy,
                    false,
                ),
                ("到达末尾后循环查找差异", |s| &mut s.stop_at_end, true),
            ],
            Self::Rules => &[
                ("忽略空白", |s| &mut s.ignore_whitespace, false),
                ("忽略行尾空白", |s| &mut s.ignore_trailing, false),
                ("忽略大小写", |s| &mut s.ignore_case, false),
                ("忽略 CRLF 差异", |s| &mut s.ignore_crlf, false),
                ("比较内容", |s| &mut s.quick_compare, true),
                ("检测移动和重命名", |s| &mut s.detect_moves, false),
            ],
            _ => &[],
        }
    }

    fn matches(self, query: &str) -> bool {
        let extra: &[&str] = match self {
            Self::Startup => &[
                "主页",
                "打开工作空间…",
                "新建会话",
                "文件夹比较",
                "文本比较",
                "文件夹同步",
                "表格比较",
                "图片比较",
                "十六进制比较",
            ],
            Self::Appearance => &[
                "主题",
                "语言",
                "浅色",
                "深色",
                "跟随系统",
                "字号",
                "差异配色",
            ],
            Self::Navigation => &["上下文", "上下文行数"],
            Self::Rules => &["文本比较", "文件夹比较", "新会话的比较规则"],
            Self::FileFormats => &["匹配文件名", "语法", "查看器", "对齐", "外部转换"],
            Self::Files => &[
                "备份",
                "回收站",
                "编码",
                "大小上限",
                "自动检测",
                "UTF-8",
                "UTF-16LE",
                "UTF-16BE",
                "UTF-32LE",
                "UTF-32BE",
                "GBK",
                "Big5",
                "Shift_JIS",
            ],
            Self::Config => &["导入…", "导出…", "恢复默认…", "TOML"],
            _ => &[],
        };
        let contains = |s: &str| s.to_lowercase().contains(query);
        std::iter::once(self.info().0)
            .chain(extra.iter().copied())
            .chain(self.toggles().iter().map(|t| t.0))
            .any(|s| contains(s) || contains(tr(s)))
            || (self == Self::Appearance && Lang::ALL.iter().any(|l| contains(l.native_name())))
    }
}

struct Panel {
    search: Entity<InputState>,
    shortcut: Entity<InputState>,
    shortcut_command: (&'static str, &'static str),
    format_fields: [Entity<InputState>; 8],
    focus: FocusHandle,
    category: Category,
    lang: Lang,
    choosing: bool,
    message: String,
}

impl Panel {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(w, cx).placeholder(tr("搜索")));
        let shortcut = cx.new(|cx| {
            let mut state = InputState::new(w, cx).placeholder("f9 / ctrl-alt-g");
            if let Some(chord) = cx
                .global::<Settings>()
                .shortcuts
                .get(SHORTCUTS[0].0)
                .cloned()
            {
                state.set_value(chord, w, cx);
            }
            state
        });
        let format_fields = [
            "*.log",
            "text / table / hex / picture / media",
            "rs / py / html",
            "^section ",
            "/path/to/converter",
            "/path/to/save-converter",
            r"build=\d+",
            r##"{"序号":"#[0-9]+","版本":"v[0-9.]+"}"##,
        ]
        .map(|hint| cx.new(|cx| InputState::new(w, cx).placeholder(hint)));
        search.update(cx, |s, cx| s.focus(w, cx));
        cx.observe_window_activation(w, |_, _, cx| cx.notify())
            .detach();
        cx.subscribe(&search, |this: &mut Self, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                let list = this.categories(cx);
                if let Some(&first) = list.first().filter(|_| !list.contains(&this.category)) {
                    this.select(first, cx);
                }
                cx.notify();
            }
        })
        .detach();
        Self {
            search,
            shortcut,
            shortcut_command: SHORTCUTS[0],
            format_fields,
            focus: cx.focus_handle(),
            category: cx.default_global::<PanelState>().last,
            lang: crate::i18n::current(),
            choosing: false,
            message: String::new(),
        }
    }

    fn categories(&self, cx: &App) -> Vec<Category> {
        let q = self.search.read(cx).value().trim().to_lowercase();
        Category::ALL
            .into_iter()
            .filter(|c| q.is_empty() || c.matches(&q))
            .collect()
    }

    fn select(&mut self, category: Category, cx: &mut Context<Self>) {
        self.category = category;
        cx.default_global::<PanelState>().last = category;
        self.message.clear();
        cx.notify();
    }

    fn keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let cmd = k.modifiers.platform || k.modifiers.control;
        match k.key.as_str() {
            "escape" if !self.search.read(cx).value().is_empty() => {
                self.search.update(cx, |s, cx| s.set_value("", w, cx));
                cx.notify()
            }
            "escape" => w.remove_window(),
            "w" if cmd => w.remove_window(),
            "f" | "," if cmd => self.search.update(cx, |s, cx| s.focus(w, cx)),
            "down" | "up" => {
                let list = self.categories(cx);
                if let Some(i) = list.iter().position(|&c| c == self.category) {
                    let i = if k.key == "up" {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(list.len() - 1)
                    };
                    self.select(list[i], cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        w.prevent_default();
    }

    fn appearance(settings: &Settings, narrow: bool, cx: &App) -> Div {
        let themes =
            [("system", "跟随系统"), ("light", "浅色"), ("dark", "深色")].map(|(mode, label)| {
                let selected = settings.theme_mode() == mode;
                let label = tr(label);
                option_button(mode, label, selected, cx)
                    .h(px(82.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .gap_1()
                            .items_center()
                            .child(preview(mode))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(label)
                                    .when(selected, |d| d.child(icon("check").size(px(14.)))),
                            ),
                    )
                    .on_click(move |_, w, cx| Settings::change(w, cx, |s| s.theme = mode.into()))
            });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(section("主题"))
            .child(div().flex().gap_2().children(themes))
            .child(section("文本编辑器字号").mt_3())
            .child(
                div()
                    .flex()
                    .gap_1()
                    .children([12u8, 14, 16, 18, 20].map(|size| {
                        Button::new(("font-size", usize::from(size)))
                            .small()
                            .label(format!("{size} px"))
                            .selected(settings.editor_size.unwrap_or(14) == size)
                            .on_click(move |_, w, cx| {
                                Settings::change(w, cx, |s| s.editor_size = Some(size))
                            })
                    })),
            )
            .child(
                Checkbox::new("blue-orange")
                    .small()
                    .label(tr("文本差异配色使用蓝色和橙色"))
                    .checked(settings.blue_orange)
                    .on_change(|&value, w, cx| Settings::change(w, cx, |s| s.blue_orange = value)),
            )
            .child(section("语言").mt_3())
            .children(Lang::ALL.chunks(if narrow { 2 } else { 5 }).map(|row| {
                div()
                    .flex()
                    .gap_1()
                    .children(row.iter().copied().map(|lang| {
                        let selected = crate::i18n::current() == lang;
                        option_button(lang.code(), lang.native_name(), selected, cx)
                            .label(lang.native_name())
                            .on_click(move |_, w, cx| {
                                Settings::change(w, cx, |s| s.lang = lang.code().into())
                            })
                    }))
            }))
    }

    fn content(&self, w: &Window, cx: &Context<Self>) -> Div {
        let mut settings = cx.global::<Settings>().clone();
        let mut body = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_3()
            .child(section(self.category.info().0).text_size(px(17.)).mb_1());
        if matches!(self.category, Category::Rules | Category::Editor) {
            body = body.child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr("仅用于新会话")),
            );
        }
        for (i, &(label, field, inverted)) in self.category.toggles().iter().enumerate() {
            if self.category == Category::Rules && (i == 0 || i == 4) {
                body = body.child(
                    section(if i == 0 {
                        "文本比较"
                    } else {
                        "文件夹比较"
                    })
                    .mt_1(),
                );
            }
            body = body.child(
                Checkbox::new(("preference", i))
                    .checked(*field(&mut settings) ^ inverted)
                    .label(tr(label))
                    .on_change(move |&value, w, cx| {
                        Settings::change(w, cx, |s| *field(s) = value ^ inverted)
                    }),
            );
        }
        match self.category {
            Category::Startup => {
                let workspace = settings.startup_workspace.as_deref();
                body.child(section("新建会话"))
                    .children(
                        Settings::STARTUP_TYPES
                            .into_iter()
                            .enumerate()
                            .map(|(i, kind)| {
                                let label = kind.map_or(tr("主页"), |k| k.info().0);
                                Radio::new(("startup", i))
                                    .label(label)
                                    .checked(workspace.is_none() && settings.startup == kind)
                                    .on_change(move |_, w, cx| {
                                        Settings::change(w, cx, |s| {
                                            s.startup = kind;
                                            s.startup_workspace = None;
                                        })
                                    })
                            }),
                    )
                    .child(
                        div()
                            .mt_2()
                            .pt_3()
                            .border_t_1()
                            .border_color(cx.theme().border)
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Radio::new("use-workspace")
                                    .checked(workspace.is_some())
                                    .label(tr("打开工作空间…"))
                                    .on_change(
                                        cx.listener(|p, _, w, cx| p.choose_workspace(w, cx)),
                                    ),
                            )
                            .child(
                                Button::new("browse-workspace")
                                    .small()
                                    .icon(icon("folder-open"))
                                    .accessibility_label(tr("打开工作空间…"))
                                    .on_click(cx.listener(|p, _, w, cx| p.choose_workspace(w, cx))),
                            ),
                    )
                    .when_some(workspace, |d, path| {
                        d.child(
                            div()
                                .truncate()
                                .text_color(cx.theme().muted_foreground)
                                .child(path.to_owned()),
                        )
                    })
                    .child(self.message.clone())
            }
            Category::Appearance => body.child(Self::appearance(
                &settings,
                w.viewport_size().width < px(740.),
                cx,
            )),
            Category::Navigation => {
                body.child(section("上下文行数").mt_4())
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .children([1, 2, 3, 5, 10].into_iter().map(|n| {
                                let label = match n {
                                    1 => "1",
                                    2 => "2",
                                    3 => "3",
                                    5 => "5",
                                    _ => "10",
                                };
                                option_button(
                                    ("context-lines", n),
                                    label,
                                    settings.context_lines.unwrap_or(3) == n,
                                    cx,
                                )
                                .label(label)
                                .on_click(move |_, w, cx| {
                                    Settings::change(w, cx, |s| s.context_lines = Some(n))
                                })
                            })),
                    )
            }
            Category::Files => {
                let encodings = [
                    "",
                    "UTF-8",
                    "UTF-16LE",
                    "UTF-16BE",
                    "UTF-32LE",
                    "UTF-32BE",
                    "GBK",
                    "Big5",
                    "Shift_JIS",
                ];
                body.child(section("本地文件保护"))
                    .child(
                        Checkbox::new("backup-before-write")
                            .small()
                            .label(tr("覆盖本地文件前备份"))
                            .checked(settings.backup_before_write)
                            .on_change(|&value, w, cx| {
                                Settings::change(w, cx, |s| s.backup_before_write = value)
                            }),
                    )
                    .child(
                        Checkbox::new("recycle-files")
                            .small()
                            .label(tr("删除本地文件时移入回收站"))
                            .checked(settings.recycle_files)
                            .on_change(|&value, w, cx| {
                                Settings::change(w, cx, |s| s.recycle_files = value)
                            }),
                    )
                    .child(
                        Button::new("open-backup-folder")
                            .small()
                            .label(tr("打开备份目录"))
                            .on_click(|_, _, cx| {
                                let dir = Settings::backup_dir();
                                match std::fs::create_dir_all(&dir) {
                                    Ok(()) => cx.open_with_system(&dir),
                                    Err(e) => error(e),
                                }
                            }),
                    )
                    .child(section("编码"))
                    .children(encodings.chunks(3).map(|row| {
                        div()
                            .flex()
                            .gap_1()
                            .children(row.iter().copied().map(|enc| {
                                let label = if enc.is_empty() {
                                    tr("自动检测")
                                } else {
                                    enc
                                };
                                option_button(
                                    label,
                                    label,
                                    settings.encoding.eq_ignore_ascii_case(enc),
                                    cx,
                                )
                                .label(label)
                                .on_click(move |_, w, cx| {
                                    Settings::change(w, cx, |s| s.encoding = enc.into())
                                })
                            }))
                    }))
                    .child(section("大小上限").mt_3())
                    .child(
                        div().flex().gap_1().children(
                            [
                                (16, "16"),
                                (64, "64"),
                                (128, "128"),
                                (256, "256"),
                                (512, "512"),
                                (0, "∞"),
                            ]
                            .map(|(n, label)| {
                                option_button(
                                    label,
                                    label,
                                    settings.max_size.unwrap_or(256) == n,
                                    cx,
                                )
                                .label(label)
                                .on_click(move |_, w, cx| {
                                    Settings::change(w, cx, |s| s.max_size = Some(n))
                                })
                            }),
                        ),
                    )
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(tr("重启后生效，命令行参数优先")),
                    )
            }
            Category::Config => {
                body.child(section("TOML"))
                    .child(div().flex().gap_2().flex_wrap().children(
                        ["导入…", "导出…", "恢复默认…"].into_iter().enumerate().map(
                            |(i, label)| {
                                Button::new(("settings-file", i))
                                    .small()
                                    .label(tr(label))
                                    .on_click(cx.listener(move |p, _, w, cx| p.config(i, w, cx)))
                            },
                        ),
                    ))
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(Settings::path().display().to_string()),
                    )
                    .child(self.message.clone())
            }
            Category::Shortcuts => {
                let panel = cx.entity().downgrade();
                body.child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(
                            Button::new("shortcut-command")
                                .label(tr(self.shortcut_command.1))
                                .dropdown_menu(move |mut menu, _, _| {
                                    for &(command, label) in SHORTCUTS {
                                        let panel = panel.clone();
                                        menu = menu.item(PopupMenuItem::new(tr(label)).on_click(
                                            move |_, w, cx| {
                                                let value = cx
                                                    .global::<Settings>()
                                                    .shortcuts
                                                    .get(command)
                                                    .cloned()
                                                    .unwrap_or_default();
                                                let _ = panel.update(cx, |p, cx| {
                                                    p.shortcut_command = (command, label);
                                                    p.shortcut.update(cx, |field, cx| {
                                                        field.set_value(value, w, cx)
                                                    });
                                                    p.message.clear();
                                                    cx.notify();
                                                });
                                            },
                                        ));
                                    }
                                    menu
                                }),
                        )
                        .child(div().flex_1().child(Input::new(&self.shortcut).small()))
                        .child(
                            Button::new("save-shortcut")
                                .label(tr("保存"))
                                .small()
                                .on_click(cx.listener(|p, _, _, cx| p.save_shortcut(cx))),
                        )
                        .child(
                            Button::new("remove-shortcut")
                                .label(tr("恢复默认"))
                                .small()
                                .ghost()
                                .on_click(cx.listener(|p, _, w, cx| {
                                    p.shortcut
                                        .update(cx, |field, cx| field.set_value("", w, cx));
                                    p.save_shortcut(cx);
                                })),
                        ),
                )
                .child(self.message.clone())
            }
            Category::FileFormats => {
                let formats = settings.file_formats.clone();
                let panel = cx.entity().downgrade();
                body.child(
                    Button::new("saved-file-formats")
                        .small()
                        .label(tr("已保存的格式"))
                        .dropdown_menu(move |mut menu, _, _| {
                            for (mask, format) in &formats {
                                let (mask, format, panel) =
                                    (mask.clone(), format.clone(), panel.clone());
                                menu = menu.item(PopupMenuItem::new(mask.clone()).on_click(
                                    move |_, w, cx| {
                                        let _ = panel.update(cx, |p, cx| {
                                            let elements = serde_json::to_string(&format.elements)
                                                .unwrap_or_default();
                                            let values = [
                                                &mask,
                                                &format.viewer,
                                                &format.syntax,
                                                &format.anchor,
                                                &format.converter,
                                                &format.save_converter,
                                                &format.ignored,
                                                &elements,
                                            ];
                                            for (field, value) in p.format_fields.iter().zip(values)
                                            {
                                                field.update(cx, |input, cx| {
                                                    input.set_value(value, w, cx)
                                                });
                                            }
                                            p.message.clear();
                                            cx.notify();
                                        });
                                    },
                                ));
                            }
                            menu
                        }),
                )
                .children(
                    [
                        "匹配文件名",
                        "查看器",
                        "语法扩展名",
                        "优先对齐行（正则）",
                        "外部转换程序（文本输出）",
                        "反向转换程序（保存时使用）",
                        "不重要内容（行内正则）",
                        "语法元素（JSON 名称与正则）",
                    ]
                    .into_iter()
                    .zip(&self.format_fields)
                    .map(|(label, field)| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(tr(label))
                            .child(Input::new(field).small())
                    }),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Button::new("save-file-format")
                                .label(tr("保存"))
                                .small()
                                .on_click(cx.listener(|p, _, _, cx| p.save_format(false, cx))),
                        )
                        .child(
                            Button::new("remove-file-format")
                                .label(tr("删除"))
                                .small()
                                .ghost()
                                .on_click(cx.listener(|p, _, _, cx| p.save_format(true, cx))),
                        ),
                )
                .child(self.message.clone())
            }
            _ => body,
        }
    }

    fn save_format(&mut self, remove: bool, cx: &mut Context<Self>) {
        let [mask, viewer, syntax, anchor, converter, save_converter, ignored, elements] = self
            .format_fields
            .each_ref()
            .map(|field| field.read(cx).value().trim().to_owned());
        let mut settings = cx.global::<Settings>().clone();
        let result = (|| -> anyhow::Result<()> {
            if remove {
                anyhow::ensure!(
                    settings.file_formats.remove(&mask).is_some(),
                    "没有此文件格式"
                );
            } else {
                let format = file_formats::FileFormat {
                    viewer,
                    syntax,
                    anchor,
                    converter,
                    save_converter,
                    ignored,
                    elements: if elements.is_empty() {
                        Default::default()
                    } else {
                        serde_json::from_str(&elements)?
                    },
                };
                format.validate(&mask)?;
                settings.file_formats.insert(mask, format);
            }
            settings.save()?;
            cx.set_global(settings);
            Ok(())
        })();
        self.message =
            result.map_or_else(|error| error.to_string(), |()| tr("已更新文件格式").into());
        cx.notify();
    }

    fn save_shortcut(&mut self, cx: &mut Context<Self>) {
        let chord = self.shortcut.read(cx).value();
        let chord = chord.trim();
        let command = self.shortcut_command.0;
        let mut settings = cx.global::<Settings>().clone();
        let result = (|| -> anyhow::Result<()> {
            if chord.is_empty() {
                settings.shortcuts.remove(command);
            } else if settings
                .shortcuts
                .get(command)
                .is_none_or(|current| current != chord)
            {
                Settings::shortcut_binding(command, chord, cx)?;
                let key = Keystroke::parse_with_os(chord, cx.platform_info().os)?;
                anyhow::ensure!(
                    !settings
                        .shortcuts
                        .values()
                        .any(
                            |current| Keystroke::parse_with_os(current, cx.platform_info().os)
                                .is_ok_and(|current| current == key)
                        ),
                    "组合键已使用 · {chord}"
                );
                settings.shortcuts.insert(command.into(), chord.into());
            }
            settings.save()?;
            cx.set_global(settings);
            Ok(())
        })();
        self.message = result.map_or_else(
            |error| error.to_string(),
            |()| tr("已保存，重启后生效").into(),
        );
        cx.notify();
    }

    fn choose_workspace(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        self.choosing = true;
        self.message.clear();
        let prompt = pick(false, tr("打开工作空间…"), cx);
        cx.spawn_in(w, async move |this, cx| {
            let path = prompt.await;
            let _ = this.update_in(cx, |p, w, cx| {
                p.choosing = false;
                if let Some(path) = path {
                    match load_workspace(&path) {
                        Ok(_) => Settings::change(w, cx, |s| {
                            s.startup = None;
                            s.startup_workspace = Some(path);
                        }),
                        Err(e) => p.message = e.to_string(),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn config(&mut self, op: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        self.choosing = true;
        self.message.clear();
        let task = match op {
            0 => {
                let file = pick(false, tr("导入…"), cx);
                cx.spawn(async move |_, _| {
                    let Some(path) = file.await else {
                        return Ok(None);
                    };
                    Ok(Some(toml::from_str::<Settings>(&std::fs::read_to_string(
                        path,
                    )?)?))
                })
            }
            1 => {
                let path = Settings::path();
                let output = cx.prompt_for_new_path(
                    path.parent().unwrap_or(Path::new(".")),
                    Some("duetdiff-settings.toml"),
                );
                let settings = cx.global::<Settings>().clone();
                let protection = Settings::protection(cx);
                cx.spawn(async move |_, _| {
                    if let Some(path) = output.await?? {
                        protection.backup(&path)?;
                        std::fs::write(path, toml::to_string_pretty(&settings)?)?;
                    }
                    Ok(None)
                })
            }
            _ => {
                let answer = w.prompt(
                    PromptLevel::Warning,
                    tr("恢复默认设置"),
                    None,
                    &[tr("取消"), tr("恢复默认…")],
                    cx,
                );
                cx.spawn(async move |_, _| {
                    Ok((answer.await.ok() == Some(1)).then(Settings::default))
                })
            }
        };
        cx.spawn_in(w, async move |this, cx| {
            let result: anyhow::Result<Option<Settings>> = task.await;
            let _ = this.update_in(cx, |p, w, cx| {
                p.choosing = false;
                match result {
                    Ok(Some(value)) => Settings::change(w, cx, |s| *s = value),
                    Ok(None) => {}
                    Err(e) => p.message = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.lang != crate::i18n::current() {
            self.lang = crate::i18n::current();
            self.search.update(cx, |s, cx| {
                s.set_placeholder(tr("搜索"), w, cx);
                s.set_value("", w, cx);
            });
            w.set_window_title(tr("偏好设置"));
        }
        if cfg!(target_os = "macos") && w.is_window_active() {
            edit_menu::sync_native(
                Some(edit_menu::items(None, |cmd| {
                    edit_menu::input_action(cmd).is_some()
                })),
                false,
                cx,
            );
        }
        let categories = self.categories(cx);
        let t = cx.theme();
        let sidebar = if t.is_dark() {
            t.secondary
        } else {
            rgb(0xe5e9ed).into()
        };
        let selected = if t.is_dark() {
            rgb(0x424c5a)
        } else {
            rgb(0xcdd4db)
        };

        div()
            .id("preferences")
            .size_full()
            .flex()
            .text_size(px(13.))
            .bg(chrome(cx))
            .text_color(t.foreground)
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::keys))
            .on_action(cx.listener(|_, _: &CloseTab, w, _| w.remove_window()))
            .on_action(cx.listener(|_, _: &NewWindow, _, cx| {
                windows::open_desktop(vec![], cx).detach_and_log_err(cx)
            }))
            .on_action(
                cx.listener(|p, _: &Preferences, w, cx| {
                    p.search.update(cx, |s, cx| s.focus(w, cx))
                }),
            )
            .on_action(
                cx.listener(|p, _: &FindInPage, w, cx| p.search.update(cx, |s, cx| s.focus(w, cx))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(212.))
                    .flex_shrink_0()
                    .bg(sidebar)
                    .border_r_1()
                    .border_color(t.border)
                    .child(
                        div().p_2().child(
                            Input::new(&self.search)
                                .small()
                                .prefix(icon("search").size(px(14.)))
                                .cleanable(true),
                        ),
                    )
                    .child(
                        div()
                            .id("category-list")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .pt_1()
                            .children(categories.iter().map(|&category| {
                                let (name, glyph, color) = category.info();
                                div()
                                    .id(glyph)
                                    .test_support()
                                    .flex()
                                    .gap_2()
                                    .px_3()
                                    .items_center()
                                    .h(px(33.))
                                    .cursor_pointer()
                                    .when(category == self.category, |d| d.bg(selected))
                                    .when(category != self.category, |d| {
                                        d.hover(|d| d.bg(selected.opacity(0.5)))
                                    })
                                    .child(icon(glyph).size(px(19.)).text_color(rgb(color)))
                                    .child(div().text_size(px(14.)).truncate().child(tr(name)))
                                    .on_click(
                                        cx.listener(move |p, _, _, cx| p.select(category, cx)),
                                    )
                            })),
                    ),
            )
            .child(
                div()
                    .id(("settings-content", self.category as usize))
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .p_4()
                    .child(if categories.is_empty() {
                        section("没有匹配的项目")
                    } else {
                        self.content(w, cx)
                    }),
            )
    }
}
