//! Opens a runner's own configuration and credential files.
//!
//! A path is walked from `/` one directory at a time without following a
//! symlink, and every check is made on the opened file, not on its name:
//!
//! - every directory on the way belongs to root or to this process's user, and
//!   nobody else can write to it. A sticky directory such as `/tmp` may be on
//!   the way, but never directly holds the file;
//! - the file is a regular file with one name, belongs to root or to this
//!   user, and nobody else can write to it;
//! - a secret is also closed to readers: only its owner may read it, or, when
//!   root owns it, this process's own group.
//!
//! Publish a new version by writing a second file and renaming it over the
//! first. A reader then sees the old version or the new one, never a mix. A
//! file that changes while it is being read is refused.

use anyhow::{Context, Result, bail, ensure};
use std::ffi::CString;
use std::fs::{File, Metadata};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path};

const MAX_BYTES: u64 = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Others may read it, never write it.
    Config,
    /// Nobody else may read it.
    Secret,
}

fn me() -> (u32, u32) {
    // SAFETY: both calls only read the process's credentials and cannot fail.
    unsafe { (libc::geteuid(), libc::getegid()) }
}

fn open_at(dir: Option<&File>, name: &std::ffi::OsStr, flags: i32) -> Result<File> {
    let name = CString::new(name.as_bytes()).context("path has a NUL byte")?;
    let at = dir.map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd);
    // SAFETY: `name` is a valid C string and `at` an open descriptor for the
    // length of the call. A non-negative result is a new descriptor we own.
    let fd = unsafe {
        libc::openat(
            at,
            name.as_ptr(),
            flags | libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error()).context("open protected path");
    }
    // SAFETY: see above.
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn check_dir(meta: &Metadata, uid: u32, holds_file: bool) -> Result<()> {
    ensure!(
        [0, uid].contains(&meta.uid()),
        "a directory on the path belongs to another user"
    );
    let sticky = meta.mode() & 0o1000 != 0;
    ensure!(
        meta.mode() & 0o022 == 0 || (sticky && !holds_file),
        "a directory on the path can be changed by others"
    );
    Ok(())
}

fn check_file(meta: &Metadata, access: Access, uid: u32, gid: u32) -> Result<()> {
    ensure!(meta.is_file(), "not a regular file");
    ensure!(meta.nlink() == 1, "file has more than one name");
    ensure!(
        [0, uid].contains(&meta.uid()),
        "file belongs to another user"
    );
    ensure!(meta.mode() & 0o022 == 0, "file can be changed by others");
    if access == Access::Secret {
        let group_reads = meta.uid() == 0 && meta.gid() == gid;
        let closed = if group_reads { 0o037 } else { 0o077 };
        ensure!(meta.mode() & closed == 0, "secret file is open to others");
    }
    ensure!(meta.len() <= MAX_BYTES, "file is too large");
    Ok(())
}

/// The directory that holds `path`, checked all the way down from `/`.
fn open_parent(path: &Path, uid: u32) -> Result<File> {
    ensure!(path.is_absolute(), "path must be absolute");
    ensure!(path.file_name().is_some(), "path must name a file");
    let mut names = Vec::new();
    for part in path.parent().into_iter().flat_map(Path::components) {
        match part {
            Component::RootDir => {}
            Component::Normal(name) => names.push(name),
            _ => bail!("path must not contain '..'"),
        }
    }
    let mut dir = open_at(None, "/".as_ref(), libc::O_DIRECTORY)?;
    check_dir(&dir.metadata()?, uid, names.is_empty())?;
    for (index, name) in names.iter().enumerate() {
        dir = open_at(Some(&dir), name, libc::O_DIRECTORY)?;
        check_dir(&dir.metadata()?, uid, index + 1 == names.len())?;
    }
    Ok(dir)
}

