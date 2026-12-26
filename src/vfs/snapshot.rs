use super::{FileMeta, Filter, Vfs};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, BufReader, BufWriter, Write as _},
    path::{Component, Path},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const PREFIX: &str = "snapshot://";
pub(crate) const SUFFIX: &str = ".bcr-snapshot.json";

#[derive(Deserialize, Serialize)]
struct Inventory {
    version: u32,
    files: BTreeMap<String, SnapshotFile>,
    directories: BTreeSet<String>,
}

#[derive(Deserialize, Serialize)]
struct SnapshotFile {
    size: u64,
    mtime_nanos: i128,
    mode: Option<u32>,
    symlink: Option<String>,
    attributes: crate::fsscan::FileAttributes,
}

impl From<FileMeta> for SnapshotFile {
    fn from(meta: FileMeta) -> Self {
        let mtime_nanos = meta.mtime.duration_since(UNIX_EPOCH).map_or_else(
            |error| -(error.duration().as_nanos() as i128),
            |duration| duration.as_nanos() as i128,
        );
        Self {
            size: meta.size,
            mtime_nanos,
            mode: meta.mode,
            symlink: meta.symlink,
            attributes: meta.attributes,
        }
    }
}

impl SnapshotFile {
    fn metadata(&self) -> io::Result<FileMeta> {
        const NANOS_PER_SECOND: u128 = 1_000_000_000;
        let absolute = self.mtime_nanos.unsigned_abs();
        let seconds = u64::try_from(absolute / NANOS_PER_SECOND).map_err(io::Error::other)?;
        let duration = Duration::new(seconds, (absolute % NANOS_PER_SECOND) as u32);
        let mtime = if self.mtime_nanos < 0 {
            UNIX_EPOCH.checked_sub(duration)
        } else {
            UNIX_EPOCH.checked_add(duration)
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "目录快照时间超出范围"))?;
        Ok(FileMeta {
            size: self.size,
            mtime,
            mode: self.mode,
            symlink: self.symlink.clone(),
            attributes: self.attributes,
        })
    }
}

pub(super) struct Snapshot {
    label: String,
    inventory: Inventory,
}

pub(crate) fn source_path(spec: &str) -> Option<&str> {
    spec.strip_prefix(PREFIX).or_else(|| {
        (spec.ends_with(SUFFIX) && !spec.contains("://") && !Path::new(spec).is_dir())
            .then_some(spec)
    })
}

impl Snapshot {
    pub(super) fn open(path: &str) -> io::Result<Self> {
        let inventory: Inventory = serde_json::from_reader(BufReader::new(File::open(path)?))?;
        if inventory.version != 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "未知的目录快照版本",
            ));
        }
        if inventory
            .files
            .keys()
            .chain(&inventory.directories)
            .any(|path| {
                path.is_empty()
                    || path
                        .split('/')
                        .any(|segment| matches!(segment, "" | "." | ".."))
                    || !Path::new(path)
                        .components()
                        .all(|part| matches!(part, Component::Normal(_)))
            })
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "目录快照包含无效相对路径",
            ));
        }
        Ok(Self {
            label: format!("{PREFIX}{path}"),
            inventory,
        })
    }
}

pub(crate) fn save(root: &str, output: &Path, filter: &Filter) -> io::Result<()> {
    let source = super::open(root)?;
    let inventory = Inventory {
        version: 1,
        files: source
            .scan(filter)?
            .into_iter()
            .map(|(name, meta)| (name, meta.into()))
            .collect(),
        directories: source.scan_dirs(filter)?,
    };
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    let mut writer = BufWriter::new(temporary.as_file_mut());
    serde_json::to_writer(&mut writer, &inventory)?;
    writer.flush()?;
    drop(writer);
    temporary.persist_noclobber(output)?;
    Ok(())
}

fn unavailable() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "目录快照只包含元数据")
}

