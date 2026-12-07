//! Reader for Valve Pak (VPK) v1/v2 directory files (`pak01_dir.vpk`).
//!
//! Layout of the directory tree: for each extension, for each path, for each
//! file name, an 18-byte entry (crc, preload size, archive index, offset,
//! length, terminator) followed by the preload bytes. Strings are
//! NUL-terminated; an empty string ends the current level; `" "` means "no
//! path"/"no extension".

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::AssetError;

const SIGNATURE: u32 = 0x55AA_1234;
const ENTRY_TERMINATOR: u16 = 0xFFFF;
/// Archive index meaning "data follows the tree inside the dir file".
const DIR_ARCHIVE: u16 = 0x7FFF;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VpkEntry {
    /// Full path with forward slashes, e.g. `models/props/crate.vmdl_c`.
    pub path: String,
    pub crc: u32,
    pub preload: Vec<u8>,
    pub archive_index: u16,
    pub offset: u32,
    pub length: u32,
}

#[derive(Debug)]
pub struct Vpk {
    dir_path: PathBuf,
    /// Offset of the embedded data section (end of header + tree).
    data_offset: u64,
    entries: Vec<VpkEntry>,
    by_path: HashMap<String, usize>,
}

impl Vpk {
    pub fn open(dir_path: impl AsRef<Path>) -> Result<Self, AssetError> {
        let dir_path = dir_path.as_ref().to_path_buf();
        let bytes = std::fs::read(&dir_path)?;
        let (data_offset, entries) = parse_directory(&bytes)?;
        let by_path = entries.iter().enumerate().map(|(i, e)| (e.path.clone(), i)).collect();
        Ok(Self { dir_path, data_offset, entries, by_path })
    }

    pub fn entries(&self) -> impl Iterator<Item = &VpkEntry> {
        self.entries.iter()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, path: &str) -> Option<&VpkEntry> {
        self.by_path.get(&normalize(path)).map(|&i| &self.entries[i])
    }

    /// Path of numbered archive `index` (`pak01_dir.vpk` → `pak01_003.vpk`).
    pub fn archive_path(&self, index: u16) -> PathBuf {
        let name = self.dir_path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let stem = name.strip_suffix("_dir.vpk").unwrap_or(name);
        self.dir_path.with_file_name(format!("{stem}_{index:03}.vpk"))
    }

    /// Reads a whole file (preload bytes + archived bytes).
    pub fn read(&self, path: &str) -> Result<Vec<u8>, AssetError> {
        let entry = self.get(path).ok_or_else(|| AssetError::NotFound(path.to_owned()))?;
        let mut data = entry.preload.clone();
        if entry.length > 0 {
            let (file, offset) = if entry.archive_index == DIR_ARCHIVE {
                (self.dir_path.clone(), self.data_offset + entry.offset as u64)
            } else {
                (self.archive_path(entry.archive_index), entry.offset as u64)
            };
            let mut f = File::open(file)?;
            f.seek(SeekFrom::Start(offset))?;
            let start = data.len();
            data.resize(start + entry.length as usize, 0);
            f.read_exact(&mut data[start..])?;
        }
        Ok(data)
    }
}

fn normalize(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], AssetError> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.bytes.len());
        let end = end.ok_or(AssetError::Corrupt("unexpected end of file"))?;
        let s = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u16(&mut self) -> Result<u16, AssetError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, AssetError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn cstr(&mut self) -> Result<&'a str, AssetError> {
        let rest = &self.bytes[self.pos..];
        let len = rest.iter().position(|&b| b == 0).ok_or(AssetError::Corrupt("unterminated string"))?;
        let s = std::str::from_utf8(&rest[..len]).map_err(|_| AssetError::Corrupt("non-UTF-8 name"))?;
        self.pos += len + 1;
        Ok(s)
    }
}

