use super::{
    engine::{self, Model, Tag},
    page::Page,
    Kind, Spec,
};
use gpui_kit::{
    base::Root,
    component::input::RopeExt,
    point, px, size,
    test::{TestInput, TestWindowExt},
    AppContext, ElementInputHandler, Entity, TestAppContext, WindowHandle,
};

fn open(cx: &mut TestAppContext, model: Model) -> (WindowHandle<Root>, Entity<Page>) {
    cx.update(gpui_kit::init);
    cx.update(super::edit_menu::shortcuts);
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

pub(super) fn settle(cx: &mut TestAppContext, handle: WindowHandle<Root>) {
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
fn synchronized_panes_stop_scrolling_at_the_aligned_end(cx: &mut TestAppContext) {
    let (window, page) = open(cx, fixture(72));
    settle(cx, window);
    cx.update_window(window.into(), |_, w, cx| {
        w.scroll(
            ("input", page.read(cx).editors[1].entity_id()),
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-10000.))),
            cx,
        );
    })
    .unwrap();
    settle(cx, window);
    page.read_with(cx, |p, cx| {
        let left = p.editors[0].read(cx);
        let right = p.editors[1].read(cx);
        assert!(right.scroll_y_f64() < 0.0);
        assert!((left.scroll_y_f64() - right.scroll_y_f64()).abs() <= 1.0);
        for editor in [left, right] {
            let content_height = editor.display_map().display_row_count() as f64
                * f64::from(f32::from(editor.line_height().unwrap()));
            let height = f64::from(f32::from(editor.input_bounds().size.height));
            let content_bottom = content_height + editor.scroll_y_f64();
            assert!(
                (content_bottom - height).abs() <= 1.0,
                "content ends at {content_bottom}px in a {height}px viewport"
            );
        }
    });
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
    })
    .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
    })
    .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        let editor = &page.read(cx).editors[1];
        assert_eq!(editor.read(cx).value().as_ref(), "A🦀\n");
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-shift-z"
            } else {
                "ctrl-y"
            },
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    page.read_with(cx, |p, cx| {
        assert_eq!(
            p.editors[1].read(cx).value().as_ref(),
            "中文输入 🦀 e\u{301}"
        );
        assert!(p.dirty());
    });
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
    let before = cx
        .update_window(handle.into(), |_, window, cx| {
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
            page.read(cx).focus.clone().focus(window, cx);
            window.press(
                if cfg!(target_os = "macos") {
                    "cmd-z"
                } else {
                    "ctrl-z"
                },
                cx,
            );
            before
        })
        .unwrap();
    page.read_with(cx, |p, cx| {
        assert_eq!(p.editors[1].read(cx).value().as_ref(), before)
    });
}

#[gpui_kit::test]
fn undo_keeps_compare_layout_while_diff_updates(cx: &mut TestAppContext) {
    let original = "header\nshared\n";
    let edited = "edited header\nshared\n";
    let (handle, page) = open(
        cx,
        engine::compare(
            ["header\nleft-only\nshared\n".into(), original.into()],
            &Default::default(),
        )
        .unwrap(),
    );
    settle(cx, handle);
    let (editor, bounds) = cx
        .update_window(handle.into(), |_, w, cx| {
            let editor = page.read(cx).editors[1].clone();
            editor.update(cx, |s, cx| s.focus(w, cx));
            w.render_frame(cx);
            let bounds = editor.read(cx).input_bounds();
            TestInput::new(ElementInputHandler::new(bounds, editor.clone()), w)
                .commit_text("edited ", cx);
            (editor, bounds)
        })
        .unwrap();
    settle(cx, handle);
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(240));
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        assert_eq!(page.read(cx).model.as_ref().unwrap().text[1], edited);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
    })
    .unwrap();

    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        let state = editor.read(cx);
        assert_eq!(state.value().as_ref(), original);
        assert_eq!(page.read(cx).model.as_ref().unwrap().text[1], edited);
        assert_eq!(state.input_bounds(), bounds);
        assert_eq!(state.display_map().buffer_line_to_display_row(1), 2);
    })
    .unwrap();

    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(240));
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        assert_eq!(page.read(cx).model.as_ref().unwrap().text[1], original);
        assert_eq!(editor.read(cx).input_bounds(), bounds);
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
    })
    .unwrap();
    page.read_with(cx, |p, cx| {
        assert_eq!(p.editors[1].read(cx).value().as_ref(), "甲\n尾")
    });
}
#[gpui_kit::test]
fn comparison_undo_and_redo_follow_edits_across_both_panes(cx: &mut TestAppContext) {
    use gpui_kit::component::input::{Redo, Undo};

    let (left, right) = ("共同行\n左侧内容\n结尾", "共同行\n右侧内容\n结尾");
    let model = engine::compare([left.into(), right.into()], &Default::default()).unwrap();
    let (window, page) = open(cx, model);
    settle(cx, window);
    let step = |cx: &mut TestAppContext, action: Box<dyn gpui_kit::Action>| {
        cx.update_window(window.into(), |_, w, cx| w.dispatch_action(action, cx))
            .unwrap();
        settle(cx, window);
    };
    let contents = |cx: &mut TestAppContext| {
        page.read_with(cx, |p, cx| p.editors.each_ref().map(|e| e.read(cx).value()))
    };
    cx.update_window(window.into(), |_, w, cx| {
        w.click(("block-copy", 1usize), cx)
    })
    .unwrap();
    settle(cx, window);
    assert_eq!(contents(cx).each_ref().map(|s| s.as_ref()), [left, left]);

    cx.update_window(window.into(), |_, w, cx| {
        let editor = page.read(cx).editors[0].clone();
        editor.update(cx, |s, cx| {
            s.set_cursor_position(gpui_kit::component::input::Position::new(0, 0), w, cx);
        });
        w.render_frame(cx);
        let bounds = editor.read(cx).input_bounds();
        TestInput::new(ElementInputHandler::new(bounds, editor), w).commit_text("追加", cx);
    })
    .unwrap();
    settle(cx, window);
    let edited = format!("追加{left}");
    assert_eq!(
        contents(cx).each_ref().map(|s| s.as_ref()),
        [edited.as_str(), left]
    );

    step(cx, Box::new(Undo));
    assert_eq!(contents(cx).each_ref().map(|s| s.as_ref()), [left, left]);
    cx.update_window(window.into(), |_, w, cx| {
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
    })
    .unwrap();
    settle(cx, window);
    assert_eq!(contents(cx).each_ref().map(|s| s.as_ref()), [left, right]);
    step(cx, Box::new(Redo));
    assert_eq!(contents(cx).each_ref().map(|s| s.as_ref()), [left, left]);
    step(cx, Box::new(Redo));
    assert_eq!(
        contents(cx).each_ref().map(|s| s.as_ref()),
        [edited.as_str(), left]
    );

    step(cx, Box::new(Undo));
    step(cx, Box::new(Undo));
    assert_eq!(contents(cx).each_ref().map(|s| s.as_ref()), [left, right]);
    cx.update_window(window.into(), |_, w, cx| {
        let editor = page.read(cx).editors[0].clone();
        editor.update(cx, |s, cx| {
            s.set_cursor_position(gpui_kit::component::input::Position::new(0, 0), w, cx);
        });
        w.render_frame(cx);
        w.input("新", cx);
    })
    .unwrap();
    settle(cx, window);
    step(cx, Box::new(Redo));
    assert_eq!(
        contents(cx).each_ref().map(|s| s.as_ref()),
        [format!("新{left}").as_str(), right]
    );

    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(240));
    settle(cx, window);
    cx.update_window(window.into(), |_, w, cx| w.click("different", cx))
        .unwrap();
    settle(cx, window);
    step(cx, Box::new(Undo));
    assert_eq!(contents(cx).each_ref().map(|s| s.as_ref()), [left, right]);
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
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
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
    let workspace = toml::to_string(&super::Workspace {
        main: vec![s].into(),
        ..Default::default()
    })
    .unwrap();
    let tabs = toml::from_str::<super::Workspace>(&workspace)
        .unwrap()
        .main
        .tabs;
    assert_eq!(tabs[0].read_bytes(0).unwrap(), "归档中的文本\n".as_bytes());
    assert!(tabs[0].read_bytes(1).unwrap().is_empty());
    let original = blake3::hash(&tabs[0].read_bytes(0).unwrap());
    let new = b"updated\n";
    assert_eq!(
        tabs[0].write_member(0, original, new).unwrap(),
        blake3::hash(new)
    );
    assert!(tabs[0].write_member(0, original, b"stale").is_err());
    assert_eq!(tabs[0].read_bytes(0).unwrap(), new);
    let mut unsafe_spec = tabs[0].clone();
    unsafe_spec.member[0] = "../other.txt".into();
    assert!(unsafe_spec.write_member(0, original, b"bad").is_err());
}

