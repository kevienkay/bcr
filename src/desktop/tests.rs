use super::{
    engine::{self, Model},
    page::Page,
    Spec,
};
use gpui_kit::{
    base::Root,
    point, px, size,
    test::{TestInput, TestWindowExt},
    AppContext, ElementInputHandler, Entity, TestAppContext, WindowHandle,
};

fn open(cx: &mut TestAppContext, model: Model) -> (WindowHandle<Root>, Entity<Page>) {
    cx.update(gpui_kit::init);
    let mut content = None;
    let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        let page = cx.new(|cx| {
            let mut page = Page::shell(Spec::default(), window, cx);
            page.install(model, true, window, cx);
            page
        });
        content = Some(page.clone());
        Root::new(page, window, cx)
    });
    (window, content.unwrap())
}

fn fixture(lines: usize) -> Model {
    let mut left = String::new();
    let mut right = String::new();
    for i in 0..lines {
        let row = format!("第 {i} 行 🦀\n");
        left += &row;
        if i % 47 == 7 {
            right += "变更\n"
        } else if i % 61 != 11 {
            right += &row
        }
        if i % 113 == 90 {
            right += "插入\n"
        }
    }
    engine::compare([left, right], &Default::default()).unwrap()
}

fn settle(cx: &mut TestAppContext, handle: WindowHandle<Root>) {
    for _ in 0..6 {
        cx.update_window(handle.into(), |_, window, cx| {
            window.simulate_next_frame(cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn original_text_and_clipboard_exclude_alignment_spacers(cx: &mut TestAppContext) {
    let model = fixture(300);
    let expected = model.text[1].clone();
    let (handle, page) = open(cx, model);
    cx.update_window(handle.into(), |_, window, cx| {
        for _ in 0..4 {
            window.render_frame(cx);
        }
        let editor = page.read(cx).editors[1].clone();
        editor.update(cx, |s, cx| s.focus(window, cx));
        window.render_frame(cx);
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-c"
            } else {
                "ctrl-c"
            },
            cx,
        );
        assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), expected);
        assert_eq!(editor.read(cx).value().as_ref(), expected);
        assert!(!page.read(cx).dirty(), "加载原文不应产生用户编辑事件");
    })
    .unwrap();
}

#[gpui_kit::test]
fn unequal_inserts_and_deletes_share_display_coordinates(cx: &mut TestAppContext) {
    let (handle, page) = open(cx, fixture(300));
    cx.update_window(handle.into(), |_, window, cx| {
        for _ in 0..4 {
            window.render_frame(cx);
        }
        let p = page.read(cx);
        for pair in &p.model.as_ref().unwrap().pairs {
            if let (Some(l), Some(r)) = (pair.left, pair.right) {
                assert_eq!(
                    p.editors[0]
                        .read(cx)
                        .display_map()
                        .buffer_line_to_display_row(l),
                    p.editors[1]
                        .read(cx)
                        .display_map()
                        .buffer_line_to_display_row(r)
                );
            }
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn wheel_scrolling_synchronizes_both_panes_and_stays_virtualized(cx: &mut TestAppContext) {
    let (handle, page) = open(cx, fixture(10_000));
    settle(cx, handle);
    cx.update_window(handle.into(), |_, window, cx| {
        let id = ("input", page.read(cx).editors[0].entity_id());
        window.scroll(
            id,
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-450.))),
            cx,
        );
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        let p = page.read(cx);
        let l = p.editors[0].read(cx);
        let r = p.editors[1].read(cx);
        assert!(l.scroll_y_f64() < -100.);
        assert!((l.scroll_y_f64() - r.scroll_y_f64()).abs() < 0.5);
        assert!(l.visible_row_range().unwrap().len() < 100);
        assert!(r.visible_row_range().unwrap().len() < 100);
    })
    .unwrap();
}

#[gpui_kit::test]
fn unicode_composition_commit_undo_redo_preserves_text(cx: &mut TestAppContext) {
    let model = engine::compare(["A🦀\n".into(), "A🦀\n".into()], &Default::default()).unwrap();
    let (handle, page) = open(cx, model);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let editor = page.read(cx).editors[1].clone();
        editor.update(cx, |s, cx| s.focus(window, cx));
        window.render_frame(cx);
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        let bounds = editor.read(cx).input_bounds();
        let mut input = TestInput::new(ElementInputHandler::new(bounds, editor.clone()), window);
        input.compose_text(None, "zhong", Some(5..5), cx);
        assert!(input.marked_text_range(cx).is_some());
        input.commit_text("中文输入 🦀 e\u{301}", cx);
        assert_eq!(input.marked_text_range(cx), None);
        assert_eq!(editor.read(cx).value().as_ref(), "中文输入 🦀 e\u{301}");
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        assert_eq!(editor.read(cx).value().as_ref(), "A🦀\n");
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-shift-z"
            } else {
                "ctrl-y"
            },
            cx,
        );
        assert_eq!(editor.read(cx).value().as_ref(), "中文输入 🦀 e\u{301}");
    })
    .unwrap();
    cx.run_until_parked();
    assert!(page.read_with(cx, |p, _| p.dirty()));
}

