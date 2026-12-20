use super::*;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};

fn tool(
    id: &'static str,
    name: &str,
    label: &'static str,
    active: bool,
    enabled: bool,
    cx: &App,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    let t = cx.theme();
    div()
        .id(id)
        .test_support()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .min_w(px(56.))
        .px_2()
        .h(px(47.))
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
        .child(tr(label))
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
    fn toolbar(&self, cx: &Context<Self>) -> Stateful<Div> {
        let kind = self.spec.kind;
        let dir = kind == Kind::Dir;
        let has = self.model.as_ref().is_some_and(|m| !m.changes.is_empty()) && !self.stale;
        let can_copy = if matches!(kind, Kind::Csv | Kind::Hex) {
            self.grid.cursor.is_some()
        } else if dir {
            !self.grid.selected.is_empty() && !self.spec.paths().contains(&"")
        } else {
            has && self.current.is_some() && self.filter != 2
        };
        let can_nav = if self.text() {
            has && self.filter != 2
        } else {
            !self.grid.visible.is_empty()
        };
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
            .h(px(56.))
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
                        ("left-only", "panel-left", "仅左侧"),
                        ("right-only", "panel-right", "仅右侧"),
                    ]
                    .into_iter()
                    .take(if dir { 5 } else { 3 })
                    .enumerate()
                    .map(|(i, (id, name, label))| {
                        tool(id, name, label, self.filter == i, !self.stale, cx).on_click(
                            cx.listener(move |this, _, w, cx| {
                                if this.stale {
                                    return;
                                }
                                if this.text() {
                                    this.find = false
                                }
                                this.filter = i;
                                this.mark(None, cx);
                                this.apply_filter(cx);
                                this.focus.focus(w, cx)
                            }),
                        )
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
                        .map(|(id, name, label, res)| {
                            tool(id, name, label, false, true, cx).on_click(cx.listener(
                                move |this, _, w, cx| {
                                    if this.grid.resolve(
                                        res,
                                        this.one_merge_line
                                            && matches!(
                                                res,
                                                Resolution::Left
                                                    | Resolution::Right
                                                    | Resolution::Base
                                            ),
                                    ) {
                                        this.update_merge_preview(w, cx);
                                        this.modified[0] = this.grid.merge_dirty();
                                        this.status = format!("已{label}")
                                    } else {
                                        this.status = "请先选择冲突行".into()
                                    }
                                    cx.notify()
                                },
                            ))
                        }),
                    )
                    .child(
                        tool("merge-save", "save", "保存结果", false, true, cx)
                            .on_click(cx.listener(|this, _, _, cx| this.save_merge(cx))),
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
                        !self.busy && self.grid.data.plan.is_some(),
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
                    Kind::Edit | Kind::Patch | Kind::Merge | Kind::FolderMerge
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
                        .on_click(cx.listener(|this, _, w, cx| {
                            if this.dirty() {
                                return;
                            }
                            std::mem::swap(&mut this.spec.left, &mut this.spec.right);
                            this.reload(w, cx)
                        })),
                    )
                },
            )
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
                                "选择左侧…"
                            } else {
                                "选择右侧…"
                            }
                        } else {
                            path
                        };
                        let member = &self.spec.member[side];
                        let member_title =
                            (!member.is_empty()).then(|| format!("{title} / {member}"));
                        let title = member_title.as_deref().unwrap_or(title);
                        let available = (f32::from(self.last_width)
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
                                "{}     {}     {} 行",
                                src.encoding.name(),
                                if src.text.contains("\r\n") {
                                    "CRLF"
                                } else {
                                    "LF"
                                },
                                if k == Kind::Edit {
                                    self.editors[side].read(cx).text().lines_len()
                                } else {
                                    self.model.as_ref().map_or(0, |m| m.tags[side].len())
                                }
                            )
                        } else if side == 0 {
                            "左侧".into()
                        } else {
                            "右侧".into()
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
                                        if !matches!(
                                            k,
                                            Kind::Merge | Kind::FolderMerge | Kind::Patch
                                        ) {
                                            this.pick_side(side, w, cx)
                                        }
                                    })),
                            )
                            .when(
                                self.editable()
                                    || matches!(k, Kind::Csv | Kind::Hex)
                                        && self.spec.member.iter().all(String::is_empty),
                                |d| {
                                    d.child(
                                        div()
                                            .id(("save", side))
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
                                .text_size(px(14.))
                                .readonly(!self.editable() || self.locked)
                                .aria_label(if side == 0 { "左侧" } else { "右侧" }),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.stale || this.spec.kind == Kind::Edit {
                                return;
                            }
                            this.side = side;
                            let line = this.editors[side].read(cx).cursor_position().line as usize;
                            let i = this.model.as_ref().and_then(|m| {
                                m.changes.iter().position(|b| b.lines[side].contains(&line))
                            });
                            this.mark(i, cx)
                        }))
                }),
            )
            .when(
                self.spec.kind != Kind::Edit && !self.stale && !self.vertical,
                |d| {
                    let m = self.model.as_ref().unwrap();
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
                                    .cursor_pointer()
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
                    .map(|s| div().flex_1().truncate().px_3().child(s)),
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
                    .child("没有匹配的项目"),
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
        let r = &self.grid.data.rows[self.grid.visible[i]];
        let selected = self.grid.selected.contains(&i);
        let dir = self.spec.kind == Kind::Dir;
        let color = match r.tag {
            Tag::Equal => 0x999999,
            Tag::Delete => 0xe15d52,
            Tag::Insert => 0x27996a,
            Tag::Replace => 0xd79d30,
        };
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
            .children(r.cells.iter().enumerate().map(|(side, s)| {
                let mut d = div()
                    .flex()
                    .h_full()
                    .items_center()
                    .gap_2()
                    .w(relative(1.0 / r.cells.len() as f32))
                    .min_w_0()
                    .overflow_hidden()
                    .px_3()
                    .border_r_1()
                    .border_color(t.border);
                if let Some(table) = &self.grid.data.table {
                    let row = self.grid.visible[i];
                    let columns = self.grid.data.table_columns.as_ref();
                    let headings = &table.tables[side].headers;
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
                            (0..headings.len().max(cells.len()))
                                .filter(|j| columns.is_none_or(|cols| cols.contains(j)))
                                .map(|col| {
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
                                        .when(!selected && changed.contains(&col), |d| {
                                            d.bg(rgb(0xd79522).opacity(0.18))
                                        })
                                        .when(self.cell == Some((row, side, col)), |d| {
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
                                                if e.click_count != 2
                                                    || p.grid
                                                        .data
                                                        .table
                                                        .as_ref()
                                                        .and_then(|t| t.cells(side, row))
                                                        .is_none()
                                                {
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
                                }),
                        );
                }
                if dir && !s.is_empty() {
                    let path = s.trim_end_matches('/');
                    d = d.pl(px(12. + path.matches('/').count() as f32 * 15.));
                    if let Some(g) = &r.group {
                        d = d
                            .child(
                                icon(if self.grid.collapsed.contains(g) {
                                    "chevron-right"
                                } else {
                                    "chevron-down"
                                })
                                .size(px(12.)),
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
                    if matches!(this.spec.kind, Kind::Csv | Kind::Hex) {
                        this.side = usize::from(e.position.x > w.viewport_size().width / 2.);
                    }
                    let m = e.modifiers;
                    this.grid.select(i, m.shift, m.control || m.platform);
                    let index = this.grid.visible[i];
                    if this.text() {
                        this.current = this
                            .model
                            .as_ref()
                            .and_then(|v| v.changes.iter().rposition(|b| b.row <= index))
                    }
                    if e.click_count == 2 || this.grid.data.rows[index].group.is_some() {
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
        if self.last_width != w.viewport_size().width {
            self.last_width = w.viewport_size().width;
            self.refresh_alignment_next_frame(w, cx)
        }
        let t = cx.theme();
        let summary = if self.loading {
            "正在比较…".into()
        } else if self.stale {
            "正在更新差异…".into()
        } else if self.spec.kind == Kind::Edit {
            "文本编辑".into()
        } else if let Some(m) = &self.model {
            let n = m.changes.len();
            let index = self
                .current
                .map_or(String::new(), |i| format!("第 {} / ", i + 1));
            format!(
                "{index}{n} 处差异    仅左 {}    仅右 {}    修改 {}",
                m.counts[0], m.counts[1], m.counts[2]
            )
        } else {
            self.grid.data.summary.clone()
        };
        let body = if self.loading
            || (self.model.is_none()
                && (self.text()
                    || self.spec.kind != Kind::FindFiles && self.spec.paths().contains(&"")
                    || self.grid.data.summary.is_empty()))
        {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.muted_foreground)
                .child(if self.loading {
                    "正在比较…".into()
                } else if self.status.is_empty() {
                    "点击上方路径选择左右两侧".into()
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
                        if zoom == 0 {
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    img(image.clone())
                                        .object_fit(ObjectFit::Contain)
                                        .size_full(),
                                )
                                .into_any_element()
                        } else {
                            div()
                                .id(("zoom", i))
                                .flex_1()
                                .min_w_0()
                                .overflow_scroll()
                                .child(
                                    img(image.clone())
                                        .w(relative(zoom as f32 / 100.))
                                        .h(relative(zoom as f32 / 100.))
                                        .object_fit(ObjectFit::Contain),
                                )
                                .into_any_element()
                        }
                    }),
            )
        } else if self.text() && self.filter == 0 {
            self.editors_view(cx)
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
            .on_action(cx.listener(|p, _: &ExportReport, _, cx| p.report(cx)))
            .when(self.spec.kind == Kind::Merge, |d| {
                use gpui_kit::component::input::{Redo, Undo};
                d.on_action(cx.listener(|p, _: &Undo, w, cx| p.restore_merge(false, w, cx)))
                    .on_action(cx.listener(|p, _: &Redo, w, cx| p.restore_merge(true, w, cx)))
                    .on_action(cx.listener(|p, _: &SaveFile, _, cx| p.save_merge(cx)))
            })
            .on_action(cx.listener(|this, _: &RefreshView, w, cx| this.refresh(w, cx)))
            .on_action(cx.listener(|this, _: &PreviousDiff, _, cx| this.navigate(false, cx)))
            .on_action(cx.listener(|this, _: &NextDiff, _, cx| this.navigate(true, cx)))
            .when(
                self.editable() || matches!(self.spec.kind, Kind::Csv | Kind::Hex),
                |d| {
                    d.on_action(
                        cx.listener(|this, _: &SaveFile, _, cx| this.save(this.side, false, cx)),
                    )
                    .on_action(
                        cx.listener(|this, _: &SaveAs, _, cx| this.save(this.side, true, cx)),
                    )
                },
            )
            .when(matches!(self.spec.kind, Kind::Dir | Kind::Diff), |d| {
                d.on_action(cx.listener(|this, _: &CopyLeft, w, cx| this.transfer(0, w, cx)))
                    .on_action(cx.listener(|this, _: &CopyRight, w, cx| this.transfer(1, w, cx)))
            })
            .when(self.spec.kind != Kind::Image, |d| {
                d.on_action(cx.listener(|this, _: &FindInPage, w, cx| this.toggle_search(w, cx)))
            })
            .child(self.toolbar(cx))
            .when(
                self.operations || matches!(self.spec.kind, Kind::Sync | Kind::FindFiles),
                |d| d.child(self.advanced_bar(cx)),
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
                            .child(div().px_3().py_1().bg(chrome(cx)).child(tr("结果预览")))
                            .child(
                                div().flex_1().min_h_0().child(
                                    Editor::new(&self.output)
                                        .h_full()
                                        .w_full()
                                        .readonly(true)
                                        .bordered(false),
                                ),
                            ),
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
                    .when(self.dirty(), |d| d.child("● 未保存"))
                    .when(!self.grid.selected.is_empty(), |d| {
                        d.child(format!("已选 {} 项", self.grid.selected.len()))
                    })
                    .child(self.spec.kind.info().0),
            )
    }
}
