//! GPUI desktop entry point. A tab owns its editors and its background work.
mod document_import;
mod edit_menu;
mod engine;
mod file_formats;
mod formats;
mod grid;
mod importance;
mod inspect;
mod locale;
mod page;
mod pe_version;
#[cfg(windows)]
mod permissions;
#[cfg(windows)]
mod registry;
mod settings;
mod surface;
mod table_import;
mod tabs;
mod windows;
use locale::tr;
#[cfg(test)]
mod tests;

pub use crate::gui_args::GuiArgs;
use crate::{hexview as hex_mode, sideview::ViewOptions};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    component::{
        theme::{Theme, ThemeMode},
        ActiveTheme, Icon, Sizable,
    },
    *,
};
use page::Page;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    #[default]
    Diff,
    Dir,
    Sync,
    Edit,
    Patch,
    FindFiles,
    Merge,
    FolderMerge,
    Image,
    Csv,
    Media,
    Hex,
}
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = bcr, no_json)]
struct NewSession(Kind);

impl Kind {
    const ALL: [Self; 12] = [
        Self::Dir,
        Self::Sync,
        Self::Diff,
        Self::Merge,
        Self::FolderMerge,
        Self::Csv,
        Self::Image,
        Self::Hex,
        Self::Media,
        Self::Edit,
        Self::Patch,
        Self::FindFiles,
    ];
    fn info(self) -> (&'static str, &'static str, u32) {
        let (label, icon, color) = match self {
            Self::Diff => ("文本比较", "file-diff", 0x2479dd),
            Self::Sync => ("文件夹同步", "refresh-cw", 0x7762b5),
            Self::Dir => ("文件夹比较", "folders", 0xd48413),
            Self::Edit => ("文本编辑", "file-pen-line", 0x2479dd),
            Self::FindFiles => ("在文件中查找", "file-search", 0x2479dd),
            Self::Patch => ("文本补丁", "file-code", 0x8963c8),
            Self::Merge => ("文本合并", "git-merge", 0x8761d2),
            Self::FolderMerge => ("文件夹合并", "folder-sync", 0xd48413),
            Self::Image => ("图片比较", "image", 0x128d71),
            Self::Csv => ("表格比较", "table", 0x14865c),
            Self::Media => ("媒体比较", "audio-lines", 0x8761d2),
            Self::Hex => ("十六进制比较", "binary", 0xd45142),
        };
        (tr(label), icon, color)
    }
}
#[derive(Clone, Debug)]
struct FolderReview {
    parent: WeakEntity<Page>,
    roots: [String; 2],
    file: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Spec {
    kind: Kind,
    left: String,
    right: String,
    base: String,
    out: String,
    opts: ViewOptions,
    replacements: Vec<[String; 2]>,
    importance: importance::Importance,
    includes: Vec<String>,
    excludes: Vec<String>,
    folder: crate::fsscan::FolderRules,
    dir_text_rules: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    child_rules: Vec<page::ChildRule>,
    dir_attributes: bool,
    #[serde(skip)]
    protection: crate::vfs::Protection,
    #[cfg(windows)]
    #[serde(skip)]
    copy_permissions: bool,
    #[cfg(windows)]
    #[serde(skip)]
    copy_short_names: bool,
    report_details: crate::htmlreport::DetailLimits,
    #[serde(skip)]
    formats: std::collections::BTreeMap<String, file_formats::FileFormat>,
    member: [String; 2],
    #[serde(skip)]
    folder_review: Option<FolderReview>,
    #[serde(skip)]
    initial_text: Option<[String; 2]>,
    sync_mode: SyncMode,
    compare_content: Option<bool>,
    #[serde(skip)]
    uncached: bool,
    detect_moves: Option<bool>,
    csv_key: Option<String>,
    table_rules: formats::TableRules,
    table_parts: [usize; 2],
    manual_parts: bool,
    missing_part: [bool; 2],
    needle: String,
    opening_line: Option<u32>,
    hex_mode: hex_mode::HexValueMode,
    hex_decimal: bool,
    hex_align: bool,
    image: formats::ImageOptions,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum SyncMode {
    #[default]
    Update,
    Mirror,
    TwoWay,
}
impl SyncMode {
    fn arg(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Mirror => "mirror",
            Self::TwoWay => "two-way",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Update => "左 → 右更新",
            Self::Mirror => "左 → 右镜像",
            Self::TwoWay => "双向同步",
        }
    }
}

impl Spec {
    fn from_session(s: crate::session::Session) -> Self {
        let mut spec = s
            .gui
            .and_then(|value| value.try_into::<Self>().ok())
            .unwrap_or_else(|| Self::pair(s.left.clone(), s.right.clone()));
        spec.left = s.left;
        spec.right = s.right;
        spec.compare_content = Some(s.compare_content);
        spec.detect_moves = Some(s.detect_moves);
        spec.includes = s.includes;
        spec.excludes = s.excludes;
        spec
    }

    fn session(
        &self,
        favorite: bool,
        last_used: Option<u64>,
    ) -> anyhow::Result<crate::session::Session> {
        Ok(crate::session::Session {
            left: self.left.clone(),
            right: self.right.clone(),
            includes: self.includes.clone(),
            excludes: self.excludes.clone(),
            compare_content: self.compare_content.unwrap_or(true),
            detect_moves: self.detect_moves.unwrap_or(false),
            favorite,
            last_used,
            gui: Some(toml::Value::try_from(self)?),
        })
    }

    fn paths(&self) -> [&str; 2] {
        [&self.left, &self.right]
    }
    fn merge_base(&self) -> std::io::Result<Option<Box<dyn crate::vfs::Vfs>>> {
        (!self.base.is_empty())
            .then(|| crate::vfs::open(&self.base))
            .transpose()
    }

