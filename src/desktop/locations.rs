use super::*;
use crate::vfs::cloud_auth::{Authorization, Provider};
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    dialog::DialogButtonProps,
    menu::{DropdownMenu, PopupMenuItem},
    Disableable, WindowExt,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

struct RemoteBrowser {
    address: Entity<InputState>,
    profile_name: Entity<InputState>,
    listed: Option<String>,
    dirs: Vec<String>,
    status: String,
    loading: bool,
    authorization: Option<Arc<AtomicBool>>,
    remember: bool,
}

impl Drop for RemoteBrowser {
    fn drop(&mut self) {
        if let Some(cancel) = &self.authorization {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl Page {
    #[cfg(windows)]
    pub(super) fn registry_location(
        &mut self,
        side: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.dirty() {
            return;
        }
        let current = self.spec.paths()[side];
        let entry = cx.new(|cx| {
            let mut field = InputState::new(w, cx).placeholder("registry://HKCU/Software/…");
            if current.starts_with(super::super::registry::SCHEME) {
                field.set_value(current, w, cx);
            }
            field
        });
        let page = cx.entity().downgrade();
        w.open_alert_dialog(cx, move |dialog, _, _| {
            let (entry, page) = (entry.clone(), page.clone());
            dialog
                .title(tr("打开实时注册表键"))
                .confirm()
                .child(Input::new(&entry))
                .on_ok(move |_, w, cx| {
                    let address = entry.read(cx).value().trim().to_owned();
                    if let Err(problem) = super::super::registry::validate(&address) {
                        error(problem);
                        return false;
                    }
                    page.update(cx, |p, cx| p.set_side_path(side, address, w, cx))
                        .is_ok()
                })
        });
    }

    #[cfg(windows)]
    pub(super) fn registry_edit(&mut self, side: usize, w: &mut Window, cx: &mut Context<Self>) {
        let address = self.spec.paths()[side].to_owned();
        if self.busy || self.loading || !address.starts_with(super::super::registry::SCHEME) {
            return;
        }
        let root = address;
        let Some(relative) = self
            .registry_tree
            .selected_key(side, &self.sources[side].file.text)
        else {
            self.status = "该侧没有选中的注册表键".into();
            cx.notify();
            return;
        };
        let address = if relative.is_empty() {
            root.clone()
        } else {
            format!("{root}/{relative}")
        };
        let name = cx.new(|cx| InputState::new(w, cx).placeholder(tr("值名称，留空为默认值")));
        let value_type = cx.new(|cx| {
            InputState::new(w, cx).placeholder("REG_SZ / REG_DWORD / REG_BINARY / DELETE")
        });
        let value = cx.new(|cx| InputState::new(w, cx).placeholder(tr("值内容")));
        let page = cx.entity().downgrade();
        w.open_alert_dialog(cx, move |dialog, _, _| {
            let root = root.clone();
            let (page, address, name, value_type, value) = (
                page.clone(),
                address.clone(),
                name.clone(),
                value_type.clone(),
                value.clone(),
            );
            let contents = div()
                .flex()
                .flex_col()
                .gap_2()
                .child(address.clone())
                .child(Input::new(&name))
                .child(Input::new(&value_type))
                .child(Input::new(&value));
            dialog
                .title(tr("修改注册表值"))
                .confirm()
                .button_props(DialogButtonProps::default().ok_text(tr("应用")))
                .child(contents)
                .on_ok(move |_, w, cx| {
                    let name = name.read(cx).value().to_string();
                    let value_type = value_type.read(cx).value().to_string();
                    let value = value.read(cx).value().to_string();
                    let address = address.clone();
                    page.update(cx, |p, cx| {
                        if p.busy || p.loading || p.spec.paths()[side] != root {
                            return false;
                        }
                        p.run_disk_job(w, cx, "正在写入注册表…", true, move || {
                            super::super::registry::edit_value(
                                &address,
                                &name,
                                &value_type,
                                &value,
                            )?;
                            Ok(tr("已更新注册表值").into())
                        });
                        true
                    })
                    .unwrap_or(false)
                })
        });
    }

    pub(super) fn browse_remote(&mut self, side: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let current = self.spec.paths()[side];
        let address = cx.new(|cx| {
            let mut input = InputState::new(w, cx).placeholder("sftp://host/path  ·  s3://bucket");
            if split_address(current).is_some() {
                input.set_value(current, w, cx);
            }
            input
        });
        let profile_name = cx.new(|cx| InputState::new(w, cx).placeholder(tr("连接名称")));
        let browser = cx.new(|_| RemoteBrowser {
            address: address.clone(),
            profile_name,
            listed: None,
            dirs: vec![],
            status: String::new(),
            loading: false,
            authorization: None,
            remember: false,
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
                            b.status = tr("请输入支持的远程地址").into();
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
    if matches!(scheme, "onedrive" | "dropbox") {
        return Some((&address[..scheme.len() + 3], rest.trim_start_matches('/')));
    }
    if !matches!(
        scheme,
        "sftp" | "ftp" | "ftps" | "webdav" | "webdavs" | "s3"
    ) {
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
    Some(join_address(server, parent))
}

fn is_child(name: &str) -> bool {
    !name.is_empty() && !matches!(name, "." | "..") && !name.contains(['/', '\\'])
}

fn child_address(address: &str, name: &str) -> String {
    if address.starts_with("webdav://") || address.starts_with("webdavs://") {
        return join_address(address, &crate::vfs::webdav::encode_segment(name));
    }
    join_address(address, name)
}

fn join_address(base: &str, segment: &str) -> String {
    if base.ends_with("://") {
        format!("{base}{segment}")
    } else {
        format!("{}/{segment}", base.trim_end_matches('/'))
    }
}

fn profile_address(address: &str) -> anyhow::Result<&str> {
    let (server, _) =
        split_address(address).ok_or_else(|| anyhow::anyhow!("请输入支持的远程地址"))?;
    let (_, authority) = server.split_once("://").unwrap();
    let (credentials, _) = crate::vfs::split_auth(authority);
    anyhow::ensure!(
        credentials.is_none_or(|user| !user.contains(':')),
        "连接配置请使用不含密码的地址"
    );
    Ok(address)
}

impl RemoteBrowser {
    fn authorize(&mut self, provider: Provider, w: &mut Window, cx: &mut Context<Self>) {
        if self.authorization.is_some() {
            return;
        }
        let authorization = match Authorization::begin(provider, self.remember) {
            Ok(authorization) => authorization,
            Err(error) => {
                self.status = error.to_string();
                cx.notify();
                return;
            }
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        self.authorization = Some(cancelled.clone());
        self.status = tr("请在浏览器中完成云盘授权").into();
        cx.open_url(authorization.url.as_str());
        let job = cx.background_spawn(async move { authorization.finish(&cancelled) });
        cx.spawn_in(w, async move |browser, cx| {
            let result = job.await;
            let _ = browser.update_in(cx, |browser, w, cx| {
                browser.authorization = None;
                match result {
                    Ok(()) => browser.list(
                        match provider {
                            Provider::OneDrive => "onedrive://",
                            Provider::Dropbox => "dropbox://",
                        }
                        .into(),
                        w,
                        cx,
                    ),
                    Err(error) => {
                        browser.status = error.to_string();
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn saved_login(
        &mut self,
        provider: Provider,
        forget: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading || self.authorization.is_some() {
            return;
        }
        self.loading = true;
        self.status = tr("正在访问系统凭据库…").into();
        cx.notify();
        let job = cx.background_spawn(async move { provider.saved_login(forget) });
        cx.spawn_in(w, async move |browser, cx| {
            let result = job.await;
            let _ = browser.update_in(cx, |b, w, cx| {
                b.loading = false;
                match result {
                    Ok(()) if forget => {
                        b.dirs.clear();
                        b.listed = None;
                        b.status = tr("已清除本机登录").into();
                    }
                    Ok(()) => b.list(
                        match provider {
                            Provider::OneDrive => "onedrive://",
                            Provider::Dropbox => "dropbox://",
                        }
                        .into(),
                        w,
                        cx,
                    ),
                    Err(e) => b.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_profile(&mut self, remove: bool, cx: &mut Context<Self>) {
        let name = self.profile_name.read(cx).value();
        let name = name.trim();
        let result = (|| -> anyhow::Result<()> {
            anyhow::ensure!(!name.is_empty(), "请输入连接名称");
            let mut settings = cx.global::<settings::Settings>().clone();
            if remove {
                anyhow::ensure!(
                    settings.remote_profiles.remove(name).is_some(),
                    "没有此连接"
                );
            } else {
                let address = self.address.read(cx).value();
                let address = profile_address(address.trim())?;
                settings
                    .remote_profiles
                    .insert(name.to_owned(), address.to_owned());
            }
            settings.save()?;
            cx.set_global(settings);
            Ok(())
        })();
        self.status = result.map_or_else(
            |error| error.to_string(),
            |()| {
                tr(if remove {
                    "已删除连接"
                } else {
                    "已保存连接"
                })
                .into()
            },
        );
        cx.notify();
    }

    fn list(&mut self, address: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        if split_address(&address).is_none() {
            self.status = tr("请输入支持的远程地址").into();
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
        let profiles = cx.global::<settings::Settings>().remote_profiles.clone();
        let browser = cx.entity().downgrade();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Input::new(&self.address))
            .child(
                gpui_kit::component::checkbox::Checkbox::new("remember-cloud")
                    .small()
                    .label(tr("登录时保存到系统凭据库"))
                    .checked(self.remember)
                    .on_change(cx.listener(|b, &value, _, cx| {
                        b.remember = value;
                        cx.notify();
                    })),
            )
            .child(
                div().flex().gap_2().children(
                    [
                        ("onedrive-saved", "OneDrive", Provider::OneDrive),
                        ("dropbox-saved", "Dropbox", Provider::Dropbox),
                    ]
                    .into_iter()
                    .map(|(id, name, provider)| {
                        let owner = cx.entity().downgrade();
                        Button::new(id)
                            .small()
                            .ghost()
                            .label(format!("{name} · 已存登录"))
                            .disabled(self.loading || self.authorization.is_some())
                            .dropdown_menu(move |mut menu, _, _| {
                                for (label, forget) in [("恢复登录", false), ("清除本机登录", true)]
                                {
                                    let owner = owner.clone();
                                    menu = menu.item(PopupMenuItem::new(tr(label)).on_click(
                                        move |_, w, cx| {
                                            let _ = owner.update(cx, |b, cx| {
                                                b.saved_login(provider, forget, w, cx)
                                            });
                                        },
                                    ));
                                }
                                menu
                            })
                    }),
                ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .children(
                        [
                            ("onedrive-sign-in", "登录 OneDrive…", Provider::OneDrive),
                            ("dropbox-sign-in", "登录 Dropbox…", Provider::Dropbox),
                        ]
                        .into_iter()
                        .map(|(id, name, provider)| {
                            Button::new(id)
                                .small()
                                .label(tr(name))
                                .disabled(self.loading || self.authorization.is_some())
                                .on_click(
                                    cx.listener(move |b, _, w, cx| b.authorize(provider, w, cx)),
                                )
                        }),
                    )
                    .when_some(self.authorization.clone(), |row, cancelled| {
                        row.child(
                            Button::new("cancel-cloud-auth")
                                .small()
                                .ghost()
                                .label(tr("取消授权"))
                                .on_click(move |_, _, _| cancelled.store(true, Ordering::Relaxed)),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("remote-profiles")
                            .small()
                            .label(tr("已保存的连接"))
                            .disabled(profiles.is_empty())
                            .dropdown_menu(move |mut menu, _, _| {
                                for (name, address) in &profiles {
                                    let (name, address, browser) =
                                        (name.clone(), address.clone(), browser.clone());
                                    menu = menu.item(PopupMenuItem::new(name.clone()).on_click(
                                        move |_, w, cx| {
                                            let _ = browser.update(cx, |b, cx| {
                                                b.profile_name.update(cx, |field, cx| {
                                                    field.set_value(&name, w, cx)
                                                });
                                                b.list(address.clone(), w, cx);
                                            });
                                        },
                                    ));
                                }
                                menu
                            }),
                    )
                    .child(div().flex_1().child(Input::new(&self.profile_name).small()))
                    .child(
                        Button::new("remote-save-profile")
                            .small()
                            .label(tr("保存连接"))
                            .on_click(cx.listener(|b, _, _, cx| b.save_profile(false, cx))),
                    )
                    .child(
                        Button::new("remote-remove-profile")
                            .small()
                            .ghost()
                            .label(tr("删除"))
                            .on_click(cx.listener(|b, _, _, cx| b.save_profile(true, cx))),
                    ),
            )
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
