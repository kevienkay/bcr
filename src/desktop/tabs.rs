use super::*;
use gpui_kit::component::{
    menu::{ContextMenuExt, PopupMenuItem},
    tooltip::Tooltip,
};

#[derive(Clone)]
struct DragTab(Entity<Page>);

impl Render for DragTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_2()
            .bg(chrome(cx))
            .text_color(cx.theme().foreground)
            .border_1()
            .border_color(cx.theme().border)
            .rounded_md()
            .child(self.0.read(cx).spec.title())
    }
}

impl Desktop {
    pub(super) fn cycle_tab(&mut self, forward: bool, w: &mut Window, cx: &mut Context<Self>) {
        let n = self.tabs.len();
        if n == 0 {
            return;
        }
        let next = match (self.active, forward) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        self.select(Some(next), w, cx);
    }

    pub(super) fn reorder(
        &mut self,
        tab: &Entity<Page>,
        to: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(from) = self.tabs.iter().position(|p| p == tab) else {
            return;
        };
        if from == to || to >= self.tabs.len() {
            return;
        }
        let moved = self.tabs.remove(from);
        self.tabs.insert(to, moved);
        self.select(Some(to), w, cx);
    }

    pub(super) fn close_others(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() < 2 {
            return;
        }
        let others = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, tab)| tab.read(cx));
        if others.clone().any(|p| p.busy) {
            drop(w.prompt(
                PromptLevel::Warning,
                tr("请等待当前操作完成"),
                None,
                &[tr("关闭")],
                cx,
            ));
            return;
        }
        if others.clone().any(|p| p.dirty()) {
            // Keep all edits intact until the user saves or closes those tabs individually.
            drop(w.prompt(
                PromptLevel::Warning,
                tr("请先保存其他标签页的修改"),
                None,
                &[tr("关闭")],
                cx,
            ));
            return;
        }
        let keep = self.tabs[i].clone();
        self.tabs.retain(|tab| tab == &keep);
        self.select(Some(0), w, cx)
    }

    pub(super) fn tab(&self, i: usize, tab: &Entity<Page>, cx: &Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let p = tab.read(cx);
        let (_, name, color) = p.spec.kind.info();
        let title = p.spec.title();
        let detail = if p.spec.paths().iter().all(|s| s.is_empty()) {
            title.clone()
        } else {
            p.spec
                .paths()
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let owner = cx.entity().downgrade();
        let target = tab.downgrade();
        let multi = self.tabs.len() > 1;
        let dirty = p.dirty();
        div()
            .id(("tab", i))
            .test_support()
            .flex()
            .flex_shrink_0()
            .max_w(px(266.))
            .items_center()
            .gap_2()
            .px_3()
            .cursor_pointer()
            .border_r_1()
            .border_color(t.border)
            .when(self.active == Some(i), |d| {
                d.bg(t.background).border_t_2().border_color(rgb(0x3280e5))
            })
            .hover(|d| d.bg(t.accent))
            .tooltip(move |w, cx| Tooltip::new(detail.clone()).build(w, cx))
            .child(icon(name).text_color(rgb(color)))
            .child(div().min_w_0().truncate().child(title))
            .when(dirty, |d| {
                d.child(
                    div()
                        .id(("tab-dirty", i))
                        .test_support()
                        .flex_shrink_0()
                        .child(icon("circle-dot").size(px(10.))),
                )
            })
            .child(
                div()
                    .id(("close", i))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(tr("关闭标签页"))
                    .size(px(20.))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .hover(|d| d.bg(t.border))
                    .child(icon("x").size(px(14.)))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        cx.stop_propagation();
                        this.close(i, w, cx)
                    })),
            )
            .on_click(cx.listener(move |this, _, w, cx| this.select(Some(i), w, cx)))
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, w, cx| {
                if matches!(event,ClickEvent::Mouse(m) if m.up.button==MouseButton::Middle) {
                    this.close(i, w, cx);
                }
            }))
            .on_drag(DragTab(tab.clone()), |tab, _, _, cx| {
                cx.new(|_| tab.clone())
            })
            .drag_over::<DragTab>(|style, _, _, _| style.bg(rgb(0x3985e0).opacity(0.22)))
            .on_drop(
                cx.listener(move |this, drag: &DragTab, w, cx| this.reorder(&drag.0, i, w, cx)),
            )
            .context_menu(move |mut menu, _, _| {
                for (index, label) in [
                    "关闭标签页",
                    "关闭其它标签页",
                    "移动标签页到新窗口",
                    "保存会话",
                ]
                .into_iter()
                .enumerate()
                {
                    let owner = owner.clone();
                    let target = target.clone();
                    menu = menu.item(
                        PopupMenuItem::new(tr(label))
                            .disabled(index == 1 && !multi || index == 2 && dirty)
                            .on_click(move |_, w, cx| {
                                let _ = owner.update(cx, |p, cx| {
                                    let Some(i) =
                                        p.tabs.iter().position(|tab| tab.downgrade() == target)
                                    else {
                                        return;
                                    };
                                    match index {
                                        0 => p.close(i, w, cx),
                                        1 => p.close_others(i, w, cx),
                                        2 => {
                                            p.select(Some(i), w, cx);
                                            p.move_tab(w, cx)
                                        }
                                        _ => {
                                            p.select(Some(i), w, cx);
                                            p.show_session_editor(w, cx)
                                        }
                                    }
                                });
                            }),
                    );
                }
                menu
            })
    }
}
