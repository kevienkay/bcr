use super::*;
use crate::gui::grid::SyncChoice;
use crate::{sync, vfs};
use anyhow::{bail, ensure, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Condvar, Mutex},
};

#[derive(Default)]
struct SyncGate {
    paused: Mutex<bool>,
    resumed: Condvar,
}

impl SyncGate {
    fn wait(&self) {
        let paused = self.paused.lock().unwrap();
        drop(self.resumed.wait_while(paused, |paused| *paused).unwrap());
    }
}

#[derive(Default)]
pub(super) struct SyncPause(Arc<SyncGate>);

impl SyncPause {
    pub(super) fn paused(&self) -> bool {
        *self.0.paused.lock().unwrap()
    }

    fn toggle(&self) -> bool {
        let mut paused = self.0.paused.lock().unwrap();
        *paused = !*paused;
        self.0.resumed.notify_all();
        *paused
    }
}

impl Drop for SyncPause {
    fn drop(&mut self) {
        *self.0.paused.lock().unwrap() = false;
        self.0.resumed.notify_all();
    }
}

#[derive(Default)]
struct SyncRun {
    completed: usize,
    failures: Vec<String>,
}

enum SyncAction {
    Generated(sync::SyncOp),
    DeleteLeft(String),
}

impl SyncChoice {
    fn action(self, original: &sync::SyncOp, paths: &sync::SyncPaths) -> Result<SyncAction> {
        use sync::SyncOp;
        let file = |side: usize| {
            paths.files[side]
                .as_ref()
                .map(|(path, _, _)| path.as_str())
                .ok_or_else(|| anyhow::anyhow!("选择的一侧没有可操作的文件"))
        };
        let op = match self {
            Self::Automatic => original.clone(),
            Self::Keep => SyncOp::Skip {
                rel: original.rel().into(),
                reason: "保持原样",
            },
            Self::CopyTo(side) => {
                let source = file(1 - side)?;
                ensure!(!paths.blocked[side], "目标路径已与另一文件配对");
                let target = file(side).unwrap_or(source);
                SyncOp::Copy {
                    rel: target.into(),
                    src_rel: (source != target).then(|| source.into()),
                    from_src: side == 1,
                }
            }
            Self::Delete(0) => return Ok(SyncAction::DeleteLeft(file(0)?.into())),
            Self::Delete(side) => SyncOp::Delete {
                rel: file(side)?.into(),
            },
        };
        Ok(SyncAction::Generated(op))
    }
}

impl Spec {
    pub(super) fn single_member_hex(&self) -> bool {
        self.kind == Kind::Hex && self.member.iter().any(|m| !m.is_empty())
    }

    pub(super) fn can_write_member(&self, side: usize) -> bool {
        let root = self.paths()[side];
        let lower = root.to_ascii_lowercase();
        vfs::snapshot::source_path(root).is_none()
            && !["cab://", "iso://", "svn://"]
                .iter()
                .any(|scheme| root.starts_with(scheme))
            && !(root.starts_with("tar://")
                && (lower.ends_with(".tar.bz2") || lower.ends_with(".tbz2")))
    }

    pub(super) fn is_container_path(&self, target: &Path) -> bool {
        let Ok(target) = target.canonicalize() else {
            return false;
        };
        self.paths().into_iter().any(|root| {
            let Some((scheme, file)) = root.split_once("://") else {
                return false;
            };
            matches!(scheme, "zip" | "tar" | "7z" | "cab" | "iso")
                && Path::new(file).canonicalize().is_ok_and(|p| p == target)
        })
    }

    fn validate_member(&self, side: usize) -> Result<()> {
        let member = &self.member[side];
        ensure!(
            !member.contains(['\\', '\0'])
                && member
                    .split('/')
                    .all(|part| !matches!(part, "" | "." | "..") && !part.contains(':')),
            "无效的文件相对路径"
        );
        let root = self.paths()[side];
        if !vfs::is_remote(root) {
            let root = Path::new(root).canonicalize()?;
            let target = root.join(member);
            ensure!(
                target.canonicalize()?.starts_with(&root) && !target.is_symlink(),
                "文件路径超出目录或为链接"
            );
        }
        Ok(())
    }

    pub(in crate::gui) fn write_member(
        &self,
        side: usize,
        expected: blake3::Hash,
        bytes: &[u8],
    ) -> Result<blake3::Hash> {
        // Serialize archive rewrites, including saves from different tabs of one archive.
        static SAVES: Mutex<()> = Mutex::new(());
        let root = self.paths()[side];
        ensure!(self.can_write_member(side), "此后端只支持另存为");
        let _lock = SAVES.lock().map_err(|_| anyhow::anyhow!("保存失败"))?;
        self.validate_member(side)?;
        let fs = self.protection.open(root)?;
        let member = &self.member[side];
        let current = fs.hash(member)?;
        let digest = blake3::hash(bytes);
        if current == digest {
            return Ok(digest);
        }
        ensure!(current == expected, "源文件已在外部修改，请另存为");
        fs.write(member, bytes)?;
        drop(fs);
        ensure!(
            vfs::open(root)?.hash(member)? == digest,
            "写入后校验失败，请检查目标文件"
        );
        Ok(digest)
    }

    pub(in crate::gui) fn read_bytes(&self, side: usize) -> Result<Vec<u8>> {
        let path = self.paths()[side];
        let member = &self.member[side];
        if !member.is_empty() {
            if !vfs::is_remote(path) {
                self.validate_member(side)?;
            }
            return Ok(vfs::open(path)?.read(member)?);
        }
        if path.is_empty() {
            return Ok(Vec::new());
        }
        Ok(std::fs::read(path)?)
    }

    pub(in crate::gui) fn sync_preview(&self) -> Result<(Vec<sync::SyncOp>, Vec<sync::SyncPaths>)> {
        let [left, right] = self.paths();
        ensure!(left != right, "同步路径必须不同");
        if let (Ok(l), Ok(r)) = (
            Path::new(left).canonicalize(),
            Path::new(right).canonicalize(),
        ) {
            ensure!(
                !l.starts_with(&r) && !r.starts_with(&l),
                "同步目录不能相同或相互包含"
            );
        }
        let filter = self.folder_filter()?;
        let (left, right) = (vfs::open(left)?, vfs::open(right)?);
        sync::build_preview(
            self.sync_mode.arg(),
            self.compare_content.unwrap_or(true),
            &*left,
            &*right,
            &filter,
        )
        .map_err(anyhow::Error::msg)
    }

    fn apply_sync(
        &self,
        preview: &[sync::SyncOp],
        paths: &[sync::SyncPaths],
        rows: &[usize],
        overrides: &BTreeMap<usize, SyncChoice>,
        mut progress: impl FnMut(usize),
    ) -> Result<SyncRun> {
        let (current, current_paths) = self.sync_preview()?;
        ensure!(
            current == preview && current_paths == paths,
            "同步计划已变化，请重新预览后执行"
        );
        let actions = rows
            .iter()
            .map(|&index| {
                let choice = overrides
                    .get(&index)
                    .copied()
                    .unwrap_or(SyncChoice::Automatic);
                choice.action(&preview[index], &paths[index])
            })
            .collect::<Result<Vec<_>>>()?;
        let [left, right] = self.paths();
        let (left, right) = (self.protection.open(left)?, self.protection.open(right)?);
        let mut run = SyncRun::default();
        progress(0);
        for action in actions {
            let failure = match action {
                SyncAction::Generated(
                    sync::SyncOp::Skip { .. } | sync::SyncOp::Conflict { .. },
                ) => continue,
                #[cfg(windows)]
                SyncAction::Generated(sync::SyncOp::Copy {
                    rel,
                    src_rel,
                    from_src,
                }) if (self.copy_permissions || self.copy_short_names)
                    && self.paths().iter().all(|p| Path::new(p).is_dir()) =>
                {
                    let to = usize::from(from_src);
                    let roots = self.paths().map(Path::new);
                    let src = roots[1 - to].join(src_rel.as_deref().unwrap_or(&rel));
                    let dst = roots[to].join(&rel);
                    self.protection
                        .backup(&dst)
                        .map_err(anyhow::Error::from)
                        .and_then(|_| {
                            super::super::permissions::copy(
                                &src,
                                &dst,
                                self.copy_permissions,
                                self.copy_short_names,
                            )
                        })
                        .err()
                        .map(|e| format!("{rel} · {e}"))
                }
                SyncAction::Generated(op) => sync::execute_op(&op, &*left, &*right)
                    .map(|error| format!("{} · {error}", op.describe())),
                SyncAction::DeleteLeft(path) => left
                    .delete(&path)
                    .err()
                    .map(|error| format!("删除左侧 {path} · {error}")),
            };
            if let Some(error) = failure {
                run.failures.push(error);
            } else {
                run.completed += 1;
            }
            progress(run.completed + run.failures.len());
        }
        Ok(run)
    }
}

