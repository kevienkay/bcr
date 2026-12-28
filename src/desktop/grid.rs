//! Paired lists use one viewport so scrolling and selection cannot drift.
use super::formats::{HexFiles, Picture, TableFiles};
use super::*;
use crate::{
    compare::{self, FileEntry, FileStatus},
    fsscan::Filter,
    merge3,
    mergeview::{self, MergeView, Resolution},
    vfs,
};
use anyhow::{ensure, Result};
use engine::Tag;
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone, Copy)]
pub(super) enum SyncChoice {
    Automatic,
    Keep,
    CopyTo(usize),
    Delete(usize),
}

pub struct Row {
    pub cells: Vec<String>,
    pub tag: Tag,
    pub file: Option<FileEntry>,
    pub group: Option<String>,
    pub plan_path: Option<String>,
}
impl Row {
    fn matches_filter(&self, filter: usize, query: &str) -> bool {
        let matches_tag = match filter {
            1 => self.tag != Tag::Equal,
            2 => self.tag == Tag::Equal,
            3 => self.tag == Tag::Delete,
            4 => self.tag == Tag::Insert,
            _ => true,
        };
        matches_tag
            && (query.is_empty() || self.cells.iter().any(|s| s.to_lowercase().contains(query)))
    }

    pub fn new(cells: Vec<String>, tag: Tag) -> Self {
        Self {
            cells,
            tag,
            file: None,
            group: None,
            plan_path: None,
        }
    }
}
#[derive(Default)]
pub struct Data {
    pub rows: Vec<Row>,
    pub merge: Option<MergeView>,
    pub plan: Option<Vec<merge3::Merge3PlanItem>>,
    pub folder_overrides: std::collections::BTreeMap<usize, merge3::Merge3PlanItem>,
    pub images: Vec<Arc<Image>>,
    pub summary: String,
    pub table: Option<TableFiles>,
    pub table_columns: Option<BTreeSet<usize>>,
    pub hex: Option<HexFiles>,
    pub hits: Vec<(String, u32)>,
    pub audio: [Vec<(f32, f32)>; 2],
    pub merge_ending: Option<(String, bool)>,
    pub picture: Option<Arc<Picture>>,
    pub directory: Option<compare::CompareResult>,
    pub sync: Vec<crate::sync::SyncOp>,
    pub sync_paths: Vec<crate::sync::SyncPaths>,
    pub(super) sync_overrides: std::collections::BTreeMap<usize, SyncChoice>,
}
pub(super) fn image_asset(img: image::RgbaImage) -> Result<Arc<Image>> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    img.write_to(&mut bytes, image::ImageFormat::Png)?;
    Ok(Arc::new(Image::from_bytes(
        ImageFormat::Png,
        bytes.into_inner(),
    )))
}
impl Spec {
    // Never include the backup store when comparing or synchronizing a
    // containing directory (e.g. HOME). Use identical exclusions on both sides.
    pub(super) fn folder_filter(&self) -> Result<Filter> {
        let mut excludes = self.excludes.clone();
        if matches!(
            self.kind,
            Kind::Dir | Kind::Sync | Kind::FolderMerge | Kind::FindFiles
        ) {
            let store = self
                .protection
                .backup_dir
                .clone()
                .unwrap_or_else(settings::Settings::backup_dir);
            if let Ok(store) = store.canonicalize() {
                for root in [&self.left, &self.right, &self.base] {
                    if root.is_empty() || vfs::is_remote(root) {
                        continue;
                    }
                    let Ok(root) = Path::new(root).canonicalize() else {
                        continue;
                    };
                    if let Ok(path) = store.strip_prefix(root) {
                        if !path.as_os_str().is_empty() {
                            let name = globset::escape(
                                &path
                                    .to_string_lossy()
                                    .replace(std::path::MAIN_SEPARATOR, "/"),
                            );
                            excludes.extend([format!("{name}/**"), name]);
                        }
                    }
                }
            }
        }
        let mut filter = Filter::new(&self.includes, &excludes)?;
        filter.folder = self.folder.clone();
        Ok(filter)
    }
}

