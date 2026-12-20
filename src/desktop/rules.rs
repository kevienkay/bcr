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
            self.pattern_flags = [
                self.spec.compare_content.unwrap_or(true),
                self.spec.detect_moves.unwrap_or(false),
            ];
            for (field, values) in self
                .patterns
                .iter()
                .zip([&self.spec.includes, &self.spec.excludes])
            {
                field.update(cx, |s, cx| s.set_value(values.join(", "), w, cx));
            }
        }
        self.focus.focus(w, cx);
        cx.notify();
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
        self.spec.includes = includes;
        self.spec.excludes = excludes;
        self.spec.compare_content = Some(self.pattern_flags[0]);
        if self.spec.kind == Kind::Dir {
            self.spec.detect_moves = Some(self.pattern_flags[1]);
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
        if !text {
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
                p.pattern_flags = [false, true];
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
