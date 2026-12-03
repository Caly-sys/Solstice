use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::num::NonZeroUsize;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use lru::LruCache;
use unrar_ng::error::{Code, UnrarError};
use unrar_ng::{Archive, CursorBeforeFile, OpenArchive, Process};

use crate::formats::cbz::{
    image_dimensions_from_bytes, is_valid_image_file, natural_cmp, CbzContainer, MAX_PAGE_BYTES,
};
use crate::formats::BookContainer;
use crate::types::TocItem;

const RAR4_SIGNATURE: &[u8] = b"Rar!\x1A\x07\x00";
const RAR5_SIGNATURE: &[u8] = b"Rar!\x1A\x07\x01\x00";
const ZIP_LOCAL_HEADER: &[u8] = b"PK\x03\x04";
const ZIP_EMPTY_ARCHIVE: &[u8] = b"PK\x05\x06";
const ZIP_SPANNED_HEADER: &[u8] = b"PK\x07\x08";

const CBR_PAGE_CACHE_CAPACITY: usize = 16;
const SOLID_PREFETCH_AHEAD: usize = 3;
const MAX_COVER_BYTES: usize = 32 * 1024 * 1024;

const ENCRYPTED_ARCHIVE_MSG: &str =
    "Password-protected or encrypted CBR/RAR archives are not supported";

#[derive(Debug, Clone)]
struct RarPageEntry {
    raw_path: PathBuf,
    normalized_name: String,
    unpacked_size: u64,
}

struct RarCache {
    pages: LruCache<usize, Vec<u8>>,
    dims: HashMap<usize, (u32, u32)>,
}

impl RarCache {
    fn new() -> Self {
        Self {
            pages: LruCache::new(NonZeroUsize::new(CBR_PAGE_CACHE_CAPACITY).unwrap()),
            dims: HashMap::new(),
        }
    }
}

struct RarBackend {
    path: PathBuf,
    entries: Vec<RarPageEntry>,
    is_solid: bool,
    cache: Mutex<RarCache>,
}

enum CbrBackend {
    Zip(CbzContainer),
    Rar(RarBackend),
}

pub struct CbrContainer {
    _path: PathBuf,
    backend: CbrBackend,
}

impl CbrContainer {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let p = path.as_ref();
        if !p.exists() {
            anyhow::bail!("CBR archive not found: {:?}", p);
        }

        let meta = std::fs::metadata(p)
            .with_context(|| format!("Failed to read metadata for CBR archive {:?}", p))?;
        if !meta.is_file() {
            anyhow::bail!("CBR path is not a file: {:?}", p);
        }

        let mut file =
            File::open(p).with_context(|| format!("Failed to open CBR archive {:?}", p))?;
        let mut magic = [0u8; 8];
        let mut read_len = 0usize;
        while read_len < magic.len() {
            let n = file
                .read(&mut magic[read_len..])
                .with_context(|| format!("Failed to read signature from CBR archive {:?}", p))?;
            if n == 0 {
                break;
            }
            read_len += n;
        }
        let header = &magic[..read_len];

        if header.starts_with(ZIP_LOCAL_HEADER)
            || header.starts_with(ZIP_EMPTY_ARCHIVE)
            || header.starts_with(ZIP_SPANNED_HEADER)
        {
            let cbz = CbzContainer::open(p)
                .with_context(|| format!("Failed to open ZIP-backed CBR archive {:?}", p))?;
            if cbz.page_count() == 0 {
                anyhow::bail!("No readable image pages found in CBR archive {:?}", p);
            }
            return Ok(Self {
                _path: p.to_path_buf(),
                backend: CbrBackend::Zip(cbz),
            });
        }

        let is_rar_sig = header.starts_with(RAR4_SIGNATURE) || header.starts_with(RAR5_SIGNATURE);
        let is_sfx_pe = header.starts_with(b"MZ");
        if !is_rar_sig && !is_sfx_pe {
            anyhow::bail!(
                "Invalid or corrupt CBR archive {:?}: unrecognized RAR/ZIP file signature",
                p
            );
        }

        let rar = RarBackend::open(p.to_path_buf())?;
        Ok(Self {
            _path: p.to_path_buf(),
            backend: CbrBackend::Rar(rar),
        })
    }
}