#[test]
#[ignore = "requires a loopback HTTP listener"]
fn webdav_member_save_checks_contents_before_and_after_put() {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let spec = Spec {
        left: format!("webdav://{}/folder", listener.local_addr().unwrap()),
        member: ["data.txt".into(), String::new()],
        ..Default::default()
    };
    let server = std::thread::spawn(move || {
        let mut data = b"old".to_vec();
        for method in ["GET", "PUT", "GET", "GET"] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut head = String::new();
            reader.read_line(&mut head).unwrap();
            assert!(
                head.starts_with(&format!("{method} /folder/data.txt ")),
                "{head}"
            );
            let mut size = 0;
            loop {
                let mut header = String::new();
                assert!(reader.read_line(&mut header).unwrap() > 0);
                if header == "\r\n" {
                    break;
                }
                if let Some(s) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    size = s.trim().parse::<usize>().unwrap();
                }
            }
            if method == "PUT" {
                data.resize(size, 0);
                reader.read_exact(&mut data).unwrap();
                assert_eq!(data, b"edited");
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                data.len()
            )
            .unwrap();
            stream.write_all(&data).unwrap();
        }
        data
    });
    let original = blake3::hash(b"old");
    assert_eq!(
        spec.write_member(0, original, b"edited").unwrap(),
        blake3::hash(b"edited")
    );
    assert!(spec.write_member(0, original, b"stale").is_err());
    assert_eq!(server.join().unwrap(), b"edited");
}

#[test]
fn manual_anchors_force_alignment_without_changing_text() {
    let [l, r] = [
        "start\nL\nanchor\ntail\n",
        "start\nR\nextra\nanchor!\ntail\n",
    ]
    .map(str::to_owned);
    let result = engine::compare_aligned(
        [l.clone(), r.clone()],
        &Default::default(),
        &[[2, 3]],
        &[],
        &Default::default(),
        [""; 2],
    )
    .unwrap();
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
    let (rows, _) = tables.rows(Some("id"), &Default::default());
    assert_eq!(rows[1].tag, engine::Tag::Equal);
    assert_eq!(tables.row_indices(1), [Some(0), Some(1)]);
    tables.tables[0].rows.sort();
    let (rows, _) = tables.rows(Some("id"), &Default::default());
    assert_eq!(tables.row_indices(1), [Some(0), Some(0)]);
    assert_eq!(rows[1].tag, engine::Tag::Replace);
}

#[test]
fn table_rules_match_reordered_keys_and_apply_numeric_tolerance() {
    let dir = tempfile::tempdir().unwrap();
    let [l, r] = ["a.csv", "b.csv"].map(|f| dir.path().join(f));
    std::fs::write(&l, "id,value,stamp\n1,1.0,old\n2,10.0,old\n").unwrap();
    std::fs::write(&r, "stamp,amount,key\nnew,12,2\nnew,1.02,1\n").unwrap();
    let spec = Spec::pair(l.display().to_string(), r.display().to_string());
    let mut table = super::formats::TableFiles::load(&spec).unwrap();
    let rules = super::formats::TableRules {
        mapping: vec![
            ["id".into(), "key".into()],
            ["value".into(), "amount".into()],
        ],
        ignored: vec!["stamp".into()],
        tolerance: Some(0.05),
        ..Default::default()
    };
    let (rows, _) = table.rows(Some("id"), &rules);
    assert_eq!(
        table.display_columns(),
        [[Some(0), Some(2)], [Some(1), Some(1)], [Some(2), Some(0)]]
    );
    assert_eq!(table.row_indices(1), [Some(0), Some(1)]);
    assert_eq!(table.row_indices(2), [Some(1), Some(0)]);
    assert_eq!(rows[0].tag, engine::Tag::Equal);
    assert_eq!(rows[1].tag, engine::Tag::Equal);
    assert_eq!(rows[2].tag, engine::Tag::Replace);
    assert_eq!(table.matching_column(1, 2), Some(0));
    assert!(table.serialize(1).starts_with("stamp,amount,key\n"));
}

#[test]
fn table_name_alignment_folds_only_unambiguous_names() {
    let dir = tempfile::tempdir().unwrap();
    let [l, r] = ["a.csv", "b.csv"].map(|f| dir.path().join(f));
    std::fs::write(&l, "Order ID,Price,ab,A B\n1,12,x,y\n").unwrap();
    std::fs::write(&r, "PRICE,orderid,AB,A B\n12,1,x,y\n").unwrap();
    let spec = Spec::pair(l.display().to_string(), r.display().to_string());
    let mut table = super::formats::TableFiles::load(&spec).unwrap();
    let rules = super::formats::TableRules {
        by_name: true,
        ..Default::default()
    };
    assert!(!table.equivalent(Some("Order ID"), &rules));
    assert_eq!(
        table.display_columns(),
        [
            [Some(0), Some(1)],
            [Some(1), Some(0)],
            [Some(2), None],
            [Some(3), Some(3)],
            [None, Some(2)]
        ]
    );
    let explicit = super::formats::TableRules {
        mapping: vec![["ab".into(), "AB".into()]],
        ..rules
    };
    assert!(table.equivalent(Some("Order ID"), &explicit));
}

#[test]
fn table_date_tolerance_handles_time_zones_and_keeps_numeric_values_distinct() {
    let dir = tempfile::tempdir().unwrap();
    let [left, right] = ["a.csv", "b.csv"].map(|file| dir.path().join(file));
    std::fs::write(
        &left,
        "id,time,value\n1,2026-12-22T09:00:00+08:00,1\n2,2026-12-22,200\n",
    )
    .unwrap();
    std::fs::write(
        &right,
        "id,time,value\n1,2026-12-22T01:00:01Z,1\n2,2026-12-23,201\n",
    )
    .unwrap();
    let mut table = super::formats::TableFiles::load(&Spec::pair(
        left.display().to_string(),
        right.display().to_string(),
    ))
    .unwrap();
    let rules = super::formats::TableRules {
        date_tolerance_seconds: Some(2),
        ..Default::default()
    };
    let (rows, _) = table.rows(Some("id"), &rules);
    assert_eq!(rows[1].tag, Tag::Equal);
    assert_eq!(rows[2].tag, Tag::Replace);
    assert_eq!(table.aligned[1].changed_cols, [1, 2]);
}

#[test]
fn desktop_directory_excludes_its_own_backup_store() {
    let tmp = tempfile::tempdir().unwrap();
    let [left, right] = ["left", "right"].map(|name| tmp.path().join(name));
    let store = left.join("user[1]").join(".duetdiff-backups");
    std::fs::create_dir_all(&store).unwrap();
    std::fs::create_dir(&right).unwrap();
    std::fs::write(store.join("private"), "original").unwrap();
    std::fs::write(left.join("public"), "new").unwrap();
    let mut spec = Spec::pair(left.display().to_string(), right.display().to_string());
    spec.protection.backup_dir = Some(store);
    let data = super::grid::Data::load(&spec).unwrap().directory.unwrap();
    assert_eq!(data.entries.len(), 1);
    assert_eq!(data.entries[0].rel, "public");
    let (plan, _) = spec.sync_preview().unwrap();
    assert!(plan.iter().all(|op| op.rel() == "public"));
}

