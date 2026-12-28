use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(in crate::gui) struct ChildRule {
    // None is the default for this viewer in this directory session.
    paths: Option<[String; 2]>,
    options: Options,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Options {
    Text {
        opts: ViewOptions,
        importance: importance::Importance,
        replacements: Vec<[String; 2]>,
    },
    Table {
        key: Option<String>,
        rules: formats::TableRules,
    },
}

impl ChildRule {
    fn kind(&self) -> Kind {
        match self.options {
            Options::Text { .. } => Kind::Diff,
            Options::Table { .. } => Kind::Csv,
        }
    }

    pub(super) fn swap(&mut self) {
        if let Some(paths) = &mut self.paths {
            paths.swap(0, 1);
        }
        match &mut self.options {
            Options::Text { replacements, .. } => {
                for rule in replacements {
                    rule.swap(0, 1);
                }
            }
            Options::Table { key, rules } => {
                if let Some(name) = key {
                    if let Some(pair) = rules.mapping.iter().find(|pair| &pair[0] == name) {
                        *name = pair[1].clone();
                    }
                }
                for pair in &mut rules.mapping {
                    pair.swap(0, 1);
                }
            }
        }
    }
}

impl Spec {
    pub(in crate::gui) fn child_spec(
        &self,
        rel: [Option<&str>; 2],
        formats: &std::collections::BTreeMap<String, file_formats::FileFormat>,
    ) -> Spec {
        let paths = self.paths();
        let mut child = if paths.iter().all(|p| Path::new(p).is_dir()) {
            let [l, r] = [0, 1].map(|side| {
                rel[side].map(|p| Path::new(paths[side]).join(p).display().to_string())
            });
            match (l, r) {
                (Some(l), Some(r)) => {
                    let mut spec = Spec::pair(l, r);
                    settings::Settings::select_viewer(formats, &mut spec);
                    spec
                }
                (l, r) => Spec {
                    kind: Kind::Edit,
                    left: l.or(r).unwrap_or_default(),
                    ..Default::default()
                },
            }
        } else {
            Spec {
                left: rel[0].map_or_else(String::new, |_| paths[0].to_owned()),
                right: rel[1].map_or_else(String::new, |_| paths[1].to_owned()),
                member: rel.map(|p| p.unwrap_or_default().to_owned()),
                ..Default::default()
            }
        };
        child.opts = self.opts.clone();
        child.importance = self.importance.clone();
        child.replacements = self.replacements.clone();
        child
    }

    pub(in crate::gui) fn apply_child_rule(&self, child: &mut Spec, paths: [&str; 2]) -> bool {
        let selected = self
            .child_rules
            .iter()
            .filter(|rule| {
                rule.kind() == child.kind
                    && rule
                        .paths
                        .as_ref()
                        .is_none_or(|p| p.each_ref().map(String::as_str) == paths)
            })
            .max_by_key(|rule| rule.paths.is_some());
        match selected.map(|rule| &rule.options) {
            Some(Options::Text {
                opts,
                importance,
                replacements,
            }) => {
                child.opts = opts.clone();
                child.importance = importance.clone();
                child.replacements = replacements.clone();
            }
            Some(Options::Table { key, rules }) => {
                child.csv_key = key.clone();
                child.table_rules = rules.clone();
            }
            None => return false,
        }
        true
    }

    fn update_child_rule(&mut self, child: &Spec, paths: Option<[String; 2]>, remove: bool) {
        self.child_rules
            .retain(|rule| rule.kind() != child.kind || rule.paths != paths);
        if !remove {
            let options = match child.kind {
                Kind::Diff => Options::Text {
                    opts: child.opts.clone(),
                    importance: child.importance.clone(),
                    replacements: child.replacements.clone(),
                },
                Kind::Csv => Options::Table {
                    key: child.csv_key.clone(),
                    rules: child.table_rules.clone(),
                },
                _ => return,
            };
            self.child_rules.push(ChildRule { paths, options });
        }
    }
}

impl Page {
    pub(super) fn set_child_rule(&mut self, pair: bool, remove: bool, cx: &mut Context<Self>) {
        if self.loading || self.busy {
            return;
        }
        let Some(review) = self.spec.folder_review.as_ref() else {
            return;
        };
        let result = review.parent.update(cx, |parent, cx| {
            if parent.spec.kind != Kind::Dir
                || parent.spec.paths() != review.roots.each_ref().map(String::as_str)
            {
                return "父目录比较的路径已改变";
            }
            if parent.busy || parent.loading {
                return "请等待父目录操作完成";
            }
            let Some(file) = parent
                .grid
                .data
                .rows
                .iter()
                .filter_map(|r| r.file.as_ref())
                .find(|f| f.rel == review.file)
            else {
                return "文件对已改变，请重新打开";
            };
            let [Some(left), Some(right)] = [file.side_path(0), file.side_path(1)] else {
                return "需要两侧文件";
            };
            if !parent.folder_child(file, cx).is_some_and(|s| {
                s.paths() == self.spec.paths()
                    && s.member == self.spec.member
                    && s.kind == self.spec.kind
            }) {
                return "文件对已改变，请重新打开";
            }
            let paths = pair.then(|| [left.to_owned(), right.to_owned()]);
            parent.spec.update_child_rule(&self.spec, paths, remove);
            parent.refresh_directory(cx);
            if remove {
                "已清除目录规则，重新打开文件时生效"
            } else {
                "已应用到父目录，正在重新比较磁盘文件"
            }
        });
        self.status = tr(result.unwrap_or("父目录比较已关闭")).into();
        cx.notify();
    }

    pub(super) fn refresh_parent(&mut self, cx: &mut Context<Self>) {
        let Some(review) = &self.spec.folder_review else {
            return;
        };
        let result = review.parent.update(cx, |parent, cx| {
            if parent.spec.kind != Kind::Dir
                || parent.spec.paths() != review.roots.each_ref().map(String::as_str)
            {
                return true;
            }
            if parent.busy {
                return false;
            }
            parent.refresh_directory(cx);
            true
        });
        if matches!(result, Ok(false)) {
            self.status.push_str(" · 父目录忙，请稍后刷新");
        }
    }

    // The parent may live in a different window. Keep its focus, filters and
    // collapsed folders intact and cancel an older scan on consecutive saves.
    fn refresh_directory(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.spec.formats = cx
            .try_global::<settings::Settings>()
            .map_or_else(Default::default, |s| s.file_formats.clone());
        let mut spec = self.spec.clone();
        spec.uncached = true;
        let job = cx.background_spawn(async move { Data::load(&spec) });
        self.pending = Some(cx.spawn(async move |page, cx| {
            let result = job.await;
            let _ = page.update(cx, |p, cx| {
                p.loading = false;
                match result {
                    Ok(data) => {
                        p.grid.data = data;
                        p.apply_filter(cx);
                        p.status.clear();
                    }
                    Err(e) => p.status = format!("刷新失败 · {e:#}"),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Data, FolderReview, Kind, Page, Spec};
    use crate::gui::tests::{open_spec, settle};
    use gpui_kit::{AppContext, TestAppContext};
    use std::fs;

    #[test]
    fn pair_overrides_viewer_default_after_roundtrip_and_swap() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let [l, r] = ["l", "r"].map(|s| dir.path().join(s));
        fs::create_dir(&l)?;
        fs::create_dir(&r)?;
        for path in ["a.csv", "b.csv"] {
            fs::write(l.join(path), "id,n,note\n1,1.0,x\n2,2.0,y\n")?;
            fs::write(r.join(path), "note,n,code\nb,2.1,2\na,1.2,1\n")?;
        }
        fs::write(l.join("c.txt"), "Hello")?;
        fs::write(r.join("c.txt"), "HELLO")?;
        let mut spec = Spec::pair(l.display().to_string(), r.display().to_string());
        spec.compare_content = Some(false);
        let mut child = Spec {
            kind: Kind::Csv,
            csv_key: Some("id".into()),
            ..Default::default()
        };
        child.table_rules.by_name = true;
        child.table_rules.mapping.push(["id".into(), "code".into()]);
        child.table_rules.ignored.push("note".into());
        child.table_rules.tolerance = Some(0.25);
        let paths = ["a.csv", "a.csv"].map(str::to_owned);
        let mut strict = child.clone();
        strict.table_rules.tolerance = None;
        spec.update_child_rule(&strict, Some(paths.clone()), false);
        spec.update_child_rule(&child, None, false);
        let saved = toml::to_string(&spec.session(false, None)?)?;
        let mut restored = Spec::from_session(toml::from_str(&saved)?);
        let check = |spec: &Spec, n| -> anyhow::Result<()> {
            let data = Data::load(spec)?.directory.unwrap();
            assert_eq!(data.stats.same, n, "{:?}", data.warnings);
            assert_eq!(data.stats.differ, 3 - n);
            Ok(())
        };
        check(&restored, 1)?;
        restored.update_child_rule(&child, Some(paths), true);
        check(&restored, 2)?;
        std::mem::swap(&mut restored.left, &mut restored.right);
        for rule in &mut restored.child_rules {
            rule.swap();
        }
        check(&restored, 2)?;
        child.csv_key = Some("missing".to_string());
        restored.update_child_rule(&child, None, false);
        check(&restored, 0)?;
        Ok(())
    }

    #[gpui_kit::test]
    fn child_rules_and_saves_refresh_parent_from_disk(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let [l, r] = ["l", "r"].map(|s| dir.path().join(s));
        for (path, text) in [(&l, "Hello\n"), (&r, "HELLO\n")] {
            fs::create_dir(path).unwrap();
            fs::write(path.join("a.txt"), text).unwrap();
        }
        let spec = Spec::pair(l.display().to_string(), r.display().to_string());
        let (window, parent) = open_spec(cx, spec);
        let child = cx
            .update_window(window.into(), |_, w, cx| {
                let p = parent.read(cx);
                let file = p.grid.data.rows[0].file.as_ref().unwrap();
                let mut spec = p.folder_child(file, cx).unwrap();
                spec.folder_review = Some(FolderReview {
                    parent: parent.downgrade(),
                    roots: p.spec.paths().map(str::to_owned),
                    file: file.rel.clone(),
                });
                cx.new(|cx| Page::new(spec, w, cx))
            })
            .unwrap();
        settle(cx, window);
        let same = |cx: &mut TestAppContext| {
            parent.read_with(cx, |p, _| {
                p.grid.data.directory.as_ref().unwrap().stats.same
            })
        };
        assert_eq!(same(cx), 0);
        child.update(cx, |p, cx| {
            p.spec.opts.ignore_case = true;
            p.set_child_rule(true, false, cx);
        });
        settle(cx, window);
        assert_eq!(same(cx), 1);
        parent.read_with(cx, |p, cx| {
            let file = p.grid.data.rows[0].file.as_ref().unwrap();
            assert!(p.folder_child(file, cx).unwrap().opts.ignore_case);
        });
        child.update(cx, |p, cx| p.set_child_rule(true, true, cx));
        settle(cx, window);
        assert_eq!(same(cx), 0);
        cx.update_window(window.into(), |_, w, cx| {
            child.update(cx, |p, cx| {
                p.editors[0].update(cx, |e, cx| e.set_value("HELLO\n", w, cx))
            });
        })
        .unwrap();
        settle(cx, window);
        assert_eq!(same(cx), 0);
        child.update(cx, |p, cx| p.save(0, false, cx));
        settle(cx, window);
        assert_eq!(same(cx), 1);
    }
}
