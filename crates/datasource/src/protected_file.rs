//! Opens a runner's own configuration, credential and state files.
//!
//! A path is walked from `/` one directory at a time without following a
//! symlink, and every check is made on the opened file, not on its name.
//!
//! - [`Access::Published`] is what somebody else decides for this runner: its
//!   configuration and its grants. The file and every directory on the way
//!   belong to the publisher or to root, so the runner cannot change what it
//!   is told, not even by renaming a directory.
//! - [`Access::Secret`] is the runner's own: its signing key, its password and
//!   its state. The file belongs to this process's user and is closed to
//!   everybody else, its group included. The directories on the way belong to
//!   this user or to root.
//!
//! In both cases nobody else can write on the way, the file is a regular file
//! with one name, and a file that changes while it is being read is refused. A
//! sticky directory such as `/tmp` may be on the way, but never directly holds
//! the file.
//!
//! [`OwnDir`] is the writing side. It holds a lock on the directory, so there
//! is one writer, and it replaces a file in one step: a reader sees the old
//! version or the new one, never a mix.

use anyhow::{Context, Result, bail, ensure};
use std::ffi::{CString, OsStr};
use std::fs::{File, Metadata};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path};

const MAX_BYTES: u64 = 1 << 20;

/// The publisher a runner trusts in production.
pub const ROOT: u32 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Written by this user. Others may read it, never write it.
    Published { by: u32 },
    /// Written by this process's own user. Nobody else may read it.
    Secret,
}

impl Access {
    fn owner(self) -> u32 {
        match self {
            Self::Published { by } => by,
            Self::Secret => my_uid(),
        }
    }

    fn mode(self) -> libc::mode_t {
        match self {
            Self::Published { .. } => 0o644,
            Self::Secret => 0o600,
        }
    }
}

/// The user this process acts as.
pub fn my_uid() -> u32 {
    // SAFETY: only reads the process's credentials and cannot fail.
    unsafe { libc::geteuid() }
}

fn c_name(name: &OsStr) -> Result<CString> {
    CString::new(name.as_bytes()).context("path has a NUL byte")
}