impl Page {
    pub(super) fn review_file(
        &mut self,
        forward: bool,
        copy_to: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.loading || self.picking || self.pending_copy.is_some() {
            return;
        }
        if self.dirty() {
            self.status = tr("请先保存修改再切换差异文件").into();
            cx.notify();
            return;
        }
        let Some(review) = self.spec.folder_review.clone() else {
            return;
        };
        let Some(parent) = review.parent.upgrade() else {
            self.status = tr("父目录比较已关闭").into();
            cx.notify();
            return;
        };
        let directory = parent.read(cx);
        if directory.spec.paths() != review.roots.each_ref().map(String::as_str) {
            self.status = tr("父目录比较的路径已改变").into();
            cx.notify();
            return;
        }
        if directory.busy || directory.loading {
            self.status = tr("请等待父目录操作完成").into();
            cx.notify();
            return;
        }
        let Some(to) = copy_to else {
            let next = directory
                .grid
                .difference_file(&review.file, forward)
                .and_then(|file| directory.review_child(file, &review, cx));
            if let Some(spec) = next {
                self.spec = spec;
                self.reload(w, cx);
            } else {
                self.status = tr("此方向没有更多差异文件").into();
                cx.notify();
            }
            return;
        };
        let Some(file) = directory
            .grid
            .data
            .rows
            .iter()
            .filter_map(|row| row.file.as_ref())
            .find(|f| f.rel == review.file && f.side_path(1 - to).is_some())
            .cloned()
        else {
            self.status = tr("源侧没有可复制的文件").into();
            cx.notify();
            return;
        };
        let spec = directory.spec.for_disk(cx);
        if !confirm(&format!(
            "将 {} 复制到 {}？目标文件将被覆盖。",
            file.side_path(1 - to).unwrap(),
            spec.paths()[to]
        )) {
            return;
        }

        parent.update(cx, |p, cx| {
            p.busy = true;
            p.status = tr("正在复制…").into();
            cx.notify();
        });
        self.busy = true;
        self.status = tr("正在复制…").into();
        let job = cx.background_spawn(async move {
            let copied = super::super::grid::copy_folder_files(&spec, to, &[file]);
            let refreshed = Data::load(&spec);
            (copied, refreshed)
        });
        self.pending = Some(cx.spawn_in(w, async move |page, cx| {
            let (copied, refreshed) = job.await;
            let _ = page.update_in(cx, |p, w, cx| {
                let status = match &copied {
                    Ok(_) => tr("已复制文件").into(),
                    Err(e) => format!("复制失败 · {e}"),
                };
                let next = parent.update(cx, |parent, cx| {
                    parent.busy = false;
                    match refreshed {
                        Ok(data) => {
                            parent.grid.data = data;
                            parent.apply_filter(cx);
                            parent.status = status.clone();
                        }
                        Err(e) => parent.status = format!("{status} · 刷新失败 · {e}"),
                    }
                    cx.notify();
                    if copied.is_err() {
                        return None;
                    }
                    let file = parent
                        .grid
                        .difference_file(&review.file, true)
                        .or_else(|| {
                            parent
                                .grid
                                .data
                                .rows
                                .iter()
                                .filter_map(|row| row.file.as_ref())
                                .find(|file| file.rel == review.file)
                        })?;
                    parent.review_child(file, &review, cx)
                });
                p.busy = false;
                if copied.is_ok() {
                    if let Some(spec) = next {
                        p.spec = spec;
                    }
                    p.reload(w, cx);
                }
                p.status = status;
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn review_child(
        &self,
        file: &crate::compare::FileEntry,
        review: &FolderReview,
        cx: &App,
    ) -> Option<Spec> {
        let mut spec = self.folder_child(file, cx)?;
        spec.folder_review = Some(FolderReview {
            file: file.rel.clone(),
            ..review.clone()
        });
        Some(spec)
    }
}

impl Page {
    pub(super) fn choose_sync_action(&mut self, choice: SyncChoice, cx: &mut Context<Self>) {
        if self.busy || self.loading {
            return;
        }
        let selected = self.sync_selection();
        let data = &mut self.grid.data;
        let result = (|| -> Result<()> {
            ensure!(!selected.is_empty(), "请选中要修改的同步操作");
            let actions = selected
                .iter()
                .map(|&index| choice.action(&data.sync[index], &data.sync_paths[index]))
                .collect::<Result<Vec<_>>>()?;
            for (index, action) in selected.into_iter().zip(actions) {
                let row = &mut data.rows[index];
                let (tag, description, color) = match action {
                    SyncAction::Generated(op) => {
                        use sync::SyncOp;
                        let tag = match op {
                            SyncOp::Skip { .. } => Tag::Equal,
                            SyncOp::Delete { .. }
                            | SyncOp::RmDir { .. }
                            | SyncOp::Conflict { .. } => Tag::Delete,
                            _ => Tag::Replace,
                        };
                        let description = if let SyncOp::Delete { rel } = &op {
                            format!("删除右侧 {rel}")
                        } else {
                            op.describe()
                        };
                        (op.tag(), description, tag)
                    }
                    SyncAction::DeleteLeft(path) => ("-", format!("删除左侧 {path}"), Tag::Delete),
                };
                row.cells = vec![tag.into(), description];
                row.tag = color;
                if matches!(choice, SyncChoice::Automatic) {
                    data.sync_overrides.remove(&index);
                } else {
                    data.sync_overrides.insert(index, choice);
                }
            }
            Ok(())
        })();
        self.status = result.map_or_else(
            |error| error.to_string(),
            |()| format!("已手动设置 {} 项同步操作", data.sync_overrides.len()),
        );
        cx.notify();
    }

    fn sync_selection(&self) -> BTreeSet<usize> {
        self.grid
            .selected
            .iter()
            .filter_map(|&i| self.grid.visible.get(i).copied())
            .filter(|&i| i < self.grid.data.sync.len())
            .collect()
    }

    pub(super) fn execute_sync(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.loading || self.grid.data.sync.is_empty() {
            return;
        }
        let preview = self.grid.data.sync.clone();
        let paths = self.grid.data.sync_paths.clone();
        let overrides = self.grid.data.sync_overrides.clone();
        let rows = if self.grid.selected.is_empty() {
            (0..preview.len()).collect::<Vec<_>>()
        } else {
            self.sync_selection().into_iter().collect()
        };
        let mut removals = 0;
        let rows = rows
            .into_iter()
            .filter(|&index| {
                let choice = overrides
                    .get(&index)
                    .copied()
                    .unwrap_or(SyncChoice::Automatic);
                match choice.action(&preview[index], &paths[index]) {
                    Ok(SyncAction::Generated(
                        sync::SyncOp::Skip { .. } | sync::SyncOp::Conflict { .. },
                    )) => false,
                    Ok(SyncAction::Generated(
                        sync::SyncOp::Delete { .. } | sync::SyncOp::RmDir { .. },
                    ))
                    | Ok(SyncAction::DeleteLeft(_)) => {
                        removals += 1;
                        true
                    }
                    _ => true,
                }
            })
            .collect::<Vec<_>>();
        if rows.is_empty() {
            self.status = "没有可执行的操作".into();
            cx.notify();
            return;
        }
        if !confirm(&format!(
            "{}\n{}\n{}\n执行 {} 项操作，其中删除 {removals} 项。",
            self.spec.sync_mode.label(),
            self.spec.left,
            self.spec.right,
            rows.len()
        )) {
            return;
        }
        let spec = self.spec.for_disk(cx);
        let total = rows.len();
        let (sender, mut progress) = tokio::sync::watch::channel(0);
        let pause = SyncPause::default();
        let control = Arc::clone(&pause.0);
        self.sync_pause = Some(pause);
        self.busy = true;
        self.sync_failures.clear();
        self.status = "正在核对同步预览…".into();
        let mut job = cx.background_spawn(async move {
            spec.apply_sync(&preview, &paths, &rows, &overrides, |completed| {
                sender.send_replace(completed);
                if completed < total {
                    control.wait();
                }
            })
        });
        self.pending = Some(cx.spawn_in(w, async move |page, cx| {
            let result = loop {
                tokio::select! {
                    result = &mut job => break result,
                    Ok(()) = progress.changed() => {
                        let completed = *progress.borrow_and_update();
                        if page.update(cx, |this, cx| {
                            let state = if this.sync_pause.as_ref().is_some_and(SyncPause::paused) {
                                tr("同步已暂停")
                            } else {
                                tr("正在同步")
                            };
                            this.status = format!("{state} · {completed}/{total}");
                            cx.notify();
                        }).is_err() {
                            return;
                        }
                    }
                }
            };
            let _ = page.update_in(cx, |this, w, cx| {
                this.busy = false;
                this.sync_pause = None;
                this.reload(w, cx);
                match result {
                    Ok(run) => {
                        this.status =
                            format!("完成 {} 项，失败 {} 项", run.completed, run.failures.len());
                        this.sync_failures = run.failures;
                    }
                    Err(e) => this.status = format!("同步未完成 · {e}"),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn toggle_sync_pause(&mut self, cx: &mut Context<Self>) {
        if let Some(pause) = &self.sync_pause {
            self.status = if pause.toggle() {
                tr("将在当前文件操作结束后暂停")
            } else {
                tr("正在同步")
            }
            .into();
            cx.notify();
        }
    }

    pub(super) fn show_sync_failures(&self, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt;
        let failures = self.sync_failures.clone();
        w.open_alert_dialog(cx, move |dialog, _, _| {
            dialog.title(tr("同步失败详情")).child(
                div()
                    .id("sync-failure-list")
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(failures.iter().cloned().map(|error| div().child(error))),
            )
        });
    }

    pub(super) fn report(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.loading || self.busy {
            return;
        }
        let dialog = rfd::FileDialog::new()
            .set_title("导出比较报告")
            .set_file_name("duetdiff-report.html")
            .add_filter("HTML", &["html"])
            .add_filter("文本", &["txt"])
            .add_filter("CSV", &["csv"]);
        let Some(target) = dialog.save_file() else {
            return;
        };
        let format = ext(&target.to_string_lossy());
        let protection = settings::Settings::protection(cx);
        if let Some(data) = &self.grid.data.directory {
            let [left, right] = self.spec.paths().map(str::to_owned);
            let data = data.clone();
            let limits = self.spec.report_details;
            self.run_disk_job(w, cx, "正在导出报告…", false, move || {
                let body = match format.as_str() {
                    "csv" => crate::report::render_csv(&left, &right, &data),
                    "txt" => crate::report::render_txt(&left, &right, &data),
                    _ => crate::htmlreport::render_html_details(
                        &left,
                        &right,
                        &data,
                        &crate::report::fmt_mtime_pub(std::time::SystemTime::now()),
                        None,
                        true,
                        limits,
                    ),
                };
                protection.backup(&target)?;
                std::fs::write(&target, body)?;
                Ok(format!("已导出 {}", target.display()))
            });
            return;
        }
        match self.report_content(&format).and_then(|body| {
            protection.backup(&target)?;
            Ok(std::fs::write(&target, body)?)
        }) {
            Ok(()) => self.status = format!("已导出 {}", target.display()),
            Err(e) => error(e),
        }
        cx.notify();
    }

    pub(super) fn configure_report(&mut self, cx: &mut Context<Self>) {
        let value = self.option.read(cx).value();
        let parsed = value.split_once(',').and_then(|(count, kib)| {
            Some(crate::htmlreport::DetailLimits {
                files: count.trim().parse().ok()?,
                kib: kib.trim().parse().ok()?,
            })
        });
        self.status = if let Some(limits) = parsed {
            self.spec.report_details = limits;
            let count = if limits.files == 0 {
                tr("全部").to_owned()
            } else {
                limits.files.to_string()
            };
            format!("HTML 报告详情 · {count} 个文件 · 每侧 {} KiB", limits.kib)
        } else {
            tr("请输入文件数,KiB，例如 0,512").into()
        };
        cx.notify();
    }

    pub(super) fn print_report(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.loading || self.busy {
            return;
        }
        let body = if let Some(data) = &self.grid.data.directory {
            let [left, right] = self.spec.paths();
            Ok(crate::report::render_txt(left, right, data))
        } else {
            self.report_content("txt")
        };
        match body {
            Ok(body) => self.run_disk_job(w, cx, "正在打印报告…", false, move || {
                crate::compare::print_text(&body)?;
                Ok(tr("已发送打印任务").into())
            }),
            Err(error) => {
                self.status = error.to_string();
                cx.notify();
            }
        }
    }

    pub(super) fn snapshot_action(
        &mut self,
        side: usize,
        save: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.loading {
            return;
        }
        let snapshot = rfd::FileDialog::new().add_filter(crate::APP_NAME, &["json"]);
        if save {
            let source = self.spec.paths()[side].to_owned();
            if source.is_empty() {
                self.status = tr("请先选择源目录").into();
                cx.notify();
                return;
            }
            if let Some(path) = snapshot
                .set_file_name("folder.bcr-snapshot.json")
                .save_file()
            {
                let spec = self.spec.for_disk(cx);
                self.run_disk_job(w, cx, "正在保存快照…", false, move || {
                    spec.protection.backup(&path)?;
                    vfs::snapshot::save(&source, &path, &spec.folder_filter()?)?;
                    Ok(format!("已保存快照 {}", path.display()))
                });
            }
        } else if let Some(path) = snapshot.pick_file() {
            self.set_side_path(side, format!("snapshot://{}", path.display()), w, cx);
        }
    }

    fn report_content(&self, format: &str) -> Result<String> {
        let [left, right] = self.spec.paths();
        let rows = if self.text() {
            let Some(model) = &self.model else {
                bail!("没有可导出的结果");
            };
            ensure!(!self.stale, "请等待差异更新");
            let texts = model
                .text
                .each_ref()
                .map(|s| s.split_inclusive('\n').collect::<Vec<_>>());
            model
                .pairs
                .iter()
                .filter_map(|pair| {
                    let tag = pair.left.map(|i| model.tags[0][i]).unwrap_or(Tag::Insert);
                    (tag != Tag::Equal).then(|| {
                        [pair.left, pair.right]
                            .into_iter()
                            .enumerate()
                            .map(|(side, line)| {
                                line.map(|i| {
                                    format!(
                                        "{}  {}",
                                        i + 1,
                                        texts[side][i].trim_end_matches(['\r', '\n'])
                                    )
                                })
                                .unwrap_or_default()
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect::<Vec<_>>()
        } else {
            self.grid
                .data
                .rows
                .iter()
                .filter(|r| r.tag != Tag::Equal)
                .map(|r| r.cells.clone())
                .collect()
        };
        let title = format!("{} · {}", self.spec.kind.info().0, self.spec.title());
        let summary = if self.text() {
            format!("{} 行差异", rows.len())
        } else {
            self.grid.data.summary.clone()
        };
        if format == "csv" {
            return Ok(crate::csvcmp::serialize_csv(
                &crate::csvcmp::Table {
                    headers: vec![],
                    rows,
                },
                ',',
            ));
        }
        if format == "txt" {
            return Ok(format!(
                "{title}\n{summary}\n{left}\n{right}\n\n{}",
                rows.iter()
                    .map(|r| r.join("\t"))
                    .collect::<Vec<_>>()
                    .join("\n")
            ));
        }
        use crate::htmlreport::escape;
        let rows = rows
            .iter()
            .map(|r| {
                format!(
                    "<tr>{}</tr>",
                    r.iter()
                        .map(|s| format!("<td>{}</td>", escape(s)))
                        .collect::<String>()
                )
            })
            .collect::<String>();
        Ok(format!("<!doctype html><meta charset=utf-8><title>{0}</title><style>body{{font:16px system-ui;margin:2rem}}table{{border-collapse:collapse;width:100%}}td{{padding:.4rem;border:1px solid #bbc3ce;white-space:pre-wrap;font:14px monospace}}tr:nth-child(even){{background:#f0f3f7}}</style><h1>{0}</h1><p>{1}</p><p>{2}<br>{3}</p><table>{rows}</table>",escape(&title),escape(&summary),escape(left),escape(right)))
    }
}

#[derive(Clone, Copy)]
pub(super) enum EditGrid {
    SetCell,
    InsertRow,
    InsertBlankRow(bool),
    InsertNamedColumn(bool),
    DeleteColumn,
    CopyCell(usize),
    DeleteRow,
    InsertColumn,
    SortRows,
    CopyRow(usize),
    HexReplace,
    HexFind(bool),
    HexSubstitute(bool),
    HexOffset,
    HexOrder(crate::hexview::HexValueMode),
    HexAddress,
    HexAlign,
    CsvKey,
    CsvColumns,
    CsvByName,
    CsvMap,
    CsvIgnore,
    CsvTolerance,
    CsvDateTolerance,
    CsvPart(usize, usize),
    CsvSheet([Option<usize>; 2]),
    Clipboard,
}
impl Page {
    pub(super) fn grid_edit(&mut self, op: EditGrid, cx: &mut Context<Self>) {
        let result = self.apply_grid_edit(op, cx);
        if let Err(e) = result {
            self.status = e.to_string();
        }
        cx.notify();
    }

    fn search_hex(
        &mut self,
        back: bool,
        replace_all: Option<bool>,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        use super::edit_commands::{ByteChange, Change};
        let value = self.option.read(cx).value();
        let (pattern, replacement) = match (value.split_once('='), replace_all) {
            (Some((query, new)), Some(_)) => (query, Some(formats::parse_hex_selection(new)?)),
            (None, Some(_)) => bail!("请输入原字节=新字节"),
            (Some((query, _)), None) => (query, None),
            (None, None) => (value.as_ref(), None),
        };
        let query = formats::parse_hex_selection(pattern)?;
        ensure!(!query.is_empty(), "请输入要查找的十六进制字节");
        let Some(hex) = self.grid.data.hex.as_mut() else {
            return Ok(());
        };
        let side = self.side;
        let selected = self
            .grid
            .cursor
            .and_then(|i| self.grid.visible.get(i))
            .map(|&row| hex.range(side, row));
        let hit = hex.found.as_ref().filter(|hit| {
            hit.side == side
                && hit.query == query
                && selected.as_ref().is_some_and(|r| r.contains(&hit.offset))
        });
        let previous = hit.map(|hit| hit.offset);
        let bytes = &hex.bytes[side];
        let start = previous
            .unwrap_or_else(|| {
                selected
                    .as_ref()
                    .map_or(if back { bytes.len() } else { 0 }, |r| r.start)
            })
            .min(bytes.len());
        let matches = || {
            bytes
                .windows(query.len())
                .enumerate()
                .filter_map(|(i, b)| (b == query).then_some(i))
        };
        let offset = if replace_all == Some(true) {
            matches().next()
        } else if back {
            matches()
                .rev()
                .find(|&i| i < start)
                .or_else(|| matches().next_back())
        } else if let Some(resume) = hit.and_then(|hit| hit.resume) {
            // Do not match the prefix of bytes we have just inserted.
            matches()
                .find(|&i| i >= resume)
                .or_else(|| matches().find(|&i| i < start))
        } else {
            matches()
                .find(|&i| i > start || i == start && (previous.is_none() || replacement.is_some()))
                .or_else(|| matches().next())
        };
        let Some(offset) = offset else {
            bail!("未找到匹配字节")
        };
        let mut count = 0;
        let resume = replacement.as_ref().map(|new| offset + new.len());
        if let Some(new) = replacement {
            ensure!(new != query, "替换前后字节相同");
            let change = if replace_all == Some(true) {
                let limit = crate::encoding::env_max_bytes();
                let mut result = Vec::new();
                let mut cursor = 0;
                for i in matches() {
                    if i < cursor {
                        continue;
                    }
                    let extra = i - cursor + new.len();
                    let length = result.len().saturating_add(extra);
                    ensure!(
                        limit == 0 || length as u64 <= limit,
                        "替换结果超过文件大小限制"
                    );
                    result.try_reserve(extra)?;
                    result.extend_from_slice(&bytes[cursor..i]);
                    result.extend_from_slice(&new);
                    cursor = i + query.len();
                    count += 1;
                }
                ensure!(
                    limit == 0 || (result.len() + bytes.len() - cursor) as u64 <= limit,
                    "替换结果超过文件大小限制"
                );
                result.try_reserve(bytes.len() - cursor)?;
                result.extend_from_slice(&bytes[cursor..]);
                let new_len = result.len();
                let old = std::mem::replace(&mut hex.bytes[side], result);
                ByteChange {
                    offset: 0,
                    old,
                    new_len,
                }
            } else {
                count = 1;
                let new_len = new.len();
                let old = hex.bytes[side]
                    .splice(offset..offset + query.len(), new)
                    .collect();
                ByteChange {
                    offset,
                    old,
                    new_len,
                }
            };
            self.edit_history.record(Change::Bytes(side, vec![change]));
            self.modified[side] = hex.is_modified(side);
            (self.grid.data.rows, self.grid.data.summary) = hex.rows(&self.spec);
        }
        let address = offset.min(hex.bytes[side].len().saturating_sub(1));
        let target =
            (0..self.grid.data.rows.len()).find(|&i| hex.range(side, i).contains(&address));
        hex.found = Some(formats::HexMatch {
            side,
            offset,
            query,
            resume,
        });
        self.find = false;
        self.filter = 0;
        self.apply_filter(cx);
        if let Some(i) = self
            .grid
            .visible
            .iter()
            .position(|&row| Some(row) == target)
        {
            self.grid.select(i, false, false);
            self.grid.scroll.scroll_to_item(i, ScrollStrategy::Center);
        }
        let action = if count == 0 {
            "找到匹配".into()
        } else {
            format!("已替换 {count} 处")
        };
        self.status = format!(
            "{action} · {} · 偏移 0x{offset:X}",
            if side == 0 { "左侧" } else { "右侧" }
        );
        Ok(())
    }

    pub(super) fn apply_grid_edit(&mut self, op: EditGrid, cx: &mut Context<Self>) -> Result<()> {
        use super::edit_commands::{ByteChange, Change};
        use EditGrid::*;
        ensure!(!self.busy && !self.loading, "请等待当前操作完成");
        match op {
            HexFind(back) => return self.search_hex(back, None, cx),
            HexSubstitute(all) => return self.search_hex(false, Some(all), cx),
            _ => {}
        }
        let mut record = None;
        let value = self.option.read(cx).value();
        let row = self
            .grid
            .cursor
            .and_then(|i| self.grid.visible.get(i).copied());
        let side = self.side;
        if matches!(
            op,
            HexOrder(_) | HexAddress | HexAlign | HexOffset | HexReplace
        ) || (matches!(op, CopyRow(_) | Clipboard) && self.spec.kind == Kind::Hex)
        {
            let Some(hex) = self.grid.data.hex.as_mut() else {
                return Ok(());
            };
            match op {
                HexOrder(mode) => self.spec.hex_mode = mode,
                HexAddress => self.spec.hex_decimal = !self.spec.hex_decimal,
                HexAlign => self.spec.hex_align = !self.spec.hex_align,
                HexOffset => {
                    let offset = value.trim();
                    let offset = if self.spec.hex_decimal {
                        offset.parse()?
                    } else {
                        usize::from_str_radix(offset.trim_start_matches("0x"), 16)?
                    };
                    let Some(i) = self.grid.visible.iter().position(|&i| {
                        if self.spec.hex_align {
                            hex.range(side, i).contains(&offset)
                        } else {
                            i == offset / 16
                        }
                    }) else {
                        bail!("该偏移不在当前列表中")
                    };
                    if self.spec.hex_mode == hex_mode::HexValueMode::Raw
                        && offset < hex.bytes[side].len()
                    {
                        self.select_byte(i, side, offset, cx);
                    } else {
                        self.grid.select(i, false, false);
                    }
                    self.grid.scroll.scroll_to_item(i, ScrollStrategy::Center);
                    return Ok(());
                }
                HexReplace | CopyRow(_) => {
                    let row = row.unwrap_or(0);
                    let (target, bytes) = match op {
                        CopyRow(to) => (to, hex.line(1 - to, row).to_vec()),
                        _ => (side, formats::parse_hex(value.as_ref())?),
                    };
                    let old = hex.line(target, row).to_vec();
                    let offset = hex.range(target, row).start;
                    hex.replace_line(target, row, &bytes)?;
                    if old != bytes {
                        record = Some(Change::Bytes(
                            target,
                            vec![ByteChange {
                                offset,
                                old,
                                new_len: bytes.len(),
                            }],
                        ));
                    }
                    self.modified[target] = hex.is_modified(target);
                }
                Clipboard => {
                    let Some(row) = row else {
                        bail!("请先选中一行")
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        crate::hexview::hex_values_text(hex.line(side, row), Default::default())
                            .trim()
                            .into(),
                    ));
                    return Ok(());
                }
                _ => unreachable!(),
            }
            (self.grid.data.rows, self.grid.data.summary) = hex.rows(&self.spec);
        } else {
            let Some(table) = self.grid.data.table.as_mut() else {
                return Ok(());
            };
            let row = row.unwrap_or(0);
            let indices = table.row_indices(row);
            let column = |text: &str| -> Result<usize> {
                let n = text.trim().parse::<usize>()?;
                n.checked_sub(1)
                    .ok_or_else(|| anyhow::anyhow!("列号从 1 开始"))
            };
            let edit_side = match op {
                CopyCell(to) | CopyRow(to) => Some(to),
                SetCell | InsertRow | InsertBlankRow(_) | DeleteRow | InsertColumn
                | InsertNamedColumn(_) | DeleteColumn | SortRows => Some(side),
                _ => None,
            };
            if let Some(target) = edit_side {
                ensure!(
                    self.spec.member.iter().all(String::is_empty) && !table.read_only(),
                    "归档、远程或导入的表格使用只读视图"
                );
                record = Some(Change::Table(target, table.tables[target].clone()));
            }
            let selected_column = || {
                self.selected_cell
                    .filter(|&(r, s, _)| r == row && s == side)
                    .map(|(_, _, col)| col)
                    .ok_or_else(|| anyhow::anyhow!("请选择单元格"))
            };
            let mut changed = None;
            match op {
                CsvKey => {
                    let k = value.trim();
                    if !k.is_empty() {
                        let keys = table
                            .keys(Some(k), &self.spec.table_rules)
                            .ok_or_else(|| anyhow::anyhow!("两侧必须有指定的主键列"))?;
                        ensure!(
                            [0, 1]
                                .into_iter()
                                .all(|side| table.column_index(side, &keys[side]).is_some()),
                            "两侧必须有指定的主键列"
                        );
                        ensure!(
                            table.tables.iter().zip(&keys).all(|(t, key)| {
                                let mut keys = std::collections::HashSet::new();
                                t.rows.iter().all(|r| {
                                    t.key_of(r, key)
                                        .is_some_and(|v| !v.is_empty() && keys.insert(v))
                                })
                            }),
                            "主键值不能为空或重复"
                        );
                    }
                    self.spec.csv_key = (!k.is_empty()).then(|| k.to_owned());
                }
                CsvColumns => table.hide_equal_columns = !table.hide_equal_columns,
                CsvSheet(indices) => {
                    self.spec.manual_parts = true;
                    for (side, index) in indices.into_iter().enumerate() {
                        if let Some(i) = index {
                            table.select_part(side, i)?;
                            self.spec.table_parts[side] = i;
                        } else {
                            table.tables[side] = crate::csvcmp::Table::new("", ',', false);
                        }
                        self.spec.missing_part[side] = index.is_none();
                    }
                    self.anchor_start = None;
                }
                CsvPart(side, index) => {
                    self.spec.manual_parts = true;
                    self.spec.missing_part[side] = false;
                    table.select_part(side, index)?;
                    self.spec.table_parts[side] = index;
                    self.anchor_start = None;
                }
                CsvByName => self.spec.table_rules.by_name = !self.spec.table_rules.by_name,
                CsvMap => {
                    let mut used = [
                        std::collections::BTreeSet::new(),
                        std::collections::BTreeSet::new(),
                    ];
                    let mut mapping = Vec::new();
                    for entry in value.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                        let (left, right) = entry
                            .split_once('=')
                            .ok_or_else(|| anyhow::anyhow!("列映射格式为 左列名=右列名"))?;
                        let pair = [left, right].map(str::trim);
                        for (side, name) in pair.into_iter().enumerate() {
                            ensure!(
                                table.tables[side]
                                    .headers
                                    .iter()
                                    .filter(|h| h.as_str() == name)
                                    .count()
                                    == 1
                                    && used[side].insert(name),
                                "列名不存在或重复：{name}"
                            );
                        }
                        mapping.push(pair.map(str::to_owned));
                    }
                    self.spec.table_rules.mapping = mapping;
                }
                CsvIgnore => {
                    let mut ignored = value
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect::<Vec<_>>();
                    ignored.sort();
                    ignored.dedup();
                    ensure!(
                        ignored
                            .iter()
                            .all(|name| table.tables.iter().any(|t| t.headers.contains(name))),
                        "忽略列必须使用现有列名"
                    );
                    self.spec.table_rules.ignored = ignored;
                }
                CsvTolerance => {
                    let tolerance = (!value.trim().is_empty())
                        .then(|| value.trim().parse::<f64>())
                        .transpose()?;
                    ensure!(
                        tolerance.is_none_or(|n| n.is_finite() && n >= 0.),
                        "容差必须为有限非负数"
                    );
                    self.spec.table_rules.tolerance = tolerance;
                }
                CsvDateTolerance => {
                    self.spec.table_rules.date_tolerance_seconds = (!value.trim().is_empty())
                        .then(|| value.trim().parse::<u64>())
                        .transpose()?;
                }
                Clipboard => {
                    let cells = if row == 0 {
                        &table.tables[side].headers
                    } else {
                        let i = indices[side].ok_or_else(|| anyhow::anyhow!("当前侧没有这一行"))?;
                        &table.tables[side].rows[i]
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(cells.join("\t")));
                    return Ok(());
                }
                CopyRow(to) => {
                    let source =
                        indices[1 - to].ok_or_else(|| anyhow::anyhow!("源侧没有这一行"))?;
                    let values = if self.spec.table_rules.by_name
                        || !self.spec.table_rules.mapping.is_empty()
                    {
                        let mut target = indices[to].map_or_else(
                            || vec![String::new(); table.tables[to].headers.len()],
                            |row| table.tables[to].rows[row].clone(),
                        );
                        for pair in table.display_columns() {
                            if let (Some(src), Some(dst)) = (pair[1 - to], pair[to]) {
                                if dst >= target.len() {
                                    target.resize(dst + 1, String::new());
                                }
                                target[dst] = table.tables[1 - to].rows[source]
                                    .get(src)
                                    .cloned()
                                    .unwrap_or_default();
                            }
                        }
                        target
                    } else {
                        table.tables[1 - to].rows[source].clone()
                    };
                    let dest = &mut table.tables[to].rows;
                    if let Some(i) = indices[to] {
                        dest[i] = values;
                    } else {
                        dest.push(values);
                    }
                    changed = Some(to);
                }
                CopyCell(to) => {
                    let col = selected_column()?;
                    let other = table
                        .matching_column(side, col)
                        .ok_or_else(|| anyhow::anyhow!("另一侧没有对应列"))?;
                    let [src_col, col] = if side == to {
                        [other, col]
                    } else {
                        [col, other]
                    };
                    let text = table
                        .cells(1 - to, row)
                        .and_then(|r| r.get(src_col))
                        .cloned()
                        .ok_or_else(|| anyhow::anyhow!("源侧没有该单元格"))?;
                    let t = &mut table.tables[to];
                    ensure!(col < t.headers.len(), "目标侧没有该列");
                    let dest = if row == 0 {
                        &mut t.headers
                    } else {
                        &mut t.rows[indices[to].ok_or_else(|| anyhow::anyhow!("目标侧没有该行"))?]
                    };
                    if col >= dest.len() {
                        dest.resize(col + 1, String::new());
                    }
                    dest[col] = text;
                    changed = Some(to);
                }
                InsertBlankRow(after) => {
                    let t = &mut table.tables[side];
                    let index = indices[side]
                        .map_or(if row == 0 { 0 } else { t.rows.len() }, |i| {
                            i + usize::from(after)
                        });
                    t.rows.insert(index, vec![String::new(); t.headers.len()]);
                    changed = Some(side);
                }
                InsertNamedColumn(after) => {
                    let col = selected_column()? + usize::from(after);
                    let t = &mut table.tables[side];
                    ensure!(
                        col <= t.headers.len() && !value.trim().is_empty(),
                        "请填写有效的列名"
                    );
                    t.headers.insert(col, value.trim().into());
                    for row in &mut t.rows {
                        if row.len() < col {
                            row.resize(col, String::new());
                        }
                        row.insert(col, String::new());
                    }
                    changed = Some(side);
                }
                DeleteColumn => {
                    let col = selected_column()?;
                    let t = &mut table.tables[side];
                    ensure!(
                        col < t.headers.len() && t.headers.len() > 1,
                        "表格必须保留至少一列"
                    );
                    if let Some(key) = self.spec.csv_key.as_ref() {
                        ensure!(
                            t.headers.get(col) != Some(key)
                                && !key.parse::<usize>().is_ok_and(|i| i >= col),
                            "删除该列前请清除主键对齐"
                        );
                    }
                    t.headers.remove(col);
                    for row in &mut t.rows {
                        if col < row.len() {
                            row.remove(col);
                        }
                    }
                    changed = Some(side);
                }
                SetCell => {
                    let (col, text) = if let Some((_, _, col)) = self
                        .cell
                        .filter(|(cell_row, cell_side, _)| *cell_row == row && *cell_side == side)
                    {
                        (col, value.as_ref())
                    } else {
                        let (index, text) = value
                            .split_once('=')
                            .ok_or_else(|| anyhow::anyhow!("请输入 列号=新内容"))?;
                        (column(index)?, text)
                    };
                    let t = &mut table.tables[side];
                    ensure!(col < t.headers.len(), "列号超出范围");
                    let cells = if row == 0 {
                        &mut t.headers
                    } else {
                        let i = indices[side].ok_or_else(|| anyhow::anyhow!("当前侧没有这一行"))?;
                        &mut t.rows[i]
                    };
                    if cells.len() <= col {
                        cells.resize(col + 1, String::new());
                    }
                    cells[col] = text.to_owned();
                    changed = Some(side);
                }
                InsertRow => {
                    let t = &mut table.tables[side];
                    let i = indices[side].unwrap_or(t.rows.len());
                    let fields = if value.is_empty() {
                        vec![String::new(); t.headers.len()]
                    } else {
                        let mut rows = crate::csvcmp::parse_csv(&value, table.delimiters[side]);
                        ensure!(rows.len() == 1, "请输入一行表格内容");
                        rows.remove(0)
                    };
                    t.rows.insert(i, fields);
                    changed = Some(side);
                }
                DeleteRow => {
                    let i = indices[side].ok_or_else(|| anyhow::anyhow!("请选择当前侧的数据行"))?;
                    table.tables[side].rows.remove(i);
                    changed = Some(side);
                }
                InsertColumn => {
                    let t = &mut table.tables[side];
                    let i = if let Some((n, _)) = value.split_once('=') {
                        column(n)?
                    } else {
                        t.headers.len()
                    };
                    let name = value
                        .split_once('=')
                        .map_or(value.as_ref(), |(_, name)| name);
                    ensure!(
                        i <= t.headers.len() && !name.trim().is_empty(),
                        "请填写有效的列名和位置"
                    );
                    t.headers.insert(i, name.into());
                    for r in &mut t.rows {
                        if r.len() < i {
                            r.resize(i, String::new())
                        }
                        r.insert(i, String::new());
                    }
                    changed = Some(side);
                }
                SortRows => {
                    let c = column(value.trim().trim_start_matches('-'))?;
                    let t = &mut table.tables[side];
                    ensure!(c < t.headers.len(), "无效列号");
                    let descending = value.trim_start().starts_with('-');
                    t.rows.sort_by(|a, b| {
                        let order = a.get(c).cmp(&b.get(c));
                        if descending {
                            order.reverse()
                        } else {
                            order
                        }
                    });
                    changed = Some(side);
                }
                _ => unreachable!(),
            }
            if let Some(Change::Table(side, old)) = &record {
                if old == &table.tables[*side] {
                    record = None;
                }
            }
            if let Some(side) = changed {
                if matches!(
                    op,
                    InsertRow | InsertBlankRow(_) | DeleteRow | SortRows | CsvKey
                ) {
                    table.anchors.clear();
                }
                self.modified[side] = table.is_modified(side);
            }
            if matches!(op, CsvKey) {
                table.anchors.clear();
            }
            if matches!(
                op,
                CsvKey | CsvByName | CsvMap | CsvIgnore | CsvTolerance | CsvDateTolerance
            ) {
                table.compare_sheets(self.spec.csv_key.as_deref(), &self.spec.table_rules);
            }
            (self.grid.data.rows, self.grid.data.summary) =
                table.rows(self.spec.csv_key.as_deref(), &self.spec.table_rules);
            self.grid.data.table_columns = table.visible_columns();
        }
        if let Some(change) = record {
            self.edit_history.record(change);
        }
        let selected_cell = self.selected_cell;
        self.apply_filter(cx);
        self.cell = None;
        self.selected_cell = None;
        if let Some(i) = row.and_then(|row| self.grid.visible.iter().position(|&i| i == row)) {
            self.grid.select(i, false, false);
            if matches!(op, SetCell | CopyCell(_) | HexReplace) {
                self.selected_cell = selected_cell;
            }
        }
        self.status.clear();
        Ok(())
    }

    pub(super) fn save_grid(&mut self, side: usize, ask: bool, cx: &mut Context<Self>) {
        if self.loading
            || self
                .grid
                .data
                .table
                .as_ref()
                .is_some_and(|table| table.read_only())
        {
            return;
        }
        let path = self.spec.paths()[side];
        if !ask && !path.is_empty() && !self.modified[side] {
            return;
        }
        let must_export = self
            .grid
            .data
            .table
            .as_ref()
            .is_some_and(|t| !t.sources[side].writable);
        let target = if ask || path.is_empty() || must_export {
            rfd::FileDialog::new().save_file()
        } else {
            Some(path.into())
        };
        let Some(target) = target else { return };
        if self.spec.is_container_path(&target) {
            error("不能用单个文件覆盖归档");
            return;
        }
        let original = self.spec.member[side].is_empty()
            && (target == Path::new(path)
                || (!path.is_empty()
                    && target.exists()
                    && target.canonicalize().ok() == Path::new(path).canonicalize().ok()));
        let result = if let Some(hex) = self.grid.data.hex.as_mut() {
            formats::write_hex(
                hex,
                side,
                &target,
                original,
                &settings::Settings::protection(cx),
            )
        } else if let Some(table) = self.grid.data.table.as_mut() {
            let value = if self.modified[side] {
                table.serialize(side)
            } else {
                table.sources[side].file.text.clone()
            };
            table.sources[side].save(
                &target,
                value,
                original,
                &settings::Settings::protection(cx),
            )
        } else {
            return;
        };
        match result {
            Ok(()) => {
                if !original {
                    self.spec.folder_review = None;
                }
                let path = target.to_string_lossy().into_owned();
                if side == 0 {
                    self.spec.left = path
                } else {
                    self.spec.right = path
                }
                self.spec.member[side].clear();
                self.modified[side] = false;
                if let Some(table) = self.grid.data.table.as_mut() {
                    table.mark_saved(side);
                }
                self.status = format!("已保存 {}", target.display());
                self.remember_files(cx);
                self.refresh_parent(cx);
            }
            Err(e) => error(e),
        }
        cx.notify();
    }

    pub(super) fn update_image(
        &mut self,
        edit: impl FnOnce(&mut formats::ImageOptions) -> Result<()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading || self.busy {
            return;
        }
        let Some(picture) = self.grid.data.picture.clone() else {
            return;
        };
        let mut options = self.spec.image.clone();
        if let Err(e) = edit(&mut options) {
            self.status = e.to_string();
            cx.notify();
            return;
        }
        self.busy = true;
        let render = options.clone();
        let job = cx.background_spawn(async move { picture.render(&render) });
        self.pending = Some(cx.spawn_in(w, async move |page, cx| {
            let result = job.await;
            let _ = page.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok((images, summary)) => {
                        this.spec.image = options;
                        this.grid.data.images = images;
                        this.grid.data.summary = summary;
                        this.status.clear();
                    }
                    Err(e) => this.status = e.to_string(),
                }
                cx.notify()
            });
        }));
        cx.notify()
    }
}

impl Page {
    pub(super) fn restore_merge(&mut self, redo: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.manual_output(cx) && self.grid.restore_merge(redo) {
            self.modified[0] = self.grid.merge_dirty();
            self.update_merge_preview(w, cx);
            self.status.clear();
            cx.notify();
        }
    }

    pub(super) fn manual_output(&self, cx: &App) -> bool {
        self.spec.kind == Kind::Merge
            && self.grid.data.merge.is_some()
            && self.output.read(cx).text() != self.generated_output.as_str()
    }

    pub(super) fn recheck_output(&mut self, cx: &App) {
        self.modified[0] = self.saved_output.as_ref().map_or_else(
            || self.grid.merge_dirty() || self.manual_output(cx),
            |saved| self.output.read(cx).text() != saved.as_str(),
        );
    }

    pub(super) fn update_merge_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((text, _)) = self.grid.data.merge_text(&self.spec) {
            self.generated_output = text.clone();
            self.output.update(cx, |s, cx| s.set_value(text, w, cx));
            self.recheck_output(cx);
        }
    }

    pub(super) fn save_merge(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.picking || self.busy || self.loading || self.grid.data.merge.is_none() {
            return;
        }
        let text = self.output.read(cx).value();
        let has_markers = text.lines().any(|line| line.starts_with("<<<<<<< "))
            && text.lines().any(|line| line.starts_with(">>>>>>> "));
        let path = Path::new(&self.spec.out);
        let directory = path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("merged.txt")
            .to_owned();
        self.picking = true;
        cx.spawn_in(w, async move |page, cx| {
            let result = async {
                if has_markers {
                    let answer = cx.update(|w, cx| {
                        w.prompt(
                            PromptLevel::Warning,
                            tr("合并结果含有冲突标记"),
                            None,
                            &[tr("取消"), tr("保存")],
                            cx,
                        )
                    })?;
                    if answer.await.ok() != Some(1) {
                        return anyhow::Ok(None);
                    }
                }
                let answer = cx.update(|_, cx| cx.prompt_for_new_path(&directory, Some(&name)))?;
                answer.await?
            }
            .await;
            let _ = page.update_in(cx, |p, w, cx| {
                p.picking = false;
                let target = match result {
                    Ok(Some(target)) => target,
                    Ok(None) => return,
                    Err(e) => {
                        p.status = e.to_string();
                        cx.notify();
                        return;
                    }
                };
                if p.spec.kind != Kind::Merge
                    || p.grid.data.merge.is_none()
                    || p.output.read(cx).text() != text.as_ref()
                {
                    p.status = tr("合并结果已变化，请重新保存").into();
                    cx.notify();
                    return;
                }
                match settings::Settings::protection(cx)
                    .backup(&target)
                    .and_then(|_| std::fs::write(&target, text.as_bytes()))
                {
                    Ok(()) => {
                        p.spec.out = target.to_string_lossy().into_owned();
                        p.grid.mark_merge_saved();
                        p.saved_output = Some(text.to_string());
                        p.recheck_output(cx);
                        p.status = tr("合并结果已保存").into();
                    }
                    Err(e) => {
                        drop(w.prompt(
                            PromptLevel::Critical,
                            &e.to_string(),
                            None,
                            &[tr("关闭")],
                            cx,
                        ));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn waveform(&self, border: Hsla) -> Div {
        div()
            .flex()
            .h(px(130.))
            .border_t_1()
            .border_color(border)
            .children(self.grid.data.audio.each_ref().into_iter().enumerate().map(
                |(side, points)| {
                    let points = points.clone();
                    div()
                        .flex_1()
                        .h_full()
                        .min_w_0()
                        .border_r_1()
                        .border_color(border)
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, _, w, _| {
                                    if points.is_empty() {
                                        return;
                                    }
                                    let step = bounds.size.width / points.len() as f32;
                                    let middle = bounds.origin.y + bounds.size.height / 2.;
                                    let color = rgb(if side == 0 { 0x387bd5 } else { 0x1a9b85 });
                                    for (i, &(low, high)) in points.iter().enumerate() {
                                        let y = middle
                                            - bounds.size.height * 0.44 * high.clamp(-1., 1.);
                                        let height =
                                            (bounds.size.height * 0.44 * (high - low)).max(px(1.));
                                        w.paint_quad(fill(
                                            Bounds::new(
                                                point(bounds.origin.x + step * i as f32, y),
                                                size(step.max(px(1.)), height),
                                            ),
                                            color,
                                        ));
                                    }
                                },
                            )
                            .size_full(),
                        )
                },
            ))
    }
}

impl Page {
    pub(super) fn text_operation(
        &mut self,
        command: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading || self.model.is_none() {
            return;
        }
        let editor = self.editors[self.side].clone();
        if matches!(command, 0 | 2..=6) && (!self.editable() || self.locked) {
            return;
        }
        match command {
            0 => {
                let query = self.search.read(cx).value();
                if query.is_empty() {
                    self.status = tr("请先填写查找内容").into();
                    cx.notify();
                    return;
                }
                let text = editor.read(cx).value();
                let n = text.matches(query.as_ref()).count();
                let updated =
                    text.replace(query.as_ref(), self.replacement.read(cx).value().as_ref());
                self.replace_document(&editor, updated, w, cx);
                self.status = format!("替换 {n} 项");
            }
            1 => {
                let selected = editor.read(cx).selected_value();
                if selected.is_empty() {
                    return;
                }
                if !self.find {
                    self.toggle_search(w, cx)
                }
                self.search.update(cx, |s, cx| s.set_value(selected, w, cx));
            }
            2 => {
                if let Some(text) = cx.read_from_clipboard().and_then(|p| p.text()) {
                    if !self.modified[self.side] || confirm(tr("用剪贴板内容替换未保存的文本？"))
                    {
                        self.replace_document(&editor, text, w, cx);
                    }
                }
            }
            3..=6 => {
                use crate::textops::{convert_content, ConvertMode::*};
                let mode = [ToLf, ToCrlf, Trim, TabsToSpaces][command - 3];
                let updated = convert_content(editor.read(cx).value().as_ref(), mode);
                self.replace_document(&editor, updated, w, cx);
            }
            7 => {
                self.line_numbers = !self.line_numbers;
                for e in &self.editors {
                    e.update(cx, |s, cx| s.set_line_number(self.line_numbers, w, cx))
                }
                self.refresh_alignment_next_frame(w, cx)
            }
            8 => {
                self.show_space = !self.show_space;
                for e in &self.editors {
                    e.update(cx, |s, cx| s.set_show_whitespaces(self.show_space, w, cx))
                }
            }
            9 => {
                self.show_syntax = !self.show_syntax;
                for (side, e) in self.editors.iter().enumerate() {
                    let member = &self.spec.member[side];
                    let suffix = ext(if member.is_empty() {
                        self.spec.paths()[side]
                    } else {
                        member
                    });
                    let language = if self.show_syntax {
                        match suffix.as_str() {
                            "rs" => "rust",
                            "py" => "python",
                            "ts" => "typescript",
                            "js" => "javascript",
                            "md" => "markdown",
                            v => v,
                        }
                    } else {
                        "text"
                    };
                    e.update(cx, |s, cx| s.set_highlighter(language.to_owned(), cx));
                }
            }
            10 => self.show_info = !self.show_info,
            11 => {
                if self.spec.kind != Kind::Edit {
                    self.vertical = !self.vertical;
                    self.refresh_alignment_next_frame(w, cx)
                }
            }
            12 => self.locked = !self.locked,
            13 => self.bookmarks[self.side] = Some(editor.read(cx).cursor_position()),
            14 => {
                if let Some(pos) = self.bookmarks[self.side] {
                    editor.update(cx, |s, cx| s.set_cursor_position(pos, w, cx))
                }
            }
            15 => self.bookmarks = [None; 2],
            16 if self.spec.kind == Kind::Diff => {
                let line = editor.read(cx).cursor_position().line as usize;
                if let Some((side, first)) = self
                    .anchor_start
                    .take()
                    .filter(|(side, _)| *side != self.side)
                {
                    let candidate = if side == 0 {
                        [first, line]
                    } else {
                        [line, first]
                    };
                    let Some(model) = &self.model else { return };
                    let in_range = (0..2).all(|i| candidate[i] < model.tags[i].len());
                    let ordered = self.anchors.iter().all(|other| {
                        (candidate[0] < other[0] && candidate[1] < other[1])
                            || (candidate[0] > other[0] && candidate[1] > other[1])
                    });
                    if in_range && ordered {
                        self.anchors.push(candidate);
                        self.anchors.sort_unstable();
                        self.recompare(false, w, cx)
                    } else {
                        self.status = tr("对齐行超出范围或与已有对齐交叉").into()
                    }
                } else {
                    self.anchor_start = Some((self.side, line));
                    self.status = tr("请选择另一侧的对齐行").into();
                }
            }
            17 if self.spec.kind == Kind::Diff => {
                self.anchors.clear();
                self.anchor_start = None;
                self.recompare(false, w, cx);
            }
            18 if self.spec.kind == Kind::Diff && !self.stale => {
                let (Some(index), Some(model)) = (self.current, &self.model) else {
                    return;
                };
                let block = &model.changes[index];
                let [left, right] =
                    [0, 1].map(|side| model.text[side][block.bytes[side].clone()].to_owned());
                let mut spec = Spec {
                    kind: Kind::Diff,
                    ..Default::default()
                };
                spec.initial_text = Some([left, right]);
                cx.emit(spec);
            }
            19 | 20 if self.spec.kind == Kind::Diff => {
                if command == 19 {
                    self.spec.opts.ignore_trailing = !self.spec.opts.ignore_trailing;
                } else {
                    self.spec.opts.ignore_crlf = !self.spec.opts.ignore_crlf;
                }
                self.recompare(false, w, cx);
            }
            21 => {
                let current = Path::new(self.spec.paths()[self.side]);
                let left = current
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(|v| v.display().to_string())
                    .unwrap_or_default();
                cx.emit(Spec {
                    kind: Kind::FindFiles,
                    left,
                    needle: self.search.read(cx).value().to_string(),
                    ..Default::default()
                });
            }
            22 | 23
                if self.spec.kind == Kind::Diff
                    && !self.locked
                    && self.editable()
                    && !self.stale =>
            {
                let model = self.model.as_ref().unwrap();
                let line = editor.read(cx).cursor_position().line as usize;
                let Some(pair) = model.pairs.iter().find(|p| {
                    if self.side == 0 {
                        p.left == Some(line)
                    } else {
                        p.right == Some(line)
                    }
                }) else {
                    return;
                };
                let dest = command - 22;
                let rows = [pair.left, pair.right];
                let (Some(from), Some(to)) = (rows[1 - dest], rows[dest]) else {
                    self.status = "请使用差异块复制处理增删行".into();
                    cx.notify();
                    return;
                };
                let target = self.editors[dest].clone();
                let replacement = model.text[1 - dest]
                    .split_inclusive('\n')
                    .nth(from)
                    .unwrap_or_default();
                target.update(cx, |s, cx| {
                    let content = s.text();
                    let start = content.line_start_offset(to);
                    let end = if to + 1 < content.lines_len() {
                        content.line_start_offset(to + 1)
                    } else {
                        content.len()
                    };
                    s.set_selected_range(start..end, cx);
                    s.replace(replacement.to_owned(), w, cx);
                });
                self.changed(dest, w, cx);
            }

            _ => {}
        }
        cx.notify()
    }

    pub(super) fn replace_document(
        &mut self,
        editor: &Entity<EditorState>,
        updated: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if editor.read(cx).text() == updated.as_str() {
            return;
        }
        editor.update(cx, |s, cx| s.replace_all(updated, w, cx));
        self.changed(self.side, w, cx);
    }
}

impl Page {
    pub(super) fn directory_navigation(
        &mut self,
        cmd: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let current = [self.spec.left.clone(), self.spec.right.clone()];
        let paths = match cmd {
            0 => {
                let Some(p) = self.directory_back.pop() else {
                    return;
                };
                self.directory_forward.push(current);
                p
            }
            1 => {
                let Some(p) = self.directory_forward.pop() else {
                    return;
                };
                self.directory_back.push(current);
                p
            }
            _ => {
                if self.spec.paths().iter().any(|p| !Path::new(p).is_dir()) {
                    return;
                }
                let [l, r] = self.spec.paths().map(|v| {
                    Path::new(v)
                        .canonicalize()
                        .ok()
                        .and_then(|p| p.parent().map(|p| p.display().to_string()))
                });
                let (Some(l), Some(r)) = (l, r) else { return };
                self.directory_back.push(current);
                self.directory_forward.clear();
                [l, r]
            }
        };
        [self.spec.left, self.spec.right] = paths;
        self.spec.folder.pairs.clear();
        self.spec.child_rules.clear();
        self.reload(w, cx)
    }

    pub(super) fn directory_selection(&mut self, cmd: usize, cx: &mut Context<Self>) {
        self.grid.selected = match cmd {
            0 => (0..self.grid.visible.len())
                .filter(|i| !self.grid.selected.contains(i))
                .collect(),
            1 => self
                .grid
                .visible
                .iter()
                .enumerate()
                .filter(|(_, i)| matches!(self.grid.data.rows[**i].tag, Tag::Insert | Tag::Delete))
                .map(|(i, _)| i)
                .collect(),
            _ => Default::default(),
        };
        cx.notify();
    }
}

impl Page {
    pub(super) fn pick_folder_merge_path(
        &mut self,
        output: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.picking {
            return;
        }
        self.picking = true;
        let response = pick(
            true,
            if output {
                "选择输出目录"
            } else {
                "选择共同祖先"
            },
            cx,
        );
        cx.spawn_in(w, async move |owner, cx| {
            let path = response.await;
            let _ = owner.update_in(cx, |p, w, cx| {
                p.picking = false;
                if let Some(path) = path.filter(|_| !p.busy) {
                    if output {
                        p.spec.out = path;
                    } else {
                        p.spec.base = path;
                        p.reload(w, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn execute_folder_merge(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(plan) = self.grid.data.plan.as_ref().filter(|_| !self.busy) else {
            return;
        };
        let (_, side) = match self.spec.folder_output() {
            Ok(output) => output,
            Err(error) => {
                self.status = error.to_string();
                cx.notify();
                return;
            }
        };
        let target = if side.is_some() {
            "覆盖输入目录"
        } else {
            "写入输出目录"
        };
        if !confirm(&format!(
            "将 {} 项操作应用到 {}？\n{target}",
            plan.len(),
            self.spec.out
        )) {
            return;
        }
        let (spec, preview) = (self.spec.for_disk(cx), plan.clone());
        let overrides = self.grid.data.folder_overrides.clone();
        self.run_disk_job(w, cx, "正在合并…", false, move || {
            let filter = spec.folder_filter()?;
            let base = spec.merge_base()?;
            let mut plan = crate::merge3::build_folder_plan(
                base.as_deref(),
                &*vfs::open(&spec.left)?,
                &*vfs::open(&spec.right)?,
                &filter,
            )?
            .0;
            ensure!(plan == preview, "文件夹合并计划已变化，请重新比较");
            for (index, choice) in overrides {
                plan[index] = choice;
            }
            let n = Data::execute(&spec, &plan)?;
            Ok(format!("已保存合并结果 · {n} 项冲突"))
        });
    }

    pub(super) fn resolve_folder_item(
        &mut self,
        choice: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.loading {
            return;
        }
        let data = &mut self.grid.data;
        let result = (|| -> Result<()> {
            let i = self
                .grid
                .cursor
                .and_then(|i| self.grid.visible.get(i).copied())
                .ok_or_else(|| anyhow::anyhow!("请选择待处理的文件"))?;
            let original = data
                .plan
                .as_ref()
                .and_then(|p| p.get(i))
                .filter(|item| item.conflicted || item.op == "merge")
                .ok_or_else(|| anyhow::anyhow!("请选择冲突或需要合并的文件"))?;
            let row = &mut data.rows[i];
            if let Some(source) = choice {
                let mut item = original.clone();
                item.conflicted = false;
                if source == "delete" {
                    item.op = "delete".into();
                    item.from = None;
                    row.cells[1] = tr("已选择删除").into();
                } else {
                    let side = usize::from(source == "right");
                    ensure!(
                        row.file.as_ref().and_then(|f| f.side_path(side)).is_some(),
                        "选择的一侧没有这个文件"
                    );
                    item.op = "copy".into();
                    item.from = Some(source.into());
                    row.cells[1] = tr(if side == 0 {
                        "已采用左侧"
                    } else {
                        "已采用右侧"
                    })
                    .into();
                }
                row.tag = Tag::Replace;
                data.folder_overrides.insert(i, item);
            } else {
                data.folder_overrides.remove(&i);
                row.cells[1] = format!(
                    "{}    {}",
                    original.op,
                    original.from.as_deref().unwrap_or("")
                );
                row.tag = if original.conflicted {
                    Tag::Delete
                } else {
                    Tag::Replace
                };
            }
            Ok(())
        })();
        self.status = result.map_or_else(
            |e| e.to_string(),
            |_| format!("已手动处理 {} 项", data.folder_overrides.len()),
        );
        cx.notify();
    }
    pub(super) fn directory_mutation(
        &mut self,
        cmd: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let entries = self
            .grid
            .selected
            .iter()
            .filter_map(|&i| self.grid.data.rows[self.grid.visible[i]].file.as_ref());
        if cmd == 0 {
            for path in entries
                .flat_map(|file| [file.side_path(0), file.side_path(1)].into_iter().flatten())
            {
                let escaped = path
                    .replace('[', "[[]")
                    .replace('*', "[*]")
                    .replace('?', "[?]");
                if !self.spec.excludes.contains(&escaped) {
                    self.spec.excludes.push(escaped);
                }
            }
            self.reload(w, cx);
            return;
        }
        let side = cmd - 1;
        let path = self.spec.paths()[side].to_owned();
        let rels = entries
            .filter_map(|f| f.side_path(side).map(str::to_owned))
            .collect::<Vec<_>>();
        if rels.is_empty() || !confirm(&format!("从 {path} 删除选中的 {} 个文件？", rels.len()))
        {
            return;
        }
        let protection = settings::Settings::protection(cx);
        self.run_disk_job(w, cx, "正在删除…", true, move || {
            let backend = protection.open(&path)?;
            let mut errors = Vec::new();
            for rel in &rels {
                if let Err(e) = backend.delete(rel) {
                    errors.push(format!("{rel} · {e}"))
                }
            }
            Ok(format!(
                "已删除 {} 个文件，失败 {} 个{}",
                rels.len() - errors.len(),
                errors.len(),
                errors
                    .first()
                    .map(|v| format!(" · {v}"))
                    .unwrap_or_default()
            ))
        });
    }

    pub(super) fn run_disk_job(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        status: &str,
        reload: bool,
        f: impl FnOnce() -> Result<String> + Send + 'static,
    ) {
        self.busy = true;
        self.status = status.into();
        let job = cx.background_spawn(async move { f() });
        self.pending = Some(cx.spawn_in(w, async move |page, cx| {
            let result = job.await;
            let _ = page.update_in(cx, |p, w, cx| {
                p.busy = false;
                if reload {
                    p.reload(w, cx);
                }
                p.status = result.unwrap_or_else(|e| format!("操作失败 · {e}"));
                cx.notify();
            });
        }));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Spec, SyncChoice};
    use crate::sync::SyncOp;

    #[test]
    fn sync_pause_stops_between_files_and_resumes_remaining_work() {
        use std::{
            fs,
            sync::{mpsc, Arc},
        };
        let root = tempfile::tempdir().unwrap();
        let [left, right] = ["left", "right"].map(|s| root.path().join(s));
        fs::create_dir(&left).unwrap();
        fs::create_dir(&right).unwrap();
        for file in ["a.txt", "b.txt"] {
            fs::write(left.join(file), file).unwrap();
        }
        let spec = Spec {
            left: left.display().to_string(),
            right: right.display().to_string(),
            ..Default::default()
        };
        let (plan, paths) = spec.sync_preview().unwrap();
        let pause = super::SyncPause::default();
        let gate = Arc::clone(&pause.0);
        let (reached, paused) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            spec.apply_sync(&plan, &paths, &[0, 1], &Default::default(), |completed| {
                if completed == 1 {
                    *gate.paused.lock().unwrap() = true;
                    reached.send(()).unwrap();
                    gate.wait();
                }
            })
        });
        paused
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        assert_eq!(fs::read_to_string(right.join("a.txt")).unwrap(), "a.txt");
        assert!(!right.join("b.txt").exists());
        assert!(pause.paused());
        assert!(!pause.toggle());
        assert_eq!(worker.join().unwrap().unwrap().completed, 2);
        assert_eq!(fs::read_to_string(right.join("b.txt")).unwrap(), "b.txt");
    }

    #[test]
    fn sync_rejects_obsolete_preview_and_executes_only_selected_rows() {
        let tmp = tempfile::tempdir().unwrap();
        let [a, b] = ["a", "b"].map(|n| tmp.path().join(n));
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        std::fs::write(a.join("first"), b"l").unwrap();
        let spec = Spec {
            left: a.to_string_lossy().into_owned(),
            right: b.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let (old, paths) = spec.sync_preview().unwrap();
        std::fs::write(a.join("second"), b"x").unwrap();
        assert!(spec
            .apply_sync(&old, &paths, &[0], &Default::default(), |_| {})
            .is_err());
        assert!(!b.join("first").exists());
        let (plan, paths) = spec.sync_preview().unwrap();
        let target = plan
            .iter()
            .position(|p| matches!(p,SyncOp::Copy{rel,..} if rel=="second"))
            .unwrap();
        let run = spec
            .apply_sync(&plan, &paths, &[target], &Default::default(), |_| {})
            .unwrap();
        assert_eq!(run.completed, 1);
        assert_eq!(std::fs::read(b.join("second")).unwrap(), b"x");
        assert!(!b.join("first").exists());
    }

    #[test]
    fn sync_uses_mapped_names_and_filters_complete_pairs() {
        let tmp = tempfile::tempdir().unwrap();
        let [a, b] = ["a", "b"].map(|n| tmp.path().join(n));
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        std::fs::write(a.join("mapped.txt"), b"updated data").unwrap();
        std::fs::write(b.join("mapped.md"), b"old").unwrap();
        std::fs::write(b.join("private"), b"x").unwrap();
        let mut spec = Spec {
            left: a.display().to_string(),
            right: b.display().to_string(),
            sync_mode: super::SyncMode::Mirror,
            folder: crate::fsscan::FolderRules {
                extensions: vec![["txt".into(), "md".into()]],
                min_size: Some(5),
                modified_days: Some(1),
                ..Default::default()
            },
            ..Default::default()
        };
        let (plan, paths) = spec.sync_preview().unwrap();
        assert_eq!(
            plan,
            [SyncOp::Copy {
                rel: "mapped.md".into(),
                src_rel: Some("mapped.txt".into()),
                from_src: true
            }]
        );
        let mut progress = Vec::new();
        let result = spec
            .apply_sync(&plan, &paths, &[0], &Default::default(), |n| {
                progress.push(n)
            })
            .unwrap();
        assert_eq!(result.completed, 1);
        assert_eq!(progress, [0, 1]);
        assert_eq!(std::fs::read(b.join("mapped.md")).unwrap(), b"updated data");
        assert_eq!(std::fs::read(b.join("private")).unwrap(), b"x");
        assert!(!b.join("mapped.txt").exists());
        std::fs::write(a.join("mapped.md"), b"would collide").unwrap();
        spec.folder.pairs = vec![["mapped.txt".into(), "mapped.md".into()]];
        assert_eq!(
            spec.sync_preview().unwrap().0,
            [SyncOp::Conflict {
                rel: "mapped.md".into()
            }]
        );
    }

    #[test]
    fn sync_overrides_can_reverse_a_mapped_conflict_and_keep_other_files() {
        let tmp = tempfile::tempdir().unwrap();
        let [left, right] = ["left", "right"].map(|name| tmp.path().join(name));
        std::fs::create_dir(&left).unwrap();
        std::fs::create_dir(&right).unwrap();
        let stamp = filetime::FileTime::from_unix_time(1_700_000_000, 0);
        for (dir, path, bytes) in [
            (&left, "left.txt", b"old"),
            (&right, "right.txt", b"new"),
            (&left, "unchanged-by-sync", b"one"),
            (&right, "delete-right", b"two"),
            (&left, "delete-left", b"now"),
        ] {
            let path = dir.join(path);
            std::fs::write(&path, bytes).unwrap();
            filetime::set_file_mtime(&path, stamp).unwrap();
        }
        let spec = Spec {
            left: left.display().to_string(),
            right: right.display().to_string(),
            sync_mode: super::SyncMode::TwoWay,
            protection: crate::vfs::Protection {
                backup_dir: Some(tmp.path().join("versions")),
                recycle: false,
            },
            folder: crate::fsscan::FolderRules {
                pairs: vec![["left.txt".into(), "right.txt".into()]],
                ..Default::default()
            },
            ..Default::default()
        };
        let (preview, paths) = spec.sync_preview().unwrap();
        let index = |name| preview.iter().position(|op| op.rel() == name).unwrap();
        let overrides = [
            (index("right.txt"), SyncChoice::CopyTo(0)),
            (index("unchanged-by-sync"), SyncChoice::Keep),
            (index("delete-left"), SyncChoice::Delete(0)),
            (index("delete-right"), SyncChoice::Delete(1)),
        ]
        .into();
        let rows = (0..preview.len()).collect::<Vec<_>>();
        let result = spec
            .apply_sync(&preview, &paths, &rows, &overrides, |_| {})
            .unwrap();
        assert_eq!(result.completed, 3);
        assert!(result.failures.is_empty());
        assert_eq!(std::fs::read(left.join("left.txt")).unwrap(), b"new");
        let version = std::fs::read_dir(tmp.path().join("versions"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            std::fs::read(version.join("content/left.txt")).unwrap(),
            b"old"
        );
        assert!(!left.join("right.txt").exists());
        assert!(!left.join("delete-left").exists());
        assert!(!right.join("delete-right").exists());
        assert!(!right.join("unchanged-by-sync").exists());
    }
}
