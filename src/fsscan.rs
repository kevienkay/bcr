use globset::{Glob, GlobSet, GlobSetBuilder};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;

#[cfg(test)]
use std::fs::File;
#[cfg(test)]
use std::io::Read;

/// 文件元数据（快速比较用）
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FileMeta {
    pub size: u64,
    #[serde(with = "crate::systemtime_secs")]
    pub mtime: SystemTime,
    /// Unix 权限位（r/w/x + 文件类型位；非 Unix 平台或后端不支持时为 None）
    pub mode: Option<u32>,
    /// 符号链接目标（普通文件为 None）
    pub symlink: Option<String>,
    #[serde(default)]
    pub attributes: FileAttributes,
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct FileAttributes {
    pub owner: Option<u32>,
    pub group: Option<u32>,
    pub windows: Option<u32>,
}

/// 统一相对路径分隔符：Windows 的 `\` 转为 `/`。
/// 这样 glob 匹配、GUI 树视图、zip/sftp 对比在所有平台使用同一套 key。
fn norm_rel(rel: &std::path::Path) -> String {
    let s = rel.to_string_lossy();
    if cfg!(windows) {
        s.replace('\\', "/")
    } else {
        s.into_owned()
    }
}

/// glob 过滤规则：include 白名单 + exclude 黑名单
pub struct Filter {
    pub(crate) folder: FolderRules,
    include: Option<GlobSet>,
    exclude: Option<GlobSet>,
    /// 原始 include 模式（缓存键用）
    pub(crate) includes: Vec<String>,
    /// 原始 exclude 模式（缓存键用）
    pub(crate) excludes: Vec<String>,
    /// B4 符号链接跟随：true 时扫描跟随链接（防死循环由 walkdir 保证）；默认不跟随
    pub(crate) follow_symlinks: bool,
}

impl Filter {
    pub fn new(includes: &[String], excludes: &[String]) -> Result<Self, globset::Error> {
        Ok(Filter {
            folder: FolderRules::default(),
            include: build_set(includes)?,
            exclude: build_set(excludes)?,
            includes: includes.to_vec(),
            excludes: excludes.to_vec(),
            follow_symlinks: false,
        })
    }

    /// B4：开启符号链接跟随（CLI --follow-symlinks）
    pub fn set_follow_symlinks(mut self, on: bool) -> Self {
        self.follow_symlinks = on;
        self
    }

    /// 文件级过滤：include 白名单 + exclude 黑名单
    pub fn accept(&self, rel: &str) -> bool {
        if let Some(inc) = &self.include {
            if !inc.is_match(rel) {
                return false;
            }
        }
        !self.is_excluded(rel)
    }

    /// 目录级剪枝：仅检查 exclude（目录不参与 include 匹配）
    pub fn is_excluded(&self, rel: &str) -> bool {
        self.exclude
            .as_ref()
            .map(|s| s.is_match(rel))
            .unwrap_or(false)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct FolderRules {
    pub unicode_names: bool,
    pub pairs: Vec<[String; 2]>,
    pub extensions: Vec<[String; 2]>,
    pub names: Vec<[String; 2]>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub modified_days: Option<u32>,
    pub owner: Option<u32>,
    pub group: Option<u32>,
    pub links: Option<bool>,
    pub windows_mask: Option<u32>,
}

type Inventory = BTreeMap<String, FileMeta>;
type FilePair = (Option<String>, Option<String>);

impl FolderRules {
    pub fn active(&self) -> bool {
        self != &Self::default()
    }

    pub fn validate(&self) -> io::Result<()> {
        let error = |msg| io::Error::new(io::ErrorKind::InvalidInput, msg);
        if matches!((self.min_size, self.max_size), (Some(min), Some(max)) if min > max) {
            return Err(error("最小大小不能大于最大大小"));
        }
        let mut used = [BTreeSet::new(), BTreeSet::new()];
        for pair in &self.pairs {
            for side in 0..2 {
                let value = pair[side].as_str();
                if value.is_empty()
                    || value.contains(['\\', ':'])
                    || value.split('/').any(|part| matches!(part, "" | "." | ".."))
                    || !used[side].insert(value)
                {
                    return Err(error("手动配对需要唯一且有效的相对路径"));
                }
            }
        }
        let mut used = [BTreeSet::new(), BTreeSet::new()];
        for pair in &self.extensions {
            for side in 0..2 {
                let value = &pair[side];
                if value.is_empty()
                    || value.contains(['.', '/', '\\', ':', '=', ';'])
                    || value.chars().any(char::is_whitespace)
                    || !used[side].insert(value)
                {
                    return Err(error("扩展名映射需要唯一的扩展名，例如 txt=md"));
                }
            }
        }
        for pair in &self.names {
            if pair.iter().any(|name| {
                name.matches('*').count() != 1 || name.contains(['/', '\\', ':', '=', ';', '?'])
            }) {
                return Err(error("文件名映射每侧需要一个 *，例如 Apples*=Bananas*"));
            }
        }
        Ok(())
    }

    fn canonical_names(map: &Inventory) -> BTreeMap<String, Option<&str>> {
        use unicode_normalization::UnicodeNormalization;
        let mut names = BTreeMap::new();
        for path in map.keys() {
            names
                .entry(path.nfc().collect())
                .and_modify(|entry| *entry = None)
                .or_insert(Some(path.as_str()));
        }
        names
    }

    pub fn check_sync_names(&self, map: &Inventory) -> Result<(), String> {
        if self.unicode_names {
            if let Some((name, _)) = Self::canonical_names(map)
                .into_iter()
                .find(|(_, path)| path.is_none())
            {
                return Err(format!(
                    "多个文件规范化后同名，请解除 Unicode 配对或先重命名：{name}"
                ));
            }
        }
        Ok(())
    }

    pub fn align(&self, left: &Inventory, right: &Inventory) -> Vec<FilePair> {
        let now = SystemTime::now();
        let mut remaining =
            [left, right].map(|map| map.keys().map(String::as_str).collect::<BTreeSet<_>>());
        let mut pairs = Vec::new();
        let mut match_paths = |left: &str, right: &str| {
            if remaining[0].contains(left) && remaining[1].contains(right) {
                remaining[0].remove(left);
                remaining[1].remove(right);
                pairs.push((Some(left.to_owned()), Some(right.to_owned())));
            }
        };
        for [left, right] in &self.pairs {
            match_paths(left, right);
        }
        for path in left.keys() {
            match_paths(path, path);
        }
        if self.unicode_names {
            let targets = Self::canonical_names(right);
            for (name, source) in Self::canonical_names(left) {
                if let (Some(source), Some(Some(target))) = (source, targets.get(&name)) {
                    match_paths(source, target);
                }
            }
        }
        for [source, target] in &self.names {
            let Some((prefix, suffix)) = source.split_once('*') else {
                continue;
            };
            let Some((before, after)) = target.split_once('*') else {
                continue;
            };
            for path in left.keys() {
                let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
                if let Some(value) = name
                    .strip_prefix(prefix)
                    .and_then(|name| name.strip_suffix(suffix))
                {
                    let separator = if parent.is_empty() { "" } else { "/" };
                    match_paths(path, &format!("{parent}{separator}{before}{value}{after}"));
                }
            }
        }
        let extensions = self
            .extensions
            .iter()
            .map(|[l, r]| (l.as_str(), r.as_str()))
            .collect::<BTreeMap<_, _>>();
        if !extensions.is_empty() {
            for path in left.keys() {
                let name = path.rsplit('/').next().unwrap_or(path);
                if let Some((_, ext)) = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()) {
                    if let Some(right) = extensions.get(ext) {
                        let start = path.len() - ext.len();
                        match_paths(path, &format!("{}{right}", &path[..start]));
                    }
                }
            }
        }
        pairs.extend(
            remaining[0]
                .iter()
                .map(|path| (Some((*path).to_owned()), None)),
        );
        pairs.extend(
            remaining[1]
                .iter()
                .map(|path| (None, Some((*path).to_owned()))),
        );
        pairs.retain(|(l, r)| {
            [l.as_ref().map(|p| &left[p]), r.as_ref().map(|p| &right[p])]
                .into_iter()
                .flatten()
                .any(|meta| self.matches(meta, now))
        });
        pairs.sort_unstable_by(|(a, b), (c, d)| {
            a.as_ref().or(b.as_ref()).cmp(&c.as_ref().or(d.as_ref()))
        });
        pairs
    }

    fn matches(&self, meta: &FileMeta, now: SystemTime) -> bool {
        self.min_size.is_none_or(|v| meta.size >= v)
            && self.max_size.is_none_or(|v| meta.size <= v)
            && self.modified_days.is_none_or(|days| {
                now.duration_since(meta.mtime).unwrap_or_default().as_secs()
                    <= u64::from(days) * 86_400
            })
            && self
                .owner
                .is_none_or(|owner| meta.attributes.owner == Some(owner))
            && self
                .group
                .is_none_or(|group| meta.attributes.group == Some(group))
            && self
                .links
                .is_none_or(|links| meta.symlink.is_some() == links)
            && self.windows_mask.is_none_or(|mask| {
                meta.attributes
                    .windows
                    .is_some_and(|attrs| attrs & mask == mask)
            })
    }
}

fn build_set(patterns: &[String]) -> Result<Option<GlobSet>, globset::Error> {
    if patterns.is_empty() {
        return Ok(None);
    }
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        b.add(Glob::new(p)?);
    }
    Ok(Some(b.build()?))
}

/// 扫描目录树，返回 (相对路径 -> 元数据)，BTreeMap 保证有序
pub fn scan(root: &Path, filter: &Filter) -> io::Result<BTreeMap<String, FileMeta>> {
    let mut map = BTreeMap::new();
    for entry in WalkDir::new(root)
        .follow_links(filter.follow_symlinks)
        .into_iter()
        .filter_entry(|e| {
            let rel = match e.path().strip_prefix(root) {
                Ok(r) => r,
                Err(_) => return true,
            };
            if rel.as_os_str().is_empty() {
                return true; // 根目录
            }
            if e.file_type().is_dir() {
                let s = norm_rel(rel);
                // 两种写法都试，兼容 "sub" 与 "sub/" 模式
                return !(filter.is_excluded(&s) || filter.is_excluded(&format!("{s}/")));
            }
            true
        })
    {
        let entry = match entry {
            Ok(e) => e,
            Err(err) => {
                eprintln!("duetdiff: 扫描警告: {err}");
                continue;
            }
        };
        let ft = entry.file_type();
        let is_symlink = ft.is_symlink();
        if !ft.is_file() && !is_symlink {
            continue;
        }
        let rel = match entry.path().strip_prefix(root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let rel_str = norm_rel(rel);
        if !filter.accept(&rel_str) {
            continue;
        }
        // 符号链接：读取链接自身元数据（symlink_metadata，不跟随目标），记录目标路径
        let meta = if is_symlink {
            match std::fs::symlink_metadata(entry.path()) {
                Ok(m) => m,
                Err(err) => {
                    eprintln!("duetdiff: 元数据读取失败 {rel_str}: {err}");
                    continue;
                }
            }
        } else {
            match entry.metadata() {
                Ok(m) => m,
                Err(err) => {
                    eprintln!("duetdiff: 元数据读取失败 {rel_str}: {err}");
                    continue;
                }
            }
        };
        let symlink = if is_symlink {
            std::fs::read_link(entry.path()).ok().map(|p| norm_rel(&p))
        } else {
            None
        };
        map.insert(
            rel_str,
            FileMeta {
                size: meta.len(),
                mtime: meta.modified().unwrap_or(UNIX_EPOCH),
                mode: unix_mode(&meta),
                symlink,
                attributes: file_attributes(&meta),
            },
        );
    }
    Ok(map)
}

fn file_attributes(meta: &std::fs::Metadata) -> FileAttributes {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        FileAttributes {
            owner: Some(meta.uid()),
            group: Some(meta.gid()),
            windows: None,
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        FileAttributes {
            windows: Some(meta.file_attributes()),
            ..FileAttributes::default()
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = meta;
        FileAttributes::default()
    }
}
/// Unix 权限位（非 Unix 平台返回 None）
#[cfg(unix)]
fn unix_mode(meta: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(meta.permissions().mode())
}

/// Unix 权限位（Windows 无此概念）
#[cfg(not(unix))]
fn unix_mode(_meta: &std::fs::Metadata) -> Option<u32> {
    None
}

/// 扫描目录树中的子目录相对路径集合（不含根目录本身），供 mirror 空目录清理使用。
pub fn scan_dirs(root: &Path, filter: &Filter) -> io::Result<BTreeSet<String>> {
    let mut dirs = std::collections::BTreeSet::new();
    for entry in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let rel = match e.path().strip_prefix(root) {
                Ok(r) => r,
                Err(_) => return true,
            };
            if rel.as_os_str().is_empty() {
                return true;
            }
            if e.file_type().is_dir() {
                let s = norm_rel(rel);
                return !(filter.is_excluded(&s) || filter.is_excluded(&format!("{s}/")));
            }
            true
        })
    {
        let entry = match entry {
            Ok(e) => e,
            Err(err) => {
                eprintln!("duetdiff: 扫描警告: {err}");
                continue;
            }
        };
        if !entry.file_type().is_dir() {
            continue;
        }
        let rel = match entry.path().strip_prefix(root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let rel_str = norm_rel(rel);
        if rel_str.is_empty() {
            continue;
        }
        dirs.insert(rel_str);
    }
    Ok(dirs)
}

/// 对两侧同路径文件做 blake3 哈希比对
///
/// 生产代码已改用 [`crate::vfs::content_equal_vfs`]，此函数仅保留给 fsscan 自身测试。
#[cfg(test)]
pub fn content_equal(left_dir: &Path, right_dir: &Path, rel: &str) -> io::Result<bool> {
    Ok(hash_file(&left_dir.join(rel))? == hash_file(&right_dir.join(rel))?)
}

#[cfg(test)]
fn hash_file(path: &Path) -> io::Result<blake3::Hash> {
    let mut f = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn unicode_equivalence_preserves_real_names_and_rejects_ambiguous_sync() {
        let entry = FileMeta {
            size: 42,
            mtime: UNIX_EPOCH,
            mode: None,
            symlink: None,
            attributes: Default::default(),
        };
        let a = "dir/é.txt".to_owned();
        let b = "dir/e\u{301}.txt".to_owned();
        let left = Inventory::from([(a.clone(), entry.clone())]);
        let mut right = Inventory::from([(b.clone(), entry.clone())]);
        let mut rules = FolderRules::default();
        assert_eq!(rules.align(&left, &right).len(), 2);
        rules.unicode_names = true;
        assert_eq!(rules.align(&left, &right), vec![(Some(a.clone()), Some(b))]);
        assert!(rules.check_sync_names(&right).is_ok());
        right.insert(a, entry);
        assert!(rules.check_sync_names(&right).is_err());
        assert_eq!(rules.align(&left, &right).len(), 2);
    }

    fn filter(includes: &[&str], excludes: &[&str]) -> Filter {
        let inc: Vec<String> = includes.iter().map(|s| s.to_string()).collect();
        let exc: Vec<String> = excludes.iter().map(|s| s.to_string()).collect();
        Filter::new(&inc, &exc).unwrap()
    }

    #[test]
    fn filter_empty_accepts_all() {
        let f = filter(&[], &[]);
        assert!(f.accept("a.txt"));
        assert!(f.accept("sub/b.rs"));
        assert!(!f.is_excluded("anything"));
    }

    #[test]
    fn filter_include_whitelist() {
        let f = filter(&["*.rs"], &[]);
        assert!(f.accept("main.rs"));
        assert!(!f.accept("main.c"));
        assert!(!f.accept("sub/mod.txt"));
    }

    #[test]
    fn filter_exclude_blacklist() {
        let f = filter(&[], &["*.log", "target/**"]);
        assert!(!f.accept("x.log"));
        assert!(f.accept("x.txt"));
        assert!(!f.accept("target/debug/bcr"));
        // globset 的 dir/** 匹配目录本身时需要尾斜杠写法（scan 会两种都试）
        assert!(f.is_excluded("target/"));
        assert!(f.is_excluded("target/debug"));
    }

    #[test]
    fn filter_include_and_exclude_combined() {
        let f = filter(&["*.rs"], &["test/**"]);
        assert!(f.accept("src/main.rs"));
        assert!(!f.accept("test/mod.rs"));
    }

    #[test]
    fn filter_invalid_glob_errors() {
        let inc = vec!["[".to_string()]; // 非法 glob
        assert!(Filter::new(&inc, &[]).is_err());
    }

    #[test]
    fn scan_indexes_files_recursively() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("sub/deep")).unwrap();
        fs::write(dir.path().join("a.txt"), "aaa").unwrap();
        fs::write(dir.path().join("sub/b.txt"), "bb").unwrap();
        fs::write(dir.path().join("sub/deep/c.txt"), "c").unwrap();
        let f = filter(&[], &[]);
        let map = scan(dir.path(), &f).unwrap();
        assert_eq!(map.len(), 3);
        assert!(map.contains_key("a.txt"));
        assert!(map.contains_key("sub/b.txt"));
        assert!(map.contains_key("sub/deep/c.txt"));
        assert_eq!(map["a.txt"].size, 3);
        assert_eq!(map["sub/b.txt"].size, 2);
    }

    #[test]
    fn scan_respects_exclude_on_dir_and_file() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("skip")).unwrap();
        fs::write(dir.path().join("keep.txt"), "k").unwrap();
        fs::write(dir.path().join("skip/drop.txt"), "d").unwrap();
        fs::write(dir.path().join("skip.log"), "l").unwrap();
        let f = filter(&[], &["skip/**", "*.log"]);
        let map = scan(dir.path(), &f).unwrap();
        assert!(map.contains_key("keep.txt"));
        assert!(!map.contains_key("skip/drop.txt"));
        assert!(!map.contains_key("skip.log"));
    }

    #[test]
    fn scan_respects_include_whitelist() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("a.rs"), "1").unwrap();
        fs::write(dir.path().join("b.txt"), "2").unwrap();
        let f = filter(&["*.rs"], &[]);
        let map = scan(dir.path(), &f).unwrap();
        assert!(map.contains_key("a.rs"));
        assert!(!map.contains_key("b.txt"));
    }

    #[test]
    fn scan_empty_dir_returns_empty_map() {
        let dir = tempdir().unwrap();
        let f = filter(&[], &[]);
        assert!(scan(dir.path(), &f).unwrap().is_empty());
    }

    #[test]
    fn content_equal_same_content_true() {
        let d1 = tempdir().unwrap();
        let d2 = tempdir().unwrap();
        fs::write(d1.path().join("f.txt"), "hello").unwrap();
        fs::write(d2.path().join("f.txt"), "hello").unwrap();
        assert!(content_equal(d1.path(), d2.path(), "f.txt").unwrap());
    }

    #[test]
    fn content_equal_different_content_false() {
        let d1 = tempdir().unwrap();
        let d2 = tempdir().unwrap();
        fs::write(d1.path().join("f.txt"), "hello").unwrap();
        fs::write(d2.path().join("f.txt"), "world").unwrap();
        assert!(!content_equal(d1.path(), d2.path(), "f.txt").unwrap());
    }

    #[test]
    fn content_equal_large_file() {
        let d1 = tempdir().unwrap();
        let d2 = tempdir().unwrap();
        let big = "x".repeat(200_000); // 跨多个 64KB 缓冲块
        fs::write(d1.path().join("f.txt"), &big).unwrap();
        fs::write(d2.path().join("f.txt"), &big).unwrap();
        assert!(content_equal(d1.path(), d2.path(), "f.txt").unwrap());
    }

    #[test]
    fn content_equal_missing_file_errors() {
        let d1 = tempdir().unwrap();
        let d2 = tempdir().unwrap();
        assert!(content_equal(d1.path(), d2.path(), "nope.txt").is_err());
    }

    // ---- B4 符号链接跟随 ----

    #[cfg(unix)]
    #[test]
    fn scan_follow_symlinks_reads_target() {
        use std::os::unix::fs::symlink;
        let d = tempdir().unwrap();
        fs::write(d.path().join("real.txt"), "target-content").unwrap();
        symlink(d.path().join("real.txt"), d.path().join("link.txt")).unwrap();

        // 默认不跟随：链接记录为 symlink 条目（大小=链接自身长度）
        let f = Filter::new(&[], &[]).unwrap();
        let m = scan(d.path(), &f).unwrap();
        assert!(m.contains_key("link.txt"));
        assert!(m["link.txt"].symlink.is_some());

        // 跟随：链接按目标文件处理（symlink=None，size=目标大小）
        let f2 = Filter::new(&[], &[]).unwrap().set_follow_symlinks(true);
        let m2 = scan(d.path(), &f2).unwrap();
        assert!(m2.contains_key("link.txt"));
        assert_eq!(m2["link.txt"].symlink, None);
        assert_eq!(m2["link.txt"].size, "target-content".len() as u64);
    }
}
