use crate::{
    Config,
    engine::{self, Model, Op, Tag},
    probe::Probe,
};
use gpui_kit::{
    AppContext, ElementInputHandler, Entity, TestAppContext, WindowHandle,
    base::Root,
    point, px, size,
    test::{TestInput, TestWindowExt},
};

fn open(cx: &mut TestAppContext, model: Model) -> (WindowHandle<Root>, Entity<Probe>) {
    cx.update(gpui_kit::init);
    let mut content = None;
    let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        let probe = cx.new(|cx| {
            let config = Config {
                lines: 300,
                benchmark: false,
                exit_after: false,
                output: "results/test.json".into(),
                files: None,
                highlight: false,
            };
            let mut probe = Probe::shell(config, window, cx);
            probe.install(model, true, window, cx);
            probe
        });
        content = Some(probe.clone());
        Root::new(probe, window, cx)
    });
    (window, content.unwrap())
}

fn fixture(lines: usize) -> Model {
    let (left, right) = engine::fixture(lines);
    engine::compare(left, right, &engine::default_binary()).unwrap()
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
    let expected = model.right.clone();
    let (handle, probe) = open(cx, model);
    cx.update_window(handle.into(), |_, window, cx| {
        for _ in 0..4 {
            window.render_frame(cx);
        }
        let editor = probe.read(cx).editors[1].clone();
        editor.update(cx, |s, cx| s.focus(window, cx));
        window.render_frame(cx);
        window.press("cmd-a", cx);
        window.press("cmd-c", cx);
        assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), expected);
        assert_eq!(editor.read(cx).value().as_ref(), expected);
        assert!(!probe.read(cx).dirty, "加载原文不应产生用户编辑事件");
    })
    .unwrap();
}

#[gpui_kit::test]
fn unequal_inserts_and_deletes_share_display_coordinates(cx: &mut TestAppContext) {
    let (handle, probe) = open(cx, fixture(300));
    cx.update_window(handle.into(), |_, window, cx| {
        for _ in 0..4 {
            window.render_frame(cx);
        }
        let p = probe.read(cx);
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
    let (handle, probe) = open(cx, fixture(10_000));
    settle(cx, handle);
    cx.update_window(handle.into(), |_, window, cx| {
        let id = ("input", probe.read(cx).editors[0].entity_id());
        window.scroll(
            id,
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-450.))),
            cx,
        );
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        let p = probe.read(cx);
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
    let model = engine::from_ops(
        "A🦀\n".into(),
        "A🦀\n".into(),
        &[Op {
            tag: Tag::Equal,
            old_range: [0, 1],
            new_range: [0, 1],
        }],
    )
    .unwrap();
    let (handle, probe) = open(cx, model);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let editor = probe.read(cx).editors[1].clone();
        editor.update(cx, |s, cx| s.focus(window, cx));
        window.render_frame(cx);
        window.press("cmd-a", cx);
        let bounds = editor.read(cx).input_bounds();
        let mut input = TestInput::new(ElementInputHandler::new(bounds, editor.clone()), window);
        input.compose_text(None, "zhong", Some(5..5), cx);
        assert!(input.marked_text_range(cx).is_some());
        input.commit_text("中文输入 🦀 e\u{301}", cx);
        assert_eq!(input.marked_text_range(cx), None);
        assert_eq!(editor.read(cx).value().as_ref(), "中文输入 🦀 e\u{301}");
        window.press("cmd-z", cx);
        assert_eq!(editor.read(cx).value().as_ref(), "A🦀\n");
        window.press("cmd-shift-z", cx);
        assert_eq!(editor.read(cx).value().as_ref(), "中文输入 🦀 e\u{301}");
    })
    .unwrap();
    cx.run_until_parked();
    assert!(probe.read_with(cx, |p, _| p.dirty));
}

#[gpui_kit::test]
fn wrap_padding_aligns_the_line_after_unequal_long_lines(cx: &mut TestAppContext) {
    let l = format!("{}\n尾行\n", "左侧 ".repeat(60));
    let r = format!("{}\n尾行\n", "right ".repeat(150));
    let model = engine::from_ops(
        l,
        r,
        &[
            Op {
                tag: Tag::Replace,
                old_range: [0, 1],
                new_range: [0, 1],
            },
            Op {
                tag: Tag::Equal,
                old_range: [1, 2],
                new_range: [1, 2],
            },
        ],
    )
    .unwrap();
    let (handle, probe) = open(cx, model);
    cx.update_window(handle.into(), |_, window, cx| {
        probe.update(cx, |p, cx| p.toggle_wrap(window, cx));
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        let p = probe.read(cx);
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
    let (handle, probe) = open(cx, fixture(30));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let editor = probe.read(cx).editors[1].clone();
        editor.update(cx, |s, cx| s.focus(window, cx));
        window.render_frame(cx);
        let before = editor.read(cx).value().to_string();
        let bounds = editor.read(cx).input_bounds();
        TestInput::new(ElementInputHandler::new(bounds, editor.clone()), window)
            .commit_text("新增", cx);
        let left = probe.read(cx).editors[0].read(cx).value().to_string();
        let right = editor.read(cx).value().to_string();
        let model = engine::compare(left, right, &engine::default_binary()).unwrap();
        probe.update(cx, |p, cx| p.install(model, false, window, cx));
        for _ in 0..3 {
            window.render_frame(cx);
        }
        window.press("cmd-z", cx);
        assert_eq!(editor.read(cx).value().as_ref(), before);
    })
    .unwrap();
}

#[gpui_kit::test]
fn deferred_programmatic_seek_synchronizes_without_feedback(cx: &mut TestAppContext) {
    let (handle, probe) = open(cx, fixture(1000));
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        probe.read(cx).editors[0]
            .clone()
            .update(cx, |s, cx| s.set_scroll_y_f64(-12000., cx));
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        let p = probe.read(cx);
        let l = p.editors[0].read(cx).scroll_y_f64();
        let r = p.editors[1].read(cx).scroll_y_f64();
        assert!((l + 12000.).abs() < 0.5);
        assert!((l - r).abs() < 0.5);
    })
    .unwrap();
}

#[gpui_kit::test]
fn next_difference_button_starts_at_first_change(cx: &mut TestAppContext) {
    let (handle, probe) = open(cx, fixture(300));
    settle(cx, handle);
    cx.update_window(handle.into(), |_, window, cx| window.click("next-diff", cx))
        .unwrap();
    settle(cx, handle);
    cx.update_window(handle.into(), |_, _, cx| {
        let p = probe.read(cx);
        let row = p.model.as_ref().unwrap().changes[0];
        let height = f64::from(f32::from(p.editors[0].read(cx).line_height().unwrap()));
        assert!(
            (p.editors[0].read(cx).scroll_y_f64() + (row as f64 * height - 80.).max(0.)).abs()
                < 0.5
        );
    })
    .unwrap();
}
