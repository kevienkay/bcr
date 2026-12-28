use super::*;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
    tooltip::Tooltip,
    Disableable,
};

#[derive(Default)]
struct RecentFiles(Vec<(Kind, String)>);
impl Global for RecentFiles {}

pub(super) fn label(side: usize) -> &'static str {
    tr(if side == 0 {
        "打开左侧文件"
    } else {
        "打开右侧文件"
    })
}

impl Spec {
    pub(super) fn has_file_pickers(&self) -> bool {
        matches!(
            self.kind,
            Kind::Diff | Kind::Hex | Kind::Csv | Kind::Image | Kind::Media
        )
    }
}

impl Page {
    pub(super) fn file_picker_title(&self, side: usize) -> String {
        let path = self.spec.paths()[side];
        let member = &self.spec.member[side];
        if member.is_empty() {
            path.to_owned()
        } else {
            format!("{path} / {member}")
        }
    }

    pub(super) fn remember_files(&self, cx: &mut App) {
        if !self.spec.has_file_pickers() || self.spec.initial_text.is_some() {
            return;
        }
        let recent = &mut cx.default_global::<RecentFiles>().0;
        for (side, path) in self.spec.paths().into_iter().enumerate() {
            if path.is_empty() || !self.spec.member[side].is_empty() || path.contains("://") {
                continue;
            }
            recent.retain(|(kind, p)| *kind != self.spec.kind || p != path);
            recent.insert(0, (self.spec.kind, path.to_owned()));
        }
        recent.truncate(32);
    }

    pub(super) fn edit_file_path(&self, side: usize, w: &mut Window, cx: &mut Context<Self>) {
        let path = self.file_picker_title(side);
        self.path_inputs[side].update(cx, |field, cx| {
            field.set_value(path, w, cx);
            field.focus(w, cx);
            field.select_all(w, cx);
        });
        cx.notify();
    }

    pub(super) fn submit_file_path(
        &mut self,
        side: usize,
        raw: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.picking || self.loading {
            return;
        }
        if raw == self.file_picker_title(side) || raw.trim().is_empty() {
            self.focus.focus(w, cx);
            return;
        }
        let path = raw.trim();
        let path = path
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(path);
        let path = if let Some(rest) = path.strip_prefix("~/") {
            std::env::home_dir()
                .map(|p| p.join(rest).to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_owned())
        } else {
            path.to_owned()
        };
        self.choose_path(side, Task::ready(Some(path)), w, cx);
    }