#[gpui_kit::test]
fn wrap_padding_aligns_the_line_after_unequal_long_lines(cx: &mut TestAppContext) {
    let l = format!("{}\n尾行\n", "左侧 ".repeat(60));
    let r = format!("{}\n尾行\n", "right ".repeat(150));
    let model = engine::compare([l, r], &Default::default()).unwrap();
    let (handle, page) = open(cx, model);
    cx.update_window(handle.into(), |_, window, cx| {
        page.update(cx, |p, cx| p.toggle_wrap(window, cx));
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        let p = page.read(cx);
        let a = p.editors[0]
            .read(cx)
            .display_map()
            .buffer_line_to_display_row(1);
        let b = p.editors[1]
            .read(cx)
            .display_map()
            .buffer_line_to_display_row(1);
        assert!(a > 1 && b > 1);
        assert_eq!(a, b, "长行换行后，两侧后续行仍应对齐");
    })
    .unwrap();
}

#[gpui_kit::test]
fn recompare_does_not_reset_edit_history(cx: &mut TestAppContext) {
    let (handle, page) = open(cx, fixture(30));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let editor = page.read(cx).editors[1].clone();
        editor.update(cx, |s, cx| s.focus(window, cx));
        window.render_frame(cx);
        let before = editor.read(cx).value().to_string();
        let bounds = editor.read(cx).input_bounds();
        TestInput::new(ElementInputHandler::new(bounds, editor.clone()), window)
            .commit_text("新增", cx);
        let left = page.read(cx).editors[0].read(cx).value().to_string();
        let right = editor.read(cx).value().to_string();
        let model = engine::compare([left, right], &Default::default()).unwrap();
        page.update(cx, |p, cx| p.install(model, false, window, cx));
        for _ in 0..3 {
            window.render_frame(cx);
        }
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        assert_eq!(editor.read(cx).value().as_ref(), before);
    })
    .unwrap();
}

#[gpui_kit::test]
fn deferred_programmatic_seek_synchronizes_without_feedback(cx: &mut TestAppContext) {
    let (handle, page) = open(cx, fixture(1000));
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        page.read(cx).editors[0]
            .clone()
            .update(cx, |s, cx| s.set_scroll_y_f64(-12000., cx));
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        let p = page.read(cx);
        let l = p.editors[0].read(cx).scroll_y_f64();
        let r = p.editors[1].read(cx).scroll_y_f64();
        assert!((l + 12000.).abs() < 0.5);
        assert!((l - r).abs() < 0.5);
    })
    .unwrap();
}