impl Data {
    pub fn load(s: &Spec) -> Result<Self> {
        let mut d = Self::default();
        let [l, r] = s.paths();
        let filter = s.folder_filter()?;
        match s.kind {
            Kind::Dir => {
                let has_rules = s.dir_text_rules || !s.child_rules.is_empty();
                let content = s.compare_content.unwrap_or(true) || has_rules;
                let moves = s.detect_moves.unwrap_or(false);
                let result = if has_rules {
                    let [left, right] = [vfs::open(l)?, vfs::open(r)?];
                    let mut result = compare::compare_vfs_with_cache(
                        &*left,
                        &*right,
                        &filter,
                        content,
                        moves,
                        s.dir_attributes,
                        false,
                        false,
                        false,
                    )?;
                    compare_directory_rules(s, [&*left, &*right], &mut result)?;
                    result
                } else if s.uncached || s.folder.active() || s.dir_attributes {
                    compare::compare_vfs_with_cache(
                        &*vfs::open(l)?,
                        &*vfs::open(r)?,
                        &filter,
                        content,
                        moves,
                        s.dir_attributes,
                        false,
                        false,
                        false,
                    )?
                } else if Path::new(l).is_dir() && Path::new(r).is_dir() {
                    compare::compare_dirs(Path::new(l), Path::new(r), &filter, content, moves)?
                } else {
                    compare::compare_vfs(&*vfs::open(l)?, &*vfs::open(r)?, &filter, content, moves)?
                };
                let stats = result.stats;
                d.summary = format!(
                    "{} 个文件    修改 {}    仅左 {}    仅右 {}    相同 {}",
                    result.entries.len(),
                    stats.differ,
                    stats.left_only,
                    stats.right_only,
                    stats.same
                );
                if let Some(w) = result.warnings.first() {
                    d.summary += &format!("    ⚠ {w}")
                }
                let mut groups = BTreeSet::new();
                for file in result.entries.iter().cloned() {
                    let tag = match file.status {
                        FileStatus::Same => Tag::Equal,
                        FileStatus::LeftOnly => Tag::Delete,
                        FileStatus::RightOnly => Tag::Insert,
                        _ => Tag::Replace,
                    };
                    let mut prefix = String::new();
                    let mut parts = file.rel.split('/').peekable();
                    while let Some(part) = parts.next() {
                        if parts.peek().is_none() {
                            break;
                        }
                        prefix.push_str(part);
                        prefix.push('/');
                        groups.insert(prefix.clone());
                    }
                    let cells =
                        [0, 1].map(|side| file.side_path(side).unwrap_or_default().to_owned());
                    d.rows.push(Row {
                        cells: cells.into(),
                        file: Some(file),
                        group: None,
                        plan_path: None,
                        tag,
                    });
                }
                for g in groups {
                    d.rows.push(Row {
                        cells: vec![g.clone(), g.clone()],
                        group: Some(g),
                        plan_path: None,
                        tag: Tag::Equal,
                        file: None,
                    })
                }
                d.rows.sort_by(|a, b| a.path().cmp(b.path()));
                d.directory = Some(result);
            }
            Kind::Sync => {
                (d.sync, d.sync_paths) = s.sync_preview()?;
                d.rows = d
                    .sync
                    .iter()
                    .map(|op| {
                        use crate::sync::SyncOp;
                        let tag = match op {
                            SyncOp::Skip { .. } => Tag::Equal,
                            SyncOp::Delete { .. }
                            | SyncOp::RmDir { .. }
                            | SyncOp::Conflict { .. } => Tag::Delete,
                            _ => Tag::Replace,
                        };
                        let mut row = Row::new(vec![op.tag().into(), op.describe()], tag);
                        row.plan_path = Some(op.rel().to_owned());
                        row
                    })
                    .collect();
                d.add_plan_groups();
                d.summary = format!(
                    "{} · {} 项操作",
                    s.sync_mode.label(),
                    d.rows.iter().filter(|r| r.tag != Tag::Equal).count()
                );
            }
            Kind::Merge => {
                let texts = [&s.base, &s.left, &s.right].map(|p| engine::Source::read(p));
                let [b, l, r] = texts;
                let [b, l, r] = [b?, l?, r?];
                ensure!(
                    ![&b, &l, &r].iter().any(|src| src.file.is_binary),
                    "无法合并二进制文本"
                );
                let original = if s.base.is_empty() {
                    &l.file.text
                } else {
                    &b.file.text
                };
                d.merge_ending = Some((
                    if original.contains("\r\n") {
                        "\r\n"
                    } else {
                        "\n"
                    }
                    .into(),
                    original.ends_with('\n'),
                ));
                let view = if s.base.is_empty() {
                    mergeview::build_two_way_merge(&l.file.text, &r.file.text)
                } else {
                    mergeview::build_merge_view(&b.file.text, &l.file.text, &r.file.text)
                };
                d.set_merge(view);
            }
            Kind::FolderMerge => {
                let base = s.merge_base()?;
                let left_vfs = vfs::open(l)?;
                let right_vfs = vfs::open(r)?;
                let (plan, stats) =
                    merge3::build_folder_plan(base.as_deref(), &*left_vfs, &*right_vfs, &filter)?;
                for item in &plan {
                    let mut row = Row::new(
                        vec![
                            item.rel.clone(),
                            format!("{}    {}", item.op, item.from.as_deref().unwrap_or("")),
                        ],
                        if item.conflicted {
                            Tag::Delete
                        } else {
                            Tag::Replace
                        },
                    );
                    row.plan_path = Some(item.rel.clone());
                    d.rows.push(row);
                }
                if let (Ok(left), Ok(right)) = (left_vfs.scan(&filter), right_vfs.scan(&filter)) {
                    for row in &mut d.rows {
                        let Some(path) = &row.plan_path else {
                            continue;
                        };
                        let left = left.get(path).cloned();
                        let right = right.get(path).cloned();
                        let status = match (&left, &right) {
                            (Some(_), None) => FileStatus::LeftOnly,
                            (None, Some(_)) => FileStatus::RightOnly,
                            (Some(_), Some(_)) => FileStatus::Differ,
                            (None, None) => continue,
                        };
                        row.file = Some(FileEntry {
                            rel: path.clone(),
                            status,
                            left,
                            right,
                            moved_to: None,
                            paired_right: None,
                            attrs_differ: false,
                        });
                    }
                }
                d.add_plan_groups();
                d.summary = format!(
                    "计划 {} 项    冲突 {}    输出到 {}",
                    plan.len(),
                    stats.conflicts,
                    s.out
                );
                d.plan = Some(plan);
            }
            Kind::Image => {
                let picture = Picture::load(s)?;
                (d.images, d.summary) = picture.render(&s.image)?;
                d.picture = Some(Arc::new(picture));
            }

            Kind::FindFiles => {
                ensure!(Path::new(l).is_dir(), "请选择查找目录");
                ensure!(!s.needle.is_empty(), "请输入查找内容");
                const MAX_HITS: usize = 500;
                const MAX_FILE: u64 = 5 * 1024 * 1024;
                for entry in walkdir::WalkDir::new(l)
                    .follow_links(false)
                    .into_iter()
                    .filter_entry(|e| {
                        e.depth() == 0
                            || !e.file_name().to_str().is_some_and(|n| {
                                matches!(n, ".git" | "node_modules" | "target" | "dist")
                            })
                    })
                {
                    let Ok(entry) = entry else { continue };
                    if !entry.file_type().is_file()
                        || !entry.metadata().is_ok_and(|m| m.len() <= MAX_FILE)
                    {
                        continue;
                    }
                    let path = entry.path().to_string_lossy().into_owned();
                    let Ok(source) = engine::Source::read(&path) else {
                        continue;
                    };
                    if source.file.is_binary {
                        continue;
                    }
                    let name = entry
                        .path()
                        .strip_prefix(l)
                        .unwrap_or(entry.path())
                        .display();
                    for (line, text) in source
                        .file
                        .text
                        .lines()
                        .enumerate()
                        .filter(|(_, v)| v.contains(&s.needle))
                        .take(MAX_HITS - d.rows.len())
                    {
                        d.hits.push((path.clone(), line as u32));
                        d.rows.push(Row::new(
                            vec![format!("{name} · {}", line + 1), text.into()],
                            Tag::Replace,
                        ));
                    }
                    if d.rows.len() == MAX_HITS {
                        break;
                    }
                }
                d.summary = format!(
                    "{} 个匹配{}",
                    d.rows.len(),
                    if d.rows.len() == MAX_HITS {
                        "，已达到显示上限"
                    } else {
                        ""
                    }
                );
            }
            Kind::Media => {
                let info = [l, r].map(crate::mediacmp::read_media_info);
                d.audio = [0, 1].map(|side| {
                    if info[side].format.as_deref() != Some("WAV") {
                        return vec![];
                    }
                    crate::mediacmp::read_wav_pcm([l, r][side]).map_or_else(Vec::new, |pcm| {
                        crate::mediacmp::downsample_envelope(&pcm.samples, 512)
                    })
                });
                let tags = [l, r].map(|path| {
                    if matches!(
                        ext(path).as_str(),
                        "mp3" | "flac" | "ogg" | "oga" | "aac" | "m4a"
                    ) {
                        crate::encoding::check_size(path)?;
                        crate::mp3tag::parse_audio(path)
                    } else {
                        Ok(crate::mp3tag::Mp3Tags::default())
                    }
                });
                let [left_tags, right_tags] = tags;
                let fields = |info: &crate::mediacmp::MediaInfo, tags: crate::mp3tag::Mp3Tags| {
                    let mut fields = info.fields();
                    fields.extend(
                        tags.fields()
                            .into_iter()
                            .filter_map(|(k, v)| v.map(|value| (k, Some(value.to_owned())))),
                    );
                    fields
                };
                let a = fields(&info[0], left_tags?);
                let b = fields(&info[1], right_tags?);
                for name in a.keys().chain(b.keys()).copied().collect::<BTreeSet<_>>() {
                    let x = a.get(name).cloned().flatten();
                    let y = b.get(name).cloned().flatten();
                    let tag = if x == y { Tag::Equal } else { Tag::Replace };
                    d.rows.push(Row::new(
                        vec![
                            format!("{name}     {}", x.unwrap_or_default()),
                            format!("{name}     {}", y.unwrap_or_default()),
                        ],
                        tag,
                    ))
                }
            }
            Kind::Csv => {
                let mut table = TableFiles::load(s)?;
                table.compare_sheets(s.csv_key.as_deref(), &s.table_rules);
                (d.rows, d.summary) = table.rows(s.csv_key.as_deref(), &s.table_rules);
                d.table_columns = table.visible_columns();
                d.table = Some(table);
            }
            Kind::Hex => {
                let mut hex = HexFiles::load(s)?;
                (d.rows, d.summary) = hex.rows(s);
                d.hex = Some(hex);
            }
            _ => unreachable!(),
        }
        if d.summary.is_empty() {
            d.summary = format!(
                "{} 行    {} 行有差异",
                d.rows.len(),
                d.rows.iter().filter(|r| r.tag != Tag::Equal).count()
            )
        }
        Ok(d)
    }
    pub fn merge_text(&self, s: &Spec) -> Option<(String, usize)> {
        let view = self.merge.as_ref()?;
        let (lines, unresolved) = mergeview::render_merged(view, &s.left, &s.right);
        let (ending, final_ending) = self.merge_ending.as_ref()?;
        let mut text = lines.join(ending);
        if *final_ending && !lines.is_empty() {
            text.push_str(ending)
        }
        Some((text, unresolved))
    }
    fn add_plan_groups(&mut self) {
        let groups = self
            .rows
            .iter()
            .filter_map(|r| r.plan_path.as_deref())
            .flat_map(|path| {
                path.match_indices('/')
                    .map(move |(i, _)| path[..=i].to_owned())
            })
            .collect::<BTreeSet<_>>();
        self.rows.extend(groups.into_iter().map(|path| {
            let mut row = Row::new(vec![path.clone(), String::new()], Tag::Equal);
            row.group = Some(path);
            row
        }));
    }

