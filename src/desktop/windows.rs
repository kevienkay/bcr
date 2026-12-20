use super::*;
use std::collections::HashMap;

#[derive(Default)]
struct Desktops(HashMap<AnyWindowHandle, WeakEntity<Desktop>>);
impl Global for Desktops {}
use gpui_kit::base::Root;

pub(super) fn open_desktop(
    specs: Vec<Spec>,
    cx: &mut App,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<Desktop>)>> {
    let settings = cx
        .try_global::<settings::Settings>()
        .cloned()
        .unwrap_or_default();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            settings.dimensions(),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("bcr".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |w, cx| {
        settings.apply_theme(w, cx);
        let desktop = cx.new(|cx| Desktop::new(specs, w, cx));
        cx.default_global::<Desktops>()
            .0
            .insert(w.window_handle(), desktop.downgrade());
        cx.activate(true);
        desktop
    })
}

fn peers(cx: &mut App) -> Vec<(WindowHandle<Root>, Entity<Desktop>)> {
    let peers = &mut cx.default_global::<Desktops>().0;
    peers.retain(|_, desktop| desktop.upgrade().is_some());
    peers
        .iter()
        .filter_map(|(w, desktop)| Some((w.downcast::<Root>()?, desktop.upgrade()?)))
        .collect()
}

pub(super) fn quit(cx: &mut App) {
    let windows = peers(cx);
    if windows.iter().any(|(_, p)| p.read(cx).has_jobs(cx)) {
        error(tr("请等待当前操作完成"));
        return;
    }
    if windows.iter().any(|(_, p)| p.read(cx).has_changes(cx))
        && !confirm(tr("仍有未保存的修改。放弃修改并退出？"))
    {
        return;
    }
    if let Some((handle, _)) = windows
        .into_iter()
        .find(|(handle, _)| handle.is_active(cx) == Some(true))
    {
        let _ = handle.update(cx, |_, w, cx| settings::Settings::persist_dimensions(w, cx));
    }
    cx.quit()
}

impl Desktop {
    pub(super) fn move_tab(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.active else { return };
        let tab = self.tabs[index].clone();
        if tab.read(cx).dirty() {
            error(tr("请先保存当前会话"));
            return;
        }
        let spec = tab.read(cx).spec.clone();
        let job = open_desktop(vec![spec], cx);
        cx.spawn_in(w, async move |owner, cx| match job.await {
            Ok(_) => {
                let _ = owner.update_in(cx, |p, w, cx| {
                    if let Some(i) = p
                        .tabs
                        .iter()
                        .position(|t| t == &tab)
                        .filter(|_| !tab.read(cx).dirty())
                    {
                        p.close(i, w, cx)
                    }
                });
            }
            Err(e) => error(e),
        })
        .detach();
    }

    pub(super) fn merge_windows(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let current = w.window_handle();
        let windows = peers(cx);
        let mut added = 0;
        let mut skipped = 0;
        for (handle, peer) in windows {
            if AnyWindowHandle::from(handle) == current {
                continue;
            }
            let peer = peer.read(cx);
            if peer.has_changes(cx) {
                skipped += 1;
                continue;
            }
            let specs = peer
                .tabs
                .iter()
                .map(|p| p.read(cx).spec.clone())
                .collect::<Vec<_>>();
            if handle.update(cx, |_, w, _| w.remove_window()).is_ok() {
                for spec in specs {
                    self.open(spec, w, cx);
                    added += 1;
                }
            }
        }
        if skipped > 0 {
            error(format!(
                "已合并 {added} 个标签。{skipped} 个窗口有未保存的修改。"
            ));
        }
    }
}

impl Desktop {
    pub(super) fn window_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        use gpui_kit::component::{
            button::{Button, ButtonVariants},
            menu::{DropdownMenu, PopupMenuItem},
        };
        let root = cx.entity().downgrade();
        Button::new("window-actions")
            .label(tr("窗口"))
            .ghost()
            .small()
            .dropdown_menu(move |mut menu, _, _| {
                for (index, label) in ["新建窗口", "移动标签页到新窗口", "合并所有窗口", "保存会话"]
                    .into_iter()
                    .enumerate()
                {
                    let root = root.clone();
                    menu = menu.item(PopupMenuItem::new(tr(label)).on_click(move |_, w, cx| {
                        let _ = root.update(cx, |p, cx| match index {
                            0 => open_desktop(vec![], cx).detach_and_log_err(cx),
                            1 => p.move_tab(w, cx),
                            2 => p.merge_windows(w, cx),
                            _ => p.show_session_editor(w, cx),
                        });
                    }));
                }
                menu
            })
    }
}
