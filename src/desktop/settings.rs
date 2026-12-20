use super::*;
use crate::i18n::Lang;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    WindowExt,
};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    theme: String,
    lang: String,
    window_size: Option<[f32; 2]>,
    encoding: String,
    max_size: Option<u64>,
    ignore_whitespace: bool,
    ignore_trailing: bool,
    ignore_case: bool,
    ignore_crlf: bool,
    #[serde(flatten)]
    other: BTreeMap<String, toml::Value>,
}
impl Global for Settings {}

impl Settings {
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
    fn save(&self) -> anyhow::Result<()> {
        Ok(std::fs::write(Self::path(), toml::to_string_pretty(self)?)?)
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
        s.opts.ignore_whitespace |= self.ignore_whitespace;
        s.opts.ignore_trailing |= self.ignore_trailing;
        s.opts.ignore_case |= self.ignore_case;
        s.opts.ignore_crlf |= self.ignore_crlf;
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
            eprintln!("bcr: {e}")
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
        if w.has_active_dialog(cx) {
            return;
        }
        w.open_dialog(cx, |dialog, w, cx| {
            let settings = cx.global::<Settings>();
            let narrow = w.viewport_size().width < px(610.);
            let languages = Lang::ALL.chunks(if narrow { 2 } else { 5 }).map(|row| {
                div()
                    .flex()
                    .gap_2()
                    .children(row.iter().copied().map(|lang| {
                        let selected = crate::i18n::current() == lang;
                        option_button(lang.code(), lang.native_name(), selected, cx)
                            .when(selected, |b| b.icon(icon("check").size(px(14.))))
                            .label(lang.native_name())
                            .on_click(move |_, w, cx| {
                                Self::change(w, cx, |s| s.lang = lang.code().into())
                            })
                    }))
            });
            let themes = [("system", "跟随系统"), ("light", "浅色"), ("dark", "深色")].map(
                |(mode, label)| {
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
                        .on_click(move |_, w, cx| Self::change(w, cx, |s| s.theme = mode.into()))
                },
            );
            let rules = [
                ("忽略空白", settings.ignore_whitespace),
                ("忽略行尾空白", settings.ignore_trailing),
                ("忽略大小写", settings.ignore_case),
                ("忽略 CRLF 差异", settings.ignore_crlf),
            ];
            let body = div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .text_size(px(13.))
                .gap_2()
                .child(section("主题"))
                .child(div().flex().gap_3().children(themes))
                .child(section("语言").mt_2())
                .children(languages)
                .child(section("新会话的比较规则").mt_2())
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .children(rules.into_iter().enumerate().map(|(i, (label, on))| {
                            div()
                                .w(relative(if narrow { 1. } else { 0.5 }))
                                .py_1()
                                .child(
                                    Checkbox::new(("default-rule", i))
                                        .small()
                                        .checked(on)
                                        .label(tr(label))
                                        .on_change(move |&value, w, cx| {
                                            Self::change(w, cx, |s| match i {
                                                0 => s.ignore_whitespace = value,
                                                1 => s.ignore_trailing = value,
                                                2 => s.ignore_case = value,
                                                _ => s.ignore_crlf = value,
                                            })
                                        }),
                                )
                        })),
                );
            dialog
                .centered()
                .width(px(648.))
                .title(tr("偏好设置"))
                .child(body)
                .footer(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .pt_3()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .children(["导入…", "导出…", "恢复默认…"].into_iter().enumerate().map(
                            |(i, label)| {
                                Button::new(("settings-file", i))
                                    .ghost()
                                    .small()
                                    .label(tr(label))
                                    .on_click(move |_, w, cx| Self::settings_file(i, w, cx))
                            },
                        ))
                        .child(div().flex_1())
                        .child(
                            Button::new("done")
                                .primary()
                                .small()
                                .px_4()
                                .label(tr("关闭"))
                                .on_click(|_, w, cx| w.close_dialog(cx)),
                        ),
                )
        });
    }

    fn change(w: &mut Window, cx: &mut App, edit: impl FnOnce(&mut Settings)) {
        let mut settings = cx.global::<Settings>().clone();
        edit(&mut settings);
        if let Err(e) = settings.save() {
            error(e);
            return;
        }
        let lang = Lang::parse(&settings.lang).unwrap_or(cx.global::<StartupLanguage>().0);
        if lang != crate::i18n::current() {
            crate::i18n::set_lang(lang);
            set_native_menus(cx);
        }
        if settings.theme_mode() != cx.global::<Settings>().theme_mode() {
            settings.apply_theme(w, cx);
        }
        cx.set_global(settings);
        cx.refresh_windows();
    }

    fn settings_file(op: usize, w: &mut Window, cx: &mut App) {
        let d = rfd::FileDialog::new().add_filter("TOML", &["toml"]);
        match op {
            0 => {
                if let Some(p) = d.pick_file() {
                    let result = std::fs::read_to_string(p)
                        .map_err(anyhow::Error::from)
                        .and_then(|s| Ok(toml::from_str::<Settings>(&s)?));
                    match result {
                        Ok(import) => Self::change(w, cx, |s| *s = import),
                        Err(e) => error(e),
                    }
                }
            }
            1 => {
                if let Some(p) = d.set_file_name("bcr-settings.toml").save_file() {
                    let s = cx.try_global::<Settings>().cloned().unwrap_or_default();
                    if let Err(e) = toml::to_string_pretty(&s)
                        .map_err(anyhow::Error::from)
                        .and_then(|s| Ok(std::fs::write(p, s)?))
                    {
                        error(e)
                    }
                }
            }
            _ => {
                if confirm(tr("恢复默认设置")) {
                    Self::change(w, cx, |s| *s = Settings::default())
                }
            }
        }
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
