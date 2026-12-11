//! File safety: atomic writes (temp file, fsync, rename), optionally private (0600 on Unix).

use craft_anything_evidence::ToolError;
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `bytes` to `path` atomically, keeping the existing file's permissions when it exists.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), ToolError> {
    write_impl(path, bytes, false)
}

/// Write `bytes` to `path` atomically with owner-only permissions (0600 on Unix). Used for
/// configuration files that may hold paths or tokens, and for the key fallback file.
pub fn write_atomic_private(path: &Path, bytes: &[u8]) -> Result<(), ToolError> {
    write_impl(path, bytes, true)
}

/// A stable lock entry and its containing directory. Windows keeps that directory from
/// being renamed while the lock is in use; Unix opens the entry relative to its directory handle.
pub struct LockFile {
    file: std::fs::File,
    _directory: std::fs::File,
}

impl LockFile {
    pub fn try_lock(&self) -> Result<(), std::fs::TryLockError> {
        self.file.try_lock()
    }
}

/// Open the final directory itself, refusing a link rather than traversing it.
fn lock_directory(path: &Path) -> Result<std::fs::File, ToolError> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(nix::libc::O_DIRECTORY | nix::libc::O_NOFOLLOW | nix::libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        // BACKUP_SEMANTICS | OPEN_REPARSE_POINT; omit FILE_SHARE_DELETE to hold its identity.
        options.custom_flags(0x0200_0000 | 0x0020_0000).share_mode(0x1 | 0x2);
    }
    let directory = options.open(path).map_err(|error| ToolError::io(path.display(), error))?;
    let metadata = directory.metadata().map_err(|error| ToolError::io(path.display(), error))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(ToolError::invalid("The record directory isn't a regular directory."));
    }
    Ok(directory)
}

fn lock_entry(directory: &std::fs::File, path: &Path, create: bool) -> Result<std::fs::File, ToolError> {
    #[cfg(unix)]
    let file = {
        use nix::fcntl::{OFlag, openat};
        use nix::sys::stat::Mode;
        let name = path.file_name().ok_or_else(|| ToolError::invalid("The record lock has no file name."))?;
        let mut flags = OFlag::O_RDWR | OFlag::O_CLOEXEC | OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK;
        if create {
            flags |= OFlag::O_CREAT;
        }
        let owned = openat(directory, name, flags, Mode::S_IRUSR | Mode::S_IWUSR)
            .map_err(|error| ToolError::io(path.display(), std::io::Error::from_raw_os_error(error as i32)))?;
        std::fs::File::from(owned)
    };
    #[cfg(not(unix))]
    let file = {
        let _ = directory;
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create(create);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;
            options.custom_flags(0x0020_0000);
        }
        options.open(path).map_err(|error| ToolError::io(path.display(), error))?
    };
    let metadata = file.metadata().map_err(|error| ToolError::io(path.display(), error))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(ToolError::invalid("The record lock isn't a regular file."));
    }
    Ok(file)
}

/// Open an owner-only regular lock file without following a raced-in leaf or final-directory
/// link. Never creates parents, truncates existing data or changes existing file permissions.
pub fn open_lock_file(path: &Path, create: bool) -> Result<LockFile, ToolError> {
    let parent = path.parent().ok_or_else(|| ToolError::invalid("The record lock has no directory."))?;
    let directory = lock_directory(parent)?;
    let file = lock_entry(&directory, path, create)?;
    Ok(LockFile { file, _directory: directory })
}

fn write_impl(path: &Path, bytes: &[u8], private: bool) -> Result<(), ToolError> {
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        Some(_) => std::path::PathBuf::from("."),
        None => return Err(ToolError::invalid(format!("{} has no parent folder", path.display()))),
    };
    std::fs::create_dir_all(&dir).map_err(|e| ToolError::io(dir.display(), e))?;
    let existing_perms = std::fs::metadata(path).ok().map(|m| m.permissions());
    let (tmp, mut f) = create_temp(&dir, path, private, &COUNTER)?;
    let result = (|| {
        if private {
            set_private(&tmp)?;
        } else if let Some(p) = existing_perms {
            std::fs::set_permissions(&tmp, p).map_err(|e| ToolError::io(tmp.display(), e))?;
        }
        f.write_all(bytes).map_err(|e| ToolError::io(tmp.display(), e))?;
        f.sync_all().map_err(|e| ToolError::io(tmp.display(), e))?;
        drop(f);
        rename_retrying(&tmp, path).map_err(|e| ToolError::io(path.display(), e))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Reserve a short, new temporary file before entering the cleanup scope. A collision belongs to
/// another write, so it must never be truncated or removed by this call.
fn create_temp(dir: &Path, destination: &Path, private: bool, counter: &AtomicU64) -> Result<(std::path::PathBuf, std::fs::File), ToolError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        if private {
            options.mode(0o600);
        }
    }
    #[cfg(not(unix))]
    let _ = private;
    let destination_name = destination.file_name().and_then(|name| name.to_str());
    for _ in 0..64 {
        let n = counter.fetch_add(1, Ordering::Relaxed);
        let name = format!(".craft-anything.tmp-{}-{n}", std::process::id());
        // Conservatively exclude case-insensitive and Windows trailing-dot/space aliases.
        if destination_name.is_some_and(|destination| destination.trim_end_matches(['.', ' ']).eq_ignore_ascii_case(&name)) {
            continue;
        }
        let tmp = dir.join(name);
        match options.open(&tmp) {
            Ok(file) => return Ok((tmp, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(ToolError::io(tmp.display(), error)),
        }
    }
    let error = std::io::Error::new(std::io::ErrorKind::AlreadyExists, "could not reserve an unused temporary file");
    Err(ToolError::io(dir.display(), error))
}

/// On Windows a file another program has open for a moment (an antivirus scan, the search
/// indexer) can't be replaced: try again briefly before giving up.
fn rename_retrying(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && tries < 20 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            r => return r,
        }
    }
}