    pub(super) fn set_merge(&mut self, view: MergeView) {
        self.rows = view
            .rows
            .iter()
            .map(|row| {
                let cells = [&row.left, &row.base, &row.right]
                    .map(|c| c.as_ref().map(|x| x.text.clone()).unwrap_or_default());
                let tag = match row.kind {
                    mergeview::BlockKind::Context => Tag::Equal,
                    mergeview::BlockKind::Conflict => Tag::Delete,
                    _ => Tag::Replace,
                };
                Row::new(cells.into(), tag)
            })
            .collect();
        self.merge = Some(view);
        self.merge_summary();
    }

    pub(super) fn merge_summary(&mut self) {
        if let Some(m) = &self.merge {
            let conflicts = m
                .blocks
                .iter()
                .filter(|b| b.kind == mergeview::BlockKind::Conflict || b.forced_conflict);
            let pending = conflicts
                .clone()
                .filter(|b| {
                    b.resolution == Resolution::Auto
                        && (b.line_res.is_empty() || b.line_res.iter().any(Option::is_none))
                })
                .count();
            self.summary = format!("{} 处冲突    {pending} 处待解决", conflicts.count());
            for (&start, &index) in m.diff_rows.iter().zip(&m.diff_block_indices) {
                let block = &m.blocks[index];
                let count = block
                    .left
                    .len()
                    .max(block.base.len())
                    .max(block.right.len());
                let tag = if block.kind == mergeview::BlockKind::Conflict || block.forced_conflict {
                    Tag::Delete
                } else {
                    Tag::Replace
                };
                for row in &mut self.rows[start..start + count] {
                    row.tag = tag;
                }
            }
        }
    }
    pub fn execute(s: &Spec, plan: &[merge3::Merge3PlanItem]) -> Result<usize> {
        let (out, side) = s.folder_output()?;
        validate_merge_paths(&out, plan)?;
        let base = s.merge_base()?;
        let left = vfs::open(&s.left)?;
        let right = vfs::open(&s.right)?;
        if let Some(side) = side {
            let merges = merge3::in_place_merges(base.as_deref(), &*left, &*right, plan)?;
            let destination = vfs::LocalVfs::new(&out)?.protected(&s.protection);
            use vfs::Vfs as _;
            for item in plan {
                match (item.op.as_str(), item.from.as_deref()) {
                    ("copy", Some(from)) if from != side => {
                        let source = if from == "left" { &*left } else { &*right };
                        if !destination.exists(&item.rel)?
                            || !vfs::content_equal_vfs(source, &destination, &item.rel)?
                        {
                            write_merge_result(
                                &s.protection,
                                &out.join(&item.rel),
                                &source.read(&item.rel)?,
                            )?;
                        }
                    }
                    ("delete", _) if destination.exists(&item.rel)? => {
                        destination.delete(&item.rel)?
                    }
                    _ => {}
                }
            }
            for (path, bytes) in merges {
                write_merge_result(&s.protection, &out.join(path), &bytes)?;
            }
            return Ok(0);
        }
        std::fs::create_dir_all(&out)?;
        merge3::execute_folder_plan(
            base.as_deref(),
            &*left,
            &*right,
            &vfs::LocalVfs::new(&out)?.protected(&s.protection),
            plan,
            similar::Algorithm::Patience,
            false,
        )
        .map_err(Into::into)
    }
}