fn parse_directory(bytes: &[u8]) -> Result<(u64, Vec<VpkEntry>), AssetError> {
    let mut c = Cursor { bytes, pos: 0 };
    if c.u32()? != SIGNATURE {
        return Err(AssetError::BadSignature);
    }
    let version = c.u32()?;
    let tree_size = c.u32()? as usize;
    match version {
        1 => {}
        2 => {
            c.take(16)?; // file data, archive md5, other md5, signature section sizes
        }
        v => return Err(AssetError::UnsupportedVersion(v)),
    }
    let tree_start = c.pos;
    let data_offset = (tree_start + tree_size) as u64;

    let mut entries = Vec::new();
    loop {
        let ext = c.cstr()?;
        if ext.is_empty() {
            break;
        }
        loop {
            let dir = c.cstr()?;
            if dir.is_empty() {
                break;
            }
            loop {
                let name = c.cstr()?;
                if name.is_empty() {
                    break;
                }
                let crc = c.u32()?;
                let preload_len = c.u16()? as usize;
                let archive_index = c.u16()?;
                let offset = c.u32()?;
                let length = c.u32()?;
                if c.u16()? != ENTRY_TERMINATOR {
                    return Err(AssetError::Corrupt("bad entry terminator"));
                }
                let preload = c.take(preload_len)?.to_vec();
                let mut path = String::new();
                if dir != " " {
                    path.push_str(dir);
                    path.push('/');
                }
                path.push_str(name);
                if ext != " " {
                    path.push('.');
                    path.push_str(ext);
                }
                entries.push(VpkEntry { path: normalize(&path), crc, preload, archive_index, offset, length });
            }
        }
    }
    if c.pos - tree_start > tree_size {
        return Err(AssetError::Corrupt("tree larger than declared"));
    }
    Ok((data_offset, entries))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub struct TestFile<'a> {
        pub ext: &'a str,
        pub dir: &'a str,
        pub name: &'a str,
        pub preload: &'a [u8],
        pub data: &'a [u8],
    }

    /// Builds a v2 VPK with all data embedded in the dir file.
    pub fn build_vpk(files: &[TestFile]) -> Vec<u8> {
        let mut tree = Vec::new();
        let mut data = Vec::new();
        let cstr = |t: &mut Vec<u8>, s: &str| {
            t.extend_from_slice(s.as_bytes());
            t.push(0);
        };
        let mut exts: Vec<&str> = files.iter().map(|f| f.ext).collect();
        exts.dedup();
        for ext in exts {
            cstr(&mut tree, ext);
            let mut dirs: Vec<&str> = files.iter().filter(|f| f.ext == ext).map(|f| f.dir).collect();
            dirs.dedup();
            for dir in dirs {
                cstr(&mut tree, dir);
                for f in files.iter().filter(|f| f.ext == ext && f.dir == dir) {
                    cstr(&mut tree, f.name);
                    tree.extend_from_slice(&0u32.to_le_bytes());
                    tree.extend_from_slice(&(f.preload.len() as u16).to_le_bytes());
                    tree.extend_from_slice(&DIR_ARCHIVE.to_le_bytes());
                    tree.extend_from_slice(&(data.len() as u32).to_le_bytes());
                    tree.extend_from_slice(&(f.data.len() as u32).to_le_bytes());
                    tree.extend_from_slice(&ENTRY_TERMINATOR.to_le_bytes());
                    tree.extend_from_slice(f.preload);
                    data.extend_from_slice(f.data);
                }
                tree.push(0);
            }
            tree.push(0);
        }
        tree.push(0);

        let mut out = Vec::new();
        out.extend_from_slice(&SIGNATURE.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(tree.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&[0u8; 12]);
        out.extend_from_slice(&tree);
        out.extend_from_slice(&data);
        out
    }

    pub fn temp_vpk(name: &str, files: &[TestFile]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("chokepoint-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pak01_dir.vpk");
        std::fs::write(&path, build_vpk(files)).unwrap();
        path
    }

    #[test]
    fn reads_embedded_files() {
        let path = temp_vpk(
            "read",
            &[
                TestFile { ext: "vmdl_c", dir: "models/props/crates", name: "crate_a", preload: b"", data: b"hello" },
                TestFile { ext: "vmdl_c", dir: "models/props/crates", name: "crate_b", preload: b"pre", data: b"load" },
                TestFile { ext: "txt", dir: " ", name: "readme", preload: b"root file", data: b"" },
            ],
        );
        let vpk = Vpk::open(&path).unwrap();
        assert_eq!(vpk.len(), 3);
        assert_eq!(vpk.read("models/props/crates/crate_a.vmdl_c").unwrap(), b"hello");
        assert_eq!(vpk.read("MODELS\\props\\crates\\crate_b.vmdl_c").unwrap(), b"preload");
        assert_eq!(vpk.read("readme.txt").unwrap(), b"root file");
        assert!(matches!(vpk.read("nope.txt"), Err(AssetError::NotFound(_))));
        assert_eq!(vpk.archive_path(3).file_name().unwrap(), "pak01_003.vpk");
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(parse_directory(b"not a vpk at all"), Err(AssetError::BadSignature)));
        let mut truncated = build_vpk(&[TestFile { ext: "a", dir: "b", name: "c", preload: b"", data: b"" }]);
        truncated.truncate(30);
        assert!(parse_directory(&truncated).is_err());
    }

    #[test]
    fn list_props_filters_and_strips_suffix() {
        let path = temp_vpk(
            "props",
            &[
                TestFile { ext: "vmdl_c", dir: "models/props/crates", name: "crate_a", preload: b"", data: b"" },
                TestFile { ext: "vmdl_c", dir: "models/weapons", name: "ak47", preload: b"", data: b"" },
                TestFile { ext: "vmat_c", dir: "models/props/crates", name: "crate_a", preload: b"", data: b"" },
            ],
        );
        let vpk = Vpk::open(&path).unwrap();
        let props = crate::list_props(&vpk);
        assert_eq!(props.len(), 1);
        assert_eq!(props[0].model, "models/props/crates/crate_a.vmdl");
    }
}
