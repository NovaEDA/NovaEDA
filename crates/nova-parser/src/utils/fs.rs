//! Writing files without damaging what is already there.
//!
//! Design files are valuable, so Nova never writes over one in place. Use
//! [`write_new`] to create a file, and [`write_replacing`] to save over one.

use std::io::{self, Write};
use std::path::Path;

use uuid::Uuid;

/// Creates the file at `path` and writes `text` into it.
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
pub fn write_new(path: &Path, text: &str) -> io::Result<()> {
    std::fs::File::create_new(path)?.write_all(text.as_bytes())
}

/// Saves `text` to `path`, replacing the file in one step.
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
pub fn write_replacing(path: &Path, text: &str) -> io::Result<()> {
    // A random name, so that two saves cannot use the same temporary file.
    let temporary = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let result = write_new(&temporary, text).and_then(|()| std::fs::rename(&temporary, path));
    if result.is_err() {
        // The first error is the useful one; a failed cleanup is ignored.
        let _ = std::fs::remove_file(&temporary);
    }
    result
}