    fn folder_output(&self) -> anyhow::Result<(std::path::PathBuf, Option<&'static str>)> {
        use anyhow::ensure;
        ensure!(!self.out.is_empty(), "请选择合并输出目录");
        let path = Path::new(&self.out);
        let output = if path.exists() {
            path.canonicalize()?
        } else {
            let absolute = std::path::absolute(path)?;
            let parent = absolute.parent().unwrap();
            parent.canonicalize()?.join(
                absolute
                    .file_name()
                    .ok_or_else(|| anyhow::anyhow!("无效的输出目录"))?,
            )
        };
        let mut overwrite = None;
        for (path, side) in [
            (&self.left, Some("left")),
            (&self.right, Some("right")),
            (&self.base, None),
        ] {
            if path.is_empty() || crate::vfs::is_remote(path) {
                continue;
            }
            let input = Path::new(path).canonicalize()?;
            if output == input && side.is_some() {
                ensure!(overwrite.is_none(), "左右输入目录必须不同");
                overwrite = side;
            } else {
                ensure!(
                    !output.starts_with(&input) && !input.starts_with(&output),
                    "合并输出不得与输入目录相互包含"
                );
            }
        }
        if overwrite.is_none() && output.exists() {
            ensure!(
                std::fs::read_dir(&output)?.next().is_none(),
                "请选择空目录或其中一侧作为输出"
            );
        }
        Ok((output, overwrite))
    }
    fn pair(left: String, right: String) -> Self {
        let mut spec = Self {
            left,
            right,
            ..Default::default()
        };
        let paths = spec.paths();
        let archive = |path: &str| {
            if path.is_empty() {
                Some(String::new())
            } else {
                crate::vfs::archive_spec(path)
            }
        };
        if paths.iter().any(|p| crate::vfs::is_remote(p)) {
            spec.kind = Kind::Dir;
            if let Some(path) = crate::vfs::archive_spec(&spec.left) {
                spec.left = path
            }
            if let Some(path) = crate::vfs::archive_spec(&spec.right) {
                spec.right = path
            }
        } else if Path::new(paths[0]).is_dir()
            && (paths[1].is_empty() || Path::new(paths[1]).is_dir())
        {
            spec.kind = Kind::Dir
        } else if let [Some(l), Some(r)] = [crate::vfs::archive_spec(paths[0]), archive(paths[1])] {
            spec.kind = Kind::Dir;
            spec.left = l;
            spec.right = r;
        } else if crate::csvcmp::is_csv_file(paths[0])
            && (paths[1].is_empty() || crate::csvcmp::is_csv_file(paths[1]))
            || paths
                .iter()
                .any(|p| table_import::kind(p) == Some(table_import::Kind::Workbook))
                && paths.iter().all(|p| {
                    p.is_empty() || crate::csvcmp::is_csv_file(p) || table_import::kind(p).is_some()
                })
        {
            spec.kind = Kind::Csv
        } else if !paths[0].is_empty()
            && paths.iter().all(|p| {
                matches!(
                    ext(p).as_str(),
                    "mp3" | "wav" | "flac" | "ogg" | "oga" | "aac" | "m4a"
                ) || p.is_empty()
            })
        {
            spec.kind = Kind::Media
        } else if crate::imgcmp::is_image_file(paths[0])
            && (paths[1].is_empty() || crate::imgcmp::is_image_file(paths[1]))
        {
            spec.kind = Kind::Image
        }
        spec
    }
    fn title(&self) -> String {
        if let Some(m) = self.member.iter().find(|s| !s.is_empty()) {
            return Path::new(m)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
        }
        let [l, r] = self.paths().map(|p| {
            Path::new(p)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(p)
        });
        if l.is_empty() && r.is_empty() {
            return if self.initial_text.is_some() {
                tr("隔离差异").into()
            } else {
                self.kind.info().0.into()
            };
        }
        if r.is_empty() || l == r {
            l.into()
        } else {
            format!("{l} ⇄ {r}")
        }
    }
}
fn ext(p: &str) -> String {
    Path::new(p)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Workspace {
    #[serde(flatten)]
    main: WorkspaceWindow,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    windows: Vec<WorkspaceWindow>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct WorkspaceWindow {
    tabs: Vec<Spec>,
    active: Option<usize>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    home: bool,
}
impl From<Vec<Spec>> for WorkspaceWindow {
    fn from(tabs: Vec<Spec>) -> Self {
        Self {
            tabs,
            ..Default::default()
        }
    }
}
fn load_workspace(path: &str) -> anyhow::Result<Workspace> {
    Ok(toml::from_str(&std::fs::read_to_string(path)?)?)
}
fn command_line_specs(args: &GuiArgs) -> Vec<Spec> {
    if !args.open.is_empty() {
        return file_manager_specs(&args.open);
    }
    let mut s = Spec::default();
    if let Some(m) = &args.merge_dir {
        let offset = usize::from(m.len() == 4);
        s.kind = Kind::FolderMerge;
        if offset == 1 {
            s.base = m[0].clone();
        }
        s.left = m[offset].clone();
        s.right = m[offset + 1].clone();
        s.out = m[offset + 2].clone();
    } else if let Some(m) = &args.merge {
        s.kind = Kind::Merge;
        let offset = m.len() - 2;
        if offset == 1 {
            s.base = m[0].clone();
        }
        s.left = m[offset].clone();
        s.right = m[offset + 1].clone();
    } else if let Some(p) = &args.edit {
        s.kind = Kind::Edit;
        s.left = p.clone()
    } else if let Some(p) = &args.patch {
        s.kind = Kind::Patch;
        s.left = p.clone()
    } else if let Some(l) = &args.left {
        s = Spec::pair(l.clone(), args.right.clone().unwrap_or_default())
    } else {
        return vec![];
    }
    s.opts = ViewOptions {
        ignore_whitespace: args.ignore_whitespace,
        ignore_trailing: args.ignore_trailing,
        ignore_case: args.ignore_case,
        ignore_crlf: args.ignore_crlf,
        ignore_lines: args.ignore_lines.clone(),
    };
    vec![s]
}

fn file_manager_specs(paths: &[String]) -> Vec<Spec> {
    paths
        .chunks(2)
        .map(|pair| Spec::pair(pair[0].clone(), pair.get(1).cloned().unwrap_or_default()))
        .collect()
}

#[cfg(target_os = "macos")]
fn file_url_paths(urls: &[String]) -> Vec<String> {
    urls.iter()
        .filter_map(|s| url::Url::parse(s).ok()?.to_file_path().ok())
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}
fn chrome(cx: &App) -> Hsla {
    if cx.theme().is_dark() {
        cx.theme().secondary
    } else {
        rgb(0xf0f3f5).into()
    }
}
fn icon(name: &str) -> Icon {
    Icon::empty()
        .path(format!("icons/{name}.svg"))
        .size(px(17.))
}
fn confirm(message: &str) -> bool {
    rfd::MessageDialog::new()
        .set_title(crate::APP_NAME)
        .set_description(message)
        .set_buttons(rfd::MessageButtons::OkCancel)
        .show()
        == rfd::MessageDialogResult::Ok
}
fn error(message: impl ToString) {
    rfd::MessageDialog::new()
        .set_title(crate::APP_NAME)
        .set_description(message.to_string())
        .set_level(rfd::MessageLevel::Error)
        .show();
}
// Native panels must return to GPUI before AppKit processes callbacks. A
// synchronous runModal loop re-enters App while its mutable borrow is held.
fn pick(dir: bool, name: &str, cx: &mut App) -> Task<Option<String>> {
    let response = cx.prompt_for_paths(PathPromptOptions {
        files: !dir,
        directories: dir,
        multiple: false,
        prompt: Some(name.to_owned().into()),
    });
    cx.spawn(async move |_| match response.await {
        Ok(Ok(Some(paths))) => paths.first().map(|p| p.to_string_lossy().into_owned()),
        Ok(Ok(None)) => None,
        result => {
            eprintln!("duetdiff: path prompt failed: {result:?}");
            None
        }
    })
}

struct Desktop {
    tabs: Vec<Entity<Page>>,
    tab_scroll: ScrollHandle,
    active: Option<usize>,
    focus: FocusHandle,
    sessions: Vec<(String, Spec)>,
    session_name: Entity<gpui_kit::component::input::InputState>,
    session_edit: bool,
    choosing: bool,
}
impl Desktop {
    fn new(saved: impl Into<WorkspaceWindow>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let sessions = Self::stored_sessions();
        let session_name = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx).placeholder(tr("会话名"))
        });
        let mut this = Self {
            tabs: vec![],
            tab_scroll: ScrollHandle::new(),
            active: None,
            focus,
            sessions,
            session_name,
            session_edit: false,
            choosing: false,
        };
        this.restore_window(saved.into(), window, cx);
        window
            .observe_window_appearance(|w, cx| {
                if cx
                    .try_global::<settings::Settings>()
                    .is_some_and(settings::Settings::follows_system)
                {
                    Theme::sync_system_appearance(Some(w), cx);
                    cx.refresh_windows();
                }
            })
            .detach();
        cx.observe_window_activation(window, |_, _, cx| cx.notify())
            .detach();
        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |w, cx| {
            let close = weak.upgrade().is_none_or(|d| d.read(cx).can_quit(cx));
            if close {
                settings::Settings::persist_dimensions(w, cx);
            }
            close
        });
        this
    }
    fn stored_sessions() -> Vec<(String, Spec)> {
        let mut entries = crate::session::load()
            .sessions
            .into_iter()
            .collect::<Vec<_>>();
        entries.sort_by_key(|(_, s)| {
            (
                std::cmp::Reverse(s.favorite),
                std::cmp::Reverse(s.last_used),
            )
        });
        entries
            .into_iter()
            .map(|(name, s)| (name, Spec::from_session(s)))
            .collect()
    }
    fn show_session_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.active else { return };
        self.session_edit = true;
        self.session_name.update(cx, |s, cx| {
            s.set_value(self.tabs[i].read(cx).spec.title(), w, cx)
        });
        self.session_name.update(cx, |s, cx| s.focus(w, cx));
        cx.notify()
    }
    fn save_session(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(i) = self.active else { return };
        let spec = &self.tabs[i].read(cx).spec;
        if spec.left.is_empty()
            || (!matches!(spec.kind, Kind::Edit | Kind::Patch | Kind::FindFiles)
                && spec.right.is_empty())
            || spec.initial_text.is_some()
        {
            error(tr("请先选择会话路径"));
            return;
        }
        let mut sessions = crate::session::load();
        let name = name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|t| t.as_secs());
        let favorite = sessions.sessions.get(&name).is_some_and(|s| s.favorite);
        if sessions.sessions.contains_key(&name) && !confirm(&format!("覆盖会话 {name}？")) {
            return;
        }
        let session = match spec.session(favorite, now) {
            Ok(s) => s,
            Err(e) => {
                error(e);
                return;
            }
        };
        sessions.sessions.insert(name, session);
        if let Err(e) = crate::session::save_all(&sessions) {
            error(e);
            return;
        }
        self.sessions = Self::stored_sessions();
        self.session_edit = false;
        cx.notify();
    }
    fn update_session(&mut self, name: &str, delete: bool, cx: &mut Context<Self>) {
        let mut sessions = crate::session::load();
        if delete {
            if !confirm(&format!("删除会话 {name}？")) {
                return;
            }
            sessions.sessions.remove(name);
        } else if let Some(s) = sessions.sessions.get_mut(name) {
            s.favorite = !s.favorite;
        }
        if let Err(e) = crate::session::save_all(&sessions) {
            error(e);
            return;
        }
        self.sessions = Self::stored_sessions();
        cx.notify();
    }
    fn has_changes(&self, cx: &App) -> bool {
        self.tabs.iter().any(|t| t.read(cx).dirty())
    }
    fn has_jobs(&self, cx: &App) -> bool {
        self.tabs.iter().any(|t| t.read(cx).busy)
    }
    fn can_quit(&self, cx: &App) -> bool {
        if self.has_jobs(cx) {
            error(tr("请等待当前操作完成"));
            return false;
        }
        !self.has_changes(cx) || confirm("仍有未保存的修改。放弃修改并退出？")
    }
    fn open(&mut self, s: Spec, w: &mut Window, cx: &mut Context<Self>) {
        let tab = cx.new(|cx| Page::new(s, w, cx));
        cx.subscribe_in(&tab, w, |this, _, s: &Spec, w, cx| {
            if cx
                .try_global::<settings::Settings>()
                .is_some_and(|p| p.child_window)
            {
                windows::open_desktop(vec![s.clone()], cx).detach_and_log_err(cx);
            } else {
                this.open(s.clone(), w, cx)
            }
        })
        .detach();
        cx.observe(&tab, |_, _, cx| cx.notify()).detach();
        let index = self
            .active
            .filter(|_| {
                cx.try_global::<settings::Settings>()
                    .is_some_and(|s| s.adjacent_tabs)
            })
            .map_or(self.tabs.len(), |i| i + 1);
        self.tabs.insert(index, tab);
        self.active = Some(index);
        self.tab_scroll.scroll_to_item(index);
        self.session_edit = false;
        cx.notify();
    }
    fn select(&mut self, index: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        self.active = index;
        self.session_edit = false;
        if let Some(i) = index {
            self.tab_scroll.scroll_to_item(i);
            self.tabs[i].read(cx).focus.clone().focus(w, cx)
        } else {
            self.focus.focus(w, cx)
        }
        cx.notify()
    }

    fn session_name_focused(&self, w: &Window, cx: &App) -> bool {
        self.session_edit && self.session_name.read(cx).focus_handle(cx).is_focused(w)
    }

    fn edit_items(&self, page: Option<&Page>, w: &Window, cx: &App) -> Vec<edit_menu::Item> {
        edit_menu::items(page.map(|p| p.spec.kind), |cmd| {
            if self.session_name_focused(w, cx) {
                return edit_menu::input_action(cmd).is_some();
            }
            page.is_some_and(|p| p.edit_enabled(cmd, w, cx))
        })
    }

    fn edit_history(&self, command: edit_menu::Command, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.active.filter(|_| !self.session_name_focused(w, cx)) {
            self.tabs[i].update(cx, |p, cx| p.run_basic(command, w, cx));
        }
    }
    fn close(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.tabs[i].read(cx).busy {
            error(tr("请等待当前操作完成"));
            return;
        }
        if self.tabs[i].read(cx).dirty() && !confirm("放弃此标签中未保存的修改？") {
            return;
        }
        self.tabs.remove(i);
        if self.tabs.is_empty()
            && cx
                .try_global::<settings::Settings>()
                .is_some_and(|s| s.close_last)
        {
            settings::Settings::persist_dimensions(w, cx);
            w.remove_window();
            return;
        }
        let next = self.active.and_then(|a| {
            if a > i {
                Some(a - 1)
            } else if a < self.tabs.len() {
                Some(a)
            } else {
                self.tabs.len().checked_sub(1)
            }
        });
        self.select(next, w, cx)
    }
    fn choose(&mut self, k: Kind, w: &mut Window, cx: &mut Context<Self>) {
        let mut s = Spec {
            kind: k,
            ..Default::default()
        };
        if let Some(settings) = cx.try_global::<settings::Settings>() {
            settings.apply_defaults(&mut s);
        }

        if !matches!(k, Kind::Edit | Kind::Patch) {
            self.open(s, w, cx);
            return;
        }
        if self.choosing {
            return;
        }
        self.choosing = true;
        cx.spawn_in(w, async move |owner, cx| {
            let Ok(prompt) = cx.update(|_, cx| pick(false, k.info().0, cx)) else {
                return;
            };
            let path = prompt.await;
            let _ = owner.update_in(cx, |this, w, cx| {
                this.choosing = false;
                if let Some(path) = path {
                    s.left = path;
                    this.open(s, w, cx);
                }
            });
        })
        .detach();
    }

    fn open_files(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        self.choosing = true;
        let response = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(w, async move |owner, cx| {
            let result = response.await;
            let _ = owner.update_in(cx, |this, w, cx| {
                this.choosing = false;
                match result {
                    Ok(Ok(Some(paths))) => {
                        let mut paths = paths.into_iter().map(|p| p.to_string_lossy().into_owned());
                        if let Some(a) = paths.next() {
                            this.open_pair(a, paths.next().unwrap_or_default(), w, cx)
                        }
                    }
                    Ok(Ok(None)) => {}
                    e => eprintln!("duetdiff: path prompt failed: {e:?}"),
                }
            });
        })
        .detach();
    }
    fn open_pair(&mut self, left: String, right: String, w: &mut Window, cx: &mut Context<Self>) {
        let mut spec = Spec::pair(left, right);
        if let Some(settings) = cx.try_global::<settings::Settings>() {
            settings.apply_defaults(&mut spec);
        }
        self.open(spec, w, cx);
    }
    fn dropped(&mut self, files: &ExternalPaths, w: &mut Window, cx: &mut Context<Self>) {
        let mut paths = files
            .paths()
            .iter()
            .map(|p| p.to_string_lossy().into_owned());
        let Some(l) = paths.next() else { return };
        self.open_pair(l, paths.next().unwrap_or_default(), w, cx)
    }
    fn workspace(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        self.choosing = true;
        let job = if save {
            let workspace = Workspace {
                main: self.snapshot(cx),
                windows: windows::workspace_peers(w.window_handle(), cx),
            };
            let prompt = cx.prompt_for_new_path(
                &std::env::current_dir().unwrap_or_default(),
                Some("duetdiff-workspace.toml"),
            );
            let protection = settings::Settings::protection(cx);
            cx.spawn(async move |_, _| {
                if let Some(path) = prompt.await?? {
                    protection.backup(&path)?;
                    std::fs::write(path, toml::to_string_pretty(&workspace)?)?;
                }
                anyhow::Ok(None)
            })
        } else {
            let prompt = pick(false, tr("打开工作空间…"), cx);
            cx.spawn(async move |_, _| match prompt.await {
                Some(path) => load_workspace(&path).map(Some),
                None => Ok(None),
            })
        };
        cx.spawn_in(w, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |p, w, cx| {
                p.choosing = false;
                match result {
                    Ok(Some(workspace)) => {
                        p.restore_window(workspace.main, w, cx);
                        windows::restore_peers(workspace.windows, w.window_handle(), cx);
                    }
                    Ok(None) => {}
                    Err(e) => drop(w.prompt(
                        PromptLevel::Critical,
                        &e.to_string(),
                        None,
                        &[tr("关闭")],
                        cx,
                    )),
                }
            });
        })
        .detach();
    }
    fn snapshot(&self, cx: &App) -> WorkspaceWindow {
        let mut active = None;
        let mut tabs = Vec::new();
        for (i, tab) in self.tabs.iter().enumerate() {
            let spec = &tab.read(cx).spec;
            if spec.initial_text.is_some() {
                continue;
            }
            if self.active == Some(i) {
                active = Some(tabs.len());
            }
            tabs.push(spec.clone());
        }
        WorkspaceWindow {
            tabs,
            active,
            home: self.active.is_none(),
        }
    }
    fn restore_window(&mut self, saved: WorkspaceWindow, w: &mut Window, cx: &mut Context<Self>) {
        let start = self.tabs.len();
        if !saved.tabs.is_empty() {
            self.active = start.checked_sub(1);
            for spec in saved.tabs {
                self.open(spec, w, cx);
            }
            if let Some(i) = saved.active.filter(|i| *i < self.tabs.len() - start) {
                self.select(Some(start + i), w, cx);
            }
        }
        if saved.home {
            self.select(None, w, cx);
        }
    }
    fn home(&self, w: &Window, cx: &Context<Self>) -> Div {
        use std::sync::{Arc, LazyLock};
        static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                crate::APP_ICON.to_vec(),
            ))
        });
        let width = w.viewport_size().width;
        let columns = if width >= px(880.) {
            4
        } else if width >= px(715.) {
            3
        } else {
            2
        };
        let scroll = w.viewport_size().height < px(200. + (12 / columns) as f32 * 100.);
        let t = cx.theme();
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .w(px(280.))
                    .flex()
                    .flex_col()
                    .bg(chrome(cx))
                    .border_r_1()
                    .border_color(t.border)
                    .p_3()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_1()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(img(LOGO.clone()).size(px(40.)))
                            .child(crate::APP_NAME),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .px_2()
                            .py_2()
                            .child(tr("已保存的会话")),
                    )
                    .child(
                        div()
                            .id("sessions")
                            .overflow_y_scroll()
                            .flex_1()
                            .children(self.sessions.iter().enumerate().map(|(i, (name, s))| {
                                use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
                                let s = s.clone();
                                let name = name.clone();
                                let list = cx.entity().downgrade();
                                div()
                                    .id(("session", i))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(t.accent))
                                    .child(icon(s.kind.info().1))
                                    .child(div().truncate().child(name.clone()))
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        if cx
                                            .try_global::<settings::Settings>()
                                            .is_some_and(|p| p.child_window)
                                        {
                                            windows::open_desktop(vec![s.clone()], cx)
                                                .detach_and_log_err(cx);
                                        } else {
                                            this.open(s.clone(), w, cx)
                                        }
                                    }))
                                    .context_menu(move |mut menu, _, _| {
                                        for (i, label) in
                                            ["切换收藏", "删除会话"].into_iter().enumerate()
                                        {
                                            let root = list.clone();
                                            let name = name.clone();
                                            menu =
                                                menu.item(PopupMenuItem::new(tr(label)).on_click(
                                                    move |_, _, cx| {
                                                        let _ = root.update(cx, |p, cx| {
                                                            p.update_session(&name, i == 1, cx)
                                                        });
                                                    },
                                                ));
                                        }
                                        menu
                                    })
                            }))
                            .when(self.sessions.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_color(t.muted_foreground)
                                        .px_2()
                                        .child(tr("暂无保存的会话")),
                                )
                            }),
                    )
                    .children(
                        ["打开工作空间…", "保存工作空间…"]
                            .into_iter()
                            .enumerate()
                            .map(|(i, label)| {
                                div()
                                    .id(label)
                                    .cursor_pointer()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .hover(|d| d.bg(t.accent))
                                    .child(tr(label))
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.workspace(i == 1, w, cx)
                                    }))
                            }),
                    ),
            )
            .child(
                div()
                    .id("session-types")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .when(scroll, |d| d.overflow_y_scroll().py_4())
                    .when(!scroll, |d| d.justify_center())
                    .items_center()
                    .gap_5()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("新建会话")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .w_full()
                            .max_w(px(660.))
                            .flex_shrink_0()
                            .justify_center()
                            .children(Kind::ALL.into_iter().map(|k| {
                                let (title, name, color) = k.info();
                                div()
                                    .id(title)
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .w(relative(1. / columns as f32))
                                    .px_2()
                                    .h(px(100.))
                                    .rounded_lg()
                                    .gap_3()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(t.secondary))
                                    .child(icon(name).size(px(29.)).text_color(rgb(color)))
                                    .child(div().text_center().h(px(40.)).child(title))
                                    .on_click(
                                        cx.listener(move |this, _, w, cx| this.choose(k, w, cx)),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .text_color(t.muted_foreground)
                            .text_center()
                            .px_3()
                            .child(tr("拖入两个文件或文件夹，直接开始比较")),
                    ),
            )
    }
}
impl Render for Desktop {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::input::{Redo, Undo};
        let native_menu = cx.platform_info().is_mac();
        if native_menu && w.is_window_active() {
            let edit = self
                .active
                .map(|i| self.edit_items(Some(self.tabs[i].read(cx)), w, cx));
            edit_menu::sync_native(edit, !self.tabs.is_empty(), cx);
        }
        let t = cx.theme();
        div()
            .id("desktop")
            .size_full()
            .flex()
            .flex_col()
            .bg(t.background)
            .text_color(t.foreground)
            .text_size(px(13.))
            .track_focus(&self.focus)
            .on_drop(cx.listener(Self::dropped))
            .on_action(cx.listener(|_, _: &Preferences, w, cx| settings::Settings::open(w, cx)))
            .when(self.active.is_some(), |d| {
                d.on_action(cx.listener(|p, _: &SaveSession, w, cx| p.show_session_editor(w, cx)))
                    .on_action(cx.listener(|p, _: &CloseTab, w, cx| {
                        if let Some(i) = p.active {
                            p.close(i, w, cx)
                        }
                    }))
                    .on_action(cx.listener(|p, _: &Undo, w, cx| {
                        p.edit_history(edit_menu::Command::Undo, w, cx)
                    }))
                    .on_action(cx.listener(|p, _: &Redo, w, cx| {
                        p.edit_history(edit_menu::Command::Redo, w, cx)
                    }))
            })
            .when(
                self.active.is_some_and(|i| !self.tabs[i].read(cx).dirty()),
                |d| d.on_action(cx.listener(|p, _: &MoveTab, w, cx| p.move_tab(w, cx))),
            )
            .on_action(cx.listener(|_, _: &NewWindow, _, cx| {
                windows::open_desktop(vec![], cx).detach_and_log_err(cx)
            }))
            .on_action(cx.listener(|p, _: &MergeWindows, w, cx| p.merge_windows(w, cx)))
            .on_action(cx.listener(|p, action: &NewSession, w, cx| p.choose(action.0, w, cx)))
            .on_action(cx.listener(|p, _: &NewTab, w, cx| p.select(None, w, cx)))
            .on_action(cx.listener(|p, _: &OpenFiles, w, cx| p.open_files(w, cx)))
            .when(!self.tabs.is_empty(), |d| {
                d.on_action(cx.listener(|p, _: &PreviousTab, w, cx| p.cycle_tab(false, w, cx)))
                    .on_action(cx.listener(|p, _: &NextTab, w, cx| p.cycle_tab(true, w, cx)))
            })
            .when(self.active.is_some() && self.tabs.len() > 1, |d| {
                d.on_action(cx.listener(|p, _: &CloseOtherTabs, w, cx| {
                    if let Some(i) = p.active {
                        p.close_others(i, w, cx)
                    }
                }))
            })
            .on_action(cx.listener(|this, _: &OpenWorkspace, w, cx| this.workspace(false, w, cx)))
            .on_action(cx.listener(|this, _: &SaveWorkspace, w, cx| this.workspace(true, w, cx)))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                let k = &e.keystroke;
                if this.session_edit && matches!(k.key.as_str(), "enter" | "escape") {
                    if k.key == "enter" {
                        let name = this.session_name.read(cx).value();
                        this.save_session(&name, cx);
                    } else {
                        this.select(this.active, w, cx);
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if !(k.modifiers.platform || k.modifiers.control) {
                    return;
                }
                match k.key.as_str() {
                    "s" if k.modifiers.alt => this.show_session_editor(w, cx),
                    "n" => windows::open_desktop(vec![], cx).detach_and_log_err(cx),
                    "t" => this.select(None, w, cx),
                    "w" if k.modifiers.shift => {
                        if let Some(i) = this.active {
                            this.close_others(i, w, cx);
                        }
                    }
                    "w" => {
                        if let Some(i) = this.active {
                            this.close(i, w, cx)
                        }
                    }
                    "o" => this.open_files(w, cx),
                    "]" | "["
                        if !k.modifiers.shift
                            && this.active.is_some_and(|i| {
                                matches!(this.tabs[i].read(cx).spec.kind, Kind::Diff | Kind::Edit)
                            }) =>
                    {
                        return
                    }
                    "]" | "[" | "}" | "{" => {
                        this.cycle_tab(matches!(k.key.as_str(), "]" | "}"), w, cx)
                    }
                    "tab" if k.modifiers.control => this.cycle_tab(!k.modifiers.shift, w, cx),
                    _ => return,
                }
                cx.stop_propagation();
                w.prevent_default()
            }))
            .when(!native_menu, |d| {
                d.child(edit_menu::window_menu_bar(self, cx))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .bg(chrome(cx))
                    .h(px(36.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .id("home")
                            .flex()
                            .items_center()
                            .h_full()
                            .gap_2()
                            .px_4()
                            .cursor_pointer()
                            .when(self.active.is_none(), |d| d.bg(t.background))
                            .hover(|d| d.bg(t.accent))
                            .child(icon("house"))
                            .child(tr("主页"))
                            .on_click(cx.listener(|this, _, w, cx| this.select(None, w, cx))),
                    )
                    .child(
                        div()
                            .id("tabs")
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_x_scroll()
                            .h_full()
                            .track_scroll(&self.tab_scroll)
                            .children(
                                self.tabs
                                    .iter()
                                    .enumerate()
                                    .map(|(i, tab)| self.tab(i, tab, cx)),
                            ),
                    )
                    .when(native_menu, |d| d.child(self.window_menu(cx)))
                    .child(self.settings_button())
                    .child(
                        div()
                            .id("theme")
                            .px_3()
                            .cursor_pointer()
                            .child(icon(if t.is_dark() { "sun" } else { "moon" }))
                            .on_click(cx.listener(|p, _, w, cx| p.switch_theme(w, cx))),
                    ),
            )
            .when(self.session_edit && self.active.is_some(), |d| {
                d.child(
                    div()
                        .flex()
                        .h(px(38.))
                        .items_center()
                        .gap_3()
                        .px_3()
                        .bg(chrome(cx))
                        .child(tr("保存会话"))
                        .child(div().w(px(320.)).child(
                            gpui_kit::component::input::Input::new(&self.session_name).small(),
                        ))
                        .child(
                            div()
                                .id("save-session")
                                .cursor_pointer()
                                .child(tr("保存"))
                                .on_click(cx.listener(|p, _, _, cx| {
                                    let name = p.session_name.read(cx).value();
                                    p.save_session(name.as_ref(), cx)
                                })),
                        )
                        .child(
                            div()
                                .id("cancel-session")
                                .cursor_pointer()
                                .child(tr("取消"))
                                .on_click(cx.listener(|p, _, _, cx| {
                                    p.session_edit = false;
                                    cx.notify()
                                })),
                        ),
                )
            })
            .child(if let Some(i) = self.active {
                self.tabs[i].clone().into_any_element()
            } else {
                self.home(w, cx).into_any_element()
            })
    }
}