fn write_merge_result(protection: &vfs::Protection, path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write as _;
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("无效的输出路径"))?;
    std::fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        ensure!(
            meta.is_file() && !meta.is_symlink(),
            "输出文件在合并期间发生变化 · {}",
            path.display()
        );
        temporary.as_file().set_permissions(meta.permissions())?;
    }
    temporary.write_all(bytes)?;
    protection.backup(path)?;
    temporary.persist(path)?;
    Ok(())
}

fn compare_directory_rules(
    s: &Spec,
    sides: [&dyn vfs::Vfs; 2],
    result: &mut compare::CompareResult,
) -> Result<()> {
    if sides.iter().any(|side| side.metadata_only()) {
        return Ok(());
    }
    let limit = crate::encoding::env_max_bytes();
    for entry in result
        .entries
        .iter_mut()
        .filter(|entry| entry.status == FileStatus::Differ && !entry.attrs_differ)
    {
        let [Some(left), Some(right)] = [entry.left.as_ref(), entry.right.as_ref()] else {
            continue;
        };
        if [left, right]
            .iter()
            .any(|meta| (limit != 0 && meta.size > limit) || meta.symlink.is_some())
        {
            continue;
        }
        let paths = [entry.side_path(0).unwrap(), entry.side_path(1).unwrap()];
        let mut child = s.child_spec(paths.map(Some), &s.formats);
        let scoped = s.apply_child_rule(&mut child, paths);
        if !scoped && !s.dir_text_rules {
            continue;
        }
        let equivalent = if scoped && child.kind == Kind::Csv {
            TableFiles::load(&child)
                .map(|mut table| table.equivalent(child.csv_key.as_deref(), &child.table_rules))
        } else if scoped {
            child.formats = s.formats.clone();
            page::load_sources(&child, |side| {
                let bytes = sides[side].read(paths[side])?;
                ensure!(
                    limit == 0 || bytes.len() as u64 <= limit,
                    "文件超过文本大小上限"
                );
                Ok(bytes)
            })
            .and_then(|sources| {
                if sources.iter().any(|src| src.file.is_binary) {
                    return Ok(false);
                }
                let names = [0, 1].map(|side| {
                    if child.member[side].is_empty() {
                        child.paths()[side]
                    } else {
                        paths[side]
                    }
                });
                Ok(child
                    .compare_text_files(sources.map(|src| src.file.text), &[], names)?
                    .changes
                    .is_empty())
            })
        } else {
            directory_text_equal(s, sides, paths, limit)
        };
        let same = match equivalent {
            Ok(same) => same,
            Err(e) => {
                result
                    .warnings
                    .push(format!("{} · 规则比较失败 · {e:#}", entry.rel));
                continue;
            }
        };
        if same {
            entry.status = FileStatus::Same;
            result.stats.differ -= 1;
            result.stats.same += 1;
        }
    }
    Ok(())
}

