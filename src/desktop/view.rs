use super::*;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    menu::{ContextMenuExt, PopupMenuItem},
    Disableable,
};

fn tool(
    id: &'static str,
    name: &str,
    label: &'static str,
    active: bool,
    enabled: bool,
    width: f32,
    cx: &App,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    use gpui_kit::component::{kbd::Kbd, tooltip::Tooltip};
    let t = cx.theme();
    let label = tr(label);
    let shortcut = move || match id {
        "prev-diff" => Some("Shift+F7".into()),
        "next-diff" => Some("F7".into()),
        "to-left" => Some("Ctrl+Shift+←".into()),
        "to-right" => Some("Ctrl+Shift+→".into()),
        "all" | "different" | "same" | "context" | "left-only" | "right-only" | "find"
        | "reload" => {
            let key = match id {
                "all" => "1",
                "different" => "2",
                "same" => "3",
                "context" | "left-only" => "4",
                "right-only" => "5",
                "find" => "F",
                _ => "R",
            };
            Some(format!(
                "{}{key}",
                if cfg!(target_os = "macos") {
                    "⌘"
                } else {
                    "Ctrl+"
                }
            ))
        }
        _ => None,
    };
    let compact = width < 52.;
    div()
        .id(id)
        .tooltip(move |w, cx| {
            Tooltip::new(label)
                .key_binding(shortcut().map(Kbd::label))
                .build(w, cx)
        })
        .test_support()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .min_w(px(width.min(56.)))
        .max_w(px(width))
        .px_1()
        .h(px(if compact { 32. } else { 47. }))
        .rounded_md()
        .gap_1()
        .text_size(px(11.))
        .when(active, |d| {
            d.bg(rgb(0x3485eb).opacity(0.15))
                .text_color(rgb(if t.is_dark() { 0x8fc2ff } else { 0x135fae }))
        })
        .when(!enabled, |d| d.opacity(0.38))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|d| d.bg(rgb(0x4288cf).opacity(0.18)))
        })
        .child(icon(name))
        .when(!compact, |d| {
            d.child(div().max_w(px(width - 8.)).truncate().child(label))
        })
}
fn separator(cx: &App) -> Div {
    div()
        .h(px(34.))
        .w(px(1.))
        .mx_1()
        .bg(cx.theme().border)
        .flex_shrink_0()
}
impl Page {
    fn swap_sides(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.dirty() {
            return;
        }
        self.spec.folder_review = None;
        std::mem::swap(&mut self.spec.left, &mut self.spec.right);
        self.spec.member.swap(0, 1);
        self.spec.table_parts.swap(0, 1);
        for rule in &mut self.spec.child_rules {
            rule.swap();
        }
        self.spec.missing_part.swap(0, 1);
        for rule in &mut self.spec.replacements {
            rule.swap(0, 1);
        }
        for rule in self
            .spec
            .folder
            .pairs
            .iter_mut()
            .chain(&mut self.spec.folder.extensions)
        {
            rule.swap(0, 1);
        }
        if let Some(table) = &self.grid.data.table {
            if self.spec.table_rules.by_name || !self.spec.table_rules.mapping.is_empty() {
                self.spec.csv_key = table
                    .keys(self.spec.csv_key.as_deref(), &self.spec.table_rules)
                    .map(|keys| keys[1].clone());
            }
        }
        for rule in &mut self.spec.table_rules.mapping {
            rule.swap(0, 1);
        }
        if let Some(text) = &mut self.spec.initial_text {
            text.swap(0, 1);
        }
        self.reload(w, cx)
    }
    pub(super) fn can_copy(&self) -> bool {
        if self.busy || self.loading || self.stale {
            return false;
        }
        match self.spec.kind {
            Kind::Csv | Kind::Hex => {
                self.grid.cursor.is_some()
                    && (self.spec.kind == Kind::Hex
                        || self.spec.member.iter().all(String::is_empty))
                    && !self
                        .grid
                        .data
                        .table
                        .as_ref()
                        .is_some_and(|table| table.read_only())
            }
            Kind::Dir => !self.grid.selected.is_empty() && !self.spec.paths().contains(&""),
            Kind::Diff => {
                self.current.is_some() && self.filter != 2 && self.editable() && !self.locked
            }
            _ => false,
        }
    }
    fn can_navigate(&self) -> bool {
        if self.text() {
            self.spec.kind != Kind::Edit
                && self.model.as_ref().is_some_and(|m| !m.changes.is_empty())
                && !self.stale
                && self.filter != 2
        } else {
            !self.grid.visible.is_empty() && self.filter != 2
        }
    }
    fn toolbar(&self, cx: &Context<Self>) -> Stateful<Div> {
        let kind = self.spec.kind;
        let dir = kind == Kind::Dir;
        // Leave room for separators and gaps. On small windows keep every
        // action reachable, with its full label and shortcut in the tooltip.
        let count = match kind {
            Kind::Diff => 16,
            Kind::Dir => 15,
            Kind::Merge => 16,
            Kind::Hex | Kind::Csv => 11,
            Kind::Patch => 10,
            Kind::Edit | Kind::Image => 4,
            _ => 10,
        };
        let budget = (f32::from(self.last_viewport.width) - 72.) / count as f32 - 4.;
        let width = if budget < 65. {
            budget.clamp(28., 36.)
        } else {
            budget
        };
        let tool = |id, name: &str, label, active, enabled, cx: &App| {
            tool(id, name, label, active, enabled, width, cx)
        };
        let can_copy = self.can_copy();
        let can_nav = self.can_navigate();
        div()
            .id("tools")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, w, cx| {
                    this.remember_pane(w, cx);
                    w.prevent_default()
                }),
            )
            .flex()
            .items_center()
            .h(px(if width < 52. { 42. } else { 56. }))
            .flex_shrink_0()
            .px_2()
            .gap_1()
            .overflow_x_scroll()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(chrome(cx))
            .when(
                dir || matches!(kind, Kind::Diff | Kind::Csv | Kind::Hex),
                |d| {
                    d.children(
                        [
                            ("to-left", "arrow-left", "复制到左"),
                            ("to-right", "arrow-right", "复制到右"),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(to, (id, name, label))| {
                            tool(id, name, label, false, can_copy, cx).on_click(cx.listener(
                                move |this, _, w, cx| {
                                    if can_copy {
                                        this.transfer(to, w, cx)
                                    }
                                },
                            ))
                        }),
                    )
                    .child(separator(cx))
                },
            )
            .when(kind != Kind::Edit && kind != Kind::Image, |d| {
                d.children(
                    [
                        ("all", "list", "全部"),
                        ("different", "diff", "差异"),
                        ("same", "equal", "相同"),
                        if self.text() {
                            ("context", "list-collapse", "上下文")
                        } else {
                            ("left-only", "panel-left", "仅左侧")
                        },
                        ("right-only", "panel-right", "仅右侧"),
                    ]
                    .into_iter()
                    .take(if dir {
                        5
                    } else if self.text() {
                        4
                    } else {
                        3
                    })
                    .enumerate()
                    .map(|(i, (id, name, label))| {
                        tool(
                            id,
                            name,
                            label,
                            self.filter == i,
                            !self.stale && !self.loading,
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, w, cx| this.set_filter(i, w, cx)))
                    }),
                )
                .child(separator(cx))
                .children(
                    [
                        ("prev-diff", "arrow-up", "上一差异"),
                        ("next-diff", "arrow-down", "下一差异"),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (id, name, label))| {
                        tool(id, name, label, false, can_nav, cx)
                            .on_click(cx.listener(move |this, _, _, cx| this.navigate(i == 1, cx)))
                    }),
                )
            })
            .when(kind != Kind::Image, |d| {
                d.child(
                    tool("find", "search", "查找", self.find, true, cx)
                        .on_click(cx.listener(|this, _, w, cx| this.toggle_search(w, cx))),
                )
            })
            .when(self.text(), |d| {
                d.child(
                    tool("wrap", "text-wrap", "自动换行", self.wrap, true, cx)
                        .on_click(cx.listener(|this, _, w, cx| this.toggle_wrap(w, cx))),
                )
            })
            .when(kind == Kind::Diff, |d| {
                d.child(separator(cx)).children(
                    [
                        (
                            "spaces",
                            "space",
                            "忽略空白",
                            self.spec.opts.ignore_whitespace,
                        ),
                        (
                            "case",
                            "case-sensitive",
                            "忽略大小写",
                            self.spec.opts.ignore_case,
                        ),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (id, name, label, on))| {
                        tool(id, name, label, on, true, cx).on_click(cx.listener(
                            move |this, _, w, cx| {
                                if i == 0 {
                                    this.spec.opts.ignore_whitespace = !on
                                } else {
                                    this.spec.opts.ignore_case = !on
                                }
                                this.recompare(false, w, cx)
                            },
                        ))
                    }),
                )
            })
            .when(dir, |d| {
                d.child(
                    tool(
                        "collapse",
                        "list-tree",
                        if self.grid.collapsed.is_empty() {
                            "全部折叠"
                        } else {
                            "全部展开"
                        },
                        false,
                        true,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.grid.collapsed.is_empty() {
                            this.grid.collapsed = this
                                .grid
                                .data
                                .rows
                                .iter()
                                .filter_map(|r| r.group.clone())
                                .collect()
                        } else {
                            this.grid.collapsed.clear()
                        }
                        this.apply_filter(cx)
                    })),
                )
            })
            .when(kind == Kind::Merge, |d| {
                d.child(separator(cx))
                    .children(
                        [
                            (
                                "accept-l",
                                "arrow-right-to-line",
                                "采用左侧",
                                Resolution::Left,
                            ),
                            ("accept-b", "git-branch", "采用基准", Resolution::Base),
                            (
                                "accept-lr",
                                "list-end",
                                "先左后右",
                                Resolution::LeftThenRight,
                            ),
                            (
                                "accept-rl",
                                "list-start",
                                "先右后左",
                                Resolution::RightThenLeft,
                            ),
                            (
                                "accept-r",
                                "arrow-left-to-line",
                                "采用右侧",
                                Resolution::Right,
                            ),
                        ]
                        .into_iter()
                        .filter(|(_, _, _, res)| {
                            *res != Resolution::Base || !self.spec.base.is_empty()
                        })
                        .map(|(id, name, label, res)| {
                            tool(
                                id,
                                name,
                                label,
                                false,
                                !self.manual_output(cx)
                                    && self.grid.current_merge_change().is_some(),
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, w, cx| {
                                    let line = this.one_merge_line
                                        && matches!(
                                            res,
                                            Resolution::Left | Resolution::Base | Resolution::Right
                                        );
                                    this.run_edit(edit_menu::Command::Resolve(res, line), w, cx);
                                    cx.notify()
                                },
                            ))
                        }),
                    )
                    .child(
                        tool("merge-save", "save", "保存结果", false, true, cx)
                            .on_click(cx.listener(|this, _, w, cx| this.save_merge(w, cx))),
                    )
            })
            .when(kind == Kind::Merge, |d| {
                d.child(
                    tool(
                        "merge-line",
                        "text-cursor",
                        "逐行采用",
                        self.one_merge_line,
                        true,
                        cx,
                    )
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.one_merge_line = !p.one_merge_line;
                        cx.notify()
                    })),
                )
                .child(
                    tool(
                        "merge-preview",
                        "panel-bottom",
                        "结果预览",
                        self.merge_preview,
                        true,
                        cx,
                    )
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.merge_preview = !p.merge_preview;
                        cx.notify()
                    })),
                )
            })
            .when(kind == Kind::FolderMerge, |d| {
                d.child(
                    tool(
                        "execute",
                        "folder-sync",
                        "执行合并",
                        false,
                        !self.busy && !self.spec.out.is_empty() && self.grid.data.plan.is_some(),
                        cx,
                    )
                    .on_click(cx.listener(|p, _, w, cx| p.execute_folder_merge(w, cx))),
                )
            })
            .when(kind == Kind::Image, |d| {
                d.child(
                    tool("overlay", "blend", "差异叠加", self.grid.overlay, true, cx).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.grid.overlay = !this.grid.overlay;
                            cx.notify()
                        }),
                    ),
                )
            })
            .child(separator(cx))
            .child(
                tool("reload", "refresh-cw", "重新比较", false, !self.loading, cx)
                    .on_click(cx.listener(|this, _, w, cx| this.refresh(w, cx))),
            )
            .when(
                !matches!(
                    kind,
                    Kind::Edit | Kind::Patch | Kind::Merge | Kind::FolderMerge | Kind::FindFiles
                ),
                |d| {
                    d.child(
                        tool(
                            "swap",
                            "arrow-left-right",
                            "交换两侧",
                            false,
                            !self.dirty(),
                            cx,
                        )
                        .on_click(cx.listener(|this, _, w, cx| this.swap_sides(w, cx))),
                    )
                },
            )
            .when(matches!(kind, Kind::Diff | Kind::Dir | Kind::Sync), |d| {
                d.child(
                    tool(
                        "rules",
                        "list-filter",
                        "会话设置",
                        self.rules_open,
                        !self.loading && !self.busy,
                        cx,
                    )
                    .on_click(cx.listener(|p, _, w, cx| p.toggle_rules(w, cx))),
                )
            })
            .child(
                tool(
                    "advanced-tools",
                    "sliders-horizontal",
                    "更多",
                    self.operations,
                    true,
                    cx,
                )
                .on_click(cx.listener(|p, _, _, cx| {
                    p.rules_open = false;
                    p.operations = !p.operations;
                    cx.notify()
                })),
            )
    }
    fn paths(&self, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let k = self.spec.kind;
        div()
            .flex()
            .flex_shrink_0()
            .border_b_1()
            .border_color(t.border)
            .children(
                (0..if matches!(k, Kind::Edit | Kind::FindFiles) {
                    1
                } else {
                    2
                })
                    .map(|side| {
                        let path = self.spec.paths()[side];
                        let title = if k == Kind::Patch {
                            if side == 0 {
                                "补丁前"
                            } else {
                                "补丁后"
                            }
                        } else if path.is_empty() {
                            if side == 0 {
                                tr("选择左侧…")
                            } else {
                                tr("选择右侧…")
                            }
                        } else {
                            path
                        };
                        let member = &self.spec.member[side];
                        let member_title =
                            (!member.is_empty()).then(|| format!("{title} / {member}"));
                        let title = member_title.as_deref().unwrap_or(title);
                        let available = (f32::from(self.last_viewport.width)
                            / if k == Kind::Edit { 1. } else { 2. }
                            - 100.)
                            .max(100.);
                        let max = (available / 8.) as usize;
                        let title = if title.chars().count() > max {
                            format!(
                                "…{}",
                                title
                                    .chars()
                                    .skip(title.chars().count() - max + 1)
                                    .collect::<String>()
                            )
                        } else {
                            title.to_string()
                        };
                        let src = &self.sources[side].file;
                        let info = if self.text() && self.model.is_some() {
                            format!(
                                "{}     {}     {} {}",
                                src.encoding.name(),
                                if src.text.contains("\r\n") {
                                    "CRLF"
                                } else {
                                    "LF"
                                },
                                tr("行数"),
                                if k == Kind::Edit {
                                    self.editors[side].read(cx).text().lines_len()
                                } else {
                                    self.model.as_ref().map_or(0, |m| m.tags[side].len())
                                }
                            )
                        } else if side == 0 {
                            tr("左侧").into()
                        } else {
                            tr("右侧").into()
                        };
                        div()
                            .flex()
                            .items_center()
                            .flex_1()
                            .min_w_0()
                            .h(px(51.))
                            .px_3()
                            .gap_2()
                            .border_r_1()
                            .border_color(t.border)
                            .child(
                                icon(if k == Kind::Dir {
                                    "folder-open"
                                } else {
                                    "file-text"
                                })
                                .text_color(rgb(k.info().2)),
                            )
                            .child(
                                div()
                                    .id(("path", side))
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .cursor_pointer()
                                    .hover(|d| d.text_color(rgb(0x3985d9)))
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(title),
                                    )
                                    .when(self.show_info, |d| {
                                        d.child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(t.muted_foreground)
                                                .child(info),
                                        )
                                    })
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        if k != Kind::Patch {
                                            this.pick_side(side, w, cx)
                                        }
                                    })),
                            )
                            .when(matches!(k, Kind::Dir | Kind::Sync), |d| {
                                d.child(
                                    Button::new(("remote-path", side))
                                        .label(tr("远程…"))
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(move |p, _, w, cx| {
                                            p.browse_remote(side, w, cx)
                                        })),
                                )
                            })
                            .when(cfg!(windows) && k == Kind::Diff, |d| {
                                #[cfg(windows)]
                                let d = d
                                    .child(
                                        Button::new(("registry-location", side))
                                            .small()
                                            .ghost()
                                            .label(tr("注册表…"))
                                            .on_click(cx.listener(move |p, _, w, cx| {
                                                p.registry_location(side, w, cx)
                                            })),
                                    )
                                    .when(path.starts_with(super::super::registry::SCHEME), |d| {
                                        d.child(
                                            Button::new(("registry-edit", side))
                                                .small()
                                                .ghost()
                                                .label(tr("写入值…"))
                                                .on_click(cx.listener(move |p, _, w, cx| {
                                                    p.registry_edit(side, w, cx)
                                                })),
                                        )
                                    });
                                d
                            })
                            .when(
                                self.editable()
                                    || matches!(k, Kind::Csv | Kind::Hex)
                                        && (self.spec.kind == Kind::Hex
                                            || self.spec.member.iter().all(String::is_empty))
                                        && !self
                                            .grid
                                            .data
                                            .table
                                            .as_ref()
                                            .is_some_and(|table| table.read_only()),
                                |d| {
                                    d.child(
                                        div()
                                            .id(("save", side))
                                            .test_support()
                                            .rounded_md()
                                            .p_2()
                                            .cursor_pointer()
                                            .hover(|d| d.bg(t.accent))
                                            .when(self.modified[side], |d| {
                                                d.text_color(rgb(0x3280e5))
                                            })
                                            .child(icon("save"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.save(side, false, cx)
                                            })),
                                    )
                                },
                            )
                    }),
            )
    }
    fn block_arrow(&self, index: usize, to: usize, cx: &Context<Self>) -> impl IntoElement {
        use gpui_kit::component::button::{Button, ButtonVariants};
        let delete = self
            .model
            .as_ref()
            .is_some_and(|m| m.changes[index].lines[1 - to].is_empty());
        let (name, label) = match (to, delete) {
            (0, true) => ("minus", "删除左侧差异块"),
            (_, true) => ("minus", "删除右侧差异块"),
            (0, false) => ("arrow-left", "复制到左侧"),
            _ => ("arrow-right", "复制到右侧"),
        };
        Button::new(("block-copy", index * 2 + to))
            .ghost()
            .xsmall()
            .size(px(20.))
            .tab_stop(false)
            .disabled(self.stale)
            .text_color(rgb(if cx.theme().is_dark() {
                0x94c2ff
            } else {
                0x216ab7
            }))
            .when(delete, |d| d.text_color(rgb(0xe15d52)))
            .icon(icon(name).size(px(16.)))
            .accessibility_label(tr(label))
            .tooltip(tr(label))
            .on_click(cx.listener(move |p, _, w, cx| {
                if p.stale || p.model.as_ref().is_none_or(|m| index >= m.changes.len()) {
                    return;
                }
                p.mark(Some(index), cx);
                p.transfer(to, w, cx);
            }))
    }

    fn copy_gutter(&self, from: usize, cx: &Context<Self>) -> Div {
        let gutter = div()
            .relative()
            .w(px(24.))
            .flex_shrink_0()
            .overflow_hidden()
            .bg(chrome(cx))
            .border_r_1()
            .border_color(cx.theme().border);
        if self.locked || !self.editable() {
            return gutter;
        }
        let Some(model) = &self.model else {
            return gutter;
        };
        let editors = self.editors.each_ref().map(|e| e.read(cx));
        let Some(height) = editors[from].line_height() else {
            return gutter;
        };
        let pad = gpui_kit::component::Size::default().input_py();
        let top = f64::from(f32::from(pad)) + editors[from].scroll_y_f64();
        let bottom = f64::from(f32::from(editors[from].input_bounds().size.height));
        let line = f64::from(f32::from(height));
        // Use the filled side for an insertion or deletion. Spacers and wrapping
        // mean the aligned file row alone cannot predict the screen position.
        let y = |b: &engine::Block| {
            let side = usize::from(b.lines[0].is_empty());
            let row = editors[side]
                .display_map()
                .buffer_line_to_display_row(b.lines[side].start);
            row as f64 * line + top
        };
        let first = model.changes.partition_point(|b| y(b) + line <= 0.);
        gutter.children(
            model
                .changes
                .iter()
                .enumerate()
                .skip(first)
                .take_while(|(_, b)| y(b) < bottom)
                .map(|(i, b)| {
                    div()
                        .absolute()
                        .top(px(y(b) as f32))
                        .w_full()
                        .h(height)
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(self.current == Some(i), |d| {
                            d.bg(rgb(0x3985db).opacity(0.20))
                        })
                        .child(self.block_arrow(i, 1 - from, cx))
                }),
        )
    }

    fn text_row(&self, i: usize, cx: &Context<Self>) -> AnyElement {
        let t = cx.theme();
        let row = self.grid.visible[i];
        let model = self.model.as_ref().unwrap();
        let pair = model.pairs[row];
        let arrow = if self.editable() && !self.locked && !self.stale {
            model.block_at(row).filter(|&b| model.changes[b].row == row)
        } else {
            None
        };
        let selected = self.grid.selected.contains(&i);
        let gap = i > 0 && row != self.grid.visible[i - 1] + 1;
        let tag = pair.left.map_or(Tag::Insert, |line| model.tags[0][line]);
        let unimportant =
            !model.hide_unimportant && pair.left.is_some_and(|line| model.unimportant[0][line]);
        let color = match tag {
            Tag::Equal if unimportant => rgb(0x4586c6).into(),
            Tag::Equal => t.border,
            Tag::Delete => rgb(0xe15d52).into(),
            Tag::Insert => rgb(0x27996a).into(),
            Tag::Replace => rgb(0xd79d30).into(),
        };
        div()
            .id(("row", i))
            .test_support()
            .w_full()
            .h(px(24.))
            .flex()
            .items_center()
            .border_l_2()
            .border_color(color)
            .when(tag != Tag::Equal || unimportant, |d| {
                d.bg(color.opacity(0.14))
            })
            .when(gap, |d| d.border_t_1().border_color(t.muted_foreground))
            .when(selected, |d| d.bg(rgb(0x3485eb).opacity(0.24)))
            .when(!selected, |d| d.hover(|d| d.bg(t.accent)))
            .children(
                [pair.left, pair.right]
                    .into_iter()
                    .enumerate()
                    .map(|(side, line)| {
                        let mut cell = div()
                            .flex()
                            .items_center()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .border_r_1()
                            .border_color(t.border);
                        if self.spec.kind == Kind::Diff {
                            cell = cell.child(
                                div()
                                    .w(px(24.))
                                    .flex()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .when_some(arrow, |d, b| {
                                        d.child(self.block_arrow(b, 1 - side, cx))
                                    }),
                            );
                        }
                        if let Some(line) = line {
                            let text = self.editors[side].read(cx).text();
                            if line < text.lines_len() {
                                cell = cell
                                    .when(self.line_numbers, |d| {
                                        d.child(
                                            div()
                                                .flex_shrink_0()
                                                .w(px(60.))
                                                .pr_3()
                                                .text_right()
                                                .text_size(px(12.))
                                                .text_color(t.muted_foreground)
                                                .child((line + 1).to_string()),
                                        )
                                    })
                                    .child(
                                        div()
                                            .truncate()
                                            .font_family(t.mono_font_family.clone())
                                            .child(text.slice_line(line).to_string()),
                                    );
                            }
                        }
                        cell
                    }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, e: &MouseDownEvent, w, cx| {
                    if p.stale {
                        return;
                    }
                    p.focus.focus(w, cx);
                    p.side = usize::from(e.position.x > w.viewport_size().width / 2.);
                    p.grid.select(
                        i,
                        e.modifiers.shift,
                        e.modifiers.control || e.modifiers.platform,
                    );
                    p.mark_filtered_row(cx);
                    if e.click_count == 2 {
                        p.open_row(i, w, cx)
                    }
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    fn editors_view(&self, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        div()
            .flex()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .when(self.vertical, |d| d.flex_col())
            .children(
                (0..if self.spec.kind == Kind::Edit { 1 } else { 2 }).map(|side| {
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .when(self.spec.kind == Kind::Diff && !self.vertical, |d| {
                            d.child(self.copy_gutter(side, cx))
                        })
                        .child(
                            div()
                                .id(("pane", side))
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .when(self.vertical, |d| d.border_b_1())
                                .when(!self.vertical, |d| d.border_r_1())
                                .border_color(t.border)
                                .child(
                                    Editor::new(&self.editors[side])
                                        .h_full()
                                        .w_full()
                                        .bordered(false)
                                        .text_size(px(cx
                                            .try_global::<settings::Settings>()
                                            .and_then(|s| s.editor_size)
                                            .unwrap_or(14)
                                            .clamp(10, 32)
                                            as f32))
                                        .readonly(!self.editable() || self.locked || self.busy)
                                        .aria_label(tr(if side == 0 {
                                            "左侧"
                                        } else {
                                            "右侧"
                                        })),
                                )
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    if this.stale || this.spec.kind == Kind::Edit {
                                        return;
                                    }
                                    this.side = side;
                                    if this.anchor_start.is_some_and(|(start, _)| start != side) {
                                        this.text_operation(16, w, cx);
                                    }
                                    let line =
                                        this.editors[side].read(cx).cursor_position().line as usize;
                                    let i = this.model.as_ref().and_then(|m| {
                                        m.changes.iter().position(|b| b.lines[side].contains(&line))
                                    });
                                    this.mark(i, cx)
                                })),
                        )
                }),
            )
            .when_some(
                self.model
                    .as_ref()
                    .filter(|_| self.spec.kind != Kind::Edit && !self.vertical),
                |d, m| {
                    let n = m.pairs.len().max(1) as f32;
                    let mut last = None;
                    d.child(div().relative().w(px(17.)).bg(chrome(cx)).children(
                        m.changes.iter().enumerate().filter_map(|(i, b)| {
                            let y = b.row as f32 / n;
                            let bucket = (y * 500.) as usize;
                            if last == Some(bucket) {
                                return None;
                            }
                            last = Some(bucket);
                            let color = if self.current == Some(i) {
                                0x2683ef
                            } else if b.lines[0].is_empty() {
                                0x26945d
                            } else if b.lines[1].is_empty() {
                                0xde5a50
                            } else {
                                0xd69a32
                            };
                            Some(
                                div()
                                    .id(("map", i))
                                    .absolute()
                                    .top(relative(y))
                                    .left(px(3.))
                                    .w(px(11.))
                                    .min_h(px(3.))
                                    .h(relative(b.lines[0].len().max(b.lines[1].len()) as f32 / n))
                                    .bg(rgb(color))
                                    .when(!self.stale, |d| d.cursor_pointer())
                                    .on_click(cx.listener(move |this, _, _, cx| this.seek(i, cx))),
                            )
                        }),
                    ))
                },
            )
    }
    fn list_view(&self, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let dir = self.spec.kind == Kind::Dir;
        let mut body = div().flex().flex_col().flex_1().min_h_0();
        if dir {
            body = body.child(
                div()
                    .flex()
                    .bg(chrome(cx))
                    .children((0usize..2).map(|side| {
                        div()
                            .id(("heading", side))
                            .flex()
                            .gap_2()
                            .items_center()
                            .flex_1()
                            .h(px(26.))
                            .px_3()
                            .border_r_1()
                            .border_color(t.border)
                            .cursor_pointer()
                            .child(div().flex_1().child(if self.grid.reverse {
                                "名称 ↓"
                            } else {
                                "名称 ↑"
                            }))
                            .child(div().w(px(88.)).text_right().child("大小"))
                            .child(div().w(px(165.)).text_right().child("修改时间 · UTC"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.grid.reverse = !this.grid.reverse;
                                this.apply_filter(cx)
                            }))
                    })),
            )
        } else if self.spec.kind == Kind::Merge {
            body = body.child(
                div().flex().bg(chrome(cx)).children(
                    [
                        "左侧".into(),
                        format!("基准 · {}", self.spec.base),
                        "右侧".into(),
                    ]
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| *i != 1 || !self.spec.base.is_empty())
                    .map(|(_, s)| div().flex_1().truncate().px_3().child(s)),
                ),
            )
        }
        if self.grid.visible.is_empty() {
            return body.child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .items_center()
                    .child(tr("没有匹配的项目")),
            );
        }
        body.child(
            uniform_list(
                "rows",
                self.grid.visible.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                    range.map(|i| this.row(i, cx)).collect()
                }),
            )
            .track_scroll(&self.grid.scroll)
            .size_full(),
        )
    }
    fn row(&self, i: usize, cx: &Context<Self>) -> AnyElement {
        let t = cx.theme();
        if self.text() {
            return self.text_row(i, cx);
        }
        let r = &self.grid.data.rows[self.grid.visible[i]];
        let selected = self.grid.selected.contains(&i);
        let dir = self.spec.kind == Kind::Dir;
        let color = match r.tag {
            Tag::Equal => 0x999999,
            Tag::Delete => 0xe15d52,
            Tag::Insert => 0x27996a,
            Tag::Replace => 0xd79d30,
        };
        let two_way_merge = self.spec.kind == Kind::Merge && self.spec.base.is_empty();
        let columns = if two_way_merge { 2 } else { r.cells.len() };
        let cells = r
            .cells
            .iter()
            .enumerate()
            .filter(|(side, _)| !two_way_merge || *side != 1);
        let row = div()
            .id(("row", i))
            .test_support()
            .w_full()
            .flex()
            .h(px(24.))
            .items_center()
            .border_l_2()
            .border_color(rgb(color))
            .when(r.tag != Tag::Equal, |d| d.bg(rgb(color).opacity(0.14)))
            .when(selected, |d| d.bg(rgb(0x2479db)).text_color(rgb(0xffffff)))
            .when(!selected, |d| d.hover(|d| d.bg(t.accent)))
            .children(cells.map(|(side, s)| {
                let mut d = div()
                    .flex()
                    .h_full()
                    .items_center()
                    .gap_2()
                    .w(relative(1.0 / columns as f32))
                    .min_w_0()
                    .overflow_hidden()
                    .px_3()
                    .border_r_1()
                    .border_color(t.border);
                if let Some(table) = &self.grid.data.table {
                    let readonly = table.read_only();
                    let row = self.grid.visible[i];
                    let columns = self.grid.data.table_columns.as_ref();
                    let cells = table.cells(side, row).unwrap_or_default();
                    let changed = row
                        .checked_sub(1)
                        .and_then(|i| table.aligned.get(i))
                        .map(|v| v.changed_cols.as_slice())
                        .unwrap_or_default();
                    return d
                        .gap_0()
                        .px_0()
                        .when(row == 0 && !selected, |d| d.bg(chrome(cx)))
                        .children(
                            table
                                .display_columns()
                                .iter()
                                .enumerate()
                                .filter(|(slot, _)| columns.is_none_or(|cols| cols.contains(slot)))
                                .map(|(slot, pair)| {
                                    let Some(col) = pair[side] else {
                                        return div()
                                            .h_full()
                                            .flex_1()
                                            .min_w_0()
                                            .border_r_1()
                                            .border_color(t.border)
                                            .into_any_element();
                                    };
                                    let value = cells.get(col).cloned().unwrap_or_default();
                                    div()
                                        .id(("cell", side * 1_000_000 + col))
                                        .test_support()
                                        .h_full()
                                        .flex_1()
                                        .min_w_0()
                                        .px_2()
                                        .border_r_1()
                                        .border_color(t.border)
                                        .when(row == 0, |d| d.font_weight(FontWeight::SEMIBOLD))
                                        .when(!selected && changed.contains(&slot), |d| {
                                            d.bg(rgb(0xd79522).opacity(0.18))
                                        })
                                        .when(self.selected_cell == Some((row, side, col)), |d| {
                                            d.border_color(rgb(0x3c8bea)).border_1()
                                        })
                                        .child(
                                            div()
                                                .truncate()
                                                .child(value.replace(['\r', '\n'], " ↵ ")),
                                        )
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |p, e: &MouseDownEvent, w, cx| {
                                                if p.grid
                                                    .data
                                                    .table
                                                    .as_ref()
                                                    .and_then(|t| t.cells(side, row))
                                                    .is_none()
                                                {
                                                    return;
                                                }
                                                p.selected_cell = Some((row, side, col));
                                                if e.click_count == 1 || readonly {
                                                    p.focus.focus(w, cx);
                                                    let m = e.modifiers;
                                                    p.grid.select(
                                                        i,
                                                        m.shift,
                                                        m.control || m.platform,
                                                    );
                                                    p.side = side;
                                                    p.cell = None;
                                                    if p.anchor_start
                                                        .is_some_and(|(start, _)| start != side)
                                                    {
                                                        p.align_table(w, cx);
                                                    }
                                                    cx.stop_propagation();
                                                    w.prevent_default();
                                                    cx.notify();
                                                    return;
                                                }
                                                p.grid.select(i, false, false);
                                                p.side = side;
                                                p.cell = Some((row, side, col));
                                                p.operations = true;
                                                p.option.update(cx, |s, cx| {
                                                    s.set_value(value.clone(), w, cx);
                                                    s.focus(w, cx)
                                                });
                                                cx.stop_propagation();
                                                w.prevent_default();
                                                cx.notify();
                                            }),
                                        )
                                        .into_any_element()
                                }),
                        );
                }
                if let Some(hex) = self
                    .grid
                    .data
                    .hex
                    .as_ref()
                    .filter(|_| self.spec.hex_mode == hex_mode::HexValueMode::Raw)
                {
                    let row = self.grid.visible[i];
                    let start = hex.range(side, row).start;
                    let bytes = hex.line(side, row);
                    let other = hex.line(1 - side, row);
                    if bytes.is_empty() {
                        return d;
                    }
                    return d
                        .gap_0()
                        .px_1()
                        .font_family("monospace")
                        .text_size(px(12.))
                        .child(
                            div()
                                .w(px(72.))
                                .flex_shrink_0()
                                .child(hex_mode::format_offset(start, !self.spec.hex_decimal)),
                        )
                        .children((0..16).map(|col| {
                            let cell = div()
                                .id(("hex-byte", (row * 16 + col) * 2 + side))
                                .test_support()
                                .w(px(20.))
                                .h_full()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(col == 8, |d| d.ml_1());
                            let Some(&value) = bytes.get(col) else {
                                return cell;
                            };
                            let offset = start + col;
                            let cursor = self
                                .grid
                                .byte_cursor
                                .filter(|c| c.side == side && c.offset == offset);
                            let label = cursor.and_then(|c| c.high).map_or_else(
                                || format!("{value:02X}"),
                                |high| format!("{high:X}_"),
                            );
                            cell.cursor_pointer()
                                .when(other.get(col) != Some(&value), |d| {
                                    d.bg(rgb(0xe59436).opacity(0.32))
                                })
                                .when(cursor.is_some(), |d| {
                                    d.bg(rgb(0xffda68)).text_color(rgb(0x181818))
                                })
                                .hover(|d| d.bg(rgb(0x6686da).opacity(0.45)))
                                .child(label)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |p, e: &MouseDownEvent, w, cx| {
                                        if e.modifiers.shift
                                            || e.modifiers.platform
                                            || e.modifiers.control
                                            || p.loading
                                            || p.busy
                                        {
                                            return;
                                        }
                                        p.focus.focus(w, cx);
                                        p.select_byte(i, side, offset, cx);
                                        cx.stop_propagation();
                                        w.prevent_default();
                                    }),
                                )
                        }))
                        .child(
                            div().ml_2().truncate().child(
                                bytes
                                    .iter()
                                    .copied()
                                    .map(hex_mode::ascii_byte)
                                    .collect::<String>(),
                            ),
                        );
                }
                if (dir || r.group.is_some()) && !s.is_empty() {
                    let path = s.trim_end_matches('/');
                    d = d.pl(px(12. + path.matches('/').count() as f32 * 15.));
                    if let Some(g) = &r.group {
                        d = d
                            .child(
                                div()
                                    .id(("toggle-directory", side * self.grid.visible.len() + i))
                                    .cursor_pointer()
                                    .child(
                                        icon(if self.grid.collapsed.contains(g) {
                                            "chevron-right"
                                        } else {
                                            "chevron-down"
                                        })
                                        .size(px(12.)),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, _, w, cx| {
                                            cx.stop_propagation();
                                            p.open_row(i, w, cx);
                                        }),
                                    ),
                            )
                            .child(icon("folder").text_color(rgb(0xd6993c)))
                    } else {
                        d = d.child(icon("file").size(px(14.)))
                    }
                    d = d.child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(path.rsplit('/').next().unwrap_or("").to_owned()),
                    );
                    if let Some(f) = &r.file {
                        if let Some(meta) = [&f.left, &f.right][side] {
                            d = d
                                .child(
                                    div()
                                        .w(px(88.))
                                        .text_right()
                                        .child(crate::report::fmt_size_raw(meta.size)),
                                )
                                .child(
                                    div()
                                        .w(px(165.))
                                        .text_right()
                                        .child(crate::report::fmt_mtime_pub(meta.mtime)),
                                )
                        }
                    }
                } else {
                    d = d.child(div().truncate().font_family("monospace").child(s.clone()))
                }
                d
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                    this.focus.focus(w, cx);
                    this.cell = None;
                    this.selected_cell = None;
                    if matches!(this.spec.kind, Kind::Csv | Kind::Hex | Kind::Merge) {
                        let merge = this.spec.kind == Kind::Merge;
                        let three_way = merge && !this.spec.base.is_empty();
                        let columns = if three_way { 3 } else { 2 };
                        this.side = ((e.position.x / (w.viewport_size().width / columns as f32))
                            as usize)
                            .min(columns - 1);
                        if merge && !three_way {
                            this.side *= 2;
                        }
                    }
                    let m = e.modifiers;
                    this.grid.select(i, m.shift, m.control || m.platform);
                    if this.spec.kind == Kind::Merge
                        && this.anchor_start.is_some_and(|(side, _)| side != this.side)
                    {
                        this.align_merge(w, cx);
                        cx.notify();
                        return;
                    }
                    if e.click_count == 2 {
                        this.open_row(i, w, cx)
                    }
                    cx.notify()
                }),
            );
        if !dir {
            return row.into_any_element();
        }
        let page = cx.entity().downgrade();
        row.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _, _, cx| {
                if !this.grid.selected.contains(&i) {
                    this.grid.select(i, false, false)
                }
                cx.notify();
            }),
        )
        .context_menu(move |mut menu, _, _| {
            let target = page.clone();
            menu = menu.item(PopupMenuItem::new("打开").on_click(move |_, w, cx| {
                let _ = target.update(cx, |p, cx| {
                    if i < p.grid.visible.len() {
                        p.open_row(i, w, cx)
                    }
                });
            }));
            for (side, label) in ["复制到左侧…", "复制到右侧…"].into_iter().enumerate()
            {
                let target = page.clone();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                    let _ = target.update(cx, |p, cx| p.transfer(side, w, cx));
                }));
            }
            menu = menu.separator();
            for (i, label) in ["排除所选文件", "删除左侧所选文件…", "删除右侧所选文件…"]
                .into_iter()
                .enumerate()
            {
                let target = page.clone();
                menu = menu.item(PopupMenuItem::new(tr(label)).on_click(move |_, w, cx| {
                    let _ = target.update(cx, |p, cx| p.directory_mutation(i, w, cx));
                }));
            }
            menu
        })
        .into_any_element()
    }
}
impl Render for Page {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.last_viewport != w.viewport_size() {
            self.last_viewport = w.viewport_size();
            self.refresh_alignment_next_frame(w, cx)
        }
        let t = cx.theme();
        let summary = if self.loading {
            tr("正在比较…").into()
        } else if self.spec.kind == Kind::Edit {
            tr("文本编辑").into()
        } else if let Some(m) = &self.model {
            let n = m.changes.len();
            use crate::i18n::{fmt, Key};
            let count = self.current.map_or_else(
                || fmt(Key::DiffBlocks, &[&n.to_string()]),
                |i| fmt(Key::DiffCount, &[&(i + 1).to_string(), &n.to_string()]),
            );
            format!(
                "{count}    {} {}    {} {}    {}",
                tr("仅左侧"),
                m.counts[0],
                tr("仅右侧"),
                m.counts[1],
                fmt(Key::StatReplace, &[&m.counts[2].to_string()])
            )
        } else {
            self.grid.data.summary.clone()
        };
        let body = if self.loading
            || (self.model.is_none()
                && (self.text()
                    || self.spec.kind != Kind::FindFiles
                        && self.spec.paths().contains(&"")
                        && !self.spec.single_member_hex()
                    || self.grid.data.summary.is_empty()))
        {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.muted_foreground)
                .child(if self.loading {
                    tr("正在比较…").into()
                } else if self.status.is_empty() {
                    tr("点击上方路径选择左右两侧").into()
                } else {
                    self.status.clone()
                })
        } else if self.spec.kind == Kind::Image {
            div().flex().flex_1().min_h_0().children(
                self.grid
                    .data
                    .images
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| (*i == 2) == self.grid.overlay)
                    .map(|(i, image)| {
                        let zoom = self.spec.image.zoom;
                        div()
                            .id(("picture-pane", i))
                            .flex_1()
                            .min_w_0()
                            .when(zoom != 0, |d| d.overflow_scroll())
                            .when(
                                self.grid.overlay_selected && (i == 2 || i == self.side),
                                |d| d.border_1().border_color(rgb(0x368bee)),
                            )
                            .on_click(cx.listener(move |p, _, w, cx| {
                                if i != 2 {
                                    p.side = i;
                                }
                                p.grid.overlay_selected = true;
                                p.focus.focus(w, cx);
                                cx.notify();
                            }))
                            .child(
                                img(image.clone())
                                    .when(zoom == 0, |d| {
                                        d.object_fit(ObjectFit::Contain).size_full()
                                    })
                                    .when(zoom != 0, |d| {
                                        d.w(relative(zoom as f32 / 100.))
                                            .h(relative(zoom as f32 / 100.))
                                    }),
                            )
                    }),
            )
        } else if self.text() && self.filter == 0 {
            self.with_registry_tree(self.editors_view(cx), cx)
        } else {
            self.list_view(cx)
        };
        div()
            .id("page")
            .size_full()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::keys))
            .on_action(cx.listener(|p, _: &ExportReport, w, cx| p.report(w, cx)))
            .key_context(self.edit_context())
            .on_action(cx.listener(|p, a: &edit_menu::EditAction, w, cx| p.run_edit(a.0, w, cx)))
            .on_action(
                cx.listener(|p, _: &gpui_kit::component::input::Undo, w, cx| {
                    p.run_basic(edit_menu::Command::Undo, w, cx)
                }),
            )
            .on_action(
                cx.listener(|p, _: &gpui_kit::component::input::Redo, w, cx| {
                    p.run_basic(edit_menu::Command::Redo, w, cx)
                }),
            )
            .on_action(
                cx.listener(|p, _: &gpui_kit::component::input::Cut, w, cx| {
                    p.run_basic(edit_menu::Command::Cut, w, cx)
                }),
            )
            .on_action(
                cx.listener(|p, _: &gpui_kit::component::input::Copy, w, cx| {
                    p.run_basic(edit_menu::Command::Copy, w, cx)
                }),
            )
            .on_action(
                cx.listener(|p, _: &gpui_kit::component::input::Paste, w, cx| {
                    p.run_basic(edit_menu::Command::Paste, w, cx)
                }),
            )
            .on_action(
                cx.listener(|p, _: &gpui_kit::component::input::Delete, w, cx| {
                    p.run_basic(edit_menu::Command::Delete, w, cx)
                }),
            )
            .on_action(
                cx.listener(|p, _: &gpui_kit::component::input::SelectAll, w, cx| {
                    p.run_basic(edit_menu::Command::SelectAll, w, cx)
                }),
            )
            .when(self.spec.kind == Kind::Merge, |d| {
                d.on_action(cx.listener(|p, _: &SaveFile, w, cx| p.save_merge(w, cx)))
            })
            .on_action(cx.listener(|this, _: &RefreshView, w, cx| this.refresh(w, cx)))
            .when(self.can_navigate(), |d| {
                d.on_action(cx.listener(|this, _: &PreviousDiff, _, cx| this.navigate(false, cx)))
                    .on_action(cx.listener(|this, _: &NextDiff, _, cx| this.navigate(true, cx)))
            })
            .when(
                self.editable()
                    || matches!(self.spec.kind, Kind::Csv | Kind::Hex)
                        && !self
                            .grid
                            .data
                            .table
                            .as_ref()
                            .is_some_and(|table| table.read_only()),
                |d| {
                    d.on_action(
                        cx.listener(|this, _: &SaveFile, _, cx| this.save(this.side, false, cx)),
                    )
                    .on_action(
                        cx.listener(|this, _: &SaveAs, _, cx| this.save(this.side, true, cx)),
                    )
                },
            )
            .when(self.spec.folder_review.is_some(), |d| {
                d.on_action(cx.listener(|p, _: &PreviousDifferenceFile, w, cx| {
                    p.review_file(false, None, w, cx)
                }))
                .on_action(
                    cx.listener(|p, _: &NextDifferenceFile, w, cx| {
                        p.review_file(true, None, w, cx)
                    }),
                )
                .on_action(cx.listener(|p, _: &CopyFileLeftAndNext, w, cx| {
                    p.review_file(true, Some(0), w, cx)
                }))
                .on_action(cx.listener(|p, _: &CopyFileRightAndNext, w, cx| {
                    p.review_file(true, Some(1), w, cx)
                }))
            })
            .when(self.can_copy(), |d| {
                d.on_action(cx.listener(|this, _: &CopyLeft, w, cx| this.transfer(0, w, cx)))
                    .on_action(cx.listener(|this, _: &CopyRight, w, cx| this.transfer(1, w, cx)))
            })
            .when(self.spec.kind != Kind::Image, |d| {
                d.on_action(cx.listener(|this, _: &FindInPage, w, cx| this.show_search(w, cx)))
            })
            .when(
                matches!(self.spec.kind, Kind::Diff | Kind::Dir | Kind::Sync)
                    && !self.loading
                    && !self.busy,
                |d| d.on_action(cx.listener(|p, _: &SessionRules, w, cx| p.toggle_rules(w, cx))),
            )
            .when(
                !self.dirty()
                    && matches!(
                        self.spec.kind,
                        Kind::Diff
                            | Kind::Dir
                            | Kind::Sync
                            | Kind::Image
                            | Kind::Media
                            | Kind::Hex
                            | Kind::Csv
                    ),
                |d| d.on_action(cx.listener(|p, _: &SwapSides, w, cx| p.swap_sides(w, cx))),
            )
            .when(self.text(), |d| {
                d.on_action(cx.listener(|p, _: &FindNext, w, cx| p.repeat_search(false, w, cx)))
                    .on_action(
                        cx.listener(|p, _: &FindPrevious, w, cx| p.repeat_search(true, w, cx)),
                    )
                    .on_action(cx.listener(|p, _: &GoToLine, w, cx| {
                        if !p.find {
                            p.toggle_search(w, cx);
                        }
                        p.line.update(cx, |s, cx| s.focus(w, cx))
                    }))
                    .on_action(cx.listener(|p, _: &ToggleWrap, w, cx| p.toggle_wrap(w, cx)))
                    .on_action(
                        cx.listener(|p, _: &ToggleNumbers, w, cx| p.text_operation(7, w, cx)),
                    )
                    .on_action(cx.listener(|p, _: &ToggleSpaces, w, cx| p.text_operation(8, w, cx)))
                    .on_action(cx.listener(|p, _: &ToggleSyntax, w, cx| p.text_operation(9, w, cx)))
            })
            .child(self.toolbar(cx))
            .when(self.spec.kind == Kind::Merge, |d| {
                let base = if self.spec.base.is_empty() {
                    tr("添加共同祖先…").to_owned()
                } else {
                    format!("{} · {}", tr("共同祖先"), self.spec.base)
                };
                d.child(
                    div()
                        .flex()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .child(
                            Button::new("text-merge-base")
                                .small()
                                .label(base)
                                .disabled(self.busy || self.loading || self.picking)
                                .on_click(cx.listener(|p, _, w, cx| p.pick_side(2, w, cx))),
                        )
                        .when(!self.spec.base.is_empty(), |d| {
                            d.child(
                                Button::new("text-merge-remove-base")
                                    .small()
                                    .ghost()
                                    .label(tr("移除共同祖先"))
                                    .disabled(self.dirty() || self.loading || self.picking)
                                    .on_click(cx.listener(|p, _, w, cx| {
                                        p.spec.base.clear();
                                        p.reload(w, cx);
                                    })),
                            )
                        }),
                )
            })
            .when(self.spec.kind == Kind::FolderMerge, |d| {
                let base = if self.spec.base.is_empty() {
                    tr("添加共同祖先…").to_owned()
                } else {
                    format!("{} · {}", tr("共同祖先"), self.spec.base)
                };
                let output = if self.spec.out.is_empty() {
                    tr("选择输出目录…").to_owned()
                } else {
                    format!("{} · {}", tr("输出目录"), self.spec.out)
                };
                d.child(
                    div()
                        .flex()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .child(
                            Button::new("folder-merge-base")
                                .small()
                                .label(base)
                                .disabled(self.busy || self.picking)
                                .on_click(cx.listener(|p, _, w, cx| {
                                    p.pick_folder_merge_path(false, w, cx)
                                })),
                        )
                        .when(!self.spec.base.is_empty(), |d| {
                            d.child(
                                Button::new("folder-merge-remove-base")
                                    .small()
                                    .ghost()
                                    .label(tr("移除共同祖先"))
                                    .disabled(self.busy || self.picking)
                                    .on_click(cx.listener(|p, _, w, cx| {
                                        p.spec.base.clear();
                                        p.reload(w, cx);
                                    })),
                            )
                        })
                        .child(
                            Button::new("folder-merge-output")
                                .small()
                                .label(output)
                                .disabled(self.busy || self.picking)
                                .on_click(
                                    cx.listener(|p, _, w, cx| {
                                        p.pick_folder_merge_path(true, w, cx)
                                    }),
                                ),
                        ),
                )
            })
            .when(self.rules_open, |d| d.child(self.rules_bar(cx)))
            .when(
                self.operations
                    || matches!(self.spec.kind, Kind::Sync | Kind::FindFiles)
                    || self
                        .grid
                        .data
                        .table
                        .as_ref()
                        .is_some_and(|table| table.read_only()),
                |d| d.child(self.advanced_bar(cx)),
            )
            .when_some(
                self.grid
                    .data
                    .table
                    .as_ref()
                    .filter(|table| !table.sheets.is_empty()),
                |d, table| {
                    d.child(
                        div()
                            .id("sheet-tabs")
                            .flex()
                            .flex_shrink_0()
                            .overflow_x_scroll()
                            .gap_1()
                            .px_3()
                            .py_1()
                            .children(table.sheets.iter().enumerate().map(|(i, sheet)| {
                                let indices = sheet.indices;
                                let active = (0..2).all(|side| {
                                    indices[side]
                                        == (!self.spec.missing_part[side])
                                            .then_some(self.spec.table_parts[side])
                                });
                                div()
                                    .id(("sheet-tab", i))
                                    .test_support()
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .rounded_md()
                                    .px_2()
                                    .py_1()
                                    .when(active, |d| d.bg(t.accent))
                                    .hover(|d| d.bg(t.accent))
                                    .when(sheet.changed, |d| {
                                        d.text_color(rgb(if t.is_dark() {
                                            0xff9788
                                        } else {
                                            0xb33726
                                        }))
                                    })
                                    .child(sheet.label.clone())
                                    .on_click(cx.listener(move |p, _, _, cx| {
                                        p.grid_edit(
                                            super::operations::EditGrid::CsvSheet(indices),
                                            cx,
                                        )
                                    }))
                            })),
                    )
                },
            )
            .when(self.find, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .h(px(38.))
                        .child(icon("search"))
                        .child(div().w(px(240.)).child(Input::new(&self.search).small()))
                        .when(self.editable(), |d| {
                            d.child(
                                div()
                                    .id("replacement")
                                    .test_support()
                                    .w(px(160.))
                                    .child(Input::new(&self.replacement).small()),
                            )
                            .child(
                                div()
                                    .id("replace")
                                    .test_support()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(t.accent))
                                    .child("替换")
                                    .on_click(
                                        cx.listener(|this, _, w, cx| this.replace_match(w, cx)),
                                    ),
                            )
                        })
                        .when(self.text(), |d| {
                            d.child(div().w(px(86.)).child(Input::new(&self.line).small()))
                        })
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_color(t.muted_foreground)
                                .child("Enter 下一项    Shift Enter 上一项    Esc 关闭"),
                        )
                        .child(
                            div()
                                .id("close-search")
                                .cursor_pointer()
                                .child(icon("x"))
                                .on_click(cx.listener(|this, _, w, cx| this.toggle_search(w, cx))),
                        ),
                )
            })
            .child(self.paths(cx))
            .child(body)
            .when(
                self.spec.kind == Kind::Merge
                    && self.merge_preview
                    && self.grid.data.merge.is_some(),
                |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .h(relative(0.26))
                            .min_h(px(130.))
                            .border_t_1()
                            .border_color(t.border)
                            .child(
                                div()
                                    .px_3()
                                    .py_1()
                                    .flex()
                                    .gap_3()
                                    .bg(chrome(cx))
                                    .child(tr("合并结果"))
                                    .when(self.manual_output(cx), |d| {
                                        d.child(
                                            div()
                                                .text_color(t.muted_foreground)
                                                .child(tr("结果已手动编辑")),
                                        )
                                    }),
                            )
                            .child(div().flex_1().min_h_0().child(
                                Editor::new(&self.output).h_full().w_full().bordered(false),
                            )),
                    )
                },
            )
            .when(
                self.spec.kind == Kind::Media && self.grid.data.audio.iter().any(|p| !p.is_empty()),
                |d| d.child(self.waveform(t.border)),
            )
            .child(
                div()
                    .h(px(28.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .px_3()
                    .gap_4()
                    .text_size(px(12.))
                    .border_t_1()
                    .border_color(t.border)
                    .bg(chrome(cx))
                    .child(summary)
                    .child(div().flex_1().truncate().child(self.status.clone()))
                    .when(!self.sync_failures.is_empty(), |d| {
                        use gpui_kit::component::button::{Button, ButtonVariants};
                        d.child(
                            Button::new("sync-failures")
                                .ghost()
                                .xsmall()
                                .label(tr("查看失败详情"))
                                .on_click(cx.listener(|p, _, w, cx| p.show_sync_failures(w, cx))),
                        )
                    })
                    .when(self.dirty(), |d| d.child(format!("● {}", tr("未保存"))))
                    .when(!self.grid.selected.is_empty(), |d| {
                        d.child(format!("{} {}", tr("选中"), self.grid.selected.len()))
                    })
                    .child(self.spec.kind.info().0),
            )
    }
}