#[gpui_kit::test]
fn next_difference_button_starts_at_first_change(cx: &mut TestAppContext) {
    let (handle, page) = open(cx, fixture(300));
    settle(cx, handle);
    cx.update_window(handle.into(), |_, window, cx| window.click("next-diff", cx))
        .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        let p = page.read(cx);
        let row = p.model.as_ref().unwrap().changes[0].row;
        let height = f64::from(f32::from(p.editors[0].read(cx).line_height().unwrap()));
        assert!(
            (p.editors[0].read(cx).scroll_y_f64() + (row as f64 * height - 80.).max(0.)).abs()
                < 0.5
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn copy_block_is_undoable(cx: &mut TestAppContext) {
    let m = engine::compare(
        ["甲\n新增\n尾".into(), "甲\n尾".into()],
        &Default::default(),
    )
    .unwrap();
    let (handle, page) = open(cx, m);
    settle(cx, handle);
    for button in ["next-diff", "to-right"] {
        cx.update_window(handle.into(), |_, w, cx| w.click(button, cx))
            .unwrap();
        settle(cx, handle);
    }
    cx.update_window(handle.into(), |_, w, cx| {
        let e = page.read(cx).editors[1].clone();
        assert_eq!(e.read(cx).value().as_ref(), "甲\n新增\n尾");
        assert!(page.read(cx).dirty());
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        assert_eq!(e.read(cx).value().as_ref(), "甲\n尾");
    })
    .unwrap()
}
#[gpui_kit::test]
fn shared_find_keeps_editor_tops_aligned(cx: &mut TestAppContext) {
    let (handle, page) = open(cx, fixture(100));
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        page.read(cx).editors[1]
            .clone()
            .update(cx, |e, cx| e.focus(w, cx));
        w.render_frame(cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-f"
            } else {
                "ctrl-f"
            },
            cx,
        );
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        let [a, b] = page
            .read(cx)
            .editors
            .each_ref()
            .map(|e| e.read(cx).input_bounds());
        assert_eq!(a.origin.y, b.origin.y);
        assert!(a.origin.y > px(120.));
    })
    .unwrap();
}

#[test]
fn folder_tree_filters_and_range_selection() {
    use super::{
        grid::{Data, Grid},
        Kind,
    };
    let tmp = tempfile::tempdir().unwrap();
    let [l, r] = ["a", "b"].map(|s| tmp.path().join(s));
    for p in [&l, &r] {
        std::fs::create_dir_all(p.join("nested")).unwrap();
        std::fs::write(p.join("nested/shared"), "same").unwrap()
    }
    std::fs::write(l.join("nested/only"), "unique").unwrap();
    std::fs::write(r.join("extra"), "extra").unwrap();
    let s = Spec::pair(l.to_string_lossy().into(), r.to_string_lossy().into());
    assert_eq!(s.kind, Kind::Dir);
    let mut grid = Grid::default();
    grid.data = Data::load(&s).unwrap();
    grid.filter(0, "");
    assert_eq!(grid.visible.len(), 4);
    grid.select(0, false, false);
    grid.select(2, true, false);
    assert_eq!(grid.selected.len(), 3);
    grid.select(1, false, true);
    assert_eq!(grid.selected.len(), 2);
    grid.filter(1, "");
    assert_eq!(grid.visible.len(), 3);
    grid.collapsed.insert("nested/".into());
    grid.filter(0, "");
    assert_eq!(grid.visible.len(), 2);
    grid.collapsed.clear();
    grid.filter(3, "");
    assert_eq!(grid.visible.len(), 2);
    grid.filter(4, "");
    assert_eq!(grid.visible.len(), 1);
}

