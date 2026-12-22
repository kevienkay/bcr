use super::*;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    dialog::DialogButtonProps,
    Disableable, WindowExt,
};

struct RemoteBrowser {
    address: Entity<InputState>,
    listed: Option<String>,
    dirs: Vec<String>,
    status: String,
    loading: bool,
}

impl Page {
    pub(super) fn browse_remote(&mut self, side: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let current = self.spec.paths()[side];
        let address = cx.new(|cx| {
            let mut input = InputState::new(w, cx).placeholder("sftp://host/path");
            if split_address(current).is_some() {
                input.set_value(current, w, cx);
            }
            input
        });
        let browser = cx.new(|_| RemoteBrowser {
            address: address.clone(),
            listed: None,
            dirs: vec![],
            status: String::new(),
            loading: false,
        });
        let page = cx.entity().downgrade();
        w.open_alert_dialog(cx, move |dialog, _, _| {
            let page = page.clone();
            let browser = browser.clone();
            dialog
                .title(if side == 0 {
                    tr("打开左侧远程文件夹")
                } else {
                    tr("打开右侧远程文件夹")
                })
                .confirm()
                .button_props(DialogButtonProps::default().ok_text(tr("打开")))
                .child(browser.clone())
                .on_ok(move |_, w, cx| {
                    let address = browser.read(cx).address.read(cx).value().trim().to_owned();
                    if split_address(&address).is_none() {
                        browser.update(cx, |b, cx| {
                            b.status = tr("请输入 SFTP、FTP、FTPS 或 WebDAV 地址").into();
                            cx.notify();
                        });
                        return false;
                    }
                    page.update(cx, |p, cx| {
                        if p.busy {
                            return false;
                        }
                        p.set_side_path(side, address, w, cx);
                        true
                    })
                    .unwrap_or(true)
                })
        });
        w.on_next_frame(move |w, cx| address.update(cx, |s, cx| s.focus(w, cx)));
    }
}

fn split_address(address: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = address.split_once("://")?;
    if !matches!(scheme, "sftp" | "ftp" | "ftps" | "webdav" | "webdavs") {
        return None;
    }
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (_, host) = crate::vfs::split_auth(authority);
    if host.trim().is_empty() {
        return None;
    }
    Some((&address[..scheme.len() + 3 + authority.len()], path))
}

fn parent(address: &str) -> Option<String> {
    let (server, path) = split_address(address)?;
    let path = path.trim_end_matches('/');
    if path.is_empty() {
        return None;
    }
    let parent = path.rsplit_once('/').map_or("", |(p, _)| p);
    Some(format!("{server}/{parent}"))
}

fn is_child(name: &str) -> bool {
    !name.is_empty() && !matches!(name, "." | "..") && !name.contains(['/', '\\'])
}

fn child_address(address: &str, name: &str) -> String {
    let address = address.trim_end_matches('/');
    if address.starts_with("webdav://") || address.starts_with("webdavs://") {
        return format!("{address}/{}", crate::vfs::webdav::encode_segment(name));
    }
    format!("{address}/{name}")
}

impl RemoteBrowser {
    fn list(&mut self, address: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        if split_address(&address).is_none() {
            self.status = tr("请输入 SFTP、FTP、FTPS 或 WebDAV 地址").into();
            cx.notify();
            return;
        }
        self.address
            .update(cx, |s, cx| s.set_value(&address, w, cx));
        self.loading = true;
        self.dirs.clear();
        self.listed = None;
        self.status = tr("正在读取远程目录…").into();
        let location = address.clone();
        let fetch = cx.background_spawn(async move { crate::vfs::open(&location)?.child_dirs() });
        cx.spawn_in(w, async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |b, cx| {
                b.loading = false;
                match result {
                    Ok(mut dirs) => {
                        dirs.retain(|s| is_child(s));
                        dirs.sort_unstable();
                        dirs.dedup();
                        b.status = if dirs.is_empty() {
                            tr("没有子文件夹").into()
                        } else {
                            String::new()
                        };
                        b.dirs = dirs;
                        b.listed = Some(address);
                    }
                    Err(e) => b.status = format!("{} · {e}", tr("无法读取远程目录")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for RemoteBrowser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let address = self.address.read(cx).value();
        let parent = parent(address.trim());
        let showing = self.listed.as_deref() == Some(address.trim());
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Input::new(&self.address))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("remote-list")
                            .label(tr("列出文件夹"))
                            .small()
                            .disabled(self.loading)
                            .on_click(cx.listener(|b, _, w, cx| {
                                let address = b.address.read(cx).value().trim().to_owned();
                                b.list(address, w, cx)
                            })),
                    )
                    .when_some(parent, |d, parent| {
                        d.child(
                            Button::new("remote-parent")
                                .label(tr("上一级"))
                                .small()
                                .disabled(self.loading)
                                .on_click(
                                    cx.listener(move |b, _, w, cx| b.list(parent.clone(), w, cx)),
                                ),
                        )
                    }),
            )
            .when(
                !self.status.is_empty() && (self.loading || self.listed.is_none() || showing),
                |d| {
                    d.child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.status.clone()),
                    )
                },
            )
            .when(showing && !self.dirs.is_empty(), |d| {
                d.child(
                    div()
                        .id("remote-subfolders")
                        .max_h(px(250.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(self.dirs.iter().enumerate().map(|(i, name)| {
                            let path = child_address(address.trim(), name);
                            Button::new(("remote-child", i))
                                .label(name.clone())
                                .ghost()
                                .small()
                                .on_click(
                                    cx.listener(move |b, _, w, cx| b.list(path.clone(), w, cx)),
                                )
                        })),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{child_address, is_child, parent, split_address};

    #[test]
    fn remote_navigation_keeps_the_server_and_path_components_separate() {
        assert_eq!(
            parent("sftp://alice@host:2222/a/b@c/").unwrap(),
            "sftp://alice@host:2222/a"
        );
        assert_eq!(parent("webdavs://host/folder").unwrap(), "webdavs://host/");
        assert!(parent("ftps://host/").is_none());
        assert!(split_address("file:///tmp").is_none());
        assert!(is_child("数据 2026"));
        assert!(!is_child("../other"));
        assert!(!is_child(".."));
        assert_eq!(
            child_address("webdavs://host/a/", "# b"),
            "webdavs://host/a/%23%20b"
        );
    }
}