impl RarBackend {
    fn open(path: PathBuf) -> Result<Self> {
        let archive = Archive::new(&path)
            .open_for_listing()
            .map_err(|e| map_unrar_error("open CBR/RAR archive", &path, e))?;

        if archive.has_encrypted_headers() {
            anyhow::bail!("{}", ENCRYPTED_ARCHIVE_MSG);
        }

        let is_solid = archive.is_solid();
        let mut entries = Vec::new();
        let mut cursor_hdr = archive;

        while let Some(cursor_file) = cursor_hdr
            .read_header()
            .map_err(|e| map_unrar_error("read CBR/RAR header", &path, e))?
        {
            let next_hdr = {
                let entry = cursor_file.entry();
                let normalized = normalize_archive_name(&entry.filename);
                if entry.is_file()
                    && is_safe_archive_entry(&entry.filename, &normalized)
                    && is_valid_image_file(&normalized)
                {
                    if entry.is_encrypted() {
                        anyhow::bail!("{}", ENCRYPTED_ARCHIVE_MSG);
                    }
                    if entry.unpacked_size > MAX_PAGE_BYTES {
                        anyhow::bail!(
                            "CBR entry '{}' exceeds maximum allowed page size ({} bytes)",
                            normalized,
                            MAX_PAGE_BYTES
                        );
                    }
                    entries.push(RarPageEntry {
                        raw_path: entry.filename.clone(),
                        normalized_name: normalized,
                        unpacked_size: entry.unpacked_size,
                    });
                }
                cursor_file
                    .skip()
                    .map_err(|e| map_unrar_error("skip CBR/RAR entry", &path, e))?
            };
            cursor_hdr = next_hdr;
        }

        if entries.is_empty() {
            anyhow::bail!("No readable image pages found in CBR/RAR archive {:?}", path);
        }

        entries.sort_by(|a, b| natural_cmp(&a.normalized_name, &b.normalized_name));

        Ok(Self {
            path,
            entries,
            is_solid,
            cache: Mutex::new(RarCache::new()),
        })
    }

    fn page_count(&self) -> usize {
        self.entries.len()
    }

    fn load_page_bytes(&self, index: usize) -> Result<Vec<u8>> {
        let target = self.entries.get(index).ok_or_else(|| {
            anyhow::anyhow!(
                "Page index {} out of bounds (total: {})",
                index,
                self.entries.len()
            )
        })?;

        if target.unpacked_size > MAX_PAGE_BYTES {
            anyhow::bail!(
                "CBR entry '{}' exceeds maximum allowed page size ({} bytes)",
                target.normalized_name,
                MAX_PAGE_BYTES
            );
        }

        {
            let mut cache = self
                .cache
                .lock()
                .map_err(|_| anyhow::anyhow!("CBR cache mutex was poisoned"))?;
            if let Some(cached) = cache.pages.get(&index) {
                return Ok(cached.clone());
            }
        }

        let mut wanted: Vec<(usize, &RarPageEntry)> = vec![(index, target)];
        if self.is_solid {
            let cache = self
                .cache
                .lock()
                .map_err(|_| anyhow::anyhow!("CBR cache mutex was poisoned"))?;
            let end = (index + SOLID_PREFETCH_AHEAD).min(self.entries.len().saturating_sub(1));
            for i in (index + 1)..=end {
                if !cache.pages.contains(&i) && self.entries[i].unpacked_size <= MAX_PAGE_BYTES {
                    wanted.push((i, &self.entries[i]));
                }
            }
        }

        let archive = Archive::new(&self.path)
            .open_for_processing()
            .map_err(|e| map_unrar_error("open CBR/RAR archive for reading", &self.path, e))?;

        if archive.has_encrypted_headers() {
            anyhow::bail!("{}", ENCRYPTED_ARCHIVE_MSG);
        }

        let mut extracted: Vec<(usize, Vec<u8>)> = Vec::with_capacity(wanted.len());
        let mut cursor_hdr = archive;
        let mut target_bytes: Option<Vec<u8>> = None;

        while let Some(cursor_file) = cursor_hdr
            .read_header()
            .map_err(|e| map_unrar_error("read CBR/RAR entry header", &self.path, e))?
        {
            cursor_hdr = self.process_entry(
                cursor_file,
                index,
                &wanted,
                &mut target_bytes,
                &mut extracted,
            )?;

            if target_bytes.is_some() && extracted.len() >= wanted.len() {
                break;
            }
        }

        let result_bytes = target_bytes.ok_or_else(|| {
            anyhow::anyhow!(
                "Failed to locate page entry '{}' in CBR archive {:?}",
                target.normalized_name,
                self.path
            )
        })?;

        let mut cache = self
            .cache
            .lock()
            .map_err(|_| anyhow::anyhow!("CBR cache mutex was poisoned"))?;
        for (idx, bytes) in extracted {
            cache.pages.put(idx, bytes);
        }

        Ok(result_bytes)
    }

