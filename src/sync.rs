use crate::fsscan::Filter;
use crate::i18n::{fmt, t, Key};
use crate::vfs::{self, Vfs};
use clap::Args;
use std::io;
use std::time::SystemTime;

/// sync 子命令参数
#[derive(Args, Debug)]
pub struct SyncArgs {
    /// 左侧目录
    pub left: String,

    /// 右侧目录
    pub right: String,

    /// 同步模式：update（单向复制新增/更新，不删除）| mirror（单向镜像，含删除）| two-way（双向，mtime 新者胜）
    #[arg(long, default_value = "update", value_parser = ["update", "mirror", "two-way"])]
    pub mode: String,

    /// 反转方向：默认 LEFT → RIGHT，加此选项变为 RIGHT → LEFT
    #[arg(long)]
    pub reverse: bool,

    /// 只输出计划，不执行任何操作
    #[arg(long)]
    pub dry_run: bool,

    /// 对大小相同的文件对做 blake3 哈希比对（默认仅比较大小+修改时间）
    #[arg(long)]
    pub compare_content: bool,

    /// 忽略文件夹结构（A7）：跨目录层级按文件名对齐同步
    #[arg(long)]
    pub ignore_structure: bool,

    /// 符号链接跟随（B4）：扫描时跟随链接读取目标元数据（默认记录链接自身）
    #[arg(long)]
    pub follow_symlinks: bool,

    /// 包含过滤（glob，可重复）
    #[arg(long = "include")]
    pub includes: Vec<String>,

    /// 排除过滤（glob，可重复）
    #[arg(long = "exclude")]
    pub excludes: Vec<String>,

    /// 输出统计信息
    #[arg(long)]
    pub summary: bool,

    /// 以 JSON 契约输出计划/结果（schema: sync.v1，供脚本/CI 消费）
    #[arg(long)]
    pub json: bool,
}

/// 同步计划项。from_src=true 表示从 src 复制到 dst，false 反之（仅 two-way 会出现）
#[derive(Debug, Clone, PartialEq)]
pub enum SyncOp {
    Copy {
        /// 目标侧相对路径（写入目标时用）
        rel: String,
        /// 源侧相对路径（读取源时用；None = 与 rel 相同）。
        /// 忽略文件夹结构（A7）时两侧路径不同，需分别指定。
        src_rel: Option<String>,
        from_src: bool,
    },
    Delete {
        rel: String,
    },
    /// 目标侧内部重命名/移动（内容相同文件对，避免跨端复制）
    Rename {
        from: String,
        to: String,
    },
    /// 删除空目录（mirror 清理）
    RmDir {
        rel: String,
    },
    Skip {
        rel: String,
        reason: &'static str,
    },
    Conflict {
        rel: String,
    },
}

impl SyncOp {
    /// 方向标记（GUI 列表/CLI 输出用）：`->` src→dst / `<-` dst→src / `-` 删除 / `↻` 重命名 / `⌫` 删目录 / `=` 跳过 / `!` 冲突
    pub fn tag(&self) -> &'static str {
        match self {
            SyncOp::Copy { from_src: true, .. } => "->",
            SyncOp::Copy {
                from_src: false, ..
            } => "<-",
            SyncOp::Delete { .. } => "-",
            SyncOp::Rename { .. } => "↻",
            SyncOp::RmDir { .. } => "⌫",
            SyncOp::Skip { .. } => "=",
            SyncOp::Conflict { .. } => "!",
        }
    }

    /// 涉及的文件相对路径（GUI 排序/选中用）
    #[allow(dead_code)]
    pub fn rel(&self) -> &str {
        match self {
            SyncOp::Copy { rel, .. }
            | SyncOp::Delete { rel }
            | SyncOp::RmDir { rel }
            | SyncOp::Skip { rel, .. }
            | SyncOp::Conflict { rel } => rel,
            SyncOp::Rename { from, .. } => from,
        }
    }

    /// 人类可读描述
    pub fn describe(&self) -> String {
        match self {
            SyncOp::Copy {
                rel,
                src_rel: Some(s),
                from_src: true,
            } => format!("复制 {s} → {rel}"),
            SyncOp::Copy {
                rel,
                src_rel: Some(s),
                from_src: false,
            } => format!("复制 {rel} ← {s}"),
            SyncOp::Copy {
                rel,
                from_src: true,
                ..
            } => format!("复制 {} → 目标", rel),
            SyncOp::Copy {
                rel,
                from_src: false,
                ..
            } => format!("复制 {} ← 目标", rel),
            SyncOp::Delete { rel } => format!("删除 {}", rel),
            SyncOp::Rename { from, to } => format!("重命名 {} → {}", from, to),
            SyncOp::RmDir { rel } => format!("删除空目录 {}", rel),
            SyncOp::Skip { rel, reason } => format!("跳过 {} ({})", rel, reason),
            SyncOp::Conflict { rel } => format!("冲突 {}", rel),
        }
    }
}

/// 同步结果统计
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[allow(dead_code)] // 公共 API，供外部批量执行统计使用
pub struct SyncStats {
    pub copy: usize,
    pub delete: usize,
    pub rename: usize,
    pub rmdir: usize,
    pub skip: usize,
    pub conflict: usize,
    pub error: usize,
}

