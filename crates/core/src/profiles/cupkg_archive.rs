//! Local .cupkg container only. The manifest layer checks identities, grants and digests.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[path = "cupkg_archive_codec.rs"]
mod codec;

pub(crate) type Payloads = BTreeMap<usize, Vec<(String, Vec<u8>)>>;

const MANIFEST: &str = "manifest.json";
pub(crate) const MAX_MANIFEST: u64 = 2 * 1024 * 1024;
pub(crate) const MAX_PAYLOAD: u64 = 256 * 1024 * 1024;
pub(crate) const MAX_FILES: usize = 4096;
const MAX_DIRECTORY: u64 = 8 * 1024 * 1024;
const MAX_ARCHIVE: u64 = MAX_MANIFEST + MAX_PAYLOAD + 2 * MAX_DIRECTORY;

fn invalid(reason: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("invalid .cupkg: {reason}"),
    )
}

fn at(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

pub(crate) fn validate_path(path: &str) -> io::Result<()> {
    if path.len() > 1024 || path.split('/').count() > 32 {
        return Err(invalid("payload path too long or deep"));
    }
    for part in path.split('/') {
        // Win32 also treats device stems with spaces before the extension and
        // superscript port digits as devices, even on packages made on Linux.
        let stem = part.split_once('.').map_or(part, |(stem, _)| stem);
        let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
        if !crate::install::is_safe_component(part)
            || part.contains(['\\', '<', '>', '"', '|', '?', '*'])
            || part.chars().any(char::is_control)
            || matches!(stem.as_str(), "CONIN$" | "CONOUT$" | "CLOCK$")
            || (!stem.is_empty() && !crate::install::is_safe_component(&stem))
            || stem
                .strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT"))
                .is_some_and(|n| matches!(n, "0" | "¹" | "²" | "³"))
        {
            return Err(invalid(&format!("unsafe payload path {path:?}")));
        }
    }
    Ok(())
}

#[derive(Default)]
struct Names {
    file: bool,
    children: BTreeMap<String, (String, Names)>,
}

impl Names {
    fn insert(&mut self, path: &str) -> io::Result<()> {
        validate_path(path)?;
        let mut node = self;
        for part in path.split('/') {
            let (spelling, child) = node
                .children
                .entry(part.to_uppercase())
                .or_insert_with(|| (part.to_owned(), Self::default()));
            if spelling != part || child.file {
                return Err(invalid(&format!("conflicting payload path {path:?}")));
            }
            node = child;
        }
        if !node.children.is_empty() {
            return Err(invalid(&format!("file masks directory {path:?}")));
        }
        node.file = true;
        Ok(())
    }
}

#[derive(Default)]
struct Budget {
    files: usize,
    bytes: u64,
    names: BTreeMap<usize, Names>,
}

impl Budget {
    fn add(&mut self, index: usize, path: &str, size: u64) -> io::Result<()> {
        if self.files >= MAX_FILES || size > MAX_PAYLOAD - self.bytes {
            return Err(invalid("payload exceeds 4096 files or 256 MiB"));
        }
        self.names.entry(index).or_default().insert(path)?;
        self.files += 1;
        self.bytes += size;
        Ok(())
    }
}

fn check_manifest(size: u64) -> io::Result<()> {
    if size == 0 || size > MAX_MANIFEST {
        return Err(invalid("empty manifest or larger than 2 MiB"));
    }
    Ok(())
}

pub(crate) fn validate_files(files: &[(String, Vec<u8>)]) -> io::Result<()> {
    let mut budget = Budget::default();
    for (name, bytes) in files {
        budget.add(0, name, bytes.len() as u64)?;
    }
    Ok(())
}

pub(crate) fn write(path: &Path, manifest: &[u8], payloads: &Payloads) -> io::Result<()> {
    check_manifest(manifest.len() as u64)?;
    let mut budget = Budget::default();
    for (&index, files) in payloads {
        for (name, bytes) in files {
            budget.add(index, name, bytes.len() as u64)?;
        }
    }
    let mut file = File::create_new(path).map_err(|e| at(path, e))?;
    let result = write_solid(&mut file, manifest, payloads).and_then(|()| file.sync_all());
    if let Err(error) = result {
        drop(file);
        if let Err(cleanup) = fs::remove_file(path) {
            return Err(at(
                path,
                io::Error::other(format!("{error}; cleanup: {cleanup}")),
            ));
        }
        return Err(at(path, error));
    }
    Ok(())
}

fn write_solid(file: &mut File, manifest: &[u8], payloads: &Payloads) -> io::Result<()> {
    let mut stored = codec::scratch_file()?;
    write_stored_zip(&mut stored, manifest, payloads)?;
    check_container_size(stored.metadata()?.len())?;
    stored.rewind()?;
    codec::encode(stored, &mut *file)?;
    check_container_size(file.metadata()?.len())
}

fn write_stored_zip(file: &mut File, manifest: &[u8], payloads: &Payloads) -> io::Result<()> {
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file(MANIFEST, options)?;
    zip.write_all(manifest)?;
    for (index, files) in payloads {
        for (name, bytes) in files {
            zip.start_file(format!("payload/{index}/{name}"), options)?;
            zip.write_all(bytes)?;
        }
    }
    zip.finish()?;
    Ok(())
}

pub(crate) fn read(path: &Path) -> io::Result<(Vec<u8>, Payloads)> {
    read_package(path).map_err(|e| at(path, e))
}

fn read_package(path: &Path) -> io::Result<(Vec<u8>, Payloads)> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || crate::paths::is_link(&metadata) {
        return Err(invalid("expected a regular package file"));
    }
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    check_container_size(len)?;
    if len >= 2 {
        let mut signature = [0; 2];
        file.read_exact(&mut signature)?;
        file.rewind()?;
        if signature == codec::GZIP_MAGIC {
            let (stored, expanded_len) = codec::decode(file)?;
            return open_zip(stored, expanded_len, ZipFormat::Solid);
        }
        if &signature == b"PK" {
            return open_zip(file, len, ZipFormat::Legacy);
        }
    }
    check_manifest(len)?;
    Ok((read_exact_entry(file, len)?, Payloads::new()))
}