gpui_kit::actions!(
    bcr,
    [
        Quit,
        Preferences,
        NewWindow,
        MoveTab,
        MergeWindows,
        SaveSession,
        ExportReport,
        NewTab,
        OpenFiles,
        CloseOtherTabs,
        PreviousTab,
        NextTab,
        SessionRules,
        SwapSides,
        FindNext,
        FindPrevious,
        GoToLine,
        ToggleNumbers,
        ToggleSpaces,
        ToggleSyntax,
        ToggleWrap,
        OpenWorkspace,
        SaveWorkspace,
        CloseTab,
        SaveFile,
        SaveAs,
        FindInPage,
        PreviousDiff,
        NextDiff,
        PreviousDifferenceFile,
        NextDifferenceFile,
        CopyFileLeftAndNext,
        CopyFileRightAndNext,
        CopyLeft,
        CopyRight,
        RefreshView
    ]
);
pub fn run(args: &GuiArgs) -> i32 {
    let startup = settings::StartupLanguage(crate::i18n::current());
    let settings = settings::Settings::load();
    settings.set_startup_options();
    let (workspace, warning) = match settings.initial_workspace(args) {
        Ok(s) => (s, None),
        Err(e) if args.workspace.is_none() && settings.has_startup_workspace() => {
            (Workspace::default(), Some(e.to_string()))
        }
        Err(e) => {
            eprintln!("duetdiff: {e}");
            return 2;
        }
    };
    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    #[cfg(target_os = "macos")]
    let (send_files, mut open_files) = tokio::sync::mpsc::unbounded_channel();
    #[cfg(target_os = "macos")]
    app.on_open_urls(move |urls| {
        let paths = file_url_paths(&urls);
        if !paths.is_empty() {
            let _ = send_files.send(paths);
        }
    });
    app.run(move |cx| {
        cx.set_app_identity("com.duetdiff.app", crate::APP_NAME);
        gpui_kit::init(cx);
        cx.set_global(startup);
        cx.set_global(settings);
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new(
                if cfg!(target_os = "macos") {
                    "cmd-,"
                } else {
                    "ctrl-,"
                },
                Preferences,
                None,
            ),
            KeyBinding::new("f7", NextDiff, None),
            KeyBinding::new("shift-f7", PreviousDiff, None),
            KeyBinding::new("f8", NextDifferenceFile, None),
            KeyBinding::new("shift-f8", PreviousDifferenceFile, None),
            KeyBinding::new("ctrl-shift-left", CopyLeft, None),
            KeyBinding::new("ctrl-shift-right", CopyRight, None),
        ]);
        #[cfg(target_os = "macos")]
        cx.bind_keys([
            KeyBinding::new("cmd-t", NewTab, None),
            KeyBinding::new("cmd-o", OpenFiles, None),
            KeyBinding::new("cmd-n", NewWindow, None),
            KeyBinding::new("cmd-alt-s", SaveSession, None),
            KeyBinding::new("cmd-shift-w", CloseOtherTabs, None),
            KeyBinding::new("cmd-shift-[", PreviousTab, None),
            KeyBinding::new("cmd-shift-]", NextTab, None),
            KeyBinding::new("cmd-g", FindNext, None),
            KeyBinding::new("cmd-shift-g", FindPrevious, None),
            KeyBinding::new("cmd-l", GoToLine, None),
            KeyBinding::new("cmd-w", CloseTab, None),
            KeyBinding::new("cmd-s", SaveFile, None),
            KeyBinding::new("cmd-shift-s", SaveAs, None),
            KeyBinding::new("cmd-r", RefreshView, None),
            KeyBinding::new("cmd-f", FindInPage, None),
        ]);
        edit_menu::shortcuts(cx);
        settings::Settings::bind_shortcuts(cx);
        if cx.platform_info().is_mac() {
            edit_menu::sync_native(None, false, cx);
        }
        cx.on_action(|_: &Quit, cx| windows::quit(cx));
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let main_window = windows::open_workspace_window(workspace.main, cx);
        cx.spawn(async move |cx| {
            let (handle, _) = main_window.await?;
            cx.update(|cx| windows::restore_peers(workspace.windows, handle, cx));
            if let Some(message) = warning {
                handle.update(cx, |_, w, cx| {
                    drop(w.prompt(
                        PromptLevel::Warning,
                        tr("打开工作空间…"),
                        Some(&message),
                        &[tr("关闭")],
                        cx,
                    ))
                })?;
            }
            #[cfg(target_os = "macos")]
            while let Some(paths) = open_files.recv().await {
                cx.update(|cx| windows::open_external(paths, cx));
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    });
    0
}

fn app_menus(edit: Option<Menu>, has_tabs: bool) -> Vec<Menu> {
    let has_page = edit.is_some();
    let mut session = Menu::new(tr("会话")).items([
        MenuItem::submenu(
            Menu::new(tr("新建会话"))
                .items(Kind::ALL.map(|k| MenuItem::action(k.info().0, NewSession(k)))),
        ),
        MenuItem::action(tr("新建标签页"), NewTab),
        MenuItem::action(tr("新建窗口"), NewWindow),
        MenuItem::separator(),
        MenuItem::action(tr("打开工作空间…"), OpenWorkspace),
        MenuItem::action(tr("保存工作空间…"), SaveWorkspace),
    ]);
    let mut file = Menu::new(tr("文件")).items([MenuItem::action(tr("打开文件…"), OpenFiles)]);
    let mut search = Menu::new(tr("搜索"));
    let mut window = Menu::new(tr("窗口")).items([MenuItem::action(tr("新建窗口"), NewWindow)]);
    if has_tabs {
        window.items.extend([
            MenuItem::action(tr("选择上一个标签页"), PreviousTab),
            MenuItem::action(tr("选择下一个标签页"), NextTab),
        ]);
    }
    if has_page {
        session.items.extend([
            MenuItem::action(tr("保存会话"), SaveSession),
            MenuItem::action(tr("会话设置"), SessionRules),
            MenuItem::action(tr("交换两侧"), SwapSides),
            MenuItem::separator(),
            MenuItem::action(tr("关闭标签页"), CloseTab),
            MenuItem::action(tr("关闭其它标签页"), CloseOtherTabs),
        ]);
        file.items.extend([
            MenuItem::action(tr("保存文件"), SaveFile),
            MenuItem::action(tr("另存为…"), SaveAs),
            MenuItem::action(tr("重新比较"), RefreshView),
            MenuItem::action(tr("导出报告…"), ExportReport),
        ]);
        search.items.extend([
            MenuItem::action(tr("查找"), FindInPage),
            MenuItem::action(tr("查找下一项"), FindNext),
            MenuItem::action(tr("查找上一项"), FindPrevious),
            MenuItem::action(tr("转到行…"), GoToLine),
            MenuItem::separator(),
            MenuItem::action(tr("上一个差异文件"), PreviousDifferenceFile),
            MenuItem::action(tr("下一个差异文件"), NextDifferenceFile),
            MenuItem::action(tr("复制文件到左侧并打开下一差异文件"), CopyFileLeftAndNext),
            MenuItem::action(tr("复制文件到右侧并打开下一差异文件"), CopyFileRightAndNext),
            MenuItem::separator(),
        ]);
        window
            .items
            .push(MenuItem::action(tr("移动标签页到新窗口"), MoveTab));
    }
    search.items.push(MenuItem::action(
        tr("在文件中查找"),
        NewSession(Kind::FindFiles),
    ));
    window
        .items
        .push(MenuItem::action(tr("合并所有窗口"), MergeWindows));

    let mut menus = vec![
        Menu::new(crate::APP_NAME).items([
            MenuItem::action(tr("设置"), Preferences),
            MenuItem::separator(),
            MenuItem::action(tr("退出 DuetDiff"), Quit),
        ]),
        session,
        file,
    ];
    if let Some(edit) = edit {
        menus.push(edit);
        menus.push(Menu::new(tr("比较")).items([
            MenuItem::action(tr("上一差异"), PreviousDiff),
            MenuItem::action(tr("下一差异"), NextDiff),
            MenuItem::separator(),
            MenuItem::action(tr("复制到左侧"), CopyLeft),
            MenuItem::action(tr("复制到右侧"), CopyRight),
        ]));
    }
    menus.push(search);
    if has_page {
        menus.push(Menu::new(tr("视图")).items([
            MenuItem::action(tr("自动换行"), ToggleWrap),
            MenuItem::action(tr("行号"), ToggleNumbers),
            MenuItem::action(tr("显示空白符"), ToggleSpaces),
            MenuItem::action(tr("语法高亮"), ToggleSyntax),
        ]));
    }
    menus.push(window);
    menus
}