    fn process_entry(
        &self,
        cursor_file: OpenArchive<Process, CursorBeforeFile>,
        target_index: usize,
        wanted: &[(usize, &RarPageEntry)],
        target_bytes: &mut Option<Vec<u8>>,
        extracted: &mut Vec<(usize, Vec<u8>)>,
    ) -> Result<OpenArchive<Process, unrar_ng::CursorBeforeHeader>> {
        let matched_idx = {
            let entry = cursor_file.entry();
            if entry.is_file() {
                let normalized = normalize_archive_name(&entry.filename);
                wanted.iter().find_map(|(idx, wanted_entry)| {
                    if entry.filename == wanted_entry.raw_path
                        || normalized == wanted_entry.normalized_name
                    {
                        Some(*idx)
                    } else {
                        None
                    }
                })
            } else {
                None
            }
        };

        let Some(page_idx) = matched_idx else {
            return cursor_file
                .skip()
                .map_err(|e| map_unrar_error("skip CBR/RAR entry", &self.path, e));
        };

        if cursor_file.entry().is_encrypted() {
            anyhow::bail!("{}", ENCRYPTED_ARCHIVE_MSG);
        }
        if cursor_file.entry().unpacked_size > MAX_PAGE_BYTES {
            anyhow::bail!(
                "CBR entry {:?} exceeds maximum allowed page size ({} bytes)",
                cursor_file.entry().filename,
                MAX_PAGE_BYTES
            );
        }

        let (bytes, next_hdr) = cursor_file
            .read()
            .map_err(|e| map_unrar_error("decompress CBR/RAR page", &self.path, e))?;

        if bytes.len() as u64 > MAX_PAGE_BYTES {
            anyhow::bail!(
                "CBR page #{} exceeded maximum allowed page size ({} bytes)",
                page_idx,
                MAX_PAGE_BYTES
            );
        }

        if page_idx == target_index {
            *target_bytes = Some(bytes.clone());
        }
        extracted.push((page_idx, bytes));
        Ok(next_hdr)
    }

    fn get_page_dimensions(&self, index: usize) -> Result<(u32, u32)> {
        if index >= self.entries.len() {
            anyhow::bail!(
                "Page index {} out of bounds (total: {})",
                index,
                self.entries.len()
            );
        }

        {
            let cache = self
                .cache
                .lock()
                .map_err(|_| anyhow::anyhow!("CBR cache mutex was poisoned"))?;
            if let Some(&dims) = cache.dims.get(&index) {
                return Ok(dims);
            }
        }

        let bytes = self.load_page_bytes(index)?;
        let dims = image_dimensions_from_bytes(&bytes)?;

        let mut cache = self
            .cache
            .lock()
            .map_err(|_| anyhow::anyhow!("CBR cache mutex was poisoned"))?;
        cache.dims.insert(index, dims);
        Ok(dims)
    }

    fn load_cover_bytes(&self) -> Result<Option<Vec<u8>>> {
        if self.entries.is_empty() {
            return Ok(None);
        }
        let bytes = self.load_page_bytes(0)?;
        if bytes.len() > MAX_COVER_BYTES {
            anyhow::bail!(
                "CBR cover image exceeds maximum cover size ({} bytes)",
                MAX_COVER_BYTES
            );
        }
        Ok(Some(bytes))
    }
}

impl BookContainer for CbrContainer {
    fn page_count(&self) -> usize {
        match &self.backend {
            CbrBackend::Zip(cbz) => cbz.page_count(),
            CbrBackend::Rar(rar) => rar.page_count(),
        }
    }

    fn load_page_bytes(&self, index: usize) -> Result<Vec<u8>> {
        match &self.backend {
            CbrBackend::Zip(cbz) => cbz.load_page_bytes(index),
            CbrBackend::Rar(rar) => rar.load_page_bytes(index),
        }
    }

    fn load_cover_bytes(&self) -> Result<Option<Vec<u8>>> {
        match &self.backend {
            CbrBackend::Zip(cbz) => {
                let cover = cbz.load_cover_bytes()?;
                if let Some(ref bytes) = cover {
                    if bytes.len() > MAX_COVER_BYTES {
                        anyhow::bail!(
                            "CBR cover image exceeds maximum cover size ({} bytes)",
                            MAX_COVER_BYTES
                        );
                    }
                }
                Ok(cover)
            }
            CbrBackend::Rar(rar) => rar.load_cover_bytes(),
        }
    }