#[test]
fn directory_rules_match_wildcards_and_use_text_importance() {
    let tmp = tempfile::tempdir().unwrap();
    let [left, right] = ["left", "right"].map(|name| tmp.path().join(name));
    std::fs::create_dir(&left).unwrap();
    std::fs::create_dir(&right).unwrap();
    std::fs::write(left.join("old_code.rs"), "let n = 1; // previous\n").unwrap();
    std::fs::write(right.join("new_code.rs"), "let n = 1; // updated\n").unwrap();
    std::fs::write(left.join("real.rs"), "let n = 1;\n").unwrap();
    std::fs::write(right.join("real.rs"), "let n = 2;\n").unwrap();
    let mut spec = Spec::pair(left.display().to_string(), right.display().to_string());
    spec.dir_text_rules = true;
    spec.importance.comments = true;
    spec.folder.names = vec![["old_*".into(), "new_*".into()]];
    let data = super::grid::Data::load(&spec).unwrap().directory.unwrap();
    assert_eq!(data.stats.same, 1);
    assert_eq!(data.stats.differ, 1);
    assert_eq!(data.entries[0].paired_right.as_deref(), Some("new_code.rs"));
}

#[test]
fn folder_merge_preserves_common_files_and_refuses_in_place_conflicts() {
    let tmp = tempfile::tempdir().unwrap();
    let [base, left, right, out] =
        ["base", "left", "right", "out"].map(|name| tmp.path().join(name));
    for root in [&base, &left, &right] {
        std::fs::create_dir(root).unwrap();
        std::fs::write(root.join("shared"), "unchanged").unwrap();
    }
    std::fs::write(base.join("deleted"), "deleted by both").unwrap();
    std::fs::write(left.join("only-left"), "left").unwrap();
    std::fs::write(right.join("only-right"), "right").unwrap();
    std::fs::write(left.join("conflict"), "version one").unwrap();
    std::fs::write(right.join("conflict"), "version two").unwrap();
    let mut spec = Spec {
        kind: Kind::FolderMerge,
        left: left.display().to_string(),
        right: right.display().to_string(),
        out: left.display().to_string(),
        ..Default::default()
    };
    let mut plan = super::grid::Data::load(&spec).unwrap().plan.unwrap();
    assert!(super::grid::Data::execute(&spec, &plan).is_err());
    assert!(!left.join("only-right").exists());
    let conflict = plan.iter_mut().find(|item| item.rel == "conflict").unwrap();
    conflict.from = Some("right".into());
    conflict.conflicted = false;
    assert_eq!(super::grid::Data::execute(&spec, &plan).unwrap(), 0);
    assert_eq!(
        std::fs::read_to_string(left.join("conflict")).unwrap(),
        "version two"
    );
    assert_eq!(
        std::fs::read_to_string(left.join("only-right")).unwrap(),
        "right"
    );
    spec.base = base.display().to_string();
    spec.out = out.display().to_string();
    let plan = super::grid::Data::load(&spec).unwrap().plan.unwrap();
    assert_eq!(super::grid::Data::execute(&spec, &plan).unwrap(), 0);
    assert_eq!(
        std::fs::read_to_string(out.join("shared")).unwrap(),
        "unchanged"
    );
    assert!(!out.join("deleted").exists());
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
    assert!(write_hex(&mut hex, 0, &p, true, &Default::default()).is_err());
    assert_eq!(std::fs::read(p).unwrap(), b"external");
}

#[gpui_kit::test]
fn folder_pairing_keeps_both_real_paths_and_can_be_removed(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let [left, right] = ["left", "right"].map(|v| root.path().join(v));
    std::fs::create_dir(&left).unwrap();
    std::fs::create_dir(&right).unwrap();
    std::fs::write(left.join("original.txt"), "left\n").unwrap();
    std::fs::write(right.join("renamed.txt"), "right\n").unwrap();
    let (handle, page) = open_spec(
        cx,
        Spec::pair(left.display().to_string(), right.display().to_string()),
    );
    cx.update_window(handle.into(), |_, w, cx| {
        w.click("rules", cx);
        w.click(("row", 0usize), cx);
        w.click_with_modifiers(
            ("row", 1usize),
            gpui_kit::Modifiers {
                shift: true,
                ..Default::default()
            },
            cx,
        );
        w.click("pair-files", cx);
    })
    .unwrap();
    settle(cx, handle);
    page.read_with(cx, |p, _| {
        let session = p.spec.session(false, None).unwrap();
        assert_eq!(
            Spec::from_session(session).folder.pairs,
            [["original.txt", "renamed.txt"]]
        );
    });
    let mut opened = None;
    cx.update_window(handle.into(), |_, w, cx| {
        let received = std::rc::Rc::new(std::cell::RefCell::new(None));
        let capture = received.clone();
        let subscription = cx.subscribe(&page, move |_, s: &Spec, _| {
            *capture.borrow_mut() = Some(s.clone())
        });
        w.double_click(("row", 0usize), cx);
        opened = Some((received, subscription));
    })
    .unwrap();
    let (received, _subscription) = opened.unwrap();
    assert_eq!(
        received.borrow().as_ref().unwrap().paths(),
        [
            left.join("original.txt").to_str().unwrap(),
            right.join("renamed.txt").to_str().unwrap()
        ]
    );
    cx.update_window(handle.into(), |_, w, cx| {
        w.click("rules", cx);
        w.click(("row", 0usize), cx);
        w.click("unpair-files", cx);
    })
    .unwrap();
    settle(cx, handle);
    page.read_with(cx, |p, _| assert!(p.spec.folder.pairs.is_empty()));
}

#[gpui_kit::test]
fn hex_content_alignment_keeps_real_offsets_and_copy_history(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let [left, right] = ["left.bin", "right.bin"].map(|name| dir.path().join(name));
    let original: Vec<u8> = (0..64).collect();
    let mut changed = vec![0xff];
    changed.extend_from_slice(&original[..20]);
    changed.extend_from_slice(&original[21..]);
    changed.push(0xfe);
    std::fs::write(&left, &original).unwrap();
    std::fs::write(&right, &changed).unwrap();
    let (handle, page) = open_spec(
        cx,
        Spec {
            kind: super::Kind::Hex,
            left: left.display().to_string(),
            right: right.display().to_string(),
            ..Default::default()
        },
    );
    cx.update_window(handle.into(), |_, w, cx| {
        w.click("advanced-tools", cx);
        w.click("hex-align", cx);
        let p = page.read(cx);
        let saved = p.spec.clone();
        let session = saved.session(false, None).unwrap();
        assert!(Spec::from_session(session).hex_align);
        w.click("different", cx);
        w.click(("row", 0usize), cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        w.press("ctrl-shift-right", cx);
    })
    .unwrap();
    cx.update_window(handle.into(), |_, w, cx| {
        let undo = if cfg!(target_os = "macos") {
            "cmd-z"
        } else {
            "ctrl-z"
        };
        let redo = if cfg!(target_os = "macos") {
            "cmd-shift-z"
        } else {
            "ctrl-y"
        };
        assert!(page.read(cx).dirty());
        w.click("all", cx);
        w.press(undo, cx);
        assert!(!page.read(cx).dirty());
        w.press(redo, cx);
        w.click(("save", 1usize), cx);
    })
    .unwrap();
    assert_eq!(std::fs::read(right).unwrap(), original);
}

#[gpui_kit::test]
fn text_importance_distinguishes_comment_and_code_changes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let [left, right] = ["left.rs", "right.rs"].map(|name| dir.path().join(name));
    let left_text = "let a = 1; // 旧\nlet b = 2; /* old */\nlet url = \"https://a\";\n";
    let right_text = "let a = 1; // 新\nlet b = 3; /* new */\nlet url = \"https://b\";\n";
    std::fs::write(&left, left_text).unwrap();
    std::fs::write(&right, right_text).unwrap();
    let (handle, page) = open_spec(
        cx,
        Spec::pair(left.display().to_string(), right.display().to_string()),
    );
    cx.update_window(handle.into(), |_, w, cx| {
        w.click("rules", cx);
        w.click("ignore-comments", cx);
    })
    .unwrap();
    settle(cx, handle);
    page.read_with(cx, |p, _| {
        let model = p.model.as_ref().unwrap();
        assert_eq!(model.changed_rows(0), [1, 2]);
        assert_eq!(model.unimportant[0], [true, true, false]);
        assert_eq!(
            model.highlights[0]
                .iter()
                .map(|r| &left_text[r.clone()])
                .collect::<Vec<_>>(),
            ["2", "a"]
        );
        assert!(!p.dirty());
        let session = p.spec.session(false, None).unwrap();
        assert!(Spec::from_session(session).importance.comments);
    });
    cx.update_window(handle.into(), |_, w, cx| w.click("hide-unimportant", cx))
        .unwrap();
    settle(cx, handle);
    page.read_with(cx, |p, _| {
        assert!(p.model.as_ref().unwrap().hide_unimportant)
    });
}

