//! The current comparison owns these options, independently of application defaults.
use super::*;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
};

impl Page {
    pub(super) fn toggle_rules(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.loading {
            return;
        }
        if !self.rules_open && self.find {
            self.toggle_search(w, cx);
        }
        self.rules_open = !self.rules_open;
        if self.rules_open {
            self.operations = false;
            self.importance_pattern.update(cx, |s, cx| {
                s.set_value(self.spec.importance.pattern.clone(), w, cx);
            });
            self.pattern_flags = [
                self.spec.compare_content.unwrap_or(true),
                self.spec.detect_moves.unwrap_or(false),
                self.spec.dir_text_rules,
                self.spec.dir_attributes,
                self.spec.folder.unicode_names,
            ];
            for (field, values) in self
                .patterns
                .iter()
                .zip([&self.spec.includes, &self.spec.excludes])
            {
                field.update(cx, |s, cx| s.set_value(values.join(", "), w, cx));
            }
            let folder = &self.spec.folder;
            let numbers = [
                folder.min_size,
                folder.max_size,
                folder.modified_days.map(u64::from),
            ];
            let mapping = folder
                .extensions
                .iter()
                .map(|[l, r]| format!("{l}={r}"))
                .collect::<Vec<_>>()
                .join("; ");
            for (field, value) in self.folder_fields.iter().zip(
                std::iter::once(mapping)
                    .chain(numbers.map(|n| n.map_or_else(String::new, |n| n.to_string())))
                    .chain(std::iter::once(
                        folder
                            .names
                            .iter()
                            .map(|[l, r]| format!("{l}={r}"))
                            .collect::<Vec<_>>()
                            .join("; "),
                    ))
                    .chain(
                        [folder.owner, folder.group]
                            .map(|n| n.map_or_else(String::new, |n| n.to_string())),
                    )
                    .chain([
                        folder
                            .links
                            .map_or("", |links| if links { "link" } else { "file" })
                            .to_owned(),
                        folder
                            .windows_mask
                            .map_or_else(String::new, |mask| format!("0x{mask:x}")),
                    ]),
            ) {
                field.update(cx, |s, cx| s.set_value(value, w, cx));
            }
        }
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn apply_importance_pattern(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.spec.kind != Kind::Diff || self.loading || self.busy {
            return;
        }
        let pattern = self.importance_pattern.read(cx).value();
        if let Err(error) = regex::Regex::new(&pattern) {
            self.status = format!("{} · {error}", tr("无效的正则表达式"));
            cx.notify();
            return;
        }
        self.status.clear();
        self.spec.importance.pattern = pattern.to_string();
        self.recompare(false, w, cx);
    }

    pub(super) fn apply_patterns(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.loading {
            return;
        }

        let [includes, excludes] = self
            .patterns
            .each_ref()
            .map(|p| split_patterns(&p.read(cx).value()));
        if let Err(e) = crate::fsscan::Filter::new(&includes, &excludes) {
            self.status = e.to_string();
            cx.notify();
            return;
        }
        let fields = self
            .folder_fields
            .each_ref()
            .map(|input| input.read(cx).value());
        let folder = (|| -> anyhow::Result<_> {
            let mut folder = self.spec.folder.clone();
            if matches!(self.spec.kind, Kind::Dir | Kind::Sync) {
                let num = |index: usize| -> anyhow::Result<Option<u64>> {
                    let value = fields[index].trim();
                    (!value.is_empty())
                        .then(|| value.parse::<u64>())
                        .transpose()
                        .map_err(|_| anyhow::anyhow!("大小和修改天数需要填写非负整数"))
                };
                folder.extensions = fields[0]
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|rule| {
                        let (left, right) = rule
                            .split_once('=')
                            .ok_or_else(|| anyhow::anyhow!("扩展名映射格式为 txt=md"))?;
                        Ok([left, right].map(|v| v.trim().trim_start_matches('.').to_owned()))
                    })
                    .collect::<anyhow::Result<_>>()?;
                folder.min_size = num(1)?;
                folder.max_size = num(2)?;
                folder.modified_days = num(3)?.map(u32::try_from).transpose()?;
                folder.names = fields[4]
                    .split(';')
                    .map(str::trim)
                    .filter(|rule| !rule.is_empty())
                    .map(|rule| {
                        let (left, right) = rule
                            .split_once('=')
                            .ok_or_else(|| anyhow::anyhow!("文件名映射格式为 Apples*=Bananas*"))?;
                        Ok([left, right].map(|name| name.trim().to_owned()))
                    })
                    .collect::<anyhow::Result<_>>()?;
                folder.owner = num(5)?.map(u32::try_from).transpose()?;
                folder.group = num(6)?.map(u32::try_from).transpose()?;
                folder.links = match fields[7].trim() {
                    "" => None,
                    "file" => Some(false),
                    "link" => Some(true),
                    _ => anyhow::bail!("文件类型请输入 file 或 link"),
                };
                let mask = fields[8].trim();
                folder.windows_mask = if let Some(hex) = mask.strip_prefix("0x") {
                    Some(u32::from_str_radix(hex, 16)?)
                } else {
                    (!mask.is_empty())
                        .then(|| mask.parse::<u32>())
                        .transpose()?
                };
                folder.validate()?;
            }
            Ok(folder)
        })();
        let folder = match folder {
            Ok(folder) => folder,
            Err(e) => {
                self.status = e.to_string();
                cx.notify();
                return;
            }
        };
        if self.spec.kind == Kind::Dir && self.pattern_flags[2] {
            let pattern = self.importance_pattern.read(cx).value();
            if let Err(error) = regex::Regex::new(&pattern) {
                self.status = format!("{} · {error}", tr("无效的正则表达式"));
                cx.notify();
                return;
            }
            self.spec.importance.pattern = pattern.to_string();
        }
        self.spec.includes = includes;
        self.spec.excludes = excludes;
        self.spec.compare_content = Some(self.pattern_flags[0]);
        self.spec.folder = folder;
        self.spec.folder.unicode_names = self.pattern_flags[4];
        if self.spec.kind == Kind::Dir {
            self.spec.detect_moves = Some(self.pattern_flags[1]);
            self.spec.dir_text_rules = self.pattern_flags[2];
            self.spec.dir_attributes = self.pattern_flags[3];
        }
        self.reload(w, cx);
    }