#[cfg(unix)]
fn set_private(path: &Path) -> Result<(), ToolError> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(|e| ToolError::io(path.display(), e))
}

#[cfg(not(unix))]
fn set_private(_path: &Path) -> Result<(), ToolError> {
    // Windows: files under the user's profile are already private to the user by default ACLs.
    Ok(())
}

/// Copy `from` to `to` only if `to` does not exist yet (the first backup is never overwritten).
/// Returns true when a copy was made, false when a backup already existed.
pub fn backup_once(from: &Path, to: &Path) -> Result<bool, ToolError> {
    if to.exists() {
        return Ok(false);
    }
    let bytes = std::fs::read(from).map_err(|e| ToolError::io(from.display(), e))?;
    let mut f = match std::fs::OpenOptions::new().write(true).create_new(true).open(to) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(ToolError::io(to.display(), e)),
    };
    set_private(to)?;
    f.write_all(&bytes).map_err(|e| ToolError::io(to.display(), e))?;
    f.sync_all().map_err(|e| ToolError::io(to.display(), e))?;
    Ok(true)
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_held_record_directory_cannot_be_replaced_on_windows() {
        #[cfg(windows)]
        {
            let dir = tempfile::tempdir().unwrap();
            let parent = dir.path().join("inbox");
            std::fs::create_dir(&parent).unwrap();
            let held = open_lock_file(&parent.join("record.lock"), true).unwrap();
            assert!(std::fs::rename(&parent, dir.path().join("moved")).is_err());
            drop(held);
            std::fs::rename(&parent, dir.path().join("moved")).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_raced_directory_link_cannot_redirect_a_lock_entry() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("inbox");
        let moved = dir.path().join("moved");
        let outside = dir.path().join("outside");
        std::fs::create_dir(&parent).unwrap();
        std::fs::create_dir(&outside).unwrap();
        let directory = lock_directory(&parent).unwrap();
        std::fs::rename(&parent, &moved).unwrap();
        symlink(&outside, &parent).unwrap();
        let file = lock_entry(&directory, &parent.join("record.lock"), true).unwrap();
        file.try_lock().unwrap();
        assert!(moved.join("record.lock").is_file());
        assert!(!outside.join("record.lock").exists());
        assert!(open_lock_file(&parent.join("other.lock"), true).is_err());
        symlink(outside.join("victim"), moved.join("leaf.lock")).unwrap();
        assert!(open_lock_file(&moved.join("leaf.lock"), true).is_err());
        assert!(!outside.join("victim").exists());
    }

    #[test]
    fn lock_files_preserve_contents_and_require_a_regular_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.lock");
        std::fs::write(&path, b"kept").unwrap();
        let file = open_lock_file(&path, true).unwrap();
        file.try_lock().unwrap();
        drop(file); // Windows excludes reads through another handle while exclusively locked.
        assert_eq!(std::fs::read(&path).unwrap(), b"kept");
        assert!(open_lock_file(dir.path(), true).is_err());
        let missing = dir.path().join("missing").join("record.lock");
        assert!(open_lock_file(&missing, true).is_err());
        assert!(!missing.parent().unwrap().exists());
    }
    use super::*;

    #[test]
    fn atomic_write_replaces_and_private_is_0600() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub").join("a.txt");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        let q = dir.path().join("secret");
        write_atomic_private(&q, b"k").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&q).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // no temp files left behind
        assert_eq!(std::fs::read_dir(dir.path().join("sub")).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn temporary_file_creation_permissions_respect_private_flag() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let counter = AtomicU64::new(0);
        let destination = dir.path().join("settings.json");
        let (_, private) = create_temp(dir.path(), &destination, true, &counter).unwrap();
        // Observe the new file directly, before write_impl can call set_private.
        assert_eq!(private.metadata().unwrap().permissions().mode() & 0o077, 0);

        let regular = std::fs::File::create(dir.path().join("regular")).unwrap();
        let (_, non_private) = create_temp(dir.path(), &destination, false, &counter).unwrap();
        assert_eq!(non_private.metadata().unwrap().permissions().mode() & 0o777, regular.metadata().unwrap().permissions().mode() & 0o777);
    }

    #[test]
    fn temporary_candidates_exclude_destination_aliases() {
        let name = format!(".craft-anything.tmp-{}-0", std::process::id());
        for (component, next_counter) in [
            (name.clone(), 2),
            (name.to_ascii_uppercase(), 2),
            (format!("{name}. "), 2),
            (format!("{}. ", name.to_ascii_uppercase()), 2),
            ("settings.json".into(), 1),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let counter = AtomicU64::new(0);
            let destination = dir.path().join(".").join(component);
            let (temporary, file) = create_temp(dir.path(), &destination, false, &counter).unwrap();
            assert!(!destination.exists());
            assert_eq!(counter.load(Ordering::Relaxed), next_counter);
            assert_eq!(temporary, dir.path().join(format!(".craft-anything.tmp-{}-{}", std::process::id(), next_counter - 1)));
            assert_eq!(file.metadata().unwrap().len(), 0);
        }
    }

    #[test]
    fn backup_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("a.bak");
        std::fs::write(&a, "first").unwrap();
        assert!(backup_once(&a, &b).unwrap());
        std::fs::write(&a, "second").unwrap();
        assert!(!backup_once(&a, &b).unwrap());
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "first");
    }
}