/// 生成同步计划（纯逻辑，不执行、不输出）。
/// `mode`: "update" | "mirror" | "two-way"。返回可执行的操作列表（含 Skip/Conflict 标记）。
pub fn build_plan(
    mode: &str,
    compare_content: bool,
    src_vfs: &dyn Vfs,
    dst_vfs: &dyn Vfs,
    filter: &Filter,
    ignore_structure: bool,
) -> Result<Vec<SyncOp>, String> {
    build_plan_inner(
        mode,
        compare_content,
        src_vfs,
        dst_vfs,
        filter,
        ignore_structure,
        None,
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SyncPaths {
    pub files: [Option<(String, u64, SystemTime)>; 2],
    pub blocked: [bool; 2],
}

type Inventory = std::collections::BTreeMap<String, crate::fsscan::FileMeta>;

impl SyncPaths {
    fn new(paths: [Option<&str>; 2], inventories: [&Inventory; 2]) -> Self {
        let files = std::array::from_fn(|side| {
            let path = paths[side]?;
            let meta = inventories[side].get(path)?;
            Some((path.to_owned(), meta.size, meta.mtime))
        });
        let blocked = std::array::from_fn(|side| {
            paths[side].is_none()
                && paths[1 - side].is_some_and(|path| inventories[side].contains_key(path))
        });
        Self { files, blocked }
    }
}

#[cfg(not(feature = "legacy-egui"))]
pub(crate) fn build_preview(
    mode: &str,
    compare_content: bool,
    left: &dyn Vfs,
    right: &dyn Vfs,
    filter: &Filter,
) -> Result<(Vec<SyncOp>, Vec<SyncPaths>), String> {
    let mut paths = Vec::new();
    let plan = build_plan_inner(
        mode,
        compare_content,
        left,
        right,
        filter,
        false,
        Some(&mut paths),
    )?;
    Ok((plan, paths))
}

fn build_plan_inner(
    mode: &str,
    compare_content: bool,
    src_vfs: &dyn Vfs,
    dst_vfs: &dyn Vfs,
    filter: &Filter,
    ignore_structure: bool,
    preview_paths: Option<&mut Vec<SyncPaths>>,
) -> Result<Vec<SyncOp>, String> {
    if src_vfs.metadata_only() || dst_vfs.metadata_only() {
        return Err("目录快照不支持同步".into());
    }
    let mut src_map = src_vfs
        .scan(filter)
        .map_err(|e| format!("扫描源目录失败: {}", e))?;
    let mut dst_map = dst_vfs
        .scan(filter)
        .map_err(|e| format!("扫描目标目录失败: {}", e))?;
    if filter.folder.active() {
        return folder_plan(
            mode,
            compare_content,
            src_vfs,
            dst_vfs,
            filter,
            &src_map,
            &dst_map,
            preview_paths,
        );
    }

    // A7 忽略文件夹结构：按 basename 对齐（同名文件跨目录配对），
    // 并把两侧 map 重建为 basename → (真实 rel, meta)
    let mut src_alias: std::collections::BTreeMap<String, String> = Default::default(); // basename -> 真实 rel
    let mut dst_alias: std::collections::BTreeMap<String, String> = Default::default();
    if ignore_structure {
        let remap = |m: &std::collections::BTreeMap<String, crate::fsscan::FileMeta>| {
            let mut out: std::collections::BTreeMap<String, (String, crate::fsscan::FileMeta)> =
                Default::default();
            for (rel, meta) in m {
                let name = rel.rsplit('/').next().unwrap_or(rel);
                out.insert(name.to_string(), (rel.clone(), meta.clone()));
            }
            out
        };
        let src_by_name = remap(&src_map);
        let dst_by_name = remap(&dst_map);
        // 重建：key 用 basename，value 保留真实 rel（通过 alias 表）
        for (name, (rel, _)) in &src_by_name {
            src_alias.insert(name.clone(), rel.clone());
        }
        for (name, (rel, _)) in &dst_by_name {
            dst_alias.insert(name.clone(), rel.clone());
        }
        src_map = src_by_name
            .into_iter()
            .map(|(name, (_, meta))| (name, meta))
            .collect();
        dst_map = dst_by_name
            .into_iter()
            .map(|(name, (_, meta))| (name, meta))
            .collect();
    }

    let mut plan: Vec<SyncOp> = Vec::new();

    // 移动/重命名检测：src 独有与 dst 独有中内容一致的文件对，
    // 在 dst 内部执行 rename（保留元数据，避免跨端复制 + 删除）。
    // 匹配到的文件从后续 Copy/Delete 流程中剔除。
    let mut rename_pairs: std::collections::BTreeMap<String, String> = Default::default(); // dst_rel -> src_rel
    if mode != "two-way" {
        let src_only: Vec<&String> = src_map
            .keys()
            .filter(|k| !dst_map.contains_key(*k))
            .collect();
        let dst_only: Vec<&String> = dst_map
            .keys()
            .filter(|k| !src_map.contains_key(*k))
            .collect();
        if !src_only.is_empty() && !dst_only.is_empty() {
            // 按大小分组 dst 独有，避免全量两两比较
            let mut by_size: std::collections::BTreeMap<u64, Vec<&String>> = Default::default();
            for k in &dst_only {
                if let Some(m) = dst_map.get(*k) {
                    by_size.entry(m.size).or_default().push(*k);
                }
            }
            let mut used_dst: std::collections::BTreeSet<&String> = Default::default();
            for src_k in &src_only {
                let Some(sm) = src_map.get(*src_k) else {
                    continue;
                };
                let Some(cands) = by_size.get(&sm.size) else {
                    continue;
                };
                for dst_k in cands {
                    if used_dst.contains(dst_k) {
                        continue;
                    }
                    // 分别读取两侧哈希比较（路径不同，不能直接复用 content_equal_vfs）
                    let eq = match (src_vfs.hash(src_k), dst_vfs.hash(dst_k)) {
                        (Ok(a), Ok(b)) => a == b,
                        _ => false,
                    };
                    if eq {
                        used_dst.insert(dst_k);
                        rename_pairs.insert((*dst_k).clone(), (*src_k).clone());
                        break;
                    }
                }
            }
        }
    }

    // 合并 key 集合（已排序，保证输出顺序稳定）
    let mut keys: Vec<&String> = Vec::with_capacity(src_map.len() + dst_map.len());
    for k in src_map.keys() {
        keys.push(k);
    }
    for k in dst_map.keys() {
        if !src_map.contains_key(k) {
            keys.push(k);
        }
    }
    keys.sort();

    for key in keys {
        match (src_map.get(key), dst_map.get(key)) {
            (Some(s), Some(d)) => {
                // 镜像模式：mtime 相同仅代表"疑似一致"，需内容确认。
                // 秒级 mtime 的文件系统（ext4/overlayfs/Git Bash）上，
                // 同 size 同 mtime 的文件内容可能不同，快速判断会漏覆盖。
                let same = if s.size != d.size {
                    false
                } else if compare_content || (mode == "mirror" && s.mtime == d.mtime) {
                    match crate::vfs::content_equal_vfs(src_vfs, dst_vfs, key) {
                        Ok(eq) => eq,
                        Err(e) => {
                            return Err(format!("读取 {} 失败: {}", key, e));
                        }
                    }
                } else {
                    s.mtime == d.mtime
                };
                if same {
                    continue; // 已一致
                }
                match mode {
                    // 镜像：以源为准，无条件覆盖
                    "mirror" => {
                        plan.push(copy_op(ignore_structure, &src_alias, &dst_alias, key, true))
                    }
                    // 更新：源新才覆盖，目标新则跳过
                    "update" => {
                        if s.mtime >= d.mtime {
                            plan.push(copy_op(ignore_structure, &src_alias, &dst_alias, key, true));
                        } else {
                            plan.push(path_op(
                                "skip",
                                ignore_structure,
                                &dst_alias,
                                key,
                                t(Key::ReasonDstNewer),
                            ));
                        }
                    }
                    // 双向：mtime 新者胜，无法判定则冲突
                    _ => {
                        if s.mtime > d.mtime {
                            plan.push(copy_op(ignore_structure, &src_alias, &dst_alias, key, true));
                        } else if d.mtime > s.mtime {
                            plan.push(copy_op(
                                ignore_structure,
                                &src_alias,
                                &dst_alias,
                                key,
                                false,
                            ));
                        } else {
                            plan.push(path_op("conflict", ignore_structure, &dst_alias, key, ""));
                        }
                    }
                }
            }
            (Some(_), None) => {
                // 已匹配为移动对（dst 内部 rename），不再从 src 复制
                if rename_pairs.values().any(|v| v == key) {
                    continue;
                }
                plan.push(copy_op(ignore_structure, &src_alias, &dst_alias, key, true));
            }
            (None, Some(_)) => {
                // 已匹配为移动对：dst 内部 rename（旧路径 -> src 新路径）
                if let Some(to) = rename_pairs.get(key) {
                    plan.push(SyncOp::Rename {
                        from: if ignore_structure {
                            dst_alias
                                .get(key)
                                .cloned()
                                .unwrap_or_else(|| key.to_string())
                        } else {
                            key.clone()
                        },
                        to: to.clone(),
                    });
                    continue;
                }
                match mode {
                    "mirror" => plan.push(delete_op(ignore_structure, &dst_alias, key)),
                    "update" => plan.push(path_op(
                        "skip",
                        ignore_structure,
                        &dst_alias,
                        key,
                        t(Key::ReasonDstOnly),
                    )),
                    _ => plan.push(copy_op(
                        ignore_structure,
                        &src_alias,
                        &dst_alias,
                        key,
                        false, // two-way：目标独有 → 复制回源
                    )),
                }
            }
            (None, None) => unreachable!(),
        }
    }

    // mirror 空目录清理：删除 dst 独有目录（不在 src 中），自深向浅删除空目录
    if mode == "mirror" {
        if let (Ok(src_dirs), Ok(dst_dirs)) = (src_vfs.scan_dirs(filter), dst_vfs.scan_dirs(filter))
        {
            let mut orphan: Vec<&String> = dst_dirs.difference(&src_dirs).collect();
            // 子目录在前（深度优先），保证先删深层空目录
            orphan.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
            for d in orphan {
                plan.push(SyncOp::RmDir { rel: d.clone() });
            }
        }
    }

    if let Some(paths) = preview_paths {
        paths.extend(plan.iter().map(|op| {
            let pair = match op {
                SyncOp::Rename { .. } | SyncOp::RmDir { .. } => [None, None],
                _ => [Some(op.rel()); 2],
            };
            SyncPaths::new(pair, [&src_map, &dst_map])
        }));
    }
    Ok(plan)
}

#[allow(clippy::too_many_arguments)]
fn folder_plan(
    mode: &str,
    compare_content: bool,
    left: &dyn Vfs,
    right: &dyn Vfs,
    filter: &Filter,
    left_map: &Inventory,
    right_map: &Inventory,
    mut preview_paths: Option<&mut Vec<SyncPaths>>,
) -> Result<Vec<SyncOp>, String> {
    filter.folder.validate().map_err(|e| e.to_string())?;
    let mut plan = Vec::new();
    let copy = |src: String, dst: String, from_src| SyncOp::Copy {
        src_rel: (src != dst).then_some(src),
        rel: dst,
        from_src,
    };
    filter.folder.check_sync_names(left_map)?;
    filter.folder.check_sync_names(right_map)?;
    for pair in filter.folder.align(left_map, right_map) {
        let paths = preview_paths.as_ref().map(|_| {
            SyncPaths::new(
                [pair.0.as_deref(), pair.1.as_deref()],
                [left_map, right_map],
            )
        });
        let op = match pair {
            (Some(l), Some(r)) => {
                let (a, b) = (&left_map[&l], &right_map[&r]);
                let same = if a.size != b.size {
                    false
                } else if compare_content || mode == "mirror" && a.mtime == b.mtime {
                    if l == r {
                        crate::vfs::content_equal_vfs(left, right, &l)
                            .map_err(|e| format!("读取 {l} 失败: {e}"))?
                    } else {
                        let lh = left.hash(&l).map_err(|e| format!("读取 {l} 失败: {e}"))?;
                        let rh = right.hash(&r).map_err(|e| format!("读取 {r} 失败: {e}"))?;
                        lh == rh
                    }
                } else {
                    a.mtime == b.mtime
                };
                if same {
                    continue;
                }
                match mode {
                    "mirror" => copy(l, r, true),
                    "update" if a.mtime >= b.mtime => copy(l, r, true),
                    "update" => SyncOp::Skip {
                        rel: r,
                        reason: t(Key::ReasonDstNewer),
                    },
                    _ if a.mtime > b.mtime => copy(l, r, true),
                    _ if b.mtime > a.mtime => copy(r, l, false),
                    _ => SyncOp::Conflict { rel: r },
                }
            }
            (Some(l), None) if right_map.contains_key(&l) => SyncOp::Conflict { rel: l },
            (Some(l), None) => copy(l.clone(), l, true),
            (None, Some(r)) => match mode {
                "mirror" if !left_map.contains_key(&r) => SyncOp::Delete { rel: r },
                "update" => SyncOp::Skip {
                    rel: r,
                    reason: t(Key::ReasonDstOnly),
                },
                _ if left_map.contains_key(&r) => SyncOp::Conflict { rel: r },
                _ => copy(r.clone(), r, false),
            },
            (None, None) => unreachable!(),
        };
        if let (Some(preview), Some(paths)) = (&mut preview_paths, paths) {
            preview.push(paths);
        }
        plan.push(op);
    }
    Ok(plan)
}

/// 生成 Copy 计划项。忽略文件夹结构（A7）时源/目标路径不同，用 alias 表映射；
/// 普通模式 src_rel=None（源=目标路径）。
fn copy_op(
    ignore_structure: bool,
    src_alias: &std::collections::BTreeMap<String, String>,
    dst_alias: &std::collections::BTreeMap<String, String>,
    key: &str,
    from_src: bool,
) -> SyncOp {
    if !ignore_structure {
        return SyncOp::Copy {
            rel: key.to_string(),
            src_rel: None,
            from_src,
        };
    }
    let (read_alias, write_alias) = if from_src {
        (src_alias, dst_alias)
    } else {
        (dst_alias, src_alias)
    };
    let src_rel = read_alias
        .get(key)
        .cloned()
        .unwrap_or_else(|| key.to_string());
    let dst_rel = write_alias
        .get(key)
        .cloned()
        .unwrap_or_else(|| key.to_string());
    SyncOp::Copy {
        rel: dst_rel,
        src_rel: Some(src_rel),
        from_src,
    }
}

/// 生成 Delete 计划项。忽略文件夹结构时用目标侧真实路径。
fn delete_op(
    ignore_structure: bool,
    dst_alias: &std::collections::BTreeMap<String, String>,
    key: &str,
) -> SyncOp {
    let rel = if ignore_structure {
        dst_alias
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_string())
    } else {
        key.to_string()
    };
    SyncOp::Delete { rel }
}

/// 生成 Skip/Conflict 计划项（仅路径展示；忽略结构时用目标侧真实路径）。
fn path_op(
    op: &str,
    ignore_structure: bool,
    dst_alias: &std::collections::BTreeMap<String, String>,
    key: &str,
    reason: &'static str,
) -> SyncOp {
    let rel = if ignore_structure {
        dst_alias
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_string())
    } else {
        key.to_string()
    };
    if op == "conflict" {
        SyncOp::Conflict { rel }
    } else {
        SyncOp::Skip { rel, reason }
    }
}