#[test]
fn text_importance_maps_inline_regex_to_original_utf8_ranges() {
    let spec = Spec {
        importance: super::importance::Importance {
            pattern: r"\[编号:\d+\]".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let model = engine::compare_aligned(
        ["🦀[编号:123]旧\n".into(), "🦀[编号:4]新\n".into()],
        &spec.opts,
        &[],
        &spec.replacements,
        &spec.importance,
        spec.paths(),
    )
    .unwrap();
    for (side, expected) in ["旧", "新"].into_iter().enumerate() {
        let range = model.highlights[side].first().unwrap().clone();
        assert_eq!(&model.text[side][range], expected);
        assert!(model.unimportant[side][0]);
    }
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

pub(super) fn open_spec(cx: &mut TestAppContext, spec: Spec) -> (WindowHandle<Root>, Entity<Page>) {
    cx.update(gpui_kit::init);
    cx.update(super::edit_menu::shortcuts);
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
fn gutter_copy_keeps_panes_aligned_and_is_undoable(cx: &mut TestAppContext) {
    let left = "first\ncommon\ninserted\nend\n";
    let right = "old\ncommon\nend\n";
    let (handle, page) = open(
        cx,
        engine::compare([left.into(), right.into()], &Default::default()).unwrap(),
    );
    settle(cx, handle);
    let bounds = cx
        .update_window(handle.into(), |_, w, cx| {
            let [left, right] = page.read(cx).editors.each_ref().map(|e| e.read(cx));
            let bounds = [left.input_bounds(), right.input_bounds()];
            w.click(("block-copy", 3usize), cx);
            w.render_frame(cx);
            let p = page.read(cx);
            let [left, right] = p.editors.each_ref().map(|e| e.read(cx));
            assert_eq!([left.input_bounds(), right.input_bounds()], bounds);
            assert_eq!(right.text(), p.model.as_ref().unwrap().text[1].as_str());
            assert_eq!(
                left.display_map().buffer_line_to_display_row(3),
                right
                    .display_map()
                    .buffer_line_to_display_row(right.text().lines_len() - 2),
            );
            bounds
        })
        .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        let p = page.read(cx);
        assert_eq!(
            p.editors.each_ref().map(|e| e.read(cx).input_bounds()),
            bounds
        );
        assert_eq!(p.model.as_ref().unwrap().changes.len(), 1);
        let editor = p.editors[1].clone();
        assert_eq!(
            editor.read(cx).value().as_ref(),
            "old\ncommon\ninserted\nend\n"
        );
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
    })
    .unwrap();
    page.read_with(cx, |p, cx| {
        assert_eq!(p.editors[1].read(cx).value().as_ref(), right)
    });
}

#[gpui_kit::test]
fn settings_window_opens_once_searches_and_remembers_category(cx: &mut TestAppContext) {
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
    cx.update_window(handle.into(), |_, w, cx| assert!(!w.has_active_dialog(cx)))
        .unwrap();
    assert_eq!(cx.windows().len(), 2);
    let prefs = cx
        .windows()
        .into_iter()
        .find(|h| *h != handle.into())
        .unwrap()
        .downcast::<Root>()
        .unwrap();
    settle(cx, prefs);
    cx.update_window(prefs.into(), |_, w, cx| {
        w.click("palette", cx);
    })
    .unwrap();
    settle(cx, prefs);
    cx.update_window(prefs.into(), |_, w, cx| {
        let bounds = |id: &'static str| w.find(id).bounds();
        assert!(bounds("palette").right() < bounds("light").left());
        assert_eq!(bounds("light").top(), bounds("dark").top());
        assert!(bounds("light").left() < bounds("dark").left());
        assert_eq!(bounds("zh").top(), bounds("ko").top());
        assert!(bounds("zh").top() < bounds("es").top());
        assert_eq!(bounds("zh").left(), bounds("es").left());
        w.press("down", cx);
    })
    .unwrap();
    settle(cx, prefs);
    cx.update_window(prefs.into(), |_, w, cx| {
        w.press("up", cx);
        w.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.windows(), vec![handle.into()]);
    cx.update_window(handle.into(), |_, w, cx| Settings::open(w, cx))
        .unwrap();
    cx.run_until_parked();
    let again = cx
        .windows()
        .into_iter()
        .find(|h| *h != handle.into())
        .unwrap()
        .downcast::<Root>()
        .unwrap();
    settle(cx, again);
    cx.update_window(again.into(), |_, w, cx| {
        assert!(w.find("light").bounds().size.width > px(40.));
        w.input("CRLF", cx);
    })
    .unwrap();
    settle(cx, again);
    cx.update_window(again.into(), |_, w, cx| {
        assert!(w.find("list-filter").bounds().size.width > px(40.));
        assert!(w.find(("preference", 3usize)).bounds().size.width > px(10.));
        w.press("escape", cx);
    })
    .unwrap();
    settle(cx, again);
    cx.update_window(again.into(), |_, w, cx| {
        assert!(w.find("palette").bounds().size.width > px(40.));
        w.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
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
    use super::{tr, Desktop, Kind, OperatingSystem, PlatformInfo, PlatformTarget, SharedString};
    cx.set_platform_info(PlatformInfo {
        os: OperatingSystem::Windows,
        target: PlatformTarget::Native,
    });
    let menu = |label| SharedString::from(format!("application-menu:{}", tr(label)));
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
        for label in ["会话", "文件", "搜索", "窗口"] {
            w.find(menu(label));
        }
        for label in ["编辑", "比较", "视图"] {
            assert!(w.try_find(menu(label)).is_none());
        }
        w.click(menu("文件"), cx);
        w.press("down", cx);
        w.press("enter", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.update_window(handle.into(), |_, w, cx| {
        desktop.update(cx, |d, cx| {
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
        for label in ["编辑", "比较", "视图"] {
            w.find(menu(label));
        }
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
    cx.update_window(handle.into(), |_, w, cx| {
        desktop.update(cx, |d, cx| d.select(None, w, cx));
        w.render_frame(cx);
        assert!(w.try_find(menu("编辑")).is_none());
        w.click(menu("搜索"), cx);
        w.press("down", cx);
        w.press("enter", cx);
    })
    .unwrap();
    desktop.read_with(cx, |d, cx| {
        let active = d.active.unwrap();
        assert_eq!(d.tabs[active].read(cx).spec.kind, Kind::FindFiles);
    });
}

#[gpui_kit::test]
fn copy_navigation_respects_boundaries_and_waits_for_the_new_model(cx: &mut TestAppContext) {
    use super::settings::Settings;
    cx.update(|cx| {
        cx.set_global(
            toml::from_str::<Settings>(
                "first_diff=true\nadvance_after_copy=true\nstop_at_end=true\ncontext_lines=1",
            )
            .unwrap(),
        )
    });
    let (handle, page) = open_spec(
        cx,
        Spec {
            initial_text: Some([
                "a\nL\nb\nc\nd\nL2\ne\n".into(),
                "a\nR\nb\nc\nd\nR2\ne\n".into(),
            ]),
            ..Default::default()
        },
    );
    cx.update_window(handle.into(), |_, w, cx| {
        assert_eq!(page.read(cx).current, Some(0));
        w.press("shift-f7", cx);
        assert_eq!(page.read(cx).current, Some(0));
        w.click("context", cx);
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        w.click(("row", 1usize), cx);
        assert_eq!(page.read(cx).current, Some(0));
        w.click("to-right", cx);
    })
    .unwrap();
    cx.run_until_parked();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        let p = page.read(cx);
        assert_eq!(p.model.as_ref().unwrap().changes.len(), 1);
        assert_eq!(p.current, Some(0));
        assert_eq!(p.model.as_ref().unwrap().changes[0].row, 5);
        assert!(p.dirty());
        w.press("f7", cx);
        assert_eq!(page.read(cx).current, Some(0));
        w.click("to-right", cx);
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        let p = page.read(cx);
        assert_eq!(p.current, None);
        assert!(p.model.as_ref().unwrap().changes.is_empty());
        let editor = p.editors[1].clone();
        assert_eq!(editor.read(cx).value().as_ref(), "a\nL\nb\nc\nd\nL2\ne\n");
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
    })
    .unwrap();
    page.read_with(cx, |p, cx| {
        assert_eq!(
            p.editors[1].read(cx).value().as_ref(),
            "a\nL\nb\nc\nd\nR2\ne\n"
        );
    });
}

#[gpui_kit::test]
fn session_rule_recompares_unsaved_text_without_changing_defaults(cx: &mut TestAppContext) {
    use super::settings::Settings;
    cx.update(|cx| cx.set_global(Settings::default()));
    let (handle, page) = open_spec(
        cx,
        Spec {
            initial_text: Some(["Alpha\n".into(), "alpha\n".into()]),
            ..Default::default()
        },
    );
    cx.update_window(handle.into(), |_, w, cx| {
        let editor = page.read(cx).editors[1].clone();
        editor.update(cx, |s, cx| s.focus(w, cx));
        w.render_frame(cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        w.input("ALPHA\n", cx);
        w.click("rules", cx);
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        w.click(("session-rule", 2usize), cx)
    })
    .unwrap();
    settle(cx, handle);
    page.read_with(cx, |p, cx| {
        assert!(p.spec.opts.ignore_case);
        assert_eq!(p.editors[1].read(cx).value().as_ref(), "ALPHA\n");
        assert!(p.dirty());
        assert!(p.model.as_ref().unwrap().changes.is_empty());
        let mut fresh = Spec::default();
        cx.global::<Settings>().apply_defaults(&mut fresh);
        assert!(!fresh.opts.ignore_case);
    });
}

#[gpui_kit::test]
fn adjacent_tabs_keep_the_same_editor_when_reordered(cx: &mut TestAppContext) {
    use super::{settings::Settings, Desktop, Kind};
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(toml::from_str::<Settings>("adjacent_tabs=true").unwrap());
    });
    let handle = cx.open_window(size(px(980.), px(660.)), |w, cx| {
        let desktop = cx.new(|cx| {
            Desktop::new(
                vec![
                    Spec::default(),
                    Spec {
                        kind: Kind::Dir,
                        ..Default::default()
                    },
                ],
                w,
                cx,
            )
        });
        Root::new(desktop, w, cx)
    });
    settle(cx, handle);
    cx.update_window(handle.into(), |root, w, cx| {
        let desktop = root
            .downcast::<Root>()
            .unwrap()
            .read(cx)
            .view()
            .clone()
            .downcast::<Desktop>()
            .unwrap();
        desktop.update(cx, |d, cx| {
            let first = d.tabs[0].clone();
            d.select(None, w, cx);
            d.cycle_tab(true, w, cx);
            assert_eq!(d.active, Some(0));
            d.choose(Kind::Hex, w, cx);
            assert_eq!(d.active, Some(1));
            assert_eq!(d.tabs[2].read(cx).spec.kind, Kind::Dir);
            d.reorder(&first, 2, w, cx);
            assert_eq!(d.tabs[2], first);
            assert_eq!(d.active, Some(2));
            d.close_others(2, w, cx);
            assert_eq!(d.tabs, [first]);
            assert_eq!(d.active, Some(0));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn repeat_search_shortcuts_follow_matches_instead_of_differences(cx: &mut TestAppContext) {
    let (handle, page) = open_spec(
        cx,
        Spec {
            initial_text: Some(["one two one".into(), "other".into()]),
            ..Default::default()
        },
    );
    cx.update_window(handle.into(), |_, w, cx| w.click("find", cx))
        .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        w.input("one", cx);
        w.press("enter", cx);
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, w, cx| {
        let editor = page.read(cx).editors[0].clone();
        assert_eq!(editor.read(cx).selected_range(), 0..3);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-g"
            } else {
                "ctrl-g"
            },
            cx,
        );
        assert_eq!(editor.read(cx).selected_range(), 8..11);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-shift-g"
            } else {
                "ctrl-shift-g"
            },
            cx,
        );
        assert_eq!(editor.read(cx).selected_range(), 0..3);
    })
    .unwrap();
}

#[test]
fn startup_workspace_retains_its_rules_and_explicit_paths_take_priority() {
    use super::{settings::Settings, GuiArgs, Kind};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("startup.toml");
    std::fs::write(
        &path,
        "[[tabs]]\nkind='dir'\nleft='a'\nright='b'\ncompare_content=true",
    )
    .unwrap();
    let settings: Settings = toml::from_str(&format!(
        "startup_workspace='{}'\nignore_case=true\nquick_compare=true\nlegacy_field=42",
        path.display()
    ))
    .unwrap();
    let tabs = settings
        .initial_workspace(&GuiArgs::default())
        .unwrap()
        .main
        .tabs;
    assert_eq!(tabs[0].kind, Kind::Dir);
    assert_eq!(tabs[0].compare_content, Some(true));
    assert!(!tabs[0].opts.ignore_case);
    let args = GuiArgs {
        left: Some("file.txt".into()),
        right: Some("file2.txt".into()),
        ..Default::default()
    };
    let tabs = settings.initial_workspace(&args).unwrap().main.tabs;
    assert_eq!(tabs[0].kind, Kind::Diff);
    assert!(tabs[0].opts.ignore_case);
    assert!(toml::to_string(&settings)
        .unwrap()
        .contains("legacy_field = 42"));
    let settings: Settings =
        toml::from_str("startup='dir'\nquick_compare=true\ndetect_moves=true").unwrap();
    let tabs = settings
        .initial_workspace(&GuiArgs::default())
        .unwrap()
        .main
        .tabs;
    assert_eq!(tabs[0].compare_content, Some(false));
    assert_eq!(tabs[0].detect_moves, Some(true));
}

#[gpui_kit::test]
fn workspace_roundtrips_window_groups_tab_order_and_active_page(cx: &mut TestAppContext) {
    use super::{settings::Settings, windows, Desktop, Kind, Workspace, WorkspaceWindow};
    use gpui_kit::TaskExt;

    let workspace = Workspace {
        main: WorkspaceWindow {
            tabs: vec![
                Spec {
                    kind: Kind::Dir,
                    ..Default::default()
                },
                Spec {
                    kind: Kind::Csv,
                    ..Default::default()
                },
            ],
            active: Some(0),
            home: false,
        },
        windows: vec![WorkspaceWindow {
            tabs: vec![Spec {
                kind: Kind::Hex,
                ..Default::default()
            }],
            home: true,
            ..Default::default()
        }],
    };
    let serialized = toml::to_string_pretty(&workspace).unwrap();
    let restored = toml::from_str::<Workspace>(&serialized).unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(toml::from_str::<Settings>("adjacent_tabs=true").unwrap());
        windows::open_workspace_window(restored.main, cx).detach_and_log_err(cx);
    });
    cx.run_until_parked();
    let [main] = cx.windows().try_into().unwrap();
    cx.update(|cx| windows::restore_peers(restored.windows, main, cx));
    cx.run_until_parked();
    cx.update_window(main, |root, _, cx| {
        let root = root.downcast::<Root>().unwrap();
        let desktop = root.read(cx).view().clone().downcast::<Desktop>().unwrap();
        let main = desktop.read(cx).snapshot(cx);
        assert_eq!(main.active, Some(0));
        assert_eq!(
            main.tabs.iter().map(|s| s.kind).collect::<Vec<_>>(),
            [Kind::Dir, Kind::Csv]
        );
    })
    .unwrap();
    cx.update(|cx| {
        let peers = windows::workspace_peers(main, cx);
        assert_eq!(peers.len(), 1);
        assert!(peers[0].home);
        assert_eq!(peers[0].tabs[0].kind, Kind::Hex);
    });
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn finder_file_urls_open_a_pair_of_read_only_documents(cx: &mut TestAppContext) {
    use super::{file_url_paths, settings::Settings, windows, Desktop};
    use gpui_kit::TaskExt;

    let tmp = tempfile::tempdir().unwrap();
    let urls = ["左 doc.rtf", "右 doc.rtf"]
        .into_iter()
        .zip(["Left", "Right"])
        .map(|(file, text)| {
            let path = tmp.path().join(file);
            std::fs::write(&path, format!("{{\\rtf1\\ansi {text}}}")).unwrap();
            url::Url::from_file_path(path).unwrap().to_string()
        })
        .chain(["https://example.invalid/path".into()])
        .collect::<Vec<_>>();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Settings::default());
        windows::open_desktop(vec![], cx).detach_and_log_err(cx);
    });
    cx.run_until_parked();
    cx.update(|cx| windows::open_external(file_url_paths(&urls), cx));
    let [handle] = cx.windows().try_into().unwrap();
    let handle = handle.downcast::<Root>().unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |root, _, cx| {
        let root = root.downcast::<Root>().unwrap();
        let desktop = root.read(cx).view().clone().downcast::<Desktop>().unwrap();
        let [page] = desktop.read(cx).tabs.as_slice() else {
            panic!("expected a comparison tab")
        };
        let page = page.read(cx);
        assert_eq!(page.model.as_ref().unwrap().text, ["Left", "Right"]);
        assert!(!page.dirty());
    })
    .unwrap();
}

#[gpui_kit::test]
fn custom_shortcuts_bind_unassigned_keys_and_preserve_defaults(cx: &mut TestAppContext) {
    use super::{settings::Settings, NextDiff, PreviousDiff};
    use gpui_kit::{KeyBinding, Keystroke};
    cx.update(|cx| {
        cx.set_global(
            toml::from_str::<Settings>(
                "[shortcuts]\nnext_difference='f9'\nprevious_difference='f7'\nexport_report='a'",
            )
            .unwrap(),
        );
        cx.bind_keys([KeyBinding::new("f7", NextDiff, None)]);
        Settings::bind_shortcuts(cx);
        let bindings = |key| cx.all_bindings_for_input(&[Keystroke::parse(key).unwrap()]);
        assert!(bindings("f9")
            .iter()
            .any(|b| b.action().partial_eq(&NextDiff)));
        assert!(!bindings("f7")
            .iter()
            .any(|b| b.action().partial_eq(&PreviousDiff)));
        assert!(bindings("a").is_empty());
    });
}

#[test]
fn media_page_reports_tag_changes_when_format_information_matches() {
    use super::{grid::Data, Kind};
    let tmp = tempfile::tempdir().unwrap();
    let [left, right] = ["before", "after"].map(|title| {
        let path = tmp.path().join(format!("{title}.mp3"));
        let mut bytes = [0; 128];
        bytes[..3].copy_from_slice(b"TAG");
        bytes[3..3 + title.len()].copy_from_slice(title.as_bytes());
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    });
    let spec = Spec::pair(left, right);
    assert_eq!(spec.kind, Kind::Media);
    let data = Data::load(&spec).unwrap();
    assert!(data.rows.iter().any(|row| {
        row.tag == engine::Tag::Replace && row.cells == ["title     before", "title     after"]
    }));
}

#[gpui_kit::test]
fn edit_menu_copies_selected_lines_and_converts_line_endings_undoably(cx: &mut TestAppContext) {
    use super::edit_menu::{self, Command};
    let (window, page) = open_spec(
        cx,
        Spec {
            initial_text: Some(["a\néxtra\nb\n".into(), "a\nb\n".into()]),
            ..Default::default()
        },
    );
    cx.update(edit_menu::shortcuts);
    let [left, right] = page.read_with(cx, |p, _| p.editors.clone());
    cx.update_window(window.into(), |_, w, cx| {
        left.update(cx, |s, cx| {
            s.focus(w, cx);
            s.set_selected_range(2..8, cx);
        });
        w.render_frame(cx);
        assert!(page.read(cx).edit_enabled(Command::CopyLine(1), w, cx));
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-alt-right"
            } else {
                "ctrl-alt-right"
            },
            cx,
        );
        assert_eq!(right.read(cx).value().as_ref(), "a\néxtra\nb\n");
    })
    .unwrap();
    settle(cx, window);
    cx.update_window(window.into(), |_, w, cx| {
        page.update(cx, |p, cx| {
            p.run_edit(Command::Convert(crate::textops::ConvertMode::ToCr), w, cx)
        });
        assert_eq!(right.read(cx).value().as_ref(), "a\réxtra\rb\r");
        w.render_frame(cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
    })
    .unwrap();
    cx.update_window(window.into(),|_,w,cx|{
        assert_eq!(right.read(cx).value().as_ref(),"a\néxtra\nb\n");
        let entries=edit_menu::items(Some(super::Kind::Diff),|c|page.read(cx).edit_enabled(c,w,cx));
        assert!(entries.iter().any(|item|matches!(item,edit_menu::Item::Group(_,children) if children.iter().any(|item|matches!(item,edit_menu::Item::Group(..))))));
    }).unwrap();
}

#[gpui_kit::test]
fn edit_menu_table_insert_delete_and_history_use_the_selected_side(cx: &mut TestAppContext) {
    use super::edit_menu::Command;
    let dir = tempfile::tempdir().unwrap();
    let [l, r] = ["a.csv", "b.csv"].map(|name| {
        let p = dir.path().join(name);
        std::fs::write(&p, "id,value\n1,one\n").unwrap();
        p.to_string_lossy().into_owned()
    });
    let (window, page) = open_spec(cx, Spec::pair(l, r));
    // Select a right-side value cell by its actual coordinate.
    cx.update_window(window.into(), |_, w, cx| {
        w.within(("row", 1usize))
            .click(("cell", 1_000_001usize), cx);
        w.render_frame(cx);
        page.update(cx, |p, cx| {
            assert!(p.edit_enabled(Command::DeleteColumn, w, cx));
            p.run_edit(Command::DeleteColumn, w, cx);
            assert!(p.dirty());
            p.run_edit(Command::Undo, w, cx);
            assert!(!p.dirty());
            p.run_edit(Command::Redo, w, cx);
            assert!(p.dirty());
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn native_edit_menu_changes_with_the_active_session(cx: &mut TestAppContext) {
    use super::{
        edit_menu::{self, Command},
        Desktop, Kind, OwnedMenuItem,
    };
    cx.update(gpui_kit::init);
    let window = cx.open_window(size(px(980.), px(650.)), |w, cx| {
        let desktop = cx.new(|cx| {
            Desktop::new(
                vec![
                    Spec::default(),
                    Spec {
                        kind: Kind::Dir,
                        ..Default::default()
                    },
                ],
                w,
                cx,
            )
        });
        Root::new(desktop, w, cx)
    });
    settle(cx, window);
    cx.update_window(window.into(), |root, w, cx| {
        let desktop = root
            .downcast::<Root>()
            .unwrap()
            .read(cx)
            .view()
            .clone()
            .downcast::<Desktop>()
            .unwrap();
        let has = |cx: &super::App, command| {
            cx.get_menus().unwrap().iter().any(|menu| {
                menu.items.iter().any(|item| match item {
                    OwnedMenuItem::Action { action, .. } => {
                        action
                            .as_any()
                            .downcast_ref::<edit_menu::EditAction>()
                            .is_some_and(|a| a.0 == command)
                            || action
                                .as_any()
                                .downcast_ref::<edit_menu::DisabledEditAction>()
                                .is_some_and(|a| a.0 == command)
                    }
                    _ => false,
                })
            })
        };
        if cfg!(target_os = "macos") && w.is_window_active() {
            assert!(has(cx, Command::Expand));
            assert!(!has(cx, Command::Indent));
            desktop.update(cx, |p, cx| p.select(Some(0), w, cx));
            w.render_frame(cx);
            assert!(!has(cx, Command::Expand));
            assert!(has(cx, Command::Indent));
            desktop.update(cx, |p, cx| p.select(None, w, cx));
            w.render_frame(cx);
        } else {
            edit_menu::sync_native(Some(edit_menu::items(Some(Kind::Dir), |_| false)), true, cx);
            assert!(has(cx, Command::Expand));
            edit_menu::sync_native(
                Some(edit_menu::items(Some(Kind::Diff), |_| false)),
                true,
                cx,
            );
            assert!(!has(cx, Command::Expand));
            assert!(has(cx, Command::Indent));
            edit_menu::sync_native(None, true, cx);
        }
        assert!(cx
            .get_menus()
            .unwrap()
            .iter()
            .all(|m| m.name != super::tr("编辑")));
        assert!(!has(cx, Command::Indent));
    })
    .unwrap();
}

#[gpui_kit::test]
fn windows_menu_bar_and_undo_shortcut_target_the_active_comparison(cx: &mut TestAppContext) {
    use super::{edit_menu, tr, Desktop, OperatingSystem, PlatformInfo, PlatformTarget};
    cx.set_platform_info(PlatformInfo {
        os: OperatingSystem::Windows,
        target: PlatformTarget::Native,
    });
    cx.update(gpui_kit::init);
    cx.update(edit_menu::shortcuts);

    let original = "right\n";
    let mut desktop = None;
    let handle = cx.open_window(size(px(1280.), px(800.)), |w, cx| {
        let view = cx.new(|cx| {
            Desktop::new(
                vec![Spec {
                    initial_text: Some(["left\n".into(), original.into()]),
                    ..Default::default()
                }],
                w,
                cx,
            )
        });
        desktop = Some(view.clone());
        Root::new(view, w, cx)
    });
    let desktop = desktop.unwrap();
    settle(cx, handle);
    let editor = cx
        .update_window(handle.into(), |_, w, cx| {
            for menu in ["文件", "编辑", "比较", "搜索", "视图", "窗口"] {
                w.find(gpui_kit::SharedString::from(format!(
                    "application-menu:{}",
                    tr(menu)
                )));
            }
            let page = desktop.read(cx).tabs[0].clone();
            let editor = page.read(cx).editors[1].clone();
            editor.update(cx, |s, cx| {
                s.focus(w, cx);
                s.replace("first ", w, cx);
                s.replace("second ", w, cx);
            });
            desktop.read(cx).focus.clone().focus(w, cx);
            w.press("ctrl-z", cx);
            editor
        })
        .unwrap();
    cx.update_window(handle.into(), |_, w, cx| {
        assert_eq!(editor.read(cx).value().as_ref(), "first right\n");
        w.press("ctrl-y", cx);
    })
    .unwrap();
    cx.update_window(handle.into(), |_, w, cx| {
        assert_eq!(editor.read(cx).value().as_ref(), "first second right\n");

        w.click(
            gpui_kit::SharedString::from(format!("application-menu:{}", tr("编辑"))),
            cx,
        );
        w.press("down", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.update_window(handle.into(), |_, w, cx| {
        assert_eq!(editor.read(cx).value().as_ref(), "first right\n");
        w.press("ctrl-z", cx);
    })
    .unwrap();
    editor.read_with(cx, |s, _| assert_eq!(s.value().as_ref(), original));
}

#[test]
fn sync_folder_groups_keep_operation_indices() {
    use super::{
        grid::{Data, Grid},
        Kind,
    };
    let dir = tempfile::tempdir().unwrap();
    let left = dir.path().join("left");
    let right = dir.path().join("right");
    std::fs::create_dir_all(left.join("nested")).unwrap();
    std::fs::create_dir(&right).unwrap();
    std::fs::write(left.join("nested/item.txt"), "new").unwrap();
    let spec = Spec {
        kind: Kind::Sync,
        left: left.display().to_string(),
        right: right.display().to_string(),
        ..Default::default()
    };
    let mut grid = Grid::default();
    grid.data = Data::load(&spec).unwrap();
    grid.filter(0, "");
    let plan = grid.data.sync.len();
    assert!(grid.visible.iter().any(|&i| i >= plan));
    for &i in grid.visible.iter().filter(|&&i| i < plan) {
        assert_eq!(
            grid.data.rows[i].plan_path.as_deref(),
            Some(grid.data.sync[i].rel())
        );
    }
    grid.collapsed.insert("nested/".into());
    grid.filter(0, "");
    assert!(grid.visible.iter().all(|&i| i >= plan));
}

#[gpui_kit::test]
fn manual_merge_output_survives_source_actions_and_saves(cx: &mut TestAppContext) {
    use super::{edit_menu::Command, Kind};
    use crate::mergeview::Resolution;
    let dir = tempfile::tempdir().unwrap();
    let [base, left, right] = ["base", "left", "right"].map(|value| {
        let path = dir.path().join(value);
        std::fs::write(&path, format!("{value}\n")).unwrap();
        path.display().to_string()
    });
    let out = dir.path().join("merged.txt");
    let (window, page) = open_spec(
        cx,
        Spec {
            kind: Kind::Merge,
            base,
            left,
            right,
            ..Default::default()
        },
    );
    cx.update_window(window.into(), |_, w, cx| {
        page.update(cx, |p, cx| {
            p.output.update(cx, |s, cx| {
                s.focus(w, cx);
                s.select_all(w, cx);
            })
        });
        w.render_frame(cx);
        w.input("hand edit\n", cx);
    })
    .unwrap();
    settle(cx, window);
    cx.update_window(window.into(), |_, w, cx| {
        w.click(("row", 0usize), cx);
        page.update(cx, |p, cx| {
            assert!(p.dirty());
            assert!(!p.edit_enabled(Command::Resolve(Resolution::Right, false), w, cx));
            p.run_edit(Command::Resolve(Resolution::Right, false), w, cx);
            assert_eq!(p.output.read(cx).value().as_ref(), "hand edit\n");
        });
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
    cx.run_until_parked();
    cx.simulate_new_path_selection(|_| Some(out.clone()));
    settle(cx, window);
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "hand edit\n");
    assert!(!page.read_with(cx, |p, _| p.dirty()));
}

#[gpui_kit::test]
fn hex_cut_and_undo_cover_all_selected_rows(cx: &mut TestAppContext) {
    use super::{edit_menu::Command, Kind, Modifiers};
    let dir = tempfile::tempdir().unwrap();
    let initial = (0..64u8).collect::<Vec<_>>();
    let [left, right] = ["a.bin", "b.bin"].map(|name| {
        let path = dir.path().join(name);
        std::fs::write(&path, &initial).unwrap();
        path.display().to_string()
    });
    let (window, page) = open_spec(
        cx,
        Spec {
            kind: Kind::Hex,
            left,
            right,
            ..Default::default()
        },
    );
    cx.update_window(window.into(), |_, w, cx| {
        w.click_at(("row", 0usize), point(px(15.), px(12.)), cx);
        w.click_with_options(
            ("row", 2usize),
            gpui_kit::test::ClickOptions::new()
                .with_offset(point(px(15.), px(12.)))
                .with_modifiers(Modifiers {
                    platform: cfg!(target_os = "macos"),
                    control: !cfg!(target_os = "macos"),
                    ..Default::default()
                }),
            cx,
        );
        page.update(cx, |p, cx| p.run_edit(Command::Cut, w, cx));
        assert!(page.read(cx).dirty());
        let clipboard = cx.read_from_clipboard().unwrap().text().unwrap();
        assert_eq!(
            super::formats::parse_hex_selection(&clipboard).unwrap(),
            [&initial[..16], &initial[32..48]].concat()
        );
        page.update(cx, |p, cx| p.run_edit(Command::Undo, w, cx));
        assert!(!page.read(cx).dirty());
        page.update(cx, |p, cx| p.run_edit(Command::Redo, w, cx));
        assert!(page.read(cx).dirty());
    })
    .unwrap();
}

#[test]
fn compare_replacement_rules_keep_original_text() {
    let original = ["path=/staging\n".into(), "path=/prod\n".into()];
    let rules = [["/staging".into(), "/prod".into()]];
    let model = engine::compare_aligned(
        original.clone(),
        &Default::default(),
        &[],
        &rules,
        &Default::default(),
        [""; 2],
    )
    .unwrap();
    assert!(model.changes.is_empty());
    assert_eq!(model.text, original);
    assert_eq!(
        engine::compare(original, &Default::default())
            .unwrap()
            .changes
            .len(),
        1
    );
}

#[gpui_kit::test]
fn merge_keyboard_can_take_base_without_triggering_grid_navigation(cx: &mut TestAppContext) {
    use super::{edit_menu, Kind};
    let dir = tempfile::tempdir().unwrap();
    let [base, left, right] = ["base", "left", "right"].map(|value| {
        let path = dir.path().join(value);
        std::fs::write(&path, format!("{value}\n")).unwrap();
        path.display().to_string()
    });
    let (window, page) = open_spec(
        cx,
        Spec {
            kind: Kind::Merge,
            base,
            left,
            right,
            ..Default::default()
        },
    );
    cx.update(edit_menu::shortcuts);
    cx.update_window(window.into(), |_, w, cx| {
        w.click(("row", 0usize), cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-shift-down"
            } else {
                "ctrl-shift-down"
            },
            cx,
        );
        assert_eq!(page.read(cx).output.read(cx).value().as_ref(), "base\n");
    })
    .unwrap();
}

#[test]
fn directory_copy_expands_collapsed_selection_and_respects_filters() {
    use super::grid::{copy_folder_files, Data, Grid};

    let dir = tempfile::tempdir().unwrap();
    let [left, right] = ["left", "right"].map(|s| dir.path().join(s));
    std::fs::create_dir_all(left.join("nested/child")).unwrap();
    std::fs::create_dir(&right).unwrap();
    for (path, content) in [
        ("nested/leaf.txt", "leaf"),
        ("nested/child/deep.txt", "deep"),
        ("nested/child/private.txt", "private"),
        ("other.txt", "other"),
    ] {
        std::fs::write(left.join(path), content).unwrap();
    }
    let spec = Spec {
        excludes: vec!["**/private.txt".into()],
        ..Spec::pair(left.display().to_string(), right.display().to_string())
    };
    let mut grid = Grid::default();
    grid.data = Data::load(&spec).unwrap();
    grid.collapsed.insert("nested/".into());
    grid.filter(0, "");
    grid.select(0, false, false);
    let files = grid.selected_files(0, 0, "");
    assert_eq!(files.len(), 2);
    assert_eq!(copy_folder_files(&spec, 1, &files).unwrap(), 2);
    assert_eq!(
        std::fs::read_to_string(right.join("nested/child/deep.txt")).unwrap(),
        "deep"
    );
    assert_eq!(
        std::fs::read_to_string(right.join("nested/leaf.txt")).unwrap(),
        "leaf"
    );
    assert!(!right.join("nested/child/private.txt").exists());
    assert!(!right.join("other.txt").exists());

    grid.collapsed.clear();
    grid.filter(0, "");
    grid.select(0, false, false);
    grid.select(3, false, true);
    assert_eq!(grid.selected_files(0, 0, "").len(), 2);
}

#[gpui_kit::test]
fn directory_child_navigates_between_visible_differences(cx: &mut TestAppContext) {
    use super::{Desktop, NextDifferenceFile, PreviousDifferenceFile};

    let dir = tempfile::tempdir().unwrap();
    let [left, right] = ["left", "right"].map(|s| dir.path().join(s));
    for (root, contents) in [(&left, "left"), (&right, "right")] {
        std::fs::create_dir(root).unwrap();
        for file in ["a.txt", "c.txt"] {
            std::fs::write(root.join(file), contents).unwrap();
        }
        std::fs::write(root.join("b.txt"), "same").unwrap();
    }
    let spec = Spec::pair(left.display().to_string(), right.display().to_string());
    cx.update(gpui_kit::init);
    let mut content = None;
    let window = cx.open_window(size(px(1200.), px(740.)), |w, cx| {
        let desktop = cx.new(|cx| Desktop::new(vec![spec], w, cx));
        content = Some(desktop.clone());
        Root::new(desktop, w, cx)
    });
    let desktop = content.unwrap();
    settle(cx, window);
    cx.update_window(window.into(), |_, w, cx| {
        w.click(("row", 0usize), cx);
        w.press("enter", cx);
    })
    .unwrap();
    settle(cx, window);
    cx.update_window(window.into(), |_, w, cx| {
        let child = desktop.read(cx).tabs[1].clone();
        assert!(child.read(cx).spec.left.ends_with("a.txt"));
        assert!(child.read(cx).spec.folder_review.is_some());
        w.dispatch_action(Box::new(NextDifferenceFile), cx);
    })
    .unwrap();
    settle(cx, window);
    cx.update_window(window.into(), |_, w, cx| {
        assert!(desktop.read(cx).tabs[1]
            .read(cx)
            .spec
            .left
            .ends_with("c.txt"));
        w.dispatch_action(Box::new(PreviousDifferenceFile), cx);
    })
    .unwrap();
    settle(cx, window);
    desktop.read_with(cx, |desktop, cx| {
        assert_eq!(desktop.tabs.len(), 2);
        assert!(desktop.tabs[1].read(cx).spec.left.ends_with("a.txt"));
    });
}

#[gpui_kit::test]
fn two_way_text_merge_keeps_common_lines_and_resolves_each_difference(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let [left, right] = ["left.txt", "right.txt"].map(|s| dir.path().join(s));
    std::fs::write(&left, "start\r\nleft\r\nshared\r\nend\r\n").unwrap();
    std::fs::write(&right, "start\r\nright\r\nshared\r\nadded\r\nend\r\n").unwrap();
    let (window, page) = open_spec(
        cx,
        Spec {
            kind: Kind::Merge,
            left: left.display().to_string(),
            right: right.display().to_string(),
            ..Default::default()
        },
    );
    cx.update_window(window.into(), |_, w, cx| {
        assert_eq!(
            page.read(cx)
                .output
                .read(cx)
                .value()
                .matches("<<<<<<<")
                .count(),
            2
        );
        w.click(("row", 1usize), cx);
        w.click("accept-l", cx);
        w.click(("row", 3usize), cx);
        w.click("accept-r", cx);
        assert_eq!(
            page.read(cx).output.read(cx).value().as_ref(),
            "start\r\nleft\r\nshared\r\nadded\r\nend\r\n"
        );
    })
    .unwrap();
}
