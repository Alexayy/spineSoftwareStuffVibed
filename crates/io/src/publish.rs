use luma_core::{ProjectId, Result};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};

pub fn parent(path: &Path) -> Result<&Path> {
    if path.file_name().is_none() {
        return Err("Missing destination file name".into());
    }
    Ok(path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new(".")))
}

pub fn exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => Ok(true),
        Ok(_) => Err("Destination must not be a directory, special file or symbolic link".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

// A forked encoder can temporarily inherit the same open file description.
// Release the advisory lock at the end of this transaction, even if a child
// still holds a duplicate descriptor until exec. Windows uses delete-on-close.
#[cfg(not(windows))]
pub struct DirectoryLock(File);
#[cfg(not(windows))]
impl std::ops::Deref for DirectoryLock {
    type Target = File;
    fn deref(&self) -> &File {
        &self.0
    }
}
#[cfg(unix)]
impl Drop for DirectoryLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}
#[cfg(not(windows))]
pub fn lock(path: &Path) -> Result<DirectoryLock> {
    let f = File::open(parent(path)?).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    f.try_lock()
        .map_err(|e| format!("Destination directory busy: {e}"))?;
    Ok(DirectoryLock(f))
}

// Create a private directory lock without opening an existing file. Windows
// releases and deletes it when the owner exits, including an abnormal exit.
#[cfg(windows)]
pub fn lock(path: &Path) -> Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(parent(path)?.join(".luma-publish.lock"))
        .map_err(|e| format!("Cannot lock destination directory: {e}"))
}

// FAT and exFAT do not have hard links. No REPLACE_EXISTING flag means a
// concurrent creator wins, even between verification and the final move.
#[cfg(windows)]
fn move_new(temp: &Path, path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    let wide = |s: &Path| s.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    // std canonicalizes the parent to a verbatim path. Both staged files
    // and staged directories live beside their destination on this volume.
    let base = parent(path)?.canonicalize().map_err(|e| e.to_string())?;
    let from = wide(&base.join(temp.file_name().ok_or("Missing staged name")?));
    let to = wide(&base.join(path.file_name().ok_or("Missing final name")?));
    // SAFETY: both paths are NUL terminated and live until the call returns.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 8) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}

pub fn bytes(path: &Path, data: &[u8], replace: bool) -> Result<()> {
    staged_bytes(path, data, replace, || Ok(()))
}

/// Stage and verify new data before rotating any previous recovery copy.
/// An error in either step keeps the current document untouched.
pub fn staged_bytes(
    path: &Path,
    data: &[u8],
    replace: bool,
    before_commit: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if exists(path)? && !replace {
        return Err("OUTPUT_EXISTS".into());
    }
    let temp = parent(path)?.join(format!(".luma-{}.tmp", ProjectId::new()));
    let mut file = File::create_new(&temp).map_err(|e| e.to_string())?;
    let publish = || -> Result<()> {
        file.write_all(data)
            .and_then(|_| file.sync_all())
            .map_err(|e| e.to_string())?;
        drop(file);
        let check = luma_runtime::read_limited(&temp, data.len())?;
        if check != data {
            return Err("Temporary file verification failed".into());
        }
        drop(check);
        before_commit()?;
        if replace {
            fs::rename(&temp, path).map_err(|e| e.to_string())
        } else {
            #[cfg(windows)]
            {
                move_new(&temp, path)
            }
            #[cfg(not(windows))]
            {
                fs::hard_link(&temp, path).map_err(|e| e.to_string())
            }
        }
    };
    let result = publish();
    let _ = fs::remove_file(temp);
    result
}

pub fn directory(path: &Path, build: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let base = parent(path)?;
    if exists(path)? {
        return Err("OUTPUT_EXISTS".into());
    }
    let stage = base.join(format!(".luma-{}.tmp", ProjectId::new()));
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut private = builder;
        private.mode(0o700);
        private
    };
    builder.create(&stage).map_err(|e| e.to_string())?;
    let result = build(&stage).and_then(|()| {
        let dir = lock(path)?;
        if exists(path)? {
            return Err("OUTPUT_EXISTS".into());
        }
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{RenameFlags, renameat_with};
            let name = |p: &Path| {
                p.file_name()
                    .map(|s| s.to_owned())
                    .ok_or("Missing publish name")
            };
            renameat_with(
                &dir.0,
                name(&stage)?,
                &dir.0,
                name(path)?,
                RenameFlags::NOREPLACE,
            )
            .map_err(|e| e.to_string())?;
        }
        #[cfg(windows)]
        move_new(&stage, path)?;
        #[cfg(not(any(target_os = "linux", windows)))]
        fs::rename(&stage, path).map_err(|e| e.to_string())?;
        let _ = dir.sync_all();
        Ok(())
    });
    if result.is_err() {
        let _ = fs::remove_dir_all(stage);
    }
    result
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn copied_file_descriptor_does_not_extend_the_transaction() {
    let base = std::env::temp_dir().join(format!("luma-lock-{}", ProjectId::new()));
    fs::create_dir(&base).unwrap();
    let path = base.join("file");
    let owner = lock(&path).unwrap();
    let duplicate = owner.try_clone().unwrap();
    assert!(lock(&path).is_err());
    drop(owner);
    let next = lock(&path).unwrap();
    drop(duplicate);
    assert!(lock(&path).is_err());
    drop(next);
    fs::remove_dir(base).unwrap();
}
