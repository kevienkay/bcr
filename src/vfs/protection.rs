use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Captured at the start of each desktop operation. CLI backends use the defaults.
#[derive(Default, Clone, Debug)]
pub(crate) struct Protection {
    pub backup_dir: Option<PathBuf>,
    pub recycle: bool,
}

impl Protection {
    // One backup per archive handle, before the first member mutation.
    // Sync may rewrite the same container for each file and timestamp.
    pub(super) fn backup_archive(pending: &std::cell::RefCell<Self>, path: &str) -> io::Result<()> {
        let mut protection = pending.borrow_mut();
        protection.backup(Path::new(path))?;
        protection.backup_dir = None;
        Ok(())
    }

    pub fn backup(&self, target: &Path) -> io::Result<()> {
        let Some(root) = &self.backup_dir else {
            return Ok(());
        };
        let original = match target.canonicalize() {
            Ok(p) => p,
            Err(e) if e.kind() == io::ErrorKind::NotFound && !target.is_symlink() => {
                return self.check_store(target)
            }
            Err(e) => return Err(e),
        };
        if !original.is_file() {
            return Err(io::Error::other("仅支持备份普通文件"));
        }
        Self::save_copy(root, &original)
            .map_err(|e| io::Error::other(format!("备份 {} 失败 · {e}", target.display())))
    }

    fn save_copy(root: &Path, original: &Path) -> io::Result<()> {
        fs::create_dir_all(root)?;
        if original.starts_with(root.canonicalize()?) {
            return Err(io::Error::other("请将备份还原到原位置后再编辑"));
        }
        let stamp = chrono::DateTime::<chrono::Utc>::from(SystemTime::now())
            .format("%Y%m%d-%H%M%S")
            .to_string();
        let mut builder = tempfile::Builder::new();
        builder.prefix(&stamp);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let version = builder.tempdir_in(root)?;
        fs::write(
            version.path().join("original-path.txt"),
            original.to_string_lossy().as_bytes(),
        )?;
        let content = version.path().join("content");
        fs::create_dir(&content)?;
        let mut src = fs::File::open(original)?;
        let mut dest = fs::File::create_new(content.join(original.file_name().unwrap()))?;
        io::copy(&mut src, &mut dest)?;
        dest.sync_all()?;
        let _ = version.keep();
        Ok(())
    }

    pub(super) fn check_store(&self, path: &Path) -> io::Result<()> {
        if let Some(root) = &self.backup_dir {
            let root = match root.canonicalize() {
                Ok(root) => root,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(e),
            };
            let mut parent = Some(path);
            while let Some(p) = parent {
                match p.canonicalize() {
                    Ok(real) if real.starts_with(&root) => {
                        return Err(io::Error::other("不能修改备份目录中的文件"))
                    }
                    Ok(_) => break,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => parent = p.parent(),
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(())
    }

    pub fn delete(&self, path: &Path) -> io::Result<()> {
        self.check_store(path)?;
        if !self.recycle {
            return fs::remove_file(path);
        }
        // Keep the same file-only semantics as remove_file if a directory replaced a file.
        if path.symlink_metadata()?.is_dir() {
            return Err(io::Error::other("目标已变成目录，已取消删除"));
        }
        #[cfg(target_os = "macos")]
        let context = {
            use trash::macos::{DeleteMethod, TrashContextExtMacos};
            let mut context = trash::TrashContext::default();
            context.set_delete_method(DeleteMethod::NsFileManager);
            context
        };
        #[cfg(not(target_os = "macos"))]
        let context = trash::TrashContext::default();
        context
            .delete(path)
            .map_err(|e| io::Error::other(format!("移入回收站失败 · {e}")))
    }

    #[cfg(not(feature = "legacy-egui"))]
    pub fn open(&self, root: &str) -> io::Result<Box<dyn super::Vfs>> {
        if let Some(path) = root.strip_prefix("zip://") {
            let mut archive = super::zip::ZipVfs::open(path)?;
            archive.backup = self.clone().into();
            return Ok(Box::new(archive));
        }
        if let Some(path) = root
            .strip_prefix("tar://")
            .or_else(|| root.strip_prefix("7z://"))
        {
            let mut archive = super::archive::ArchiveVfs::open(path)?;
            archive.backup = self.clone().into();
            return Ok(Box::new(archive));
        }
        if super::is_remote(root) {
            return super::open(root);
        }
        Ok(Box::new(
            super::LocalVfs::new(Path::new(root))?.protected(self),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vfs::{LocalVfs, Vfs};

    #[test]
    fn overwrites_preserve_each_version_and_its_origin() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("versions");
        let vfs = LocalVfs {
            root: tmp.path().to_owned(),
            protection: Protection {
                backup_dir: Some(root.clone()),
                recycle: false,
            },
        };
        vfs.write("sub/文.txt", b"first")?;
        assert!(!root.exists());
        vfs.write("sub/文.txt", b"second")?;
        vfs.write("new", b"last")?;
        vfs.rename("new", "sub/文.txt")?;
        assert_eq!(vfs.read("sub/文.txt")?, b"last");
        let mut saved = vec![];
        for entry in fs::read_dir(&root)? {
            let dir = entry?.path();
            let copy = dir.join("content/文.txt");
            assert_eq!(
                fs::read_to_string(dir.join("original-path.txt"))?,
                tmp.path()
                    .join("sub/文.txt")
                    .canonicalize()?
                    .to_string_lossy()
            );
            assert!(vfs.protection.delete(&copy).is_err());
            saved.push(fs::read_to_string(copy)?);
        }
        saved.sort();
        assert_eq!(saved, ["first", "second"]);
        Ok(())
    }

    #[test]
    fn failed_backup_blocks_write_and_trash_rejects_directories() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let target = tmp.path().join("data");
        fs::write(&target, "original")?;
        let vfs = LocalVfs {
            root: tmp.path().to_owned(),
            protection: Protection {
                backup_dir: Some(target.clone()),
                recycle: true,
            },
        };
        assert!(vfs.write("data", b"changed").is_err());
        assert_eq!(fs::read_to_string(target)?, "original");
        assert!(vfs.delete(".").is_err());
        assert!(tmp.path().is_dir());
        Ok(())
    }
}
