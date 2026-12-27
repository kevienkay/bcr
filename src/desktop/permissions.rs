use anyhow::{ensure, Context, Result};
use std::{
    io,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{LocalFree, INVALID_HANDLE_VALUE},
    Security::{
        Authorization::{GetNamedSecurityInfoW, SetNamedSecurityInfoW, SE_FILE_OBJECT},
        DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
    },
    Storage::FileSystem::{
        FindClose, FindFirstFileW, SetFileShortNameW, DELETE, FILE_FLAG_BACKUP_SEMANTICS,
        WIN32_FIND_DATAW,
    },
};

// Apply the effective source DACL, protecting it against additional inherited
// permissions from the destination folder. Ownership and audit policy stay local.
fn copy_dacl(source: &Path, target: &Path) -> Result<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let from = wide(source);
    let to = wide(target);
    let mut descriptor = null_mut();
    let mut acl = null_mut();
    // SAFETY: input paths are nul-terminated and the ACL is owned by the
    // descriptor returned by GetNamedSecurityInfoW until LocalFree below.
    unsafe {
        let code = GetNamedSecurityInfoW(
            from.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut acl,
            null_mut(),
            &mut descriptor,
        );
        if code != 0 {
            return Err(io::Error::from_raw_os_error(code as i32).into());
        }
        let result = if acl.is_null() {
            Err(io::Error::other("源文件没有可复制的访问控制列表"))
        } else {
            let code = SetNamedSecurityInfoW(
                to.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                acl,
                null(),
            );
            if code == 0 {
                Ok(())
            } else {
                Err(io::Error::from_raw_os_error(code as i32))
            }
        };
        LocalFree(descriptor);
        result?;
    }
    Ok(())
}

fn short_name(source: &Path) -> io::Result<Option<[u16; 14]>> {
    let path = source
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: path is nul terminated and data remains valid for the duration of the call.
    unsafe {
        let find = FindFirstFileW(path.as_ptr(), &mut data);
        if find == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        FindClose(find);
    }
    let name = data.cAlternateFileName;
    Ok((name[0] != 0 && name.contains(&0)).then_some(name))
}

pub(super) fn copy(source: &Path, target: &Path, permissions: bool, short: bool) -> Result<()> {
    use std::io::Write;
    let parent = target
        .parent()
        .ok_or_else(|| anyhow::anyhow!("无效目标路径"))?;
    ensure!(
        !source.is_symlink() && !target.is_symlink(),
        "不能复制链接权限"
    );
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    let mut input = std::fs::File::open(source)?;
    std::io::copy(&mut input, &mut file)?;
    file.flush()?;
    file.as_file()
        .set_times(std::fs::FileTimes::new().set_modified(input.metadata()?.modified()?))?;
    // Keep the same handle across the rename. The destination may still own the
    // requested short name until persist replaces it.
    let alias = if short { short_name(source)? } else { None };
    let handle = alias
        .map(|_| {
            std::fs::OpenOptions::new()
                .access_mode(DELETE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(file.path())
        })
        .transpose()?;
    if permissions {
        copy_dacl(source, file.path())?;
    }
    file.persist(target)?;
    if let (Some(name), Some(handle)) = (alias, handle) {
        // SAFETY: handle stays open and short_name checked for a nul terminator.
        if unsafe { SetFileShortNameW(handle.as_raw_handle(), name.as_ptr()) } == 0 {
            return Err(io::Error::last_os_error()).context("文件已复制，但未能保留 NTFS 短名称");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn copies_file_and_effective_dacl_on_windows() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source.txt");
        let dst = dir.path().join("dest.txt");
        std::fs::write(&src, b"ntfs").unwrap();
        super::copy(&src, &dst, true, true).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"ntfs");
    }
}