    pub(super) fn pair_selected_files(
        &mut self,
        remove: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.spec.kind != Kind::Dir || self.loading || self.busy {
            return;
        }
        let selected = self
            .grid
            .selected
            .iter()
            .filter_map(|&i| {
                self.grid
                    .visible
                    .get(i)
                    .and_then(|&row| self.grid.data.rows[row].file.as_ref())
            })
            .collect::<Vec<_>>();
        if remove {
            let before = self.spec.folder.pairs.len();
            self.spec.folder.pairs.retain(|pair| {
                !selected
                    .iter()
                    .any(|f| f.side_path(0) == Some(&pair[0]) && f.side_path(1) == Some(&pair[1]))
            });
            if self.spec.folder.pairs.len() == before {
                self.status = "请选中手动配对的文件行".into();
                cx.notify();
                return;
            }
        } else {
            let paths = match selected.as_slice() {
                [a, b] => match (
                    a.side_path(0),
                    a.side_path(1),
                    b.side_path(0),
                    b.side_path(1),
                ) {
                    (Some(l), None, None, Some(r)) | (None, Some(r), Some(l), None) => {
                        Some([l.to_owned(), r.to_owned()])
                    }
                    _ => None,
                },
                _ => None,
            };
            let Some(pair) = paths else {
                self.status = "请选择一项仅左侧文件和一项仅右侧文件".into();
                cx.notify();
                return;
            };
            let mut folder = self.spec.folder.clone();
            folder.pairs.retain(|p| p[0] != pair[0] && p[1] != pair[1]);
            folder.pairs.push(pair);
            if let Err(error) = folder.validate() {
                self.status = error.to_string();
                cx.notify();
                return;
            }
            self.spec.folder = folder;
        }
        self.reload(w, cx);
    }

