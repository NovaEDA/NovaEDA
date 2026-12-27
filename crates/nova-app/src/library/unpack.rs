//! Unpacking a release.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Component, Path, PathBuf};

use nova_core::SOLID_ENDINGS;
use nova_parser::parser::check_parse::FileKind;
use tar::{Archive, EntryType};

use super::fetch::Release;
use super::{Halt, Phase, Progress};

/// How many bytes unpacking may look back, as a power of two.
const WINDOW: u32 = 27;

/// The name a tar file gives a file, with what stands around it, is no longer
/// than this for each file.
const AROUND: u64 = 4096;

/// Unpacks a release into a new folder. Files that are no parts of a library
/// are left out.
pub(super) fn unpack(
    packed: &Path,
    release: &Release,
    folder: &Path,
    progress: &Progress,
) -> Result<(), Halt> {
    progress.begin(Phase::Unpacking, release.unpacked);
    let broken = |error: io::Error| Halt::Failed(format!("cannot unpack the library: {error}"));
    let file = File::open(packed).map_err(broken)?;
    let mut unpacked = zstd::Decoder::new(file).map_err(broken)?;
    unpacked.window_log_max(WINDOW).map_err(broken)?;
    let most = release.unpacked + (release.files + 1) * AROUND;
    let mut archive = Archive::new(BufReader::with_capacity(1 << 20, unpacked).take(most));

    fs::create_dir_all(folder).map_err(broken)?;
    let mut made = HashSet::new();
    let (mut files, mut bytes) = (0, 0);
    for entry in archive.entries().map_err(broken)? {
        let mut entry = entry.map_err(broken)?;
        match entry.header().entry_type() {
            EntryType::Regular => {}
            // A note of git about the archive.
            EntryType::Directory | EntryType::XGlobalHeader => continue,
            // Such as a link, which could lead anywhere.
            _ => return Err(Halt::Failed("the library has more than files in it".into())),
        }
        let size = entry.size();
        files += 1;
        bytes += size;
        if files > release.files || bytes > release.unpacked {
            return Err(Halt::Failed(
                "the library is larger than it should be".into(),
            ));
        }
        let named = entry.path().map_err(broken)?;
        let path = place(&named).ok_or_else(|| {
            Halt::Failed(format!("{:?} is no file of a library", named.display()))
        })?;
        drop(named);
        if is_wanted(&path) {
            let path = folder.join(path);
            let parent = path.parent().unwrap_or(folder).to_path_buf();
            if !made.contains(&parent) {
                fs::create_dir_all(&parent).map_err(broken)?;
                made.insert(parent);
            }
            let mut file = File::create_new(&path).map_err(broken)?;
            io::copy(&mut entry, &mut file).map_err(broken)?;
        }
        progress.add(size)?;
    }
    match files == release.files {
        true => Ok(()),
        false => Err(Halt::Failed("a part of the library is missing".into())),
    }
}

/// A path of the archive, if it is one inside of a folder on every system.
fn place(path: &Path) -> Option<PathBuf> {
    let is_plain = |name: &str| {
        !name.ends_with(['.', ' '])
            && !name.contains(|sign: char| sign.is_control() || r#"<>:"|?*\/"#.contains(sign))
    };
    let mut place = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(name) if name.to_str().is_some_and(is_plain) => place.push(name),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(place).filter(|place| !place.as_os_str().is_empty())
}

/// Whether a file is a part of a library: symbols, footprints, 3D models, and
/// what is said about them.
fn is_wanted(path: &Path) -> bool {
    let ending = path.extension().and_then(|ending| ending.to_str());
    let is_solid =
        |ending: &str| (SOLID_ENDINGS.iter()).any(|solid| solid.eq_ignore_ascii_case(ending));
    matches!(
        FileKind::from_path(path),
        Some(FileKind::SymbolLibrary | FileKind::Footprint | FileKind::Module)
    ) || ending.is_some_and(|ending| ending == "txt" || is_solid(ending))
}
