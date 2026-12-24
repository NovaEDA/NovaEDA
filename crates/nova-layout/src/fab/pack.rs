//! Putting files together into a zip file, and taking them out of one.

use std::io::{Read, Write};

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};
use thiserror::Error;

/// The most that all files in a zip file may have together.
const MOST: u64 = 1 << 30;

/// What begins a file, the entry of one in the list, and the end of that.
const FILE: u32 = 0x0403_4b50;
const ENTRY: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;

/// The first of January 1980, as no file says when it was made: the same
/// files are always packed the same.
const DAY: u16 = 0x0021;

/// Why a zip file cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PackError {
    /// It is no zip file, or a part of it is missing.
    #[error("this is not a complete zip file")]
    Broken,
    /// It uses something that is not known here.
    #[error("the zip file is packed in a way that is not known")]
    Unknown,
    /// What comes out is too large.
    #[error("the files in the zip file are too large")]
    TooLarge,
}

/// Puts files, by their names, into a zip file.
pub fn pack<C: AsRef<[u8]>>(files: &[(String, C)]) -> Vec<u8> {
    let mut packed: Vec<u8> = Vec::new();
    let mut list: Vec<u8> = Vec::new();
    for (name, content) in files {
        let content = content.as_ref();
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
        // Writing into memory does not fail.
        let small = (encoder.write_all(content)).and_then(|()| encoder.finish());
        let small = small.ok().filter(|small| small.len() < content.len());
        let (method, data) = match &small {
            Some(small) => (8_u16, &small[..]),
            None => (0, &content[..]),
        };
        let mut sum = Crc::new();
        sum.update(content);
        // The same for the file and for its entry.
        let mut about: Vec<u8> = Vec::new();
        // Version 2.0, and names in UTF-8.
        for value in [20, 1 << 11, method, 0, DAY] {
            about.extend(u16::to_le_bytes(value));
        }
        for value in [sum.sum(), data.len() as u32, content.len() as u32] {
            about.extend(value.to_le_bytes());
        }
        about.extend((name.len() as u16).to_le_bytes());
        about.extend(0_u16.to_le_bytes());

        let start = packed.len() as u32;
        packed.extend(FILE.to_le_bytes());
        packed.extend(&about);
        packed.extend(name.as_bytes());
        packed.extend(data);
        list.extend(ENTRY.to_le_bytes());
        list.extend(20_u16.to_le_bytes());
        list.extend(&about);
        list.extend([0; 10]);
        list.extend(start.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let start = packed.len() as u32;
    let count = (files.len() as u16).to_le_bytes();
    packed.extend(&list);
    packed.extend(END.to_le_bytes());
    packed.extend([0; 4]);
    packed.extend(count);
    packed.extend(count);
    packed.extend((list.len() as u32).to_le_bytes());
    packed.extend(start.to_le_bytes());
    packed.extend([0; 2]);
    packed
}

/// Takes the files out of a zip file. Folders are left out.
pub fn unpack(packed: &[u8]) -> Result<Vec<(String, Vec<u8>)>, PackError> {
    let short = |at: usize| {
        let bytes = packed.get(at..at + 2)?;
        Some(u16::from_le_bytes(bytes.try_into().ok()?))
    };
    let long = |at: usize| {
        let bytes = packed.get(at..at + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    // Behind the end there can be a comment of any length.
    let last = packed.len().checked_sub(22).ok_or(PackError::Broken)?;
    let ends = (last.saturating_sub(usize::from(u16::MAX))..=last).rev();
    let end = { ends }.find(|at| long(*at) == Some(END));
    let end = end.ok_or(PackError::Broken)?;
    let count = short(end + 10).ok_or(PackError::Broken)?;
    let mut at = long(end + 16).ok_or(PackError::Broken)? as usize;
    let mut left = MOST;
    let mut files = Vec::new();
    for _ in 0..count {
        let entry = || {
            let is_entry = long(at)? == ENTRY;
            let start = long(at + 42)? as usize;
            let lengths = [28, 30, 32].map(|by| short(at + by).map(usize::from));
            let [Some(name), Some(extra), Some(comment)] = lengths else {
                return None;
            };
            let text = packed.get(at + 46..at + 46 + name)?;
            let data = start + 30 + usize::from(short(start + 26)?);
            let data = data + usize::from(short(start + 28)?);
            let small = long(at + 20)? as usize;
            is_entry.then_some(())?;
            Some((
                String::from_utf8_lossy(text).into_owned(),
                packed.get(data..data.checked_add(small)?)?,
                at + 46 + name + extra + comment,
            ))
        };
        let (name, data, next) = entry().ok_or(PackError::Broken)?;
        let about = |by: usize| long(at + by).ok_or(PackError::Broken);
        let (sum, size) = (about(16)?, u64::from(about(24)?));
        let method = short(at + 10).ok_or(PackError::Broken)?;
        // Those with a password have the first bit.
        if short(at + 8).is_none_or(|flags| flags & 1 != 0) {
            return Err(PackError::Unknown);
        }
        at = next;
        if name.ends_with('/') {
            continue;
        }
        left = left.checked_sub(size).ok_or(PackError::TooLarge)?;
        let mut content = Vec::new();
        match method {
            0 => content.extend(data),
            8 => {
                // No more than it says, whatever comes out.
                let mut decoder = DeflateDecoder::new(data).take(size + 1);
                let read = decoder.read_to_end(&mut content);
                read.map_err(|_| PackError::Broken)?;
            }
            _ => return Err(PackError::Unknown),
        }
        let mut own = Crc::new();
        own.update(&content);
        if content.len() as u64 != size || own.sum() != sum {
            return Err(PackError::Broken);
        }
        files.push((name, content));
    }
    Ok(files)
}