fn directory_text_equal(
    s: &Spec,
    sides: [&dyn vfs::Vfs; 2],
    paths: [&str; 2],
    limit: u64,
) -> Result<bool> {
    let [a, b] = [0, 1].map(|side| -> Result<_> {
        let path = paths[side];
        let root = Path::new(s.paths()[side]);
        if let Some(rule) = s
            .file_format(path)
            .filter(|rule| !rule.converter.is_empty() && root.is_dir())
        {
            return Ok(file_formats::convert(&root.join(path).to_string_lossy(), rule)?.file);
        }
        let bytes = sides[side].read(path)?;
        ensure!(
            limit == 0 || bytes.len() as u64 <= limit,
            "文件超过文本大小上限"
        );
        Ok(crate::encoding::decode(&bytes))
    });
    let [left, right] = [a?, b?];
    Ok(!left.is_binary
        && !right.is_binary
        && s.compare_text_files([left.text, right.text], &[], paths)?
            .changes
            .is_empty())
}

fn validate_merge_paths(out: &Path, plan: &[merge3::Merge3PlanItem]) -> Result<()> {
    use std::path::Component;
    let files = plan
        .iter()
        .filter(|item| item.op != "delete")
        .map(|item| Path::new(&item.rel))
        .collect::<BTreeSet<_>>();
    for item in plan {
        let path = Path::new(&item.rel);
        ensure!(
            !path.as_os_str().is_empty()
                && path
                    .components()
                    .all(|part| matches!(part, Component::Normal(_))),
            "无效的合并相对路径"
        );
        let mut previous = None;
        for relative in path.ancestors().take_while(|p| !p.as_os_str().is_empty()) {
            if previous.is_some() && item.op != "delete" {
                ensure!(
                    !files.contains(relative),
                    "输出中的文件和文件夹重名 · {}",
                    relative.display()
                );
            }
            match std::fs::symlink_metadata(out.join(relative)) {
                Ok(meta) => {
                    ensure!(
                        !meta.is_symlink(),
                        "输出路径包含符号链接 · {}",
                        relative.display()
                    );
                    ensure!(
                        meta.is_dir() == previous.is_some(),
                        "输出中的文件和文件夹重名 · {}",
                        relative.display()
                    );
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            previous = Some(relative);
        }
    }
    Ok(())
}
impl Row {
    fn path(&self) -> &str {
        self.file
            .as_ref()
            .map(|f| f.rel.as_str())
            .or(self.group.as_deref())
            .or(self.plan_path.as_deref())
            .unwrap_or("")
    }
}
type MergeChoices = Vec<(Resolution, Vec<Option<Resolution>>, bool)>;

#[derive(Default)]
pub struct Grid {
    pub byte_cursor: Option<ByteCursor>,
    pub data: Data,
    pub visible: Vec<usize>,
    pub selected: BTreeSet<usize>,
    pub anchor: Option<usize>,
    pub cursor: Option<usize>,
    pub collapsed: BTreeSet<String>,
    pub overlay: bool,
    pub overlay_selected: bool,
    pub reverse: bool,
    pub scroll: UniformListScrollHandle,
    merge_undo: Vec<MergeChoices>,
    merge_redo: Vec<MergeChoices>,
    merge_saved: Option<MergeChoices>,
}
#[derive(Clone, Copy)]
pub struct ByteCursor {
    pub side: usize,
    pub offset: usize,
    pub high: Option<u8>,
}

impl Grid {
    fn merge_choices(&self) -> MergeChoices {
        self.data
            .merge
            .as_ref()
            .map(|m| {
                m.blocks
                    .iter()
                    .map(|b| (b.resolution, b.line_res.clone(), b.forced_conflict))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn mark_merge_saved(&mut self) {
        self.merge_saved = Some(self.merge_choices());
    }

    pub fn merge_dirty(&self) -> bool {
        self.merge_saved
            .as_ref()
            .is_some_and(|s| *s != self.merge_choices())
    }

    pub fn can_restore_merge(&self, redo: bool) -> bool {
        !(if redo {
            &self.merge_redo
        } else {
            &self.merge_undo
        })
        .is_empty()
    }
    pub fn has_merge_history(&self) -> bool {
        self.can_restore_merge(false) || self.can_restore_merge(true)
    }
    pub fn current_merge_change(&self) -> Option<(usize, usize)> {
        let row = *self.visible.get(self.cursor?)?;
        self.merge_change_at(row)
    }
    fn merge_change_at(&self, row: usize) -> Option<(usize, usize)> {
        let view = self.data.merge.as_ref()?;
        let block = view
            .diff_rows
            .partition_point(|&r| r <= row)
            .checked_sub(1)?;
        let b = &view.blocks[view.diff_block_indices[block]];
        let offset = row - view.diff_rows[block];
        (offset < b.left.len().max(b.right.len()).max(b.base.len()))
            .then_some((view.diff_block_indices[block], offset))
    }
    pub fn restore_merge(&mut self, redo: bool) -> bool {
        let Some(choices) = (if redo {
            &mut self.merge_redo
        } else {
            &mut self.merge_undo
        })
        .pop() else {
            return false;
        };
        let current = self.merge_choices();
        (if redo {
            &mut self.merge_undo
        } else {
            &mut self.merge_redo
        })
        .push(current);
        if let Some(m) = &mut self.data.merge {
            for (b, (resolution, lines, forced)) in m.blocks.iter_mut().zip(choices) {
                b.forced_conflict = forced;
                b.resolution = resolution;
                b.line_res = lines;
            }
        }
        self.data.merge_summary();
        true
    }

    pub fn filter(&mut self, filter: usize, query: &str) {
        self.byte_cursor = None;
        let q = query.to_lowercase();
        self.visible.clear();
        self.selected.clear();
        self.cursor = None;
        self.anchor = None;
        let mut parents = BTreeSet::new();
        for (i, r) in self.data.rows.iter().enumerate() {
            if r.group.is_some() {
                continue;
            }
            if !r.matches_filter(filter, &q) {
                continue;
            }
            let path = r.path();
            let hidden = path.match_indices('/').any(|(end, _)| {
                let parent = &path[..=end];
                parents.insert(parent);
                self.collapsed.contains(parent)
            });
            if !hidden {
                self.visible.push(i)
            }
        }
        if !parents.is_empty() {
            self.visible
                .extend(self.data.rows.iter().enumerate().filter_map(|(i, r)| {
                    r.group
                        .as_ref()
                        .filter(|v| parents.contains(v.as_str()))
                        .map(|_| i)
                }));
            if !self.data.sync.is_empty() || self.data.plan.is_some() {
                self.visible.sort_by_key(|&i| self.data.rows[i].path());
            } else {
                self.visible.sort_unstable();
            }
        }
        if self.reverse {
            self.visible.reverse()
        }
    }
    pub fn select(&mut self, i: usize, shift: bool, multi: bool) {
        self.byte_cursor = None;
        if !multi {
            self.selected.clear()
        }
        if shift {
            let anchor = self.anchor.unwrap_or(i);
            self.selected.extend(anchor.min(i)..=anchor.max(i))
        } else {
            self.anchor = Some(i);
            if !self.selected.insert(i) {
                self.selected.remove(&i);
            }
        }
        self.cursor = Some(i)
    }
    pub fn navigate(&mut self, forward: bool, diff: bool, shift: bool, cycle: bool) {
        let n = self.visible.len();
        if n == 0 {
            return;
        }
        let start = self.cursor.unwrap_or(if forward { n - 1 } else { 0 });
        for step in 1..=n {
            let i = if forward {
                (start + step) % n
            } else {
                (start + n - step) % n
            };
            if !cycle && self.cursor.is_some() && (if forward { i <= start } else { i >= start }) {
                break;
            }
            let index = self.visible[i];
            if diff
                && !self.data.merge.as_ref().map_or_else(
                    || self.data.rows[index].tag != Tag::Equal,
                    |_| {
                        self.merge_change_at(index).is_some_and(|(i, offset)| {
                            let block = &self.data.merge.as_ref().unwrap().blocks[i];
                            offset == 0
                                && (block.kind == mergeview::BlockKind::Conflict
                                    || block.forced_conflict)
                        })
                    },
                )
            {
                continue;
            }
            self.select(i, shift, false);
            self.scroll.scroll_to_item(i, ScrollStrategy::Center);
            break;
        }
    }
    pub fn resolve(&mut self, res: Resolution, line_only: bool) -> bool {
        let Some((block, offset)) = self.current_merge_change() else {
            return false;
        };
        let before = self.merge_choices();
        let selected = self.selected_merge_blocks(block, line_only);
        let view = self.data.merge.as_mut().unwrap();
        for index in selected {
            let b = &mut view.blocks[index];
            if line_only {
                let line_count = b.left.len().max(b.right.len()).max(b.base.len());
                b.line_res.resize(line_count, None);
                b.line_res[offset] = Some(res);
            } else {
                b.resolution = res;
                b.line_res.clear();
            }
        }
        self.record_merge(before)
    }

    pub fn toggle_conflict(&mut self) -> bool {
        let Some((block, _)) = self.current_merge_change() else {
            return false;
        };
        let before = self.merge_choices();
        let items = self.selected_merge_blocks(block, false);
        let view = self.data.merge.as_mut().unwrap();
        for i in items {
            let b = &mut view.blocks[i];
            let pending = (b.kind == mergeview::BlockKind::Conflict || b.forced_conflict)
                && b.resolution == Resolution::Auto
                && (b.line_res.is_empty() || b.line_res.iter().any(Option::is_none));
            if pending {
                if b.kind == mergeview::BlockKind::Conflict {
                    // Resolve only the remaining lines, keeping explicit prior choices.
                    b.resolution = Resolution::Left;
                } else {
                    b.forced_conflict = false;
                }
            } else {
                b.forced_conflict = b.kind != mergeview::BlockKind::Conflict;
                b.resolution = Resolution::Auto;
                b.line_res.clear();
            }
        }
        self.record_merge(before)
    }

    fn selected_merge_blocks(&self, current: usize, line: bool) -> BTreeSet<usize> {
        let mut indices = BTreeSet::from([current]);
        if !line {
            indices.extend(
                self.selected
                    .iter()
                    .filter_map(|&i| self.visible.get(i))
                    .filter_map(|&row| self.merge_change_at(row).map(|(block, _)| block)),
            );
        }
        indices
    }

    fn record_merge(&mut self, before: MergeChoices) -> bool {
        if before == self.merge_choices() {
            return false;
        }
        self.merge_saved.get_or_insert_with(|| before.clone());
        self.merge_undo.push(before);
        if self.merge_undo.len() > 100 {
            self.merge_undo.remove(0);
        }
        self.merge_redo.clear();
        self.data.merge_summary();
        true
    }
    pub fn difference_file(&self, current: &str, forward: bool) -> Option<&FileEntry> {
        let ascending = forward != self.reverse;
        let candidates = self
            .visible
            .iter()
            .filter_map(|&i| self.data.rows[i].file.as_ref())
            .filter(|file| {
                file.status != FileStatus::Same
                    && if ascending {
                        file.rel.as_str() > current
                    } else {
                        file.rel.as_str() < current
                    }
            });
        if forward {
            candidates.into_iter().next()
        } else {
            candidates.into_iter().next_back()
        }
    }

    pub fn selected_files(&self, side: usize, filter: usize, query: &str) -> Vec<FileEntry> {
        let selected: BTreeSet<_> = self.selected.iter().map(|&i| self.visible[i]).collect();
        let groups: BTreeSet<_> = selected
            .iter()
            .filter_map(|&i| self.data.rows[i].group.as_deref())
            .collect();
        let query = query.to_lowercase();
        self.data
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let file = row.file.as_ref()?;
                file.side_path(side)?;
                let in_selected_folder = !groups.is_empty()
                    && row.matches_filter(filter, &query)
                    && file
                        .rel
                        .match_indices('/')
                        .any(|(end, _)| groups.contains(&file.rel[..=end]));
                (selected.contains(&i) || in_selected_folder).then(|| file.clone())
            })
            .collect()
    }
}

pub(super) fn copy_folder_files(s: &Spec, to: usize, files: &[FileEntry]) -> Result<usize> {
    let paths = s.paths();
    let selected = files
        .iter()
        .filter_map(|file| {
            let source = file.side_path(1 - to)?;
            let paired = file.paired_right.as_ref().and_then(|_| file.side_path(to));
            Some((
                source,
                paired.unwrap_or(source),
                file.side_path(to).is_some(),
            ))
        })
        .collect::<Vec<_>>();
    ensure!(!selected.is_empty(), "请选中源侧存在的文件");
    let mut targets = BTreeSet::new();
    for &(source, target, _) in &selected {
        ensure!(
            [source, target].into_iter().all(|rel| Path::new(rel)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))),
            "路径无效"
        );
        ensure!(
            targets.insert(target),
            "多个文件将写入同一目标路径：{target}"
        );
    }
    if paths.iter().any(|p| vfs::is_remote(p)) {
        let (from, dest) = (vfs::open(paths[1 - to])?, s.protection.open(paths[to])?);
        ensure!(from.describe() != dest.describe(), "两侧目录相同");
        for &(_, target, matched) in &selected {
            ensure!(
                !s.folder.active() || matched || !dest.exists(target)?,
                "目标路径已被其他文件配对占用：{target}"
            );
        }
        for &(source, target, _) in &selected {
            if source == target {
                from.copy_to(source, &*dest)?;
            } else {
                dest.write(target, &from.read(source)?)?;
            }
        }
        return Ok(selected.len());
    }
    let from = Path::new(paths[1 - to]).canonicalize()?;
    let dest = Path::new(paths[to]).canonicalize()?;
    ensure!(from != dest, "两侧目录相同");
    let sources: BTreeSet<_> = selected
        .iter()
        .map(|(source, _, _)| from.join(source))
        .collect();
    let mut files = vec![];
    for (source, target, matched) in selected {
        let src = from.join(source);
        let dst = dest.join(target);
        ensure!(!sources.contains(&dst), "目标路径与本次复制的源文件重叠");
        ensure!(
            !s.folder.active() || matched || !dst.exists(),
            "目标路径已被其他文件配对占用：{target}"
        );
        ensure!(
            src.is_file() && !src.is_symlink() && src.canonicalize()?.starts_with(&from),
            "源文件无效或为链接"
        );
        if dst.exists() {
            ensure!(src.canonicalize()? != dst.canonicalize()?, "源与目标相同");
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let (a, b) = (src.metadata()?, dst.metadata()?);
                ensure!(
                    (a.dev(), a.ino()) != (b.dev(), b.ino()),
                    "源与目标为同一文件"
                );
            }
        }
        let mut p = dst.as_path();
        while p != dest {
            ensure!(!p.is_symlink(), "跳过符号链接 {}", p.display());
            p = p.parent().unwrap();
        }
        files.push((src, dst))
    }
    for (src, dst) in &files {
        s.protection.backup(dst)?;
        std::fs::create_dir_all(dst.parent().unwrap())?;
        #[cfg(windows)]
        if s.copy_permissions || s.copy_short_names {
            super::permissions::copy(src, dst, s.copy_permissions, s.copy_short_names)?;
            continue;
        }
        std::fs::copy(src, dst)?;
    }
    Ok(files.len())
}