fn check_container_size(len: u64) -> io::Result<()> {
    if len > MAX_ARCHIVE {
        return Err(invalid("container exceeds size limit"));
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum ZipFormat {
    Legacy,
    Solid,
}

fn open_zip(mut file: File, len: u64, format: ZipFormat) -> io::Result<(Vec<u8>, Payloads)> {
    let count = check_directory(&mut file, len, format)?;
    let mut zip = ZipArchive::new(BufReader::new(file))?;
    if zip.len() != count || zip.offset() != 0 || zip.has_duplicate_names() {
        return Err(invalid("inconsistent directory or duplicate ZIP entries"));
    }
    zip.validate_header_consistency()?;
    read_zip(zip, format)
}

fn check_directory(file: &mut File, len: u64, format: ZipFormat) -> io::Result<usize> {
    // APPNOTE 4.3.16: bound the central directory before ZipArchive allocates
    // its index. Our ZIP32 writer needs neither a ZIP64 locator nor a comment.
    let mut tail = [0; 42];
    file.seek(SeekFrom::End(-42))?;
    file.read_exact(&mut tail)?;
    let end = &tail[20..];
    let count = u16::from_le_bytes([end[10], end[11]]) as usize;
    let size = u32::from_le_bytes([end[12], end[13], end[14], end[15]]) as u64;
    let start = u32::from_le_bytes([end[16], end[17], end[18], end[19]]) as u64;
    let min_entries = match format {
        ZipFormat::Legacy => 2,
        ZipFormat::Solid => 1,
    };
    if &tail[..4] == b"PK\x06\x07"
        || &end[..8] != b"PK\x05\x06\0\0\0\0"
        || end[8..10] != end[10..12]
        || end[20..] != [0, 0]
        || !(min_entries..=MAX_FILES + 1).contains(&count)
        || size > MAX_DIRECTORY
        || start + size + 22 != len
    {
        return Err(invalid("unsupported ZIP directory or entry count"));
    }
    Ok(count)
}

fn payload_name(name: &str) -> io::Result<(usize, &str)> {
    let (number, path) = name
        .strip_prefix("payload/")
        .and_then(|rest| rest.split_once('/'))
        .ok_or_else(|| invalid("unexpected ZIP entry"))?;
    let index = number
        .parse::<usize>()
        .map_err(|_| invalid("invalid payload index"))?;
    if index.to_string() != number {
        return Err(invalid("noncanonical payload index"));
    }
    Ok((index, path))
}

fn read_zip(
    mut zip: ZipArchive<BufReader<File>>,
    format: ZipFormat,
) -> io::Result<(Vec<u8>, Payloads)> {
    let mut manifest = None;
    let mut payloads = Payloads::new();
    let mut budget = Budget::default();
    for i in 0..zip.len() {
        // Select bounded-memory methods before constructing a decompressor.
        let entry = zip.by_index_data(i)?;
        let mode = entry.external_attributes();
        let supported = match entry.compression() {
            CompressionMethod::Stored => true,
            CompressionMethod::Deflated => matches!(format, ZipFormat::Legacy),
            _ => false,
        };
        if !entry.is_file()
            || entry.encrypted()
            || !matches!(mode >> 16 & 0o170000, 0 | 0o100000)
            || mode & 0x458 != 0 // DOS volume label, directory, device or reparse point
            || !supported
        {
            return Err(invalid("unsupported or non-regular ZIP entry"));
        }
        let name = entry.name()?;
        if name.as_bytes() != entry.name_raw() {
            return Err(invalid("ambiguous or non-UTF-8 ZIP name"));
        }
        let size = entry.size();
        if name == MANIFEST {
            check_manifest(size)?;
            manifest = Some(read_exact_entry(zip.by_index(i)?, size)?);
        } else {
            let (index, path) = payload_name(&name)?;
            budget.add(index, path, size)?;
            let path = path.to_owned();
            let bytes = read_exact_entry(zip.by_index(i)?, size)?;
            payloads.entry(index).or_default().push((path, bytes));
        }
    }
    let manifest = manifest.ok_or_else(|| invalid("missing manifest.json"))?;
    Ok((manifest, payloads))
}

fn read_exact_entry(mut input: impl Read, size: u64) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; size as usize];
    input.read_exact(&mut bytes)?;
    // A final read triggers ZIP CRC verification and detects understated sizes.
    if input.read(&mut [0])? != 0 {
        return Err(invalid("entry exceeds declared size"));
    }
    Ok(bytes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "disposable archive fixtures")]