pub fn read(path: &Path, access: Access) -> Result<String> {
    let (uid, gid) = me();
    let dir = open_parent(path, uid)?;
    let name = path.file_name().context("path must name a file")?;
    // Non-blocking, so a pipe in the file's place cannot hang the runner.
    let mut file = open_at(Some(&dir), name, libc::O_NONBLOCK)?;
    let before = file.metadata()?;
    check_file(&before, access, uid, gid)?;
    let mut text = String::new();
    (&mut file)
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        // No detail: it could describe the content.
        .map_err(|_| anyhow::anyhow!("file could not be read as text"))?;
    let after = file.metadata()?;
    let stamp = |m: &Metadata| {
        (
            m.len(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
        )
    };
    ensure!(
        stamp(&before) == stamp(&after) && text.len() as u64 == before.len(),
        "file changed while it was being read"
    );
    Ok(text)
}

/// Replace a file this process keeps for itself, in one step. The file must
/// already exist and pass the same checks as a secret.
pub fn replace(path: &Path, text: &str) -> Result<()> {
    read(path, Access::Secret)?;
    let mut next = path.as_os_str().to_owned();
    next.push(format!(".{}.next", std::process::id()));
    let next = Path::new(&next);
    let written = (|| {
        let _ = std::fs::remove_file(next);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(next)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(next, path)?;
        // So the new name survives a power cut as well.
        File::open(path.parent().unwrap_or(Path::new("/")))?.sync_all()
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(next);
    }
    written.context("replace protected file")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::PathBuf;

    struct Dir {
        _tmp: tempfile::TempDir,
        path: PathBuf,
    }

    fn dir() -> Dir {
        let tmp = tempfile::tempdir().unwrap();
        // The system's temporary directory can itself be behind a symlink.
        let path = tmp.path().canonicalize().unwrap();
        Dir { _tmp: tmp, path }
    }

    fn chmod(path: &Path, mode: u32) {
        fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
    }

    fn file(dir: &Dir, name: &str, mode: u32) -> PathBuf {
        let path = dir.path.join(name);
        fs::write(&path, "text").unwrap();
        chmod(&path, mode);
        path
    }

    #[test]
    fn modes_decide_what_is_accepted() {
        let d = dir();
        let path = file(&d, "f", 0o600);
        for (mode, config, secret) in [
            (0o600, true, true),
            (0o400, true, true),
            (0o644, true, false),
            (0o660, false, false),
            (0o602, false, false),
            (0o604, true, false),
        ] {
            chmod(&path, mode);
            assert_eq!(read(&path, Access::Config).is_ok(), config, "{mode:o}");
            assert_eq!(read(&path, Access::Secret).is_ok(), secret, "{mode:o}");
        }
    }

    #[test]
    fn a_root_owned_secret_may_be_open_to_our_group_only() {
        // Needs root to set up, so the rule itself is checked on real metadata.
        let d = dir();
        let meta = fs::metadata(file(&d, "f", 0o640)).unwrap();
        let (uid, gid) = (meta.uid(), meta.gid());
        let ok = check_file(&meta, Access::Secret, uid, gid).is_ok();
        assert_eq!(ok, uid == 0);
        assert!(check_file(&meta, Access::Secret, uid, gid.wrapping_add(1)).is_err());
        if uid != 0 {
            assert!(check_file(&meta, Access::Config, uid.wrapping_add(1), gid).is_err());
        }
    }

    #[test]
    fn links_pipes_and_directories_are_refused() {
        let d = dir();
        let real = file(&d, "real", 0o600);
        let link = d.path.join("link");
        symlink(&real, &link).unwrap();
        assert!(read(&link, Access::Config).is_err());

        let sub = d.path.join("sub");
        fs::create_dir(&sub).unwrap();
        chmod(&sub, 0o700);
        assert!(read(&sub, Access::Config).is_err());
        fs::write(sub.join("f"), "text").unwrap();
        chmod(&sub.join("f"), 0o600);
        let by_link = d.path.join("sublink");
        symlink(&sub, &by_link).unwrap();
        assert!(read(&sub.join("f"), Access::Secret).is_ok());
        assert!(read(&by_link.join("f"), Access::Secret).is_err());

        let pipe = d.path.join("pipe");
        let name = CString::new(pipe.as_os_str().as_bytes()).unwrap();
        // SAFETY: `name` is a valid C string.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert!(read(&pipe, Access::Config).is_err());

        fs::hard_link(&real, d.path.join("second")).unwrap();
        assert!(read(&real, Access::Config).is_err());
    }

    #[test]
    fn the_directory_must_be_closed_to_others() {
        let d = dir();
        let path = file(&d, "f", 0o600);
        for (mode, ok) in [
            (0o700, true),
            (0o755, true),
            (0o770, false),
            (0o1777, false),
        ] {
            chmod(&d.path, mode);
            assert_eq!(read(&path, Access::Secret).is_ok(), ok, "{mode:o}");
        }
        chmod(&d.path, 0o700);
        assert!(read(Path::new("relative"), Access::Config).is_err());
        assert!(read(&d.path.join("../x"), Access::Config).is_err());
        assert!(read(Path::new("/"), Access::Config).is_err());
        assert!(read(&d.path.join("absent"), Access::Config).is_err());
    }

    #[test]
    fn replace_needs_an_existing_private_file() {
        let d = dir();
        assert!(replace(&d.path.join("absent"), "new").is_err());
        let path = file(&d, "f", 0o644);
        assert!(replace(&path, "new").is_err());
        chmod(&path, 0o600);
        replace(&path, "new").unwrap();
        assert_eq!(read(&path, Access::Secret).unwrap(), "new");
        assert_eq!(fs::read_dir(&d.path).unwrap().count(), 1);
    }
}