#[gpui_kit::test]
fn click_changed_line_selects_block(cx: &mut TestAppContext) {
    let (handle, page) = open(cx, fixture(60));
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        let editor = page.read(cx).editors[0].clone();
        let height = editor.read(cx).line_height().unwrap();
        w.click_at(
            ("input", editor.entity_id()),
            point(px(90.), height * 7.5),
            cx,
        );
        assert_eq!(page.read(cx).current, Some(0));
    })
    .unwrap();
}
#[gpui_kit::test]
fn unicode_crlf_copy_preserves_surrounding_bytes(cx: &mut TestAppContext) {
    let left = "甲\r\n改动🦀\r\n尾\r\n";
    let right = "甲\r\n旧\r\n尾\r\n";
    let (handle, page) = open(
        cx,
        engine::compare([left.into(), right.into()], &Default::default()).unwrap(),
    );
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        assert_eq!(page.read(cx).editors[1].read(cx).value().as_ref(), right);
        w.click("next-diff", cx);
        w.click("to-right", cx);
        assert_eq!(page.read(cx).editors[1].read(cx).value().as_ref(), left);
    })
    .unwrap();
}
#[gpui_kit::test]
fn opens_workspace_and_returns_to_first_tab(cx: &mut TestAppContext) {
    use super::{Desktop, Kind};
    let d = tempfile::tempdir().unwrap();
    let paths = ["a.txt", "b.txt"].map(|name| {
        let p = d.path().join(name);
        std::fs::write(&p, name).unwrap();
        p.to_string_lossy().into_owned()
    });
    let [l, r] = paths.clone();
    let specs = vec![
        Spec::pair(l, r.clone()),
        Spec {
            left: r,
            kind: Kind::Edit,
            ..Default::default()
        },
    ];
    cx.update(gpui_kit::init);
    let mut desktop = None;
    let handle = cx.open_window(size(px(1200.), px(760.)), |w, cx| {
        let entity = cx.new(|cx| Desktop::new(specs, w, cx));
        desktop = Some(entity.clone());
        Root::new(entity, w, cx)
    });
    let desktop = desktop.unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        assert_eq!(desktop.read(cx).active, Some(1));
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-w"
            } else {
                "ctrl-w"
            },
            cx,
        );
        assert_eq!(desktop.read(cx).active, Some(0));
        let first = desktop.read(cx).tabs[0].read(cx);
        assert_eq!(first.model.as_ref().unwrap().changes.len(), 1);
    })
    .unwrap()
}

#[gpui_kit::test]
fn find_replace_and_jump_act_on_focused_pane(cx: &mut TestAppContext) {
    let text = "第一行\n旧值\n第三行\n";
    let (handle, page) = open(
        cx,
        engine::compare([text.into(), text.into()], &Default::default()).unwrap(),
    );
    settle(cx, handle);
    let [left, right] = page.read_with(cx, |p, _| p.editors.clone());
    macro_rules! step {
        (|$w:ident,$app:ident| $code:block) => {{
            cx.update_window(handle.into(), |_, $w, $app| $code)
                .unwrap();
            settle(cx, handle);
        }};
    }
    step!(|w, app| {
        right.update(app, |s, cx| s.focus(w, cx));
    });
    step!(|w, app| {
        w.click("find", app);
    });
    step!(|w, app| {
        w.input("旧值", app);
        w.press("enter", app);
    });
    step!(|w, app| {
        assert_eq!(right.read(app).selected_value().as_ref(), "旧值");
        w.click("replacement", app);
        w.input("新值", app);
        w.click("replace", app);
    });
    step!(|w, app| {
        assert_eq!(left.read(app).value().as_ref(), text);
        assert_eq!(right.read(app).value().as_ref(), "第一行\n新值\n第三行\n");
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-l"
            } else {
                "ctrl-l"
            },
            app,
        );
    });
    step!(|w, app| {
        w.input("3", app);
        w.press("enter", app);
    });
    assert_eq!(right.read_with(cx, |s, _| s.cursor_position().line), 2);
}