fn excluded_parent(filter: &Filter, path: &str) -> bool {
    path.match_indices('/')
        .any(|(i, _)| filter.is_excluded(&path[..i]) || filter.is_excluded(&path[..=i]))
}

impl Vfs for Snapshot {
    fn describe(&self) -> String {
        self.label.clone()
    }
    fn metadata_only(&self) -> bool {
        true
    }

    fn scan(&self, filter: &Filter) -> io::Result<BTreeMap<String, FileMeta>> {
        self.inventory
            .files
            .iter()
            .filter(|(path, _)| filter.accept(path) && !excluded_parent(filter, path))
            .map(|(path, meta)| Ok((path.clone(), meta.metadata()?)))
            .collect()
    }

    fn scan_dirs(&self, filter: &Filter) -> io::Result<BTreeSet<String>> {
        Ok(self
            .inventory
            .directories
            .iter()
            .filter(|path| !filter.is_excluded(path) && !excluded_parent(filter, path))
            .cloned()
            .collect())
    }

    fn read(&self, _: &str) -> io::Result<Vec<u8>> {
        Err(unavailable())
    }
    fn exists(&self, path: &str) -> io::Result<bool> {
        Ok(self.inventory.files.contains_key(path) || self.inventory.directories.contains(path))
    }
    fn write(&self, _: &str, _: &[u8]) -> io::Result<()> {
        Err(unavailable())
    }
    fn delete(&self, _: &str) -> io::Result<()> {
        Err(unavailable())
    }
    fn remove_dir(&self, _: &str) -> io::Result<()> {
        Err(unavailable())
    }
    fn set_mtime(&self, _: &str, _: SystemTime) -> io::Result<()> {
        Err(unavailable())
    }
}

#[derive(clap::Args, Debug)]
pub(crate) struct SnapshotArgs {
    /// 目录或远程位置
    root: String,
    /// 输出文件，例如 before.bcr-snapshot.json
    #[arg(short, long)]
    output: std::path::PathBuf,
    #[arg(long)]
    include: Vec<String>,
    #[arg(long)]
    exclude: Vec<String>,
}

pub(crate) fn run(args: &SnapshotArgs) -> i32 {
    match Filter::new(&args.include, &args.exclude)
        .map_err(io::Error::other)
        .and_then(|filter| save(&args.root, &args.output, &filter))
    {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("duetdiff: {error}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_snapshot_compares_after_the_source_has_changed() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("files");
        std::fs::create_dir(&dir).unwrap();
        std::fs::create_dir(dir.join("empty")).unwrap();
        std::fs::write(dir.join("one"), "original").unwrap();
        filetime::set_file_mtime(
            dir.join("one"),
            filetime::FileTime::from_unix_time(1_700_000_000, 345_678_901),
        )
        .unwrap();
        let output = root.path().join("before.bcr-snapshot.json");
        let filter = Filter::new(&[], &[]).unwrap();
        save(dir.to_str().unwrap(), &output, &filter).unwrap();
        let before = super::super::open(output.to_str().unwrap()).unwrap();
        let after = super::super::open(dir.to_str().unwrap()).unwrap();
        assert!(before.scan_dirs(&filter).unwrap().contains("empty"));
        assert!(before.read("one").is_err());
        let unchanged =
            crate::compare::compare_vfs(&*before, &*after, &filter, true, true).unwrap();
        assert_eq!(unchanged.stats.same, 1);
        std::fs::write(dir.join("one"), "new").unwrap();
        std::fs::write(dir.join("two"), "added").unwrap();
        let diff = crate::compare::compare_vfs(&*before, &*after, &filter, true, true).unwrap();
        assert_eq!(diff.stats.differ, 1);
        assert_eq!(diff.stats.right_only, 1);
        assert!(
            crate::sync::build_plan("mirror", true, &*before, &*after, &filter, false).is_err()
        );
        assert!(save(dir.to_str().unwrap(), &output, &filter).is_err());
    }
}