fn done(result: libc::c_int) -> std::io::Result<()> {
    if result < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn open_at(dir: Option<&File>, name: &OsStr, flags: i32) -> Result<File> {
    let name = c_name(name)?;
    let at = dir.map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd);
    // SAFETY: `name` is a valid C string and `at` an open descriptor for the
    // length of the call. A non-negative result is a new descriptor we own.
    // The mode is read only when the call creates a file.
    let fd = unsafe {
        libc::openat(
            at,
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error()).context("open protected path");
    }
    // SAFETY: see above.
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn check_dir(meta: &Metadata, owner: u32, holds_file: bool) -> Result<()> {
    ensure!(
        [ROOT, owner].contains(&meta.uid()),
        "a directory on the path belongs to another user"
    );
    let sticky = meta.mode() & 0o1000 != 0;
    ensure!(
        meta.mode() & 0o022 == 0 || (sticky && !holds_file),
        "a directory on the path can be changed by others"
    );
    Ok(())
}

fn check_file(meta: &Metadata, access: Access, owner: u32) -> Result<()> {
    ensure!(meta.is_file(), "not a regular file");
    ensure!(meta.nlink() == 1, "file has more than one name");
    ensure!(meta.uid() == owner, "file belongs to another user");
    ensure!(meta.mode() & 0o022 == 0, "file can be changed by others");
    ensure!(
        access != Access::Secret || meta.mode() & 0o077 == 0,
        "secret file is open to others"
    );
    ensure!(meta.len() <= MAX_BYTES, "file is too large");
    Ok(())
}

/// The directory that holds `path`, checked all the way down from `/`, and the
/// file's name in it.
fn open_parent(path: &Path, owner: u32) -> Result<(File, &OsStr)> {
    ensure!(path.is_absolute(), "path must be absolute");
    let file_name = path.file_name().context("path must name a file")?;
    let mut names = Vec::new();
    for part in path.parent().into_iter().flat_map(Path::components) {
        match part {
            Component::RootDir => {}
            Component::Normal(name) => names.push(name),
            _ => bail!("path must not contain '..'"),
        }
    }
    let mut dir = open_at(None, "/".as_ref(), libc::O_RDONLY | libc::O_DIRECTORY)?;
    check_dir(&dir.metadata()?, owner, names.is_empty())?;
    for (index, name) in names.iter().enumerate() {
        dir = open_at(Some(&dir), name, libc::O_RDONLY | libc::O_DIRECTORY)?;
        check_dir(&dir.metadata()?, owner, index + 1 == names.len())?;
    }
    Ok((dir, file_name))
}

fn read_in(dir: &File, name: &OsStr, access: Access) -> Result<String> {
    // Non-blocking, so a pipe in the file's place cannot hang the runner.
    let mut file = open_at(Some(dir), name, libc::O_RDONLY | libc::O_NONBLOCK)?;
    let before = file.metadata()?;
    check_file(&before, access, access.owner())?;
    let mut text = String::new();
    (&mut file)
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        // No detail: it could describe the content.
        .map_err(|_| anyhow::anyhow!("file could not be read as text"))?;
    let after = file.metadata()?;
    // No change time: a rename over this name also counts as a change there,
    // and the opened version is still whole.
    let stamp = |m: &Metadata| (m.len(), m.mtime(), m.mtime_nsec());
    ensure!(
        stamp(&before) == stamp(&after) && text.len() as u64 == before.len(),
        "file changed while it was being read"
    );
    Ok(text)
}

pub fn read(path: &Path, access: Access) -> Result<String> {
    let (dir, name) = open_parent(path, access.owner())?;
    read_in(&dir, name, access)
}

/// A directory this process alone writes to for as long as it holds this.
/// The lock ends with the process, however it ends.
#[derive(Debug)]
pub struct OwnDir {
    dir: File,
}

impl Drop for OwnDir {
    /// Closing alone is not enough: a program this process is just starting can
    /// still hold a copy of the descriptor, and the lock with it.
    fn drop(&mut self) {
        // SAFETY: `dir` is an open descriptor for the length of the call.
        let _ = done(unsafe { libc::flock(self.dir.as_raw_fd(), libc::LOCK_UN) });
    }
}

impl OwnDir {
    /// The directory that holds `path`. Fails if another process has it.
    pub fn lock(path: &Path) -> Result<Self> {
        let (dir, _) = open_parent(path, my_uid())?;
        ensure!(
            dir.metadata()?.uid() == my_uid(),
            "the directory belongs to another user"
        );
        // SAFETY: `dir` is an open descriptor for the length of the call.
        done(unsafe { libc::flock(dir.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) })
            .context("another process already writes here")?;
        Ok(Self { dir })
    }

    pub fn read(&self, name: &OsStr, access: Access) -> Result<String> {
        read_in(&self.dir, name, access)
    }

    /// Write a file, in place of the one that has this name.
    pub fn put(&self, name: &OsStr, access: Access, text: &str) -> Result<()> {
        self.write(name, access, text, true)
    }

    /// Write a file that must not exist yet.
    pub fn create(&self, name: &OsStr, access: Access, text: &str) -> Result<()> {
        self.write(name, access, text, false)
    }

    fn write(&self, name: &OsStr, access: Access, text: &str, over: bool) -> Result<()> {
        ensure!(access.owner() == my_uid(), "only its owner writes this");
        ensure!(text.len() as u64 <= MAX_BYTES, "file is too large");
        let mut next = name.to_owned();
        next.push(".next");
        let (from, to) = (c_name(&next)?, c_name(name)?);
        let at = self.dir.as_raw_fd();
        // SAFETY: in each call below both names are valid C strings and `at`
        // is an open descriptor for the length of the call.
        let remove = || done(unsafe { libc::unlinkat(at, from.as_ptr(), 0) });
        // Left by a process that was stopped here. The lock says it is gone.
        let _ = remove();
        let written = (|| -> Result<()> {
            let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL;
            let mut file = open_at(Some(&self.dir), &next, flags)?;
            file.write_all(text.as_bytes())?;
            // SAFETY: `file` is an open descriptor for the length of the call.
            done(unsafe { libc::fchmod(file.as_raw_fd(), access.mode()) })?;
            file.sync_all()?;
            if over {
                done(unsafe { libc::renameat(at, from.as_ptr(), at, to.as_ptr()) })?;
            } else {
                // Unlike a rename, a link never takes the place of a file.
                done(unsafe { libc::linkat(at, from.as_ptr(), at, to.as_ptr(), 0) })?;
                remove()?;
            }
            // So the new name survives a power cut as well.
            Ok(self.dir.sync_all()?)
        })();
        if written.is_err() {
            let _ = remove();
        }
        written.context("write protected file")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::PathBuf;

    fn mine() -> Access {
        Access::Published { by: my_uid() }
    }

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
        for (mode, published, secret) in [
            (0o600, true, true),
            (0o400, true, true),
            (0o644, true, false),
            (0o660, false, false),
            (0o602, false, false),
            (0o604, true, false),
        ] {
            chmod(&path, mode);
            assert_eq!(read(&path, mine()).is_ok(), published, "{mode:o}");
            assert_eq!(read(&path, Access::Secret).is_ok(), secret, "{mode:o}");
        }
    }

    #[test]
    fn only_the_right_owner_is_accepted() {
        let d = dir();
        let path = file(&d, "f", 0o600);
        // Somebody else would have to have written this, and did not.
        let other = Access::Published { by: my_uid() + 1 };
        assert!(read(&path, other).is_err());
        let meta = fs::metadata(&path).unwrap();
        for access in [mine(), Access::Secret] {
            assert!(check_file(&meta, access, meta.uid()).is_ok());
            assert!(check_file(&meta, access, meta.uid() + 1).is_err());
        }
        // Nor may this user own a directory on the way to a published file.
        let meta = fs::metadata(&d.path).unwrap();
        assert!(check_dir(&meta, meta.uid(), true).is_ok());
        assert_eq!(
            check_dir(&meta, meta.uid() + 1, true).is_ok(),
            my_uid() == ROOT
        );
    }

    #[test]
    fn links_pipes_and_directories_are_refused() {
        let d = dir();
        let real = file(&d, "real", 0o600);
        let link = d.path.join("link");
        symlink(&real, &link).unwrap();
        assert!(read(&link, mine()).is_err());

        let sub = d.path.join("sub");
        fs::create_dir(&sub).unwrap();
        chmod(&sub, 0o700);
        assert!(read(&sub, mine()).is_err());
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
        assert!(read(&pipe, mine()).is_err());

        fs::hard_link(&real, d.path.join("second")).unwrap();
        assert!(read(&real, mine()).is_err());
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
        assert!(read(Path::new("relative"), mine()).is_err());
        assert!(read(&d.path.join("../x"), mine()).is_err());
        assert!(read(Path::new("/"), mine()).is_err());
        assert!(read(&d.path.join("absent"), mine()).is_err());
    }

    #[test]
    fn a_directory_has_one_writer() {
        let d = dir();
        let (state, name) = (d.path.join("state"), OsStr::new("state"));
        let own = OwnDir::lock(&state).unwrap();
        assert!(OwnDir::lock(&state).is_err());
        assert!(OwnDir::lock(&d.path.join("another")).is_err());

        own.create(name, Access::Secret, "first").unwrap();
        assert!(own.create(name, Access::Secret, "again").is_err());
        own.put(name, Access::Secret, "second").unwrap();
        assert_eq!(read(&state, Access::Secret).unwrap(), "second");
        // What an interrupted write left behind is no obstacle.
        fs::write(d.path.join("state.next"), "half").unwrap();
        own.put(name, Access::Secret, "third").unwrap();
        assert_eq!(own.read(name, Access::Secret).unwrap(), "third");
        assert_eq!(fs::read_dir(&d.path).unwrap().count(), 1);

        own.put(name, mine(), "public").unwrap();
        assert_eq!(fs::metadata(&state).unwrap().mode() & 0o777, 0o644);
        let other = Access::Published { by: my_uid() + 1 };
        assert!(own.create(OsStr::new("x"), other, "x").is_err());

        // As a program that was being started at that moment would hold it.
        let copy = own.dir.try_clone().unwrap();
        drop(own);
        OwnDir::lock(&state).unwrap();
        drop(copy);
    }
}