    pub(super) fn rules_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let text = self.spec.kind == Kind::Diff;
        let opts = &self.spec.opts;
        let mut bar = div()
            .id("session-options")
            .flex()
            .flex_col()
            .flex_shrink_0()
            .px_3()
            .py_2()
            .gap_2()
            .bg(chrome(cx))
            .border_b_1()
            .border_color(cx.theme().border);
        let flags = if text {
            vec![
                ("忽略空白", opts.ignore_whitespace),
                ("忽略行尾空白", opts.ignore_trailing),
                ("忽略大小写", opts.ignore_case),
                ("忽略 CRLF 差异", opts.ignore_crlf),
            ]
        } else {
            let mut flags = vec![("比较内容", self.pattern_flags[0])];
            if self.spec.kind == Kind::Dir {
                flags.push(("检测移动和重命名", self.pattern_flags[1]));
                flags.push(("按文本规则比较", self.pattern_flags[2]));
                flags.push(("比较文件属性", self.pattern_flags[3]));
            }
            flags
        };
        bar = bar.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .flex_wrap()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr("会话设置")),
                )
                .children(flags.into_iter().enumerate().map(|(i, (label, on))| {
                    Checkbox::new(("session-rule", i))
                        .small()
                        .checked(on)
                        .label(tr(label))
                        .on_change(cx.listener(move |p, &value, w, cx| {
                            if text {
                                let opts = &mut p.spec.opts;
                                match i {
                                    0 => opts.ignore_whitespace = value,
                                    1 => opts.ignore_trailing = value,
                                    2 => opts.ignore_case = value,
                                    _ => opts.ignore_crlf = value,
                                }
                                p.recompare(false, w, cx);
                            } else {
                                p.pattern_flags[i] = value;
                            }
                            cx.notify();
                        }))
                }))
                .when(matches!(self.spec.kind, Kind::Dir | Kind::Sync), |d| {
                    d.child(
                        Checkbox::new("unicode-names")
                            .small()
                            .label(tr("配对等价 Unicode 文件名"))
                            .checked(self.pattern_flags[4])
                            .on_change(cx.listener(|p, &value, _, cx| {
                                p.pattern_flags[4] = value;
                                cx.notify();
                            })),
                    )
                })
                .child(div().flex_1())
                .child(
                    Button::new("close-rules")
                        .small()
                        .ghost()
                        .icon(icon("x"))
                        .accessibility_label(tr("关闭"))
                        .on_click(cx.listener(|p, _, w, cx| p.toggle_rules(w, cx))),
                ),
        );
        #[cfg(windows)]
        if matches!(self.spec.kind, Kind::Dir | Kind::Sync)
            && self.spec.paths().iter().all(|p| Path::new(p).is_dir())
        {
            bar = bar
                .child(
                    Checkbox::new("copy-ntfs-permissions")
                        .small()
                        .label("复制文件时保留源 DACL，关闭目标文件权限继承")
                        .checked(self.spec.copy_permissions)
                        .on_change(cx.listener(|p, &value, _, cx| {
                            p.spec.copy_permissions = value;
                            cx.notify();
                        })),
                )
                .child(
                    Checkbox::new("copy-ntfs-short-names")
                        .small()
                        .label("复制文件时保留已有的 NTFS 8.3 短名称")
                        .checked(self.spec.copy_short_names)
                        .on_change(cx.listener(|p, &value, _, cx| {
                            p.spec.copy_short_names = value;
                            cx.notify();
                        })),
                );
        }
        if text {
            bar = bar.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .child(
                        Checkbox::new("ignore-comments")
                            .small()
                            .label(tr("忽略注释"))
                            .checked(self.spec.importance.comments)
                            .on_change(cx.listener(|p, &value, w, cx| {
                                p.spec.importance.comments = value;
                                p.recompare(false, w, cx);
                            })),
                    )
                    .child(
                        Checkbox::new("hide-unimportant")
                            .small()
                            .label(tr("隐藏不重要差异"))
                            .checked(self.spec.importance.hide)
                            .on_change(cx.listener(|p, &value, w, cx| {
                                p.spec.importance.hide = value;
                                p.recompare(false, w, cx);
                            })),
                    )
                    .child(tr("不重要内容（行内正则）"))
                    .child(
                        div()
                            .w(px(220.))
                            .child(Input::new(&self.importance_pattern).small().cleanable(true)),
                    )
                    .child(
                        Button::new("apply-importance")
                            .small()
                            .label(tr("应用规则"))
                            .on_click(cx.listener(|p, _, w, cx| p.apply_importance_pattern(w, cx))),
                    ),
            );
        } else {
            bar = bar.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .children(self.patterns.iter().enumerate().map(|(i, p)| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(tr(if i == 0 {
                                "包含规则"
                            } else {
                                "排除规则"
                            }))
                            .child(Input::new(p).small().cleanable(true))
                    }))
                    .child(
                        Button::new("apply-rules")
                            .primary()
                            .small()
                            .label(tr("应用过滤"))
                            .on_click(cx.listener(|p, _, w, cx| p.apply_patterns(w, cx))),
                    ),
            );
            if !self.spec.child_rules.is_empty() {
                bar = bar.child(
                    Button::new("clear-child-rules")
                        .small()
                        .label(format!("清除子比较规则 ({})", self.spec.child_rules.len()))
                        .on_click(cx.listener(|p, _, w, cx| {
                            p.spec.child_rules.clear();
                            p.reload(w, cx);
                        })),
                );
            }
            if matches!(self.spec.kind, Kind::Dir | Kind::Sync) {
                bar = bar.child(
                    div().flex().flex_wrap().gap_2().items_center().children(
                        [
                            "扩展名映射",
                            "最小大小",
                            "最大大小",
                            "最近修改",
                            "文件名映射",
                            "所有者",
                            "组",
                            "文件类型",
                            "Windows 属性",
                        ]
                        .into_iter()
                        .zip(&self.folder_fields)
                        .enumerate()
                        .map(|(index, (label, field))| {
                            div().flex().gap_1().items_center().child(tr(label)).child(
                                div()
                                    .w(px(if matches!(index, 0 | 4) { 170. } else { 74. }))
                                    .child(Input::new(field).small().cleanable(true)),
                            )
                        }),
                    ),
                );
            }
            if self.spec.kind == Kind::Dir {
                if self.pattern_flags[2] {
                    bar = bar.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .items_center()
                            .children(
                                [
                                    ("忽略空白", opts.ignore_whitespace),
                                    ("忽略行尾空白", opts.ignore_trailing),
                                    ("忽略大小写", opts.ignore_case),
                                    ("忽略 CRLF 差异", opts.ignore_crlf),
                                    ("忽略注释", self.spec.importance.comments),
                                ]
                                .into_iter()
                                .enumerate()
                                .map(|(index, (label, value))| {
                                    Checkbox::new(("directory-text-rule", index))
                                        .small()
                                        .label(tr(label))
                                        .checked(value)
                                        .on_change(cx.listener(move |p, &value, _, cx| {
                                            match index {
                                                0 => p.spec.opts.ignore_whitespace = value,
                                                1 => p.spec.opts.ignore_trailing = value,
                                                2 => p.spec.opts.ignore_case = value,
                                                3 => p.spec.opts.ignore_crlf = value,
                                                _ => p.spec.importance.comments = value,
                                            }
                                            cx.notify();
                                        }))
                                }),
                            )
                            .child(tr("不重要内容（行内正则）"))
                            .child(div().w(px(220.)).child(
                                Input::new(&self.importance_pattern).small().cleanable(true),
                            )),
                    );
                }
                bar = bar.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Button::new("pair-files")
                                .small()
                                .label(tr("配对所选文件"))
                                .on_click(
                                    cx.listener(|p, _, w, cx| p.pair_selected_files(false, w, cx)),
                                ),
                        )
                        .child(
                            Button::new("unpair-files")
                                .small()
                                .label(tr("解除选中配对"))
                                .on_click(
                                    cx.listener(|p, _, w, cx| p.pair_selected_files(true, w, cx)),
                                ),
                        ),
                );
            }
        }
        if text || self.spec.kind == Kind::Dir && self.pattern_flags[2] {
            let mut names = std::collections::BTreeSet::new();
            if text {
                for side in 0..2 {
                    if let Some(rule) = self.spec.file_format(self.spec.file_name(side)) {
                        names.extend(rule.elements.keys().cloned());
                    }
                }
            } else {
                for format in self.spec.formats.values() {
                    names.extend(format.elements.keys().cloned())
                }
            }
            if !names.is_empty() {
                bar = bar.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(tr("忽略语法元素"))
                        .children(names.into_iter().enumerate().map(|(i, name)| {
                            Checkbox::new(("ignore-element", i))
                                .small()
                                .label(name.clone())
                                .checked(self.spec.importance.ignored_elements.contains(&name))
                                .on_change(cx.listener(move |p, &value, w, cx| {
                                    if value {
                                        p.spec.importance.ignored_elements.insert(name.clone());
                                    } else {
                                        p.spec.importance.ignored_elements.remove(&name);
                                    }
                                    if text {
                                        p.recompare(false, w, cx);
                                    } else {
                                        cx.notify();
                                    }
                                }))
                        })),
                );
            }
        }
        bar
    }
}

