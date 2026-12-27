//! Unpacking a release.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Component, Path, PathBuf};

use nova_core::SOLID_ENDINGS;
use nova_parser::parser::check_parse::FileKind;
use tar::{Archive, Entry, EntryType, PaxExtensions};

use super::fetch::Release;
use super::{Halt, Phase, Progress};

/// How many bytes unpacking may look back, as a power of two.
const WINDOW: u32 = 27;

/// What a tar file says about a file, such as a long name, takes no more bytes
/// than this. That is read into memory, other than the files.
const AROUND: u64 = 4096;

/// The packed bytes, which end with an error once the user stopped the load.
struct Stoppable<'a, R> {
    bytes: R,
    progress: &'a Progress,
}

impl<R: Read> Read for Stoppable<'_, R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        match self.progress.add(0) {
            Ok(()) => self.bytes.read(into),
            Err(_) => Err(io::Error::other("stopped")),
        }
    }
}

/// Unpacks a release into a new folder. Files that are no parts of a library
/// are left out.
pub(super) fn unpack(
    packed: &Path,
    release: &Release,
    folder: &Path,
    progress: &Progress,
) -> Result<(), Halt> {
    progress.begin(Phase::Unpacking, release.unpacked);
    let broken = |error: io::Error| match progress.add(0) {
        Ok(()) => Halt::Failed(format!("cannot unpack the library: {error}")),
        Err(halt) => halt,
    };
    let file = File::open(packed).map_err(broken)?;
    let mut unpacked = zstd::Decoder::new(file).map_err(broken)?;
    unpacked.window_log_max(WINDOW).map_err(broken)?;
    let most = release.unpacked + (release.files + 1) * AROUND;
    let bytes = BufReader::with_capacity(1 << 20, unpacked).take(most);
    let mut archive = Archive::new(Stoppable { bytes, progress });

    fs::create_dir_all(folder).map_err(broken)?;
    let mut made = HashSet::new();
    let (mut files, mut bytes) = (0, 0);
    let mut long_name = None;
    // As they are, since the names would be read whatever their size is.
    for entry in archive.entries().map_err(broken)?.raw(true) {
        let mut entry = entry.map_err(broken)?;
        match entry.header().entry_type() {
            EntryType::Regular => {}
            // What git says about the whole archive.
            EntryType::XGlobalHeader => continue,
            EntryType::Directory => {
                long_name = None;
                continue;
            }
            // What is said about the next file.
            EntryType::XHeader => {
                long_name = read_name(&mut entry).map_err(broken)?;
                continue;
            }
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
        let name = match long_name.take() {
            Some(name) => name,
            None => entry.path().map_err(broken)?.into_owned(),
        };
        let path = place(&name)
            .ok_or_else(|| Halt::Failed(format!("{:?} is no file of a library", name.display())))?;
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

/// The path of the next file, if it is too long for the usual place.
fn read_name(entry: &mut Entry<impl Read>) -> io::Result<Option<PathBuf>> {
    if entry.size() > AROUND {
        return Err(io::Error::other("a name is too long"));
    }
    let mut text = Vec::new();
    entry.read_to_end(&mut text)?;
    for said in PaxExtensions::new(&text) {
        let said = said?;
        if said.key_bytes() == b"path" {
            let name = said.value().map_err(io::Error::other)?;
            return Ok(Some(name.into()));
        }
    }
    Ok(None)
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