#[test]
fn archive_member_can_be_reopened_without_extracting() {
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let archive = tmp.path().join("example.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    zip.start_file("nested/a.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all("归档中的文本\n".as_bytes()).unwrap();
    zip.finish().unwrap();
    let s = Spec {
        left: crate::vfs::archive_spec(archive.to_str().unwrap()).unwrap(),
        member: ["nested/a.txt".into(), String::new()],
        ..Default::default()
    };
    let workspace = toml::to_string(&super::Workspace { tabs: vec![s] }).unwrap();
    let tabs = toml::from_str::<super::Workspace>(&workspace).unwrap().tabs;
    assert_eq!(tabs[0].read_bytes(0).unwrap(), "归档中的文本\n".as_bytes());
    assert!(tabs[0].read_bytes(1).unwrap().is_empty());
}

#[test]
fn manual_anchors_force_alignment_without_changing_text() {
    let [l, r] = [
        "start\nL\nanchor\ntail\n",
        "start\nR\nextra\nanchor!\ntail\n",
    ]
    .map(str::to_owned);
    let result =
        engine::compare_aligned([l.clone(), r.clone()], &Default::default(), &[[2, 3]]).unwrap();
    assert_eq!(result.text, [l, r]);
    assert!(result
        .pairs
        .iter()
        .any(|p| p.left == Some(2) && p.right == Some(3)));
    assert!(result
        .pairs
        .iter()
        .any(|p| p.left == Some(3) && p.right == Some(4)));
}

#[test]
fn table_primary_key_alignment_uses_row_indices_after_sort() {
    let tmp = tempfile::tempdir().unwrap();
    let [l, r] = ["a.csv", "b.csv"].map(|f| tmp.path().join(f));
    std::fs::write(&l, "id,value\n2,second\n1,first\n").unwrap();
    std::fs::write(&r, "id,value\n1,changed\n2,second\n").unwrap();
    let spec = Spec::pair(
        l.to_string_lossy().into_owned(),
        r.to_string_lossy().into_owned(),
    );
    let mut tables = super::formats::TableFiles::load(&spec).unwrap();
    let (rows, _) = tables.rows(Some("id"));
    assert_eq!(rows[1].tag, engine::Tag::Equal);
    assert_eq!(tables.row_indices(1), [Some(0), Some(1)]);
    tables.tables[0].rows.sort();
    let (rows, _) = tables.rows(Some("id"));
    assert_eq!(tables.row_indices(1), [Some(0), Some(0)]);
    assert_eq!(rows[1].tag, engine::Tag::Replace);
}

#[test]
fn hex_edit_guard_keeps_both_external_changes_and_neighboring_bytes() {
    use super::formats::{parse_hex, write_hex, HexFiles};
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("a.bin");
    let initial = [255; 24];
    std::fs::write(&p, initial).unwrap();
    let spec = Spec {
        left: p.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let mut hex = HexFiles::load(&spec).unwrap();
    assert!(parse_hex("A").is_err());
    assert!(parse_hex("AA 你").is_err());
    hex.replace_line(0, 1, &parse_hex("00 AA fF").unwrap())
        .unwrap();
    assert_eq!(&hex.bytes[0][..16], &initial[..16]);
    assert_eq!(&hex.bytes[0][16..], &[0, 170, 255]);
    std::fs::write(&p, b"external").unwrap();
    assert!(write_hex(&mut hex, 0, &p, true).is_err());
    assert_eq!(std::fs::read(p).unwrap(), b"external");
}

#[gpui_kit::test]
fn csv_double_click_edits_the_right_cell_and_saves(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let [left, right] = ["left.csv", "right.csv"].map(|p| dir.path().join(p));
    for p in [&left, &right] {
        std::fs::write(p, "id,value\n1,before\n").unwrap();
    }
    let spec = Spec::pair(left.display().to_string(), right.display().to_string());
    let (window, page) = open_spec(cx, spec);
    cx.update_window(window.into(), |_, w, cx| {
        w.within(("row", 1usize))
            .double_click(("cell", 1_000_001usize), cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        w.input("after", cx);
        w.press("enter", cx);
    })
    .unwrap();
    settle(cx, window);
    assert!(page.read_with(cx, |p, _| p.dirty()));
    cx.update_window(window.into(), |_, w, cx| {
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-s"
            } else {
                "ctrl-s"
            },
            cx,
        );
    })
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(left).unwrap(),
        "id,value\n1,before\n"
    );
    assert_eq!(
        std::fs::read_to_string(right).unwrap(),
        "id,value\n1,after\n"
    );
    assert!(!page.read_with(cx, |p, _| p.dirty()));
}