// Commas inside glob alternatives and character classes are part of a single glob.
pub(super) fn split_patterns(input: &str) -> Vec<String> {
    let mut braces = 0usize;
    let mut class = false;
    let mut escaped = false;
    input
        .split(|c: char| {
            if escaped {
                escaped = false;
                return false;
            }
            match c {
                '\\' => escaped = true,
                '[' => class = true,
                ']' => class = false,
                '{' if !class => braces += 1,
                '}' if !class => braces = braces.saturating_sub(1),
                ',' if !class && braces == 0 => return true,
                _ => {}
            }
            false
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Kind, Page, Spec};
    use gpui_kit::{base::Root, test::TestWindowExt};
    use gpui_kit::{px, size, AppContext, TestAppContext};

    #[gpui_kit::test]
    fn folder_patterns_validate_before_committing(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let handle = cx.open_window(size(px(940.), px(650.)), |w, cx| {
            let page = cx.new(|cx| {
                Page::new(
                    Spec {
                        kind: Kind::Dir,
                        includes: vec!["*.txt".into()],
                        ..Default::default()
                    },
                    w,
                    cx,
                )
            });
            Root::new(page, w, cx)
        });
        cx.update_window(handle.into(), |root, w, cx| {
            let page = root
                .downcast::<Root>()
                .unwrap()
                .read(cx)
                .view()
                .clone()
                .downcast::<Page>()
                .unwrap();
            w.render_frame(cx);
            w.click("rules", cx);
            w.render_frame(cx);
            page.update(cx, |p, cx| {
                assert!(p.rules_open);
                assert_eq!(p.patterns[0].read(cx).value().as_ref(), "*.txt");
                p.patterns[0].update(cx, |s, cx| s.set_value("[", w, cx));
                p.apply_patterns(w, cx);
                assert!(p.rules_open);
                assert!(!p.status.is_empty());
                assert_eq!(p.spec.includes, ["*.txt"]);
                p.patterns[0].update(cx, |s, cx| s.set_value("*.{rs,toml}, *.[ch]", w, cx));
                p.patterns[1].update(cx, |s, cx| s.set_value("target/**", w, cx));
                p.pattern_flags = [false, true, false, false, false];
                p.apply_patterns(w, cx);
                assert!(!p.rules_open);
                assert_eq!(p.spec.includes, ["*.{rs,toml}", "*.[ch]"]);
                assert_eq!(p.spec.excludes, ["target/**"]);
                assert_eq!(p.spec.compare_content, Some(false));
                assert_eq!(p.spec.detect_moves, Some(true));
            });
        })
        .unwrap();
    }
}