    fn get_page_dimensions(&self, index: usize) -> Result<(u32, u32)> {
        match &self.backend {
            CbrBackend::Zip(cbz) => cbz.get_page_dimensions(index),
            CbrBackend::Rar(rar) => rar.get_page_dimensions(index),
        }
    }

    fn is_spread(&self, index: usize) -> bool {
        if let Ok((w, h)) = self.get_page_dimensions(index) {
            w > h
        } else {
            false
        }
    }

    fn toc(&self) -> Vec<TocItem> {
        Vec::new()
    }
}

fn normalize_archive_name(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn is_safe_archive_entry(raw_path: &Path, normalized: &str) -> bool {
    if normalized.is_empty()
        || normalized.contains('\0')
        || normalized.starts_with('/')
        || normalized.starts_with('\\')
    {
        return false;
    }

    // Reject Windows drive-letter prefixes such as `C:...`
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }

    if normalized.split('/').any(|seg| seg == "..") {
        return false;
    }

    !raw_path.components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

fn map_unrar_error(action: &str, path: &Path, err: UnrarError) -> anyhow::Error {
    match err.code {
        Code::MissingPassword | Code::BadPassword => {
            anyhow::anyhow!("{}: {:?}", ENCRYPTED_ARCHIVE_MSG, path)
        }
        Code::BadArchive | Code::UnknownFormat | Code::EOpen | Code::ERead | Code::BadData => {
            anyhow::anyhow!("Failed to {} ({:?}): {}", action, path, err)
        }
        _ => anyhow::anyhow!("Failed to {} ({:?}): {}", action, path, err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use tempfile::NamedTempFile;
    use zip::write::SimpleFileOptions;

    fn make_png(width: u32, height: u32) -> Result<Vec<u8>> {
        let img = image::RgbaImage::new(width, height);
        let mut bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)?;
        Ok(bytes)
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    fn push_rar4_header(out: &mut Vec<u8>, header_body: &[u8]) {
        let crc = crc32(header_body);
        out.extend_from_slice(&((crc & 0xFFFF) as u16).to_le_bytes());
        out.extend_from_slice(header_body);
    }

    /// Build a minimal valid RAR4 stored-entry archive in memory.
    fn build_rar4_archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        // RAR4 signature
        out.extend_from_slice(RAR4_SIGNATURE);

        // Main archive header (0x73, 13 bytes total => 11-byte body after CRC)
        let mut main_body = Vec::with_capacity(11);
        main_body.push(0x73);
        main_body.extend_from_slice(&0u16.to_le_bytes()); // HEAD_FLAGS
        main_body.extend_from_slice(&13u16.to_le_bytes()); // HEAD_SIZE
        main_body.extend_from_slice(&0u16.to_le_bytes()); // HIGH_POS_AV
        main_body.extend_from_slice(&0u32.to_le_bytes()); // POS_AV
        push_rar4_header(&mut out, &main_body);

        for (name, data) in entries {
            let name_bytes = name.as_bytes();
            let head_size = (32 + name_bytes.len()) as u16;
            let pack_size = data.len() as u32;
            let file_crc = crc32(data);

            let mut body = Vec::with_capacity(30 + name_bytes.len());
            body.push(0x74); // FILE_HEAD
            body.extend_from_slice(&0x8000u16.to_le_bytes()); // HEAD_FLAGS (LONG_BLOCK)
            body.extend_from_slice(&head_size.to_le_bytes());
            body.extend_from_slice(&pack_size.to_le_bytes());
            body.extend_from_slice(&pack_size.to_le_bytes()); // UNP_SIZE
            body.push(2); // HOST_OS: Win32
            body.extend_from_slice(&file_crc.to_le_bytes());
            body.extend_from_slice(&0x5421_0000u32.to_le_bytes()); // FTIME
            body.push(29); // UNP_VER 2.9
            body.push(0x30); // METHOD: Store
            body.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            body.extend_from_slice(&0x20u32.to_le_bytes()); // FILE_ATTR
            body.extend_from_slice(name_bytes);
            push_rar4_header(&mut out, &body);
            out.extend_from_slice(data);
        }

        // End of archive header (0x7B)
        let mut end_body = Vec::with_capacity(5);
        end_body.push(0x7B);
        end_body.extend_from_slice(&0x4000u16.to_le_bytes());
        end_body.extend_from_slice(&7u16.to_le_bytes());
        push_rar4_header(&mut out, &end_body);

        out
    }

    #[test]
    fn test_cbr_zip_magic_sniffing_works() -> Result<()> {
        let p0_bytes = make_png(80, 120)?;
        let p1_bytes = make_png(240, 120)?;

        let temp = NamedTempFile::new()?;
        let cbr_path = temp.path().with_extension("cbr");

        {
            let file = File::create(&cbr_path)?;
            let mut zip = zip::ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            zip.start_file("page10.png", opts)?;
            zip.write_all(&p1_bytes)?;
            zip.start_file("page2.png", opts)?;
            zip.write_all(&p0_bytes)?;
            zip.finish()?;
        }

        let container = CbrContainer::open(&cbr_path)?;
        assert_eq!(container.page_count(), 2);
        assert_eq!(container.get_page_dimensions(0)?, (80, 120));
        assert_eq!(container.get_page_dimensions(1)?, (240, 120));
        assert!(!container.is_spread(0));
        assert!(container.is_spread(1));
        assert_eq!(container.load_page_bytes(0)?, p0_bytes);
        assert_eq!(container.load_cover_bytes()?, Some(p0_bytes));

        let _ = std::fs::remove_file(cbr_path);
        Ok(())
    }

    #[test]
    fn test_cbr_rejects_corrupt_and_empty_files() -> Result<()> {
        let empty = NamedTempFile::new()?;
        let empty_cbr = empty.path().with_extension("cbr");
        std::fs::write(&empty_cbr, b"")?;
        assert!(CbrContainer::open(&empty_cbr).is_err());

        let corrupt_cbr = empty.path().with_extension("corrupt.cbr");
        std::fs::write(&corrupt_cbr, b"Rar!\x1A\x07\x00\xFF\xFF\xFFgarbage")?;
        assert!(CbrContainer::open(&corrupt_cbr).is_err());

        let _ = std::fs::remove_file(empty_cbr);
        let _ = std::fs::remove_file(corrupt_cbr);
        Ok(())
    }

    #[test]
    fn test_cbr_rar4_filters_sorts_caches_and_extracts() -> Result<()> {
        let page2 = make_png(90, 160)?;
        let page10 = make_png(320, 160)?;

        let rar_bytes = build_rar4_archive(&[
            ("ComicInfo.xml", b"<ComicInfo/>"),
            ("__MACOSX/._page2.png", b"mac"),
            (".hidden.png", &page2),
            ("readme.txt", b"notes"),
            ("../escape.png", &page2),
            ("vol1\\page10.png", &page10),
            ("vol1/page2.png", &page2),
        ]);

        let temp = NamedTempFile::new()?;
        let cbr_path = temp.path().with_extension("cbr");
        std::fs::write(&cbr_path, &rar_bytes)?;

        let container = CbrContainer::open(&cbr_path)?;
        assert_eq!(container.page_count(), 2);
        assert_eq!(container.get_page_dimensions(0)?, (90, 160));
        assert_eq!(container.get_page_dimensions(1)?, (320, 160));
        assert!(!container.is_spread(0));
        assert!(container.is_spread(1));

        // First read (extracts + caches) and second read (hits LRU cache)
        assert_eq!(container.load_page_bytes(0)?, page2);
        assert_eq!(container.load_page_bytes(0)?, page2);
        assert_eq!(container.load_page_bytes(1)?, page10);
        assert_eq!(container.load_cover_bytes()?, Some(page2));
        assert!(container.load_page_bytes(2).is_err());

        let _ = std::fs::remove_file(cbr_path);
        Ok(())
    }

    #[test]
    fn test_cbr_path_traversal_guard() {
        assert!(!is_safe_archive_entry(
            Path::new("../escape.png"),
            "../escape.png"
        ));
        assert!(!is_safe_archive_entry(
            Path::new("sub/../../escape.png"),
            "sub/../../escape.png"
        ));
        assert!(!is_safe_archive_entry(
            Path::new("/abs/page.png"),
            "/abs/page.png"
        ));
        assert!(!is_safe_archive_entry(
            Path::new("C:\\abs\\page.png"),
            "C:/abs/page.png"
        ));
        assert!(is_safe_archive_entry(
            Path::new("Chapter 1/page_01.png"),
            "Chapter 1/page_01.png"
        ));
    }
}