#[gpui_kit::test]
fn moving_and_merging_windows_preserves_clean_sessions(cx: &mut TestAppContext) {
    use super::{windows, Desktop, Kind};
    use gpui_kit::TaskExt;
    cx.update(gpui_kit::init);
    let specs = vec![
        Spec {
            kind: Kind::Diff,
            ..Default::default()
        },
        Spec {
            kind: Kind::Dir,
            ..Default::default()
        },
    ];
    cx.update(|cx| windows::open_desktop(specs, cx).detach_and_log_err(cx));
    cx.run_until_parked();
    let [original] = cx.windows().try_into().unwrap();
    let first = cx
        .update_window(original, |root, _, cx| {
            root.downcast::<Root>()
                .unwrap()
                .read(cx)
                .view()
                .clone()
                .downcast::<Desktop>()
                .unwrap()
        })
        .unwrap();
    cx.update_window(original, |_, w, cx| {
        first.update(cx, |desktop, cx| desktop.move_tab(w, cx))
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2);
    assert_eq!(first.read_with(cx, |d, _| d.tabs.len()), 1);
    cx.update_window(original, |_, w, cx| {
        first.update(cx, |desktop, cx| desktop.merge_windows(w, cx))
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    assert_eq!(
        first.read_with(cx, |d, cx| d
            .tabs
            .iter()
            .map(|p| p.read(cx).spec.kind)
            .collect::<Vec<_>>()),
        [Kind::Diff, Kind::Dir]
    );
}

fn open_spec(cx: &mut TestAppContext, spec: Spec) -> (WindowHandle<Root>, Entity<Page>) {
    cx.update(gpui_kit::init);
    let mut page = None;
    let handle = cx.open_window(size(px(1280.), px(800.)), |w, cx| {
        let view = cx.new(|cx| Page::new(spec, w, cx));
        page = Some(view.clone());
        Root::new(view, w, cx)
    });
    settle(cx, handle);
    (handle, page.unwrap())
}

#[gpui_kit::test]
fn merge_resolution_undo_and_redo_restore_the_unsaved_state(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let [base, left, right] = ["base", "left", "right"].map(|f| dir.path().join(f));
    for (path, text) in [(&base, "base\n"), (&left, "left\n"), (&right, "right\n")] {
        std::fs::write(path, text).unwrap();
    }
    let (handle, page) = open_spec(
        cx,
        Spec {
            kind: super::Kind::Merge,
            base: base.display().to_string(),
            left: left.display().to_string(),
            right: right.display().to_string(),
            ..Default::default()
        },
    );
    cx.update_window(handle.into(), |_, w, cx| {
        w.click(("row", 0usize), cx);
        w.click("accept-l", cx);
    })
    .unwrap();
    settle(cx, handle);
    assert!(page.read_with(cx, |p, _| p.dirty()));
    for (key, dirty) in [("z", false), ("shift-z", true)] {
        cx.update_window(handle.into(), |_, w, cx| {
            w.press(
                &format!(
                    "{}-{key}",
                    if cfg!(target_os = "macos") {
                        "cmd"
                    } else {
                        "ctrl"
                    }
                ),
                cx,
            );
        })
        .unwrap();
        settle(cx, handle);
        assert_eq!(page.read_with(cx, |p, _| p.dirty()), dirty);
    }
}

#[test]
fn line_resolution_preserves_other_conflicts_and_merge_line_endings() {
    use super::{grid::Data, Kind};
    use crate::mergeview::Resolution;
    let d = tempfile::tempdir().unwrap();
    let [base, left, right] = ["base.txt", "left.txt", "right.txt"].map(|f| d.path().join(f));
    for (path, value) in [
        (&base, "a\r\nb\r\n"),
        (&left, "left a\r\nleft b\r\n"),
        (&right, "right a\r\nright b\r\n"),
    ] {
        std::fs::write(path, value).unwrap();
    }
    let spec = Spec {
        kind: Kind::Merge,
        base: base.display().to_string(),
        left: left.display().to_string(),
        right: right.display().to_string(),
        ..Default::default()
    };
    let mut grid = super::grid::Grid::default();
    grid.data = Data::load(&spec).unwrap();
    grid.filter(0, "");
    grid.select(0, false, false);
    assert!(grid.resolve(Resolution::Left, true));
    let (text, unresolved) = grid.data.merge_text(&spec).unwrap();
    assert!(text.starts_with("left a\r\n"));
    assert_eq!(unresolved, 1);
    assert!(text.contains("<<<<<<<"));
    assert!(text.contains("left b\r\n=======\r\nright b\r\n>>>>>>>"));
    grid.select(1, false, false);
    assert!(grid.resolve(Resolution::Right, true));
    assert_eq!(
        grid.data.merge_text(&spec).unwrap(),
        ("left a\r\nright b\r\n".into(), 0)
    );
    grid.mark_merge_saved();
    assert!(!grid.merge_dirty());
    assert!(grid.restore_merge(false));
    assert!(grid.merge_dirty());
    assert_eq!(grid.data.merge_text(&spec).unwrap().1, 1);
    assert!(grid.restore_merge(true));
    assert!(!grid.merge_dirty());
    assert_eq!(grid.data.merge_text(&spec).unwrap().1, 0);
}

#[test]
fn saved_sessions_preserve_view_options_and_accept_legacy_sessions() {
    use super::{Kind, SyncMode};
    for kind in [
        Kind::Merge,
        Kind::Sync,
        Kind::Edit,
        Kind::Image,
        Kind::Csv,
        Kind::Hex,
    ] {
        let spec = Spec {
            kind,
            left: "left".into(),
            right: "right".into(),
            base: "base".into(),
            out: "out".into(),
            opts: crate::sideview::ViewOptions {
                ignore_case: true,
                ..Default::default()
            },
            sync_mode: SyncMode::Mirror,
            csv_key: Some("id".into()),
            ..Default::default()
        };
        let saved = spec.session(true, Some(42)).unwrap();
        let serialized = toml::to_string(&saved).unwrap();
        let stored: crate::session::Session = toml::from_str(&serialized).unwrap();
        assert!(stored.favorite);
        assert_eq!(stored.last_used, Some(42));
        let restored = Spec::from_session(stored);
        assert_eq!(restored.kind, kind);
        assert_eq!(restored.base, "base");
        assert_eq!(restored.out, "out");
        assert!(restored.opts.ignore_case);
        assert!(matches!(restored.sync_mode, SyncMode::Mirror));
        assert_eq!(restored.csv_key.as_deref(), Some("id"));
    }
    let legacy = toml::from_str::<crate::session::Session>(
        "left='old-left'\nright='old-right'\nincludes=['*.rs']\n",
    )
    .unwrap();
    let restored = Spec::from_session(legacy);
    assert_eq!(restored.kind, Kind::Diff);
    assert_eq!(restored.includes, ["*.rs"]);
    assert_eq!(restored.left, "old-left");
}

#[test]
fn context_merges_overlaps_and_never_selects_an_unchanged_row() {
    let left = (0..20).map(|n| format!("{n}\n")).collect::<String>();
    let right = format!("extra\n{}", left.replace("5\n", "five\n"));
    let model = engine::compare([left, right], &Default::default()).unwrap();
    assert_eq!(model.changed_rows(0), [0, 6, 16]);
    let context = model.changed_rows(3);
    assert_eq!(context, (0..10).chain(13..20).collect::<Vec<_>>());
    assert_eq!(model.block_at(0), Some(0));
    assert_eq!(model.block_at(6), Some(1));
    assert_eq!(model.block_at(7), None);
    assert_eq!(model.block_at(20), None);
    let equal = engine::compare(["a".into(), "a".into()], &Default::default()).unwrap();
    assert!(equal.changed_rows(3).is_empty());
}

#[gpui_kit::test]
fn context_keyboard_selection_clears_copy_target_on_equal_rows(cx: &mut TestAppContext) {
    let (handle, page) = open(cx, fixture(80));
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| w.click("context", cx))
        .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        w.click(("row", 3usize), cx);
        assert_eq!(page.read(cx).current, Some(0));
        w.press("down", cx);
        assert_eq!(page.read(cx).current, None);
        w.press("ctrl-shift-right", cx);
        assert!(!page.read(cx).dirty());
        w.press("f7", cx);
        assert_eq!(page.read(cx).current, Some(1));
        w.press("shift-f7", cx);
        assert_eq!(page.read(cx).current, Some(0));
        w.click("different", cx);
        assert_eq!(page.read(cx).current, Some(0));
    })
    .unwrap();
}