/// 生成 Copy 计划项。忽略文件夹结构（A7）时源/目标路径不同，用 alias 表映射；
/// 普通模式 src_rel=None（源=目标路径）。
/// 执行单个同步操作，返回错误描述（成功返回 None）
pub fn execute_op(op: &SyncOp, src_vfs: &dyn Vfs, dst_vfs: &dyn Vfs) -> Option<String> {
    match op {
        SyncOp::Copy {
            rel,
            src_rel,
            from_src,
        } => {
            let (from, to) = if *from_src {
                (src_vfs, dst_vfs)
            } else {
                (dst_vfs, src_vfs)
            };
            let src_rel = src_rel.as_deref().unwrap_or(rel);
            do_copy_vfs(from, to, src_rel, rel)
                .err()
                .map(|e| e.to_string())
        }
        SyncOp::Delete { rel } => dst_vfs.delete(rel).err().map(|e| e.to_string()),
        SyncOp::Rename { from, to } => dst_vfs.rename(from, to).err().map(|e| e.to_string()),
        SyncOp::RmDir { rel } => dst_vfs.remove_dir(rel).err().map(|e| e.to_string()),
        SyncOp::Skip { .. } | SyncOp::Conflict { .. } => None,
    }
}

/// 运行 sync 子命令，返回进程退出码（0=成功，1=有冲突/有计划(dry-run)，2=错误）
pub fn run(args: &SyncArgs) -> i32 {
    // src/dst 已按 --reverse 归一：单向模式下所有写入都发生在 dst
    let (src, dst) = if args.reverse {
        (&args.right, &args.left)
    } else {
        (&args.left, &args.right)
    };

    let src_vfs = match vfs::open(src) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("duetdiff: {}", fmt(Key::OpenFailed, &[src, &e.to_string()]));
            return 2;
        }
    };
    let dst_vfs = match vfs::open(dst) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("duetdiff: {}", fmt(Key::OpenFailed, &[dst, &e.to_string()]));
            return 2;
        }
    };

    let filter = match Filter::new(&args.includes, &args.excludes) {
        Ok(f) => f.set_follow_symlinks(args.follow_symlinks),
        Err(e) => {
            eprintln!("duetdiff: {}", fmt(Key::FilterError, &[&e.to_string()]));
            return 2;
        }
    };

    let mode = args.mode.as_str();
    let plan = match build_plan(
        mode,
        args.compare_content,
        src_vfs.as_ref(),
        dst_vfs.as_ref(),
        &filter,
        args.ignore_structure,
    ) {
        Ok(p) => p,
        Err(e) => {
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string(&crate::jsonout::error_envelope(
                        "sync.v1",
                        "sync",
                        &e.to_string(),
                    ))
                    .unwrap_or_default()
                );
            }
            eprintln!("duetdiff: {}", e);
            return 2;
        }
    };

    // JSON 契约输出：dry-run 只输出计划；执行模式输出计划+结果
    if args.json && args.dry_run {
        let v = crate::jsonout::sync_plan_json(src, dst, mode, &plan);
        println!("{}", serde_json::to_string(&v).unwrap_or_default());
        let has_ops = plan.iter().any(|p| !matches!(p, SyncOp::Skip { .. }));
        return if has_ops { 1 } else { 0 };
    }

    // 输出并执行
    let mut n_copy = 0usize;
    let mut n_delete = 0usize;
    let mut n_rename = 0usize;
    let mut n_rmdir = 0usize;
    let mut n_skip = 0usize;
    let mut n_conflict = 0usize;
    let mut n_error = 0usize;

    let emit = |msg: String| {
        if !args.json {
            println!("{msg}");
        }
    };

    for p in &plan {
        match p {
            SyncOp::Copy { rel, from_src, .. } => {
                n_copy += 1;
                let (_, to) = if *from_src {
                    (src_vfs.as_ref(), dst_vfs.as_ref())
                } else {
                    (dst_vfs.as_ref(), src_vfs.as_ref())
                };
                emit(fmt(Key::TagCopy, &[rel, &to.describe()]));
                if !args.dry_run {
                    if let Some(e) = execute_op(p, src_vfs.as_ref(), dst_vfs.as_ref()) {
                        eprintln!("duetdiff: {}", fmt(Key::CopyFailed, &[rel, &e]));
                        n_error += 1;
                    }
                }
            }
            SyncOp::Delete { rel } => {
                n_delete += 1;
                emit(fmt(Key::TagDelete, &[rel]));
                if !args.dry_run {
                    if let Some(e) = execute_op(p, src_vfs.as_ref(), dst_vfs.as_ref()) {
                        eprintln!("duetdiff: {}", fmt(Key::DeleteFailed, &[rel, &e]));
                        n_error += 1;
                    }
                }
            }
            SyncOp::Rename { from, to } => {
                n_rename += 1;
                emit(fmt(Key::TagRename, &[from, to]));
                if !args.dry_run {
                    if let Some(e) = execute_op(p, src_vfs.as_ref(), dst_vfs.as_ref()) {
                        eprintln!("duetdiff: {}", fmt(Key::RenameFailed, &[from, to, &e]));
                        n_error += 1;
                    }
                }
            }
            SyncOp::RmDir { rel } => {
                n_rmdir += 1;
                emit(fmt(Key::TagRmDir, &[rel]));
                if !args.dry_run {
                    // 非空目录删除失败可忽略（残留文件已被单独处理）
                    if let Some(e) = execute_op(p, src_vfs.as_ref(), dst_vfs.as_ref()) {
                        eprintln!("duetdiff: {}", fmt(Key::RmDirFailed, &[rel, &e]));
                        n_error += 1;
                    }
                }
            }
            SyncOp::Skip { rel, reason } => {
                n_skip += 1;
                emit(fmt(Key::TagSkip, &[rel, reason]));
            }
            SyncOp::Conflict { rel } => {
                n_conflict += 1;
                emit(fmt(Key::TagConflict, &[rel]));
            }
        }
    }

    // JSON 契约输出：执行结果（含计划）
    if args.json {
        let stats = crate::sync::SyncStats {
            copy: n_copy,
            delete: n_delete,
            rename: n_rename,
            rmdir: n_rmdir,
            skip: n_skip,
            conflict: n_conflict,
            error: n_error,
        };
        let v = crate::jsonout::sync_result_json(src, dst, mode, &plan, &stats);
        println!("{}", serde_json::to_string(&v).unwrap_or_default());
        return if n_error > 0 {
            2
        } else if n_conflict > 0 || n_copy + n_delete + n_rename + n_rmdir > 0 {
            1
        } else {
            0
        };
    }

    if args.summary {
        println!(
            "{}",
            fmt(
                Key::SummarySync,
                &[
                    &n_copy.to_string(),
                    &n_delete.to_string(),
                    &n_skip.to_string(),
                    &n_conflict.to_string(),
                    &n_error.to_string(),
                ]
            )
        );
        if n_rename > 0 {
            println!("{}", fmt(Key::SummaryMoved, &[&n_rename.to_string()]));
        }
        if n_rmdir > 0 {
            println!("{}", fmt(Key::SummaryRmDir, &[&n_rmdir.to_string()]));
        }
    }

    if n_error > 0 {
        2
    } else if n_conflict > 0
        || (args.dry_run && n_copy + n_delete + n_rename + n_rmdir + n_conflict > 0)
    {
        1
    } else {
        0
    }
}