mod tests {
    use super::*;
    use crate::test_support::temp_dir;

    #[test]
    fn manifest_only_export_is_solid_and_never_overwrites() {
        let dir = temp_dir("cupkg-json");
        let path = dir.join("test.cupkg");
        let json = b"{ }\n";
        write(&path, json, &Payloads::new()).unwrap();
        let encoded = fs::read(&path).unwrap();
        assert!(encoded.starts_with(&codec::GZIP_MAGIC));
        let error = write(&path, b"{}", &Payloads::new()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&path).unwrap(), encoded);
        assert_eq!(read(&path).unwrap(), (json.to_vec(), Payloads::new()));
        let legacy = dir.join("legacy.cupkg");
        fixture(&legacy, &[MANIFEST]);
        assert!(read(&legacy).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_legacy_bare_json() {
        let dir = temp_dir("cupkg-legacy-json");
        let path = dir.join("test.cupkg");
        let json = b"{ }\n";
        fs::write(&path, json).unwrap();
        assert_eq!(read(&path).unwrap(), (json.to_vec(), Payloads::new()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn round_trips_sparse_indices_and_binary_files_without_extracting() {
        let dir = temp_dir("cupkg-zip");
        let path = dir.join("test.cupkg");
        let files = BTreeMap::from([
            (0, vec![("目录/Mod.dll".to_owned(), vec![0, 255, 42])]),
            (7, vec![("目录/Mod.dll".to_owned(), vec![])]),
        ]);
        write(&path, b"{}", &files).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.starts_with(&codec::GZIP_MAGIC));
        let (stored, _) = codec::decode(bytes.as_slice()).unwrap();
        let mut zip = ZipArchive::new(BufReader::new(stored)).unwrap();
        assert_eq!(zip.len(), 3);
        for i in 0..zip.len() {
            assert_eq!(
                zip.by_index(i).unwrap().compression(),
                CompressionMethod::Stored
            );
        }
        assert_eq!(read(&path).unwrap(), (b"{}".to_vec(), files));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_legacy_deflate_but_rejects_it_inside_gzip() {
        let dir = temp_dir("cupkg-legacy");
        let path = dir.join("legacy.cupkg");
        let mut zip = ZipWriter::new(File::create_new(&path).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file(MANIFEST, options).unwrap();
        zip.write_all(b"{}").unwrap();
        zip.start_file("payload/3/file.bin", options).unwrap();
        zip.write_all(b"data").unwrap();
        drop(zip.finish().unwrap());
        let expected = BTreeMap::from([(3, vec![("file.bin".to_owned(), b"data".to_vec())])]);
        assert_eq!(read(&path).unwrap(), (b"{}".to_vec(), expected));

        let nested = dir.join("nested.cupkg");
        codec::encode(
            File::open(path).unwrap(),
            File::create_new(&nested).unwrap(),
        )
        .unwrap();
        assert!(
            read(&nested)
                .unwrap_err()
                .to_string()
                .contains("unsupported or non-regular ZIP entry")
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_nonportable_paths_and_conflicting_prefixes() {
        for name in [
            "",
            ".",
            "..",
            "/abs",
            "a//b",
            "a/",
            "a/../b",
            "a/./b",
            "a\\b",
            "C:foo",
            "x:stream",
            "a\0b",
            "a\nb",
            "foo.",
            "foo ",
            "a?b",
            "CON",
            "lpt3.bin",
            "com¹.txt",
            "nul .dll",
            "aux/x",
            "CONOUT$",
            "a*",
            "a|b",
            "<a>",
            "\"a\"",
        ] {
            assert!(validate_path(name).is_err(), "{name:?}");
        }
        assert!(validate_path(&format!("{}b", "a/".repeat(32))).is_err());
        for (a, b) in [
            ("A", "A"),
            ("a", "A"),
            ("a", "a/b"),
            ("a/b", "a"),
            ("a/b", "A/c"),
        ] {
            let mut names = Names::default();
            names.insert(a).unwrap();
            assert!(names.insert(b).is_err(), "{a} and {b}");
        }
    }

    #[test]
    fn bounds_files_and_bytes_across_indices_before_writing() {
        let mut budget = Budget::default();
        budget.add(0, "a", MAX_PAYLOAD).unwrap();
        assert!(budget.add(1, "a", 1).is_err());
        assert!(budget.add(1, "a", u64::MAX).is_err());
        assert!(read_exact_entry(&b"extra"[..], 1).is_err());
        assert!(read_exact_entry(&b""[..], 1).is_err());
        let dir = temp_dir("cupkg-limits");
        let path = dir.join("test.cupkg");
        let files = (0..=MAX_FILES).map(|i| (i.to_string(), vec![])).collect();
        assert!(write(&path, b"{}", &BTreeMap::from([(0, files)])).is_err());
        assert!(!path.exists());
        let too_big = vec![b' '; MAX_MANIFEST as usize + 1];
        assert!(write(&path, &too_big, &Payloads::new()).is_err());
        assert!(!path.exists());
        fs::write(&path, too_big).unwrap();
        assert!(read(&path).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    fn fixture(path: &Path, names: &[&str]) {
        let mut zip = ZipWriter::new(File::create(path).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for name in names {
            zip.start_file(*name, options).unwrap();
            zip.write_all(b"{}").unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn rejects_foreign_entries_bad_indices_and_links() {
        let dir = temp_dir("cupkg-layout");
        let path = dir.join("test.cupkg");
        for name in [
            "other.json",
            "payload/0/../a",
            "payload/+1/a",
            "payload/01/a",
            "payload/1/",
            "payload/1/con",
            "payload/0/A",
            "payload/0/a/b",
        ] {
            fixture(&path, &[MANIFEST, "payload/0/a", name]);
            assert!(read(&path).is_err(), "{name}");
        }
        fixture(&path, &["payload/0/a", "payload/1/b"]);
        assert!(read(&path).is_err());
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        let options = SimpleFileOptions::default();
        zip.start_file(MANIFEST, options).unwrap();
        zip.write_all(b"{}").unwrap();
        zip.add_symlink("payload/1/link", "target", options)
            .unwrap();
        zip.finish().unwrap();
        assert!(read(&path).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_corruption_and_duplicate_central_names() {
        let dir = temp_dir("cupkg-corruption");
        let path = dir.join("test.cupkg");
        fixture(&path, &[MANIFEST, "payload/0/a", "payload/0/b"]);
        read(&path).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        // APPNOTE 4.3.12: replace the last file's external attributes with FIFO mode.
        let header = bytes.windows(4).rposition(|s| s == b"PK\x01\x02").unwrap();
        let attrs = header + 38;
        let mut special = bytes.clone();
        special[attrs..attrs + 4].copy_from_slice(&(0o010644_u32 << 16).to_le_bytes());
        fs::write(&path, special).unwrap();
        assert!(read(&path).is_err());
        let pos = bytes.windows(2).position(|s| s == b"{}").unwrap();
        bytes[pos] ^= 1;
        fs::write(&path, &bytes).unwrap();
        assert!(read(&path).is_err());
        bytes[pos] ^= 1;
        let name = b"payload/0/b";
        for i in 0..=bytes.len() - name.len() {
            if bytes[i..].starts_with(name) {
                bytes[i + name.len() - 1] = b'a';
            }
        }
        fs::write(&path, bytes).unwrap();
        assert!(read(&path).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