#[gpui_kit::test]
fn gutter_copies_only_clicked_block_and_undo_restores_target(cx: &mut TestAppContext) {
    let left = "first\ncommon\nlast\n";
    let right = "old\ncommon\n";
    let (handle, page) = open(
        cx,
        engine::compare([left.into(), right.into()], &Default::default()).unwrap(),
    );
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        w.click(("block-copy", 3usize), cx);
        let editor = page.read(cx).editors[1].clone();
        assert_eq!(editor.read(cx).value().as_ref(), "old\ncommon\nlast\n");
        w.render_frame(cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        assert_eq!(editor.read(cx).value().as_ref(), right);
    })
    .unwrap();
}

#[gpui_kit::test]
fn settings_grid_opens_once_and_escape_returns_to_the_session(cx: &mut TestAppContext) {
    use super::{settings::Settings, Desktop};
    use gpui_kit::component::WindowExt;
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Settings::default());
    });
    let handle = cx.open_window(size(px(900.), px(620.)), |w, cx| {
        let desktop = cx.new(|cx| Desktop::new(vec![], w, cx));
        Root::new(desktop, w, cx)
    });
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        w.click("settings", cx);
        Settings::open(w, cx);
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        assert!(w.has_active_dialog(cx));
        let bounds = |id: &'static str| w.find(id).bounds();
        assert_eq!(bounds("light").top(), bounds("dark").top());
        assert!(bounds("light").left() < bounds("dark").left());
        assert_eq!(bounds("zh").top(), bounds("ko").top());
        assert!(bounds("zh").top() < bounds("es").top());
        assert_eq!(bounds("zh").left(), bounds("es").left());
        w.press("escape", cx);
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| assert!(!w.has_active_dialog(cx)))
        .unwrap();
}

