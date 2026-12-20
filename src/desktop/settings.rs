use super::*;
use crate::i18n::Lang;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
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

impl Desktop {
    pub(super) fn switch_theme(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut settings = cx.try_global::<Settings>().cloned().unwrap_or_default();
        settings.theme = if cx.theme().is_dark() {
            "light".into()
        } else {
            "dark".into()
        };
        settings.apply_theme(w, cx);
        if let Err(e) = settings.save() {
            error(e)
        }
        cx.set_global(settings);
        cx.refresh_windows();
    }

    pub(super) fn settings_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let root = cx.entity().downgrade();
        let settings = cx.try_global::<Settings>().cloned().unwrap_or_default();
        Button::new("settings")
            .label(tr("设置"))
            .ghost()
            .small()
            .dropdown_menu(move |mut menu, _, _| {
                for (theme, label) in [("system", "跟随系统"), ("light", "浅色"), ("dark", "深色")]
                {
                    let checked =
                        settings.theme == theme || theme == "system" && settings.theme.is_empty();
                    let root = root.clone();
                    menu = menu.item(
                        PopupMenuItem::new(if checked {
                            format!("✓ {}", tr(label))
                        } else {
                            tr(label).into()
                        })
                        .on_click(move |_, w, cx| {
                            let _ = root.update(cx, |p, cx| {
                                p.change_settings(w, cx, |s| s.theme = theme.into())
                            });
                        }),
                    );
                }
                menu = menu.separator();
                for lang in Lang::ALL {
                    let label = if crate::i18n::current() == lang {
                        format!("✓ {}", lang.native_name())
                    } else {
                        lang.native_name().to_owned()
                    };
                    let root = root.clone();
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                        let _ = root.update(cx, |p, cx| {
                            p.change_settings(w, cx, |s| s.lang = lang.code().into())
                        });
                    }));
                }
                for (i, on, label) in [
                    (0, settings.ignore_whitespace, "忽略空白"),
                    (1, settings.ignore_trailing, "忽略行尾空白"),
                    (2, settings.ignore_case, "忽略大小写"),
                    (3, settings.ignore_crlf, "忽略 CRLF 差异"),
                ] {
                    let root = root.clone();
                    let label = format!(
                        "{}{} · {}",
                        if on { "✓ " } else { "" },
                        tr(label),
                        tr("新建会话")
                    );
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                        let _ = root.update(cx, |p, cx| {
                            p.change_settings(w, cx, |s| match i {
                                0 => s.ignore_whitespace = !on,
                                1 => s.ignore_trailing = !on,
                                2 => s.ignore_case = !on,
                                _ => s.ignore_crlf = !on,
                            })
                        });
                    }));
                }
                for (i, label) in ["导入设置…", "导出设置…", "恢复默认设置"]
                    .into_iter()
                    .enumerate()
                {
                    let root = root.clone();
                    menu = menu.item(PopupMenuItem::new(tr(label)).on_click(move |_, w, cx| {
                        let _ = root.update(cx, |p, cx| p.settings_file(i, w, cx));
                    }));
                }
                menu
            })
    }

    fn change_settings(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Settings),
    ) {
        let mut settings = cx.try_global::<Settings>().cloned().unwrap_or_default();
        edit(&mut settings);
        if let Some(lang) = Lang::parse(&settings.lang) {
            crate::i18n::set_lang(lang);
        }
        if let Err(e) = settings.save() {
            error(e);
            return;
        }
        settings.apply_theme(w, cx);
        cx.set_global(settings);
        set_native_menus(cx);
        cx.refresh_windows();
    }

    fn settings_file(&mut self, op: usize, w: &mut Window, cx: &mut Context<Self>) {
        let d = rfd::FileDialog::new().add_filter("TOML", &["toml"]);
        match op {
            0 => {
                if let Some(p) = d.pick_file() {
                    let result = std::fs::read_to_string(p)
                        .map_err(anyhow::Error::from)
                        .and_then(|s| Ok(toml::from_str::<Settings>(&s)?));
                    match result {
                        Ok(import) => self.change_settings(w, cx, |s| *s = import),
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
                    self.change_settings(w, cx, |s| *s = Settings::default())
                }
            }
        }
    }
}
