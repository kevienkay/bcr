use super::{operations::EditGrid, *};
use crate::{hexview::HexValueMode, imgcmp::DiffMode};
use gpui_kit::base::Selectable;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};

impl Page {
    pub(super) fn advanced_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let kind = self.spec.kind;
        let command = cx.entity().downgrade();
        let mut bar = div()
            .id("advanced")
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(42.))
            .bg(chrome(cx))
            .border_b_1()
            .border_color(t.border)
            .overflow_x_scroll();
        if matches!(
            kind,
            Kind::Dir | Kind::Sync | Kind::Csv | Kind::Hex | Kind::Image | Kind::FindFiles
        ) {
            let hint = match kind {
                Kind::Dir | Kind::Sync => "路径或筛选规则",
                Kind::Csv => "值、列号或 列号=新值",
                Kind::FindFiles => "查找内容",
                Kind::Hex => "偏移、字节或 AA BB=CC",
                _ => "参数或 X,Y 偏移",
            };
            bar = bar
                .child(
                    div()
                        .w(px(235.))
                        .flex_shrink_0()
                        .child(Input::new(&self.option).small()),
                )
                .child(div().text_color(t.muted_foreground).child(hint));
        }
        if self.spec.folder_review.is_some() && matches!(kind, Kind::Diff | Kind::Csv) {
            let page = command.clone();
            let kind_label = if kind == Kind::Diff {
                "用于本目录所有文本比较"
            } else {
                "用于本目录所有表格比较"
            };
            bar = bar.child(chip("child-rules", "父目录规则", cx).dropdown_menu(
                move |mut menu, _, _| {
                    for (label, pair, remove) in [
                        ("仅用于当前文件对", true, false),
                        (kind_label, false, false),
                        ("清除当前文件对规则", true, true),
                        ("清除此类比较的默认规则", false, true),
                    ] {
                        let page = page.clone();
                        menu =
                            menu.item(PopupMenuItem::new(tr(label)).on_click(move |_, _, cx| {
                                let _ = page.update(cx, |p, cx| p.set_child_rule(pair, remove, cx));
                            }));
                    }
                    menu
                },
            ));
        }
        if self.text() {
            let page = command.clone();
            bar = bar.child(chip("text-advanced", "文本操作", cx).dropdown_menu(
                move |mut menu, _, _| {
                    for (index, label) in [
                        "全部替换",
                        "使用选区查找",
                        "从剪贴板载入",
                        "转换为 LF",
                        "转换为 CRLF",
                        "移除行尾空白",
                        "制表符转空格",
                        "切换行号",
                        "切换空白符",
                        "切换语法高亮",
                        "切换文件信息",
                        "切换上下 / 左右布局",
                        "切换编辑锁定",
                        "设置书签",
                        "跳到书签",
                        "清除书签",
                        "标记对齐行 / 完成对齐",
                        "清除手动对齐",
                        "隔离当前差异",
                        "忽略行尾空白",
                        "忽略 CRLF 差异",
                        "在文件中查找",
                        "将当前行复制到左侧",
                        "将当前行复制到右侧",
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let page = page.clone();
                        menu =
                            menu.item(PopupMenuItem::new(tr(label)).on_click(move |_, w, cx| {
                                let _ = page.update(cx, |p, cx| p.text_operation(index, w, cx));
                            }));
                    }
                    menu
                },
            ));
        }
        match kind {
            Kind::FindFiles => {
                bar = bar.child(chip("search-files", "查找", cx).on_click(cx.listener(
                    |p, _, w, cx| {
                        p.spec.needle = p.option.read(cx).value().to_string();
                        p.reload(w, cx);
                    },
                )));
            }
            Kind::Sync | Kind::Dir => {
                let defs = if kind == Kind::Sync {
                    vec![
                        ("以左 → 右更新预览", Some(SyncMode::Update)),
                        ("以左 → 右镜像预览", Some(SyncMode::Mirror)),
                        ("以双向模式预览", Some(SyncMode::TwoWay)),
                    ]
                } else {
                    vec![("从此比较创建同步会话", None)]
                };
                let directory = command.clone();
                bar = bar.child(chip("directory-options", "文件夹操作", cx).dropdown_menu(
                    move |mut menu, _, _| {
                        for &(label, mode) in &defs {
                            let page = directory.clone();
                            menu =
                                menu.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                                    let _ = page.update(cx, |p, cx| {
                                        if p.busy {
                                            return;
                                        }
                                        if let Some(mode) = mode {
                                            p.spec.sync_mode = mode;
                                            p.reload(w, cx)
                                        } else {
                                            cx.emit(Spec {
                                                kind: Kind::Sync,
                                                ..p.spec.clone()
                                            })
                                        }
                                    });
                                }));
                        }
                        for (index, label) in [
                            "将参数设为左侧路径",
                            "将参数设为右侧路径",
                            "设置包含规则",
                            "设置排除规则",
                            "切换快速 / 内容比较",
                            "切换移动检测",
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let page = directory.clone();
                            menu =
                                menu.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                                    let _ = page.update(cx, |p, cx| {
                                        if p.busy {
                                            return;
                                        }
                                        let input = p.option.read(cx).value();
                                        let input = input.trim();
                                        let rules = || super::rules::split_patterns(input);
                                        match index {
                                            0 | 1 => {
                                                if input.is_empty() {
                                                    p.status = "请填写目录或后端 URL".into();
                                                    cx.notify();
                                                    return;
                                                }
                                                let input = crate::vfs::archive_spec(input)
                                                    .unwrap_or_else(|| input.into());
                                                p.set_side_path(index, input, w, cx);
                                                return;
                                            }
                                            2 => p.spec.includes = rules(),
                                            3 => p.spec.excludes = rules(),
                                            4 => {
                                                p.spec.compare_content =
                                                    Some(!p.spec.compare_content.unwrap_or(true))
                                            }
                                            _ => {
                                                p.spec.detect_moves =
                                                    Some(!p.spec.detect_moves.unwrap_or(false))
                                            }
                                        }
                                        p.reload(w, cx);
                                    });
                                }));
                        }
                        if kind == Kind::Dir {
                            for (label, side, save) in [
                                ("打开左侧目录快照…", 0, false),
                                ("打开右侧目录快照…", 1, false),
                                ("保存左侧目录快照…", 0, true),
                                ("保存右侧目录快照…", 1, true),
                            ] {
                                let page = directory.clone();
                                menu = menu.item(PopupMenuItem::new(tr(label)).on_click(
                                    move |_, w, cx| {
                                        let _ = page.update(cx, |p, cx| {
                                            p.snapshot_action(side, save, w, cx)
                                        });
                                    },
                                ));
                            }
                            for (i, label) in [
                                "后退",
                                "前进",
                                "比较父文件夹",
                                "反选",
                                "选择独有项",
                                "清除选区",
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                let page = directory.clone();
                                menu = menu.item(PopupMenuItem::new(tr(label)).on_click(
                                    move |_, w, cx| {
                                        let _ = page.update(cx, |p, cx| {
                                            if i < 3 {
                                                p.directory_navigation(i, w, cx)
                                            } else {
                                                p.directory_selection(i - 3, cx)
                                            }
                                        });
                                    },
                                ));
                            }
                        }
                        menu
                    },
                ));
                if kind == Kind::Sync {
                    use super::super::grid::SyncChoice;
                    bar = bar.child(chip("sync-action", "修改选中项", cx).dropdown_menu(
                        move |mut menu, _, _| {
                            for (label, choice) in [
                                ("保持原样", SyncChoice::Keep),
                                ("复制到左侧", SyncChoice::CopyTo(0)),
                                ("复制到右侧", SyncChoice::CopyTo(1)),
                                ("删除左侧", SyncChoice::Delete(0)),
                                ("删除右侧", SyncChoice::Delete(1)),
                                ("恢复自动计划", SyncChoice::Automatic),
                            ] {
                                let page = command.clone();
                                menu = menu.item(PopupMenuItem::new(tr(label)).on_click(
                                    move |_, _, cx| {
                                        let _ = page
                                            .update(cx, |p, cx| p.choose_sync_action(choice, cx));
                                    },
                                ));
                            }
                            menu
                        },
                    ));
                    bar = if let Some(pause) = &self.sync_pause {
                        let label = if pause.paused() {
                            "继续同步"
                        } else {
                            "暂停同步"
                        };
                        bar.child(
                            chip("pause-sync", label, cx)
                                .on_click(cx.listener(|p, _, _, cx| p.toggle_sync_pause(cx))),
                        )
                    } else {
                        bar.child(
                            chip("execute-sync", "执行同步…", cx)
                                .on_click(cx.listener(|p, _, w, cx| p.execute_sync(w, cx))),
                        )
                    };
                }
            }
            Kind::FolderMerge => {
                for (id, label, choice) in [
                    ("folder-accept-left", "采用选中项左侧", Some("left")),
                    ("folder-accept-right", "采用选中项右侧", Some("right")),
                    ("folder-accept-delete", "从结果移除选中项", Some("delete")),
                    ("folder-accept-auto", "恢复选中项自动合并", None),
                ] {
                    bar = bar.child(chip(id, label, cx).on_click(cx.listener(
                        move |p, _, _, cx| {
                            p.resolve_folder_item(choice, cx);
                        },
                    )));
                }
            }
            Kind::Csv | Kind::Hex => {
                if kind == Kind::Hex {
                    bar = bar.child(
                        chip("hex-align", "按内容对齐", cx)
                            .selected(self.spec.hex_align)
                            .on_click(
                                cx.listener(|p, _, _, cx| p.grid_edit(EditGrid::HexAlign, cx)),
                            ),
                    );
                }
                let table_readonly = self
                    .grid
                    .data
                    .table
                    .as_ref()
                    .is_some_and(|table| table.read_only());
                if let Some(table) = &self.grid.data.table {
                    use gpui_kit::component::button::{Button, ButtonVariants};
                    for side in 0..2 {
                        let parts = table.parts[side]
                            .iter()
                            .map(|(name, _)| name.clone())
                            .collect::<Vec<_>>();
                        let selected =
                            self.spec.table_parts[side].min(parts.len().saturating_sub(1));
                        let Some(name) = parts.get(selected) else {
                            continue;
                        };
                        let missing = self.spec.missing_part[side];
                        let name = if missing { "—" } else { name.as_str() };
                        let button =
                            Button::new(("table-part", side))
                                .ghost()
                                .small()
                                .label(format!(
                                    "{} · {name}",
                                    tr(if side == 0 { "左侧" } else { "右侧" })
                                ));
                        let owner = command.clone();
                        bar = bar.child(button.dropdown_menu(move |mut menu, _, _| {
                            for (index, name) in parts.iter().enumerate() {
                                let page = owner.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(name.clone())
                                        .checked(!missing && index == selected)
                                        .on_click(move |_, _, cx| {
                                            let _ = page.update(cx, |p, cx| {
                                                p.grid_edit(EditGrid::CsvPart(side, index), cx)
                                            });
                                        }),
                                );
                            }
                            menu
                        }));
                    }
                }
                let commands = if kind == Kind::Csv {
                    vec![
                        ("应用主键（列名或从 0 开始的索引）", EditGrid::CsvKey),
                        ("隐藏 / 显示相同列", EditGrid::CsvColumns),
                        ("切换按列名对齐", EditGrid::CsvByName),
                        ("应用列映射（左列名=右列名）", EditGrid::CsvMap),
                        ("应用忽略列（以逗号分隔）", EditGrid::CsvIgnore),
                        ("应用数值容差", EditGrid::CsvTolerance),
                        ("应用日期容差（秒）", EditGrid::CsvDateTolerance),
                        ("修改单元格（列号=内容）", EditGrid::SetCell),
                        ("插入行", EditGrid::InsertRow),
                        ("删除选中行", EditGrid::DeleteRow),
                        ("插入列（列名或 列号=列名）", EditGrid::InsertColumn),
                        ("按列排序（负数为降序）", EditGrid::SortRows),
                    ]
                } else {
                    vec![
                        ("查找下一组字节", EditGrid::HexFind(false)),
                        ("查找上一组字节", EditGrid::HexFind(true)),
                        ("替换一处（原字节=新字节）", EditGrid::HexSubstitute(false)),
                        ("全部替换（原字节=新字节）", EditGrid::HexSubstitute(true)),
                        ("跳到偏移", EditGrid::HexOffset),
                        ("替换选中行字节", EditGrid::HexReplace),
                        ("切换十进制地址", EditGrid::HexAddress),
                        ("逐字节显示", EditGrid::HexOrder(HexValueMode::Raw)),
                        ("小端序显示", EditGrid::HexOrder(HexValueMode::LittleEndian)),
                        ("大端序显示", EditGrid::HexOrder(HexValueMode::BigEndian)),
                    ]
                };
                bar = bar.child(chip("data-commands", "查看与编辑", cx).dropdown_menu(
                    move |mut menu, _, _| {
                        for (label, op) in commands
                            .iter()
                            .copied()
                            .chain([
                                ("复制选中行到剪贴板", EditGrid::Clipboard),
                                ("复制到左侧", EditGrid::CopyRow(0)),
                                ("复制到右侧", EditGrid::CopyRow(1)),
                            ])
                            .filter(|(_, op)| {
                                !table_readonly
                                    || matches!(
                                        op,
                                        EditGrid::CsvKey
                                            | EditGrid::CsvColumns
                                            | EditGrid::CsvByName
                                            | EditGrid::CsvMap
                                            | EditGrid::CsvIgnore
                                            | EditGrid::CsvTolerance
                                            | EditGrid::CsvDateTolerance
                                            | EditGrid::Clipboard
                                    )
                            })
                        {
                            let page = command.clone();
                            menu =
                                menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                                    let _ = page.update(cx, |p, cx| p.grid_edit(op, cx));
                                }));
                        }
                        menu
                    },
                ));
            }
            Kind::Image => {
                let side = self.side;
                for (id, label, to) in [("image-left", "左图", 0), ("image-right", "右图", 1)] {
                    bar = bar.child(chip(id, label, cx).selected(side == to).on_click(
                        cx.listener(move |p, _, _, cx| {
                            p.side = to;
                            cx.notify()
                        }),
                    ));
                }
                bar = bar.child(chip("image-tools", "图像操作", cx).dropdown_menu(
                    move |mut menu, _, _| {
                        let labels = [
                            "顺时针旋转",
                            "逆时针旋转",
                            "水平翻转",
                            "垂直翻转",
                            "上一帧",
                            "下一帧",
                            "精确比较",
                            "应用容差（0–255）",
                            "应用最小差异面积",
                            "混合模式（容差,面积）",
                            "应用差异偏移（X,Y）",
                            "重置偏移",
                            "设置缩放百分比（0 自动）",
                        ];
                        for (i, label) in labels.into_iter().enumerate() {
                            let page = command.clone();
                            menu =
                                menu.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                                    let _ = page.update(cx, |p, cx| {
                                        let side = p.side;
                                        let max =
                                            p.grid.data.picture.as_ref().map_or(1, |p| p.count());
                                        let value = p.option.read(cx).value();
                                        p.update_image(
                                            |o| {
                                                let arg = value.trim();
                                                let pair = || {
                                                    arg.split_once(',').ok_or_else(|| {
                                                        anyhow::anyhow!(
                                                            "请输入用逗号分隔的两个数值"
                                                        )
                                                    })
                                                };
                                                match i {
                                                    0 | 1 => {
                                                        o.angle[side] = (o.angle[side]
                                                            + if i == 0 { 90 } else { 270 })
                                                            % 360
                                                    }
                                                    2 => o.mirror_x[side] = !o.mirror_x[side],
                                                    3 => o.mirror_y[side] = !o.mirror_y[side],
                                                    4 => o.frame = (o.frame + max - 1) % max,
                                                    5 => o.frame = (o.frame + 1) % max,
                                                    6 => o.mode = DiffMode::Exact,
                                                    7 => {
                                                        o.mode = DiffMode::Tolerance;
                                                        o.tolerance = arg.parse()?
                                                    }
                                                    8 => {
                                                        o.mode = DiffMode::MismatchRange;
                                                        o.area = arg.parse()?
                                                    }
                                                    9 => {
                                                        let (a, b) = pair()?;
                                                        o.mode = DiffMode::Mixed;
                                                        o.tolerance = a.trim().parse()?;
                                                        o.area = b.trim().parse()?
                                                    }
                                                    10 => {
                                                        let (a, b) = pair()?;
                                                        o.offset = [
                                                            a.trim()
                                                                .parse::<i32>()?
                                                                .clamp(-8192, 8192),
                                                            b.trim()
                                                                .parse::<i32>()?
                                                                .clamp(-8192, 8192),
                                                        ]
                                                    }
                                                    11 => o.offset = [0, 0],
                                                    _ => o.zoom = arg.parse::<u16>()?.min(800),
                                                }
                                                Ok(())
                                            },
                                            w,
                                            cx,
                                        );
                                    });
                                }));
                        }
                        menu
                    },
                ));
            }
            _ => {}
        }
        bar.when(kind == Kind::Dir, |bar| {
            bar.child(
                chip("report-limits", "设置 HTML 详情（文件数,KiB）", cx)
                    .on_click(cx.listener(|p, _, _, cx| p.configure_report(cx))),
            )
        })
        .child(chip("report", "导出报告…", cx).on_click(cx.listener(|p, _, w, cx| p.report(w, cx))))
        .child(
            chip("print-report", "打印报告…", cx)
                .on_click(cx.listener(|p, _, w, cx| p.print_report(w, cx))),
        )
    }
}

fn chip(id: &'static str, label: &'static str, _: &App) -> gpui_kit::component::button::Button {
    use gpui_kit::component::button::{Button, ButtonVariants};
    Button::new(id).label(tr(label)).ghost().small()
}