    fn file_history(&self, side: usize, disabled: bool, cx: &Context<Self>) -> impl IntoElement {
        let kind = self.spec.kind;
        let page = cx.entity().downgrade();
        let current = self.spec.paths()[side].to_owned();
        let open = label(side);
        Button::new(("file-history", side))
            .small()
            .ghost()
            .compact()
            .icon(icon("chevron-down").size(px(14.)))
            .tooltip(tr("最近文件"))
            .disabled(disabled)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, cx| {
                let target = page.clone();
                menu = menu
                    .min_w(px(235.))
                    .max_w(px(480.))
                    .max_h(px(380.))
                    .scrollable(true)
                    .item(PopupMenuItem::new(open).icon(icon("folder-open")).on_click(
                        move |_, w, cx| {
                            let _ = target.update(cx, |p, cx| p.pick_side(side, w, cx));
                        },
                    ));
                let recent = cx
                    .try_global::<RecentFiles>()
                    .into_iter()
                    .flat_map(|history| history.0.iter())
                    .filter(|(viewer, path)| *viewer == kind && path != &current)
                    .take(10);
                for (i, (_, path)) in recent.enumerate() {
                    if i == 0 {
                        menu = menu.separator().label(tr("最近文件"));
                    }
                    let page = page.clone();
                    let path = path.clone();
                    let name = Path::new(&path)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    let directory = Path::new(&path)
                        .parent()
                        .unwrap_or(Path::new(""))
                        .display()
                        .to_string();
                    menu = menu.item(
                        PopupMenuItem::element(move |_, cx| {
                            div()
                                .id(("recent-file", i))
                                .test_support()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .py_1()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(name.clone()),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_ellipsis_start()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(directory.clone()),
                                )
                        })
                        .accessibility_label(path.clone())
                        .on_click(move |_, w, cx| {
                            let _ = page.update(cx, |p, cx| {
                                p.choose_path(side, Task::ready(Some(path.clone())), w, cx)
                            });
                        }),
                    );
                }
                menu
            })
    }

    pub(super) fn file_picker(&self, side: usize, w: &Window, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let title = self.file_picker_title(side);
        let disabled = self.picking || self.busy || self.loading;
        let field = &self.path_inputs[side];
        let handle = field.read(cx).focus_handle(cx);
        let focused = handle.is_focused(w);
        let open = label(side);
        let mut slot = div().flex_1().min_w_0().overflow_hidden();
        if focused {
            slot = slot.child(Input::new(field).small().appearance(false).aria_label(open));
        } else {
            let shown = if title.is_empty() {
                open.to_owned()
            } else {
                title.clone()
            };
            slot = slot.child(
                div()
                    .id(("path", side))
                    .test_support()
                    .track_focus(&handle)
                    .tab_index(side as isize)
                    .w_full()
                    .truncate()
                    .text_ellipsis_middle()
                    .text_sm()
                    .line_height(px(26.))
                    .when(title.is_empty(), |d| d.text_color(t.muted_foreground))
                    .tooltip(move |w, cx| {
                        Tooltip::new(if title.is_empty() {
                            open.to_owned()
                        } else {
                            title.clone()
                        })
                        .build(w, cx)
                    })
                    .child(shown)
                    .when(!disabled, |d| {
                        d.cursor_text().on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |page, _, w, cx| {
                                page.edit_file_path(side, w, cx);
                                w.prevent_default();
                            }),
                        )
                    }),
            );
        }
        div()
            .flex()
            .items_center()
            .w_full()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .pl_2()
                    .pr(px(2.))
                    .gap_1()
                    .bg(t.background)
                    .border_1()
                    .rounded_md()
                    .border_color(if focused { t.ring } else { t.input })
                    .when(!disabled && !focused, |d| {
                        d.hover(|d| d.border_color(t.ring))
                    })
                    .child(
                        icon("file-text")
                            .size(px(15.))
                            .text_color(rgb(self.spec.kind.info().2)),
                    )
                    .child(slot)
                    .child(self.file_history(side, disabled, cx)),
            )
            .child(
                Button::new(("browse-file", side))
                    .small()
                    .ghost()
                    .icon(icon("folder-open"))
                    .tooltip(open)
                    .disabled(disabled)
                    .on_click(cx.listener(move |p, _, w, cx| p.pick_side(side, w, cx))),
            )
            .on_drop(cx.listener(move |p, files: &ExternalPaths, w, cx| {
                if let [left, right, ..] = files.paths() {
                    let mut spec =
                        Spec::pair(left.display().to_string(), right.display().to_string());
                    if let Some(settings) = cx.try_global::<settings::Settings>() {
                        settings.apply_defaults(&mut spec);
                    }
                    cx.emit(spec);
                } else if let [path] = files.paths() {
                    if !p.loading {
                        p.choose_path(
                            side,
                            Task::ready(Some(path.to_string_lossy().into_owned())),
                            w,
                            cx,
                        );
                    }
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use crate::gui::{
        tests::{open_spec, settle},
        Spec,
    };
    use gpui_kit::{test::TestWindowExt, AppContext, Focusable, TestAppContext};

    #[gpui_kit::test]
    fn file_picker_keeps_edits_when_new_document_cannot_be_read(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("broken.docx");
        std::fs::write(&bad, b"broken").unwrap();
        let (window, page) = open_spec(cx, Spec::default());
        cx.update_window(window.into(), |_, w, cx| {
            page.update(cx, |p, cx| {
                p.editors[1].update(cx, |s, cx| s.replace_all("draft", w, cx));
                p.changed(1, w, cx);
            });
        })
        .unwrap();
        settle(cx, window);
        cx.update_window(window.into(), |_, w, cx| w.click(("path", 0usize), cx))
            .unwrap();
        settle(cx, window);
        cx.update_window(window.into(), |_, w, cx| {
            w.input(&bad.to_string_lossy(), cx);
            w.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("继续");
        settle(cx, window);
        page.read_with(cx, |p, cx| {
            assert!(p.status.contains("无法打开"), "{}", p.status);
            assert!(p.spec.left.is_empty());
            assert!(p.dirty());
            assert!(p.model.is_some());
            assert_eq!(p.editors[1].read(cx).value().as_ref(), "draft");
        });
    }

    #[gpui_kit::test]
    fn file_picker_opens_typed_paths_and_recent_files(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let [left, right, next] = ["左 侧.txt", "right.txt", "new.txt"]
            .map(|name| dir.path().join(name).display().to_string());
        for (path, content) in [(&left, "first"), (&right, "other"), (&next, "next")] {
            std::fs::write(path, content).unwrap();
        }
        let (handle, page) = open_spec(cx, Spec::pair(left.clone(), right.clone()));
        macro_rules! step {
            (|$w:ident,$app:ident| $code:block) => {{
                cx.update_window(handle.into(), |_, $w, $app| $code)
                    .unwrap();
                settle(cx, handle);
            }};
        }
        step!(|w, app| {
            w.click(("path", 0usize), app);
        });
        step!(|w, app| {
            let field = page.read(app).path_inputs[0].read(app);
            assert!(field.focus_handle(app).is_focused(w));
            assert_eq!(field.value().as_ref(), left);
            assert_eq!(field.selected_value().as_ref(), left);
            app.write_to_clipboard(gpui_kit::ClipboardItem::new_string(next.clone()));
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-v"
                } else {
                    "ctrl-v"
                },
                app,
            );
            assert_eq!(
                page.read(app).path_inputs[0].read(app).value().as_ref(),
                next
            );
            w.press("enter", app);
        });
        step!(|w, app| {
            let p = page.read(app);
            assert_eq!(p.spec.paths(), [next.as_str(), right.as_str()]);
            assert_eq!(p.editors[0].read(app).value().as_ref(), "next");
            w.click(("path", 1usize), app);
        });
        step!(|w, app| {
            w.input("missing-file.txt", app);
            w.press("enter", app);
        });
        step!(|w, app| {
            let p = page.read(app);
            assert_eq!(p.spec.right, right);
            assert_eq!(p.editors[1].read(app).value().as_ref(), "other");
            assert!(p.status.contains("missing-file.txt"));
            w.press("escape", app);
        });
        step!(|w, app| {
            w.click(("file-history", 1usize), app);
        });
        step!(|w, app| {
            w.click(("recent-file", 1usize), app);
        });
        step!(|w, app| {
            assert_eq!(page.read(app).spec.right, left);
            assert_eq!(
                page.read(app).editors[1].read(app).value().as_ref(),
                "first"
            );
            w.click(("browse-file", 0usize), app);
        });
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| None);
        settle(cx, handle);
        page.read_with(cx, |p, _| assert_eq!(p.spec.left, next));
    }
}