#[gpui_kit::test]
fn new_pairs_receive_defaults_while_restored_specs_remain_unchanged(cx: &mut TestAppContext) {
    use super::{settings::Settings, Desktop};
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(
            toml::from_str::<Settings>("ignore_case = true\nignore_crlf = true").unwrap(),
        );
    });
    let handle = cx.open_window(size(px(900.), px(620.)), |w, cx| {
        let desktop = cx.new(|cx| Desktop::new(vec![Spec::default()], w, cx));
        desktop.update(cx, |d, cx| {
            d.open_pair(String::new(), String::new(), w, cx);
            assert!(!d.tabs[0].read(cx).spec.opts.ignore_case);
            assert!(d.tabs[1].read(cx).spec.opts.ignore_case);
            assert!(d.tabs[1].read(cx).spec.opts.ignore_crlf);
        });
        Root::new(desktop, w, cx)
    });
    settle(cx, handle);
}

#[gpui_kit::test]
fn open_files_waits_for_native_selection_and_cancel_adds_no_tab(cx: &mut TestAppContext) {
    use super::Desktop;
    let dir = tempfile::tempdir().unwrap();
    let paths = [dir.path().join("a.txt"), dir.path().join("b.txt")];
    for (i, p) in paths.iter().enumerate() {
        std::fs::write(p, i.to_string()).unwrap();
    }
    cx.update(gpui_kit::init);
    let mut desktop = None;
    let handle = cx.open_window(size(px(1000.), px(720.)), |w, cx| {
        let d = cx.new(|cx| Desktop::new(vec![], w, cx));
        desktop = Some(d.clone());
        Root::new(d, w, cx)
    });
    let desktop = desktop.unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        desktop.update(cx, |d, cx| {
            d.open_files(w, cx);
            assert!(d.tabs.is_empty());
            d.open_files(w, cx);
        })
    })
    .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && options.multiple && !options.directories);
        Some(paths.to_vec())
    });
    settle(cx, handle);
    assert!(!cx.did_prompt_for_paths());
    cx.update_window(handle.into(), |_, w, cx| {
        desktop.update(cx, |d, cx| {
            assert_eq!(d.tabs.len(), 1);
            assert_eq!(d.tabs[0].read(cx).model.as_ref().unwrap().changes.len(), 1);
            d.open_files(w, cx);
        })
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| None);
    settle(cx, handle);
    desktop.read_with(cx, |d, _| {
        assert!(!d.choosing);
        assert_eq!(d.tabs.len(), 1);
    });
}
