//! Writing files without damaging what is already there.
//!
//! Design files are valuable, so Nova never writes over one in place. Use
//! [`write_new`] to create a file, and [`write_replacing`] to save over one.
//! [`try_lock`] keeps two programs from saving over each other, and
//! [`check_inside`] keeps a project from reaching out of its folder.

use std::fs::{File, TryLockError};
use std::io::{self, Write};
use std::path::{Component, Path};

use uuid::Uuid;

/// Creates the file at `path` and writes `text`, or any bytes, into it.
///
/// Unlike [`std::fs::write`], it never changes an existing file.
///
/// # Errors
///
/// Returns an error of kind [`io::ErrorKind::AlreadyExists`] if something is
/// already at `path`. Other errors, such as a missing parent folder or a full
/// disk, are passed on. After a failed write a partial file may remain.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use nova_parser::utils::fs::write_new;
///
/// write_new(Path::new("demo.nva_sch"), "(schematic\n  (format 1))\n")?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn write_new(path: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    std::fs::File::create_new(path)?.write_all(text.as_ref())
}

/// Saves `text`, or any bytes, to `path`, replacing the file in one step.
///
/// The text is first written to a temporary file in the same folder, which is
/// then renamed to `path`. A reader sees either the old content or the new,
/// and a failed save leaves the old file. The file is created if it does not
/// exist.
///
/// The new file gets default permissions, and a symbolic link at `path` is
/// replaced by a regular file. The data is not forced to disk, so a power
/// failure right after saving is not covered.
///
/// # Errors
///
/// Returns the error of writing or renaming. The temporary file is removed.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use nova_parser::utils::fs::write_replacing;
///
/// write_replacing(Path::new("demo.nva_prj"), "format_version = \"1.0.0\"\n")?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn write_replacing(path: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    // A random name, so that two saves cannot use the same temporary file.
    let temporary = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let result = write_new(&temporary, text).and_then(|()| std::fs::rename(&temporary, path));
    if result.is_err() {
        // The first error is the useful one; a failed cleanup is ignored.
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

/// A lock held on a file, given up when dropped.
#[derive(Debug)]
pub struct Lock {
    _file: File,
}

/// Locks the file at `path`, such as the `.nva_lck` file of a project, if no
/// one else holds it. The file is created if it is not there, and stays.
///
/// The lock only keeps out those who ask for it. The system gives it up when
/// the program ends, so none is left behind by a crash.
///
/// # Errors
///
/// Returns the error of creating or locking the file.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use nova_parser::utils::fs::try_lock;
///
/// let Some(_open) = try_lock(Path::new("demo.nva_lck"))? else {
///     println!("the project is open in another program");
///     return Ok(());
/// };
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn try_lock(path: &Path) -> io::Result<Option<Lock>> {
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(Lock { _file: file })),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// Checks that a file, which may be yet to be made, is in a folder. The error
/// is what to tell the user.
///
/// A project of someone else may name any folder for its libraries, or have a
/// link to one. Those can be read, but nothing may be written there. Unlike
/// [`is_inside_folder`](crate::utils::path::is_inside_folder), this looks at
/// what is on disk, and follows links.
///
/// # Errors
///
/// Returns an error if the file is somewhere else, or if the folder does not
/// exist.
pub fn check_inside(file: &Path, folder: &Path) -> Result<(), String> {
    let root = std::path::absolute(folder).ok();
    let root = root.and_then(|folder| folder.canonicalize().ok());
    // Links are followed as far as there is something; the rest of the path
    // must not lead back up.
    let path = std::path::absolute(file).unwrap_or_default();
    let known = (path.ancestors()).find(|path| path.symlink_metadata().is_ok());
    let is_plain = known
        .and_then(|known| path.strip_prefix(known).ok())
        .is_some_and(|rest| rest.components().all(|part| part != Component::ParentDir));
    let real = known.and_then(|known| known.canonicalize().ok());
    match (root, real) {
        (Some(root), Some(real)) if is_plain && real.starts_with(&root) => Ok(()),
        _ => Err(format!(
            "{}: outside of the project, where nothing is written",
            file.display()
        )),
    }
}