/// 跨后端复制并保留源 mtime（避免下次同步误判为过时）
fn do_copy_vfs(from: &dyn Vfs, to: &dyn Vfs, src_rel: &str, dst_rel: &str) -> io::Result<()> {
    // 先读源 mtime
    let mtime = {
        let filter = Filter::new(&[], &[]).unwrap();
        let map = from.scan(&filter)?;
        map.get(src_rel)
            .map(|m| m.mtime)
            .unwrap_or(SystemTime::UNIX_EPOCH)
    };
    if src_rel == dst_rel {
        from.copy_to(src_rel, to)?;
        to.set_mtime(dst_rel, mtime)?;
    } else {
        // A7 忽略文件夹结构：源/目标路径不同，读源写目标
        let data = from.read(src_rel)?;
        to.write(dst_rel, &data)?;
        to.set_mtime(dst_rel, mtime)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn args(left: &str, right: &str, mode: &str) -> SyncArgs {
        SyncArgs {
            left: left.into(),
            right: right.into(),
            mode: mode.into(),
            reverse: false,
            dry_run: false,
            compare_content: false,
            ignore_structure: false,
            follow_symlinks: false,
            includes: vec![],
            excludes: vec![],
            summary: false,
            json: false,
        }
    }

    fn write_tree(dir: &std::path::Path, entries: &[(&str, &str, i64)]) {
        for (rel, content, mtime_secs) in entries {
            let p = dir.join(rel);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&p, content).unwrap();
            let t = filetime::FileTime::from_unix_time(*mtime_secs, 0);
            filetime::set_file_mtime(&p, t).unwrap();
        }
    }

    #[test]
    fn update_mode_copies_new_files() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        write_tree(src.path(), &[("new.txt", "hello", 1_700_000_000)]);
        let a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "update",
        );
        assert_eq!(run(&a), 0);
        assert_eq!(
            fs::read_to_string(dst.path().join("new.txt")).unwrap(),
            "hello"
        );
    }

    #[test]
    fn mirror_detects_rename_instead_of_copy_delete() {
        // src 把 old.txt 重命名为 new.txt（内容相同），mirror 应识别为 [MOVE] 而非 复制+删除
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        write_tree(src.path(), &[("new.txt", "same-content", 1_700_000_000)]);
        write_tree(dst.path(), &[("old.txt", "same-content", 1_600_000_000)]);
        let a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "mirror",
        );
        assert_eq!(run(&a), 0);
        // 新路径存在且内容一致
        assert_eq!(
            fs::read_to_string(dst.path().join("new.txt")).unwrap(),
            "same-content"
        );
        // 旧路径已被 rename 移除
        assert!(!dst.path().join("old.txt").exists());
    }

    #[test]
    fn mirror_removes_orphan_empty_dirs() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        write_tree(src.path(), &[("keep.txt", "x", 1_700_000_000)]);
        // dst 有独有目录（空）与独有文件
        fs::create_dir_all(dst.path().join("orphan/deep")).unwrap();
        write_tree(
            dst.path(),
            &[
                ("keep.txt", "x", 1_700_000_000),
                ("gone.txt", "y", 1_600_000_000),
            ],
        );
        let a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "mirror",
        );
        assert_eq!(run(&a), 0);
        // 独有文件被删除
        assert!(!dst.path().join("gone.txt").exists());
        // 独有目录被清理（含深层空目录）
        assert!(!dst.path().join("orphan").exists());
        // 公共文件保留
        assert!(dst.path().join("keep.txt").exists());
    }

    #[test]
    fn update_mode_does_not_delete_dst_only() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        write_tree(src.path(), &[("a.txt", "x", 1_700_000_000)]);
        write_tree(dst.path(), &[("b.txt", "y", 1_700_000_000)]);
        let a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "update",
        );
        assert_eq!(run(&a), 0);
        assert!(dst.path().join("b.txt").exists()); // update 不删除
    }

    #[test]
    fn update_mode_skips_newer_dst() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        // 源旧目标新 → update 应跳过
        write_tree(src.path(), &[("f.txt", "old", 1_700_000_000)]);
        write_tree(dst.path(), &[("f.txt", "newer", 1_700_000_100)]);
        let a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "update",
        );
        assert_eq!(run(&a), 0);
        assert_eq!(
            fs::read_to_string(dst.path().join("f.txt")).unwrap(),
            "newer"
        );
    }

    #[test]
    fn update_mode_overwrites_when_src_newer() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        write_tree(src.path(), &[("f.txt", "newer", 1_700_000_100)]);
        write_tree(dst.path(), &[("f.txt", "old", 1_700_000_000)]);
        let a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "update",
        );
        assert_eq!(run(&a), 0);
        assert_eq!(
            fs::read_to_string(dst.path().join("f.txt")).unwrap(),
            "newer"
        );
    }

    #[test]
    fn update_mode_keeps_dst_only_files() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        write_tree(dst.path(), &[("only.txt", "x", 1_700_000_000)]);
        let a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "update",
        );
        assert_eq!(run(&a), 0);
        assert!(dst.path().join("only.txt").exists());
    }

    #[test]
    fn dry_run_does_not_write() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        write_tree(src.path(), &[("new.txt", "hello", 1_700_000_000)]);
        let mut a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "update",
        );
        a.dry_run = true;
        assert_eq!(run(&a), 1); // 有计划 → 退出码 1
        assert!(!dst.path().join("new.txt").exists());
    }

    #[test]
    fn mirror_mode_deletes_dst_only_files() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        write_tree(dst.path(), &[("old.txt", "x", 1_700_000_000)]);
        let a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "mirror",
        );
        assert_eq!(run(&a), 0);
        assert!(!dst.path().join("old.txt").exists());
    }

    #[test]
    fn mirror_mode_overwrites_regardless_of_mtime() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        // 目标更新也会被镜像覆盖
        write_tree(src.path(), &[("f.txt", "src", 1_700_000_000)]);
        write_tree(dst.path(), &[("f.txt", "dst", 1_700_000_100)]);
        let a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "mirror",
        );
        assert_eq!(run(&a), 0);
        assert_eq!(fs::read_to_string(dst.path().join("f.txt")).unwrap(), "src");
    }

    #[test]
    fn two_way_syncs_both_sides() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        write_tree(src.path(), &[("l.txt", "L", 1_700_000_000)]);
        write_tree(dst.path(), &[("r.txt", "R", 1_700_000_000)]);
        let a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "two-way",
        );
        assert_eq!(run(&a), 0);
        assert!(dst.path().join("l.txt").exists());
        assert!(src.path().join("r.txt").exists());
    }

    #[test]
    fn two_way_newer_wins() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        // 左侧新 → 覆盖右侧
        write_tree(src.path(), &[("both.txt", "L", 1_700_000_100)]);
        write_tree(dst.path(), &[("both.txt", "R", 1_700_000_000)]);
        let a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "two-way",
        );
        assert_eq!(run(&a), 0);
        assert_eq!(
            fs::read_to_string(dst.path().join("both.txt")).unwrap(),
            "L"
        );
        // 右侧新 → 覆盖左侧
        write_tree(src.path(), &[("both2.txt", "L", 1_700_000_000)]);
        write_tree(dst.path(), &[("both2.txt", "R", 1_700_000_100)]);
        let b = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "two-way",
        );
        assert_eq!(run(&b), 0);
        assert_eq!(
            fs::read_to_string(src.path().join("both2.txt")).unwrap(),
            "R"
        );
    }

    #[test]
    fn two_way_conflict_on_same_mtime_different_size() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        // 快速模式下同大小同 mtime 会被判为一致；这里用不同大小触发冲突分支
        write_tree(src.path(), &[("f.txt", "LONGER", 1_700_000_000)]);
        write_tree(dst.path(), &[("f.txt", "R", 1_700_000_000)]);
        let a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "two-way",
        );
        assert_eq!(run(&a), 1); // 冲突 → 退出码 1
    }

    #[test]
    fn two_way_conflict_compare_content_same_size() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        // 同大小同 mtime 但内容不同：快速模式判为一致，compare-content 模式判冲突
        write_tree(src.path(), &[("f.txt", "L", 1_700_000_000)]);
        write_tree(dst.path(), &[("f.txt", "R", 1_700_000_000)]);
        let mut a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "two-way",
        );
        a.compare_content = true;
        assert_eq!(run(&a), 1);
    }

    #[test]
    fn two_way_compare_content_resolves_same_content() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        // mtime 相同但内容相同 → compare-content 模式判定一致，不冲突
        write_tree(src.path(), &[("f.txt", "same", 1_700_000_000)]);
        write_tree(dst.path(), &[("f.txt", "same", 1_700_000_000)]);
        let mut a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "two-way",
        );
        a.compare_content = true;
        assert_eq!(run(&a), 0);
    }

    #[test]
    fn reverse_swaps_direction() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        // 反转后 dst 成为源：dst 独有的文件应被复制回 src
        write_tree(dst.path(), &[("only.txt", "x", 1_700_000_000)]);
        let mut a = args(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "update",
        );
        a.reverse = true;
        assert_eq!(run(&a), 0);
        assert!(src.path().join("only.txt").exists());
    }

    #[test]
    fn do_copy_vfs_creates_parents_and_preserves_mtime() {
        let dir = tempdir().unwrap();
        let from = dir.path().join("from.txt");
        fs::write(&from, "data").unwrap();
        let t = filetime::FileTime::from_unix_time(1_700_000_000, 0);
        filetime::set_file_mtime(&from, t).unwrap();
        let src = crate::vfs::LocalVfs::new(dir.path()).unwrap();
        let dst_dir = tempdir().unwrap();
        let dst = crate::vfs::LocalVfs::new(dst_dir.path()).unwrap();
        do_copy_vfs(&src, &dst, "from.txt", "from.txt").unwrap();
        let to = dst_dir.path().join("from.txt");
        assert_eq!(fs::read_to_string(&to).unwrap(), "data");
        let mtime = fs::metadata(&to).unwrap().modified().unwrap();
        let expected: std::time::SystemTime = t.into();
        assert_eq!(mtime, expected);
    }

    #[test]
    fn do_copy_vfs_missing_source_errors() {
        let dir = tempdir().unwrap();
        let src = crate::vfs::LocalVfs::new(dir.path()).unwrap();
        let dst_dir = tempdir().unwrap();
        let dst = crate::vfs::LocalVfs::new(dst_dir.path()).unwrap();
        assert!(do_copy_vfs(&src, &dst, "missing.txt", "missing.txt").is_err());
    }

    #[test]
    fn json_sync_plan_contract() {
        // sync 计划 JSON 契约形状(sync.v1)
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        write_tree(src.path(), &[("a.txt", "aaa", 1_700_000_000)]);
        write_tree(dst.path(), &[("a.txt", "aaa", 1_700_000_000)]);
        let sv = crate::vfs::LocalVfs::new(src.path()).unwrap();
        let dv = crate::vfs::LocalVfs::new(dst.path()).unwrap();
        let filter = Filter::new(&[], &[]).unwrap();
        let plan = build_plan("mirror", false, &sv, &dv, &filter, false).unwrap();
        let v = crate::jsonout::sync_plan_json(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "mirror",
            &plan,
        );
        assert_eq!(v["schema"], "sync.v1");
        assert_eq!(v["ok"], true);
        assert_eq!(v["result"]["dry_run"], true);
        assert_eq!(v["result"]["mode"], "mirror");
        assert!(v["result"]["plan"].is_array());
        assert!(v["result"]["stats"].is_object());
        // 执行结果契约
        let stats = crate::sync::SyncStats {
            copy: 1,
            delete: 0,
            rename: 0,
            rmdir: 0,
            skip: 1,
            conflict: 0,
            error: 0,
        };
        let v2 = crate::jsonout::sync_result_json(
            src.path().to_str().unwrap(),
            dst.path().to_str().unwrap(),
            "mirror",
            &plan,
            &stats,
        );
        assert_eq!(v2["result"]["dry_run"], false);
        assert_eq!(v2["result"]["stats"]["copy"], 1);
        assert_eq!(v2["result"]["stats"]["errors"], 0);
    }

    // ---- A7 忽略文件夹结构 ----

    #[test]
    fn build_plan_ignore_structure_matches_across_dirs() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        // src: a/readme.md(新) ; dst: b/readme.md(旧) + b/other.txt
        write_tree(src.path(), &[("a/readme.md", "new content", 1_700_000_100)]);
        write_tree(
            dst.path(),
            &[
                ("b/readme.md", "old", 1_700_000_000),
                ("b/other.txt", "x", 1_700_000_000),
            ],
        );
        let sv = crate::vfs::LocalVfs::new(src.path()).unwrap();
        let dv = crate::vfs::LocalVfs::new(dst.path()).unwrap();
        let filter = Filter::new(&[], &[]).unwrap();

        // 普通模式：readme.md 两侧路径不同 → 视为两侧独有（复制+删除）
        let plain = build_plan("mirror", false, &sv, &dv, &filter, false).unwrap();
        assert!(plain
            .iter()
            .any(|p| matches!(p, SyncOp::Copy { rel, .. } if rel == "a/readme.md")));

        // 忽略结构：按 basename 对齐 → 复制 src 的 readme.md 到 dst 的 b/readme.md
        let is = build_plan("mirror", true, &sv, &dv, &filter, true).unwrap();
        let copy = is
            .iter()
            .find(|p| matches!(p, SyncOp::Copy { rel, .. } if rel == "b/readme.md"))
            .expect("忽略结构后应复制到目标同名文件");
        match copy {
            SyncOp::Copy {
                rel,
                src_rel,
                from_src: true,
            } => {
                assert_eq!(rel, "b/readme.md");
                assert_eq!(src_rel.as_deref(), Some("a/readme.md"));
            }
            _ => panic!("期望 Copy op"),
        }
    }

    #[test]
    fn execute_copy_with_src_rel_writes_dst_path() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        fs::create_dir_all(src.path().join("a")).unwrap();
        fs::write(src.path().join("a/readme.md"), "data").unwrap();
        fs::create_dir_all(dst.path().join("b")).unwrap();
        let sv = crate::vfs::LocalVfs::new(src.path()).unwrap();
        let dv = crate::vfs::LocalVfs::new(dst.path()).unwrap();
        let op = SyncOp::Copy {
            rel: "b/readme.md".into(),
            src_rel: Some("a/readme.md".into()),
            from_src: true,
        };
        assert!(execute_op(&op, &sv, &dv).is_none());
        assert_eq!(
            fs::read_to_string(dst.path().join("b/readme.md")).unwrap(),
            "data"
        );
    }
}
