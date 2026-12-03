use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use anyhow::{Context, Result};
use image::ImageReader;

use crate::formats::BookContainer;
use crate::types::TocItem;

pub(crate) const MAX_PAGE_BYTES: u64 = 128 * 1024 * 1024;

/// Storage abstraction to support reading from either an on-disk File or in-memory Cursor.
pub enum ArchiveSource {
    File(File),
    Cursor(Cursor<Vec<u8>>),
}

impl Read for ArchiveSource {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            ArchiveSource::File(f) => f.read(buf),
            ArchiveSource::Cursor(c) => c.read(buf),
        }
    }
}

impl Seek for ArchiveSource {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        match self {
            ArchiveSource::File(f) => f.seek(pos),
            ArchiveSource::Cursor(c) => c.seek(pos),
        }
    }
}

pub struct CbzContainer {
    _path: Option<PathBuf>,
    archive: Mutex<zip::ZipArchive<ArchiveSource>>,
    page_entries: Vec<String>,
}

impl CbzContainer {
    /// Open a CBZ archive from a file path.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path_ref = path.as_ref();
        let file = File::open(path_ref)
            .with_context(|| format!("Failed to open CBZ file: {:?}", path_ref))?;
        let source = ArchiveSource::File(file);
        Self::from_source(source, Some(path_ref.to_path_buf()))
    }

    /// Open a CBZ archive directly from in-memory bytes (useful for tests and streams).
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        let source = ArchiveSource::Cursor(Cursor::new(bytes));
        Self::from_source(source, None)
    }

    fn from_source(source: ArchiveSource, path: Option<PathBuf>) -> Result<Self> {
        let mut zip = match zip::ZipArchive::new(source) {
            Ok(z) => z,
            Err(zip::result::ZipError::UnsupportedArchive(msg)) => {
                anyhow::bail!(
                    "Unsupported CBZ/ZIP archive format or compression method: {}",
                    msg
                );
            }
            Err(e) => {
                return Err(e).context("Failed to read ZIP archive central directory");
            }
        };

        let mut page_entries = Vec::new();
        for i in 0..zip.len() {
            let unsupported_msg = match zip.by_index(i) {
                Ok(entry) => {
                    let name = entry.name();
                    if !entry.is_dir()
                        && !name.ends_with('/')
                        && !name.ends_with('\\')
                        && is_valid_image_file(name)
                    {
                        page_entries.push(name.to_string());
                    }
                    None
                }
                Err(zip::result::ZipError::UnsupportedArchive(msg)) => Some(msg),
                Err(e) => {
                    return Err(e).with_context(|| format!("Failed to inspect ZIP entry #{}", i));
                }
            };

            if let Some(msg) = unsupported_msg {
                if let Ok(raw) = zip.by_index_raw(i) {
                    let name = raw.name().to_string();
                    let method = raw.compression();
                    anyhow::bail!(
                        "Unsupported CBZ/ZIP compression method ({:?}) in entry '{}': {}",
                        method,
                        name,
                        msg
                    );
                }
                anyhow::bail!(
                    "Unsupported CBZ/ZIP compression method in entry #{}: {}",
                    i,
                    msg
                );
            }
        }

        // Naturally sort image paths (e.g., page_2.jpg before page_10.jpg)
        page_entries.sort_by(|a, b| natural_cmp(a, b));

        Ok(Self {
            _path: path,
            archive: Mutex::new(zip),
            page_entries,
        })
    }

    /// Read raw entry bytes by internal file name.
    fn read_entry_bytes(&self, entry_name: &str) -> Result<Vec<u8>> {
        let mut archive = self.archive.lock()
            .map_err(|_| anyhow::anyhow!("ZipArchive mutex was poisoned"))?;
        let read_result: Result<Vec<u8>, &'static str> = match archive.by_name(entry_name) {
            Ok(file) => {
                let compression = file.compression();

                if file.size() > MAX_PAGE_BYTES {
                    return Err(anyhow::anyhow!(
                        "CBZ entry {:?} exceeds maximum allowed page size ({} bytes)",
                        entry_name,
                        MAX_PAGE_BYTES
                    ));
                }

                let mut data = Vec::with_capacity((file.size().min(MAX_PAGE_BYTES)) as usize);
                if let Err(e) = file.take(MAX_PAGE_BYTES + 1).read_to_end(&mut data) {
                    return Err(e).with_context(|| {
                        format!(
                            "Failed to read data for '{}' (compression method: {:?})",
                            entry_name, compression
                        )
                    });
                }

                if data.len() as u64 > MAX_PAGE_BYTES {
                    return Err(anyhow::anyhow!(
                        "CBZ entry {:?} exceeds maximum allowed page size ({} bytes)",
                        entry_name,
                        MAX_PAGE_BYTES
                    ));
                }

                Ok(data)
            }
            Err(zip::result::ZipError::UnsupportedArchive(msg)) => Err(msg),
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("Entry {:?} not found in CBZ archive", entry_name));
            }
        };

        match read_result {
            Ok(data) => Ok(data),
            Err(msg) => {
                if let Some(method) = find_entry_compression(&mut archive, entry_name) {
                    anyhow::bail!(
                        "Unsupported CBZ/ZIP compression method ({:?}) in entry '{}': {}",
                        method,
                        entry_name,
                        msg
                    );
                }
                anyhow::bail!(
                    "Unsupported CBZ/ZIP compression method in entry '{}': {}",
                    entry_name,
                    msg
                );
            }
        }
    }
}

fn find_entry_compression(
    archive: &mut zip::ZipArchive<ArchiveSource>,
    entry_name: &str,
) -> Option<zip::CompressionMethod> {
    for i in 0..archive.len() {
        if let Ok(raw) = archive.by_index_raw(i) {
            if raw.name() == entry_name {
                return Some(raw.compression());
            }
        }
    }
    None
}

impl BookContainer for CbzContainer {
    fn page_count(&self) -> usize {
        self.page_entries.len()
    }

    fn load_page_bytes(&self, index: usize) -> Result<Vec<u8>> {
        let entry_name = self.page_entries.get(index)
            .ok_or_else(|| anyhow::anyhow!("Page index {} out of bounds (total: {})", index, self.page_entries.len()))?;
        self.read_entry_bytes(entry_name)
    }

    fn load_cover_bytes(&self) -> Result<Option<Vec<u8>>> {
        if self.page_entries.is_empty() {
            return Ok(None);
        }
        self.load_page_bytes(0).map(Some)
    }

    fn get_page_dimensions(&self, index: usize) -> Result<(u32, u32)> {
        let bytes = self.load_page_bytes(index)?;
        image_dimensions_from_bytes(&bytes)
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

/// Filter for valid image files inside CBZ archives.
/// Excludes directories, non-images, macOS metadata artifacts, hidden files/folders,
/// and common metadata files like `ComicInfo.xml` and `Thumbs.db`.
pub fn is_valid_image_file(name: &str) -> bool {
    if name.is_empty() || name.ends_with('/') || name.ends_with('\\') {
        return false;
    }

    let mut file_name = "";
    for segment in name.split(['/', '\\']) {
        if segment.is_empty() {
            continue;
        }
        // Exclude macOS archive junk and hidden files/folders at any nesting depth
        if segment.eq_ignore_ascii_case("__MACOSX") || segment.starts_with('.') {
            return false;
        }
        file_name = segment;
    }

    if file_name.is_empty() {
        return false;
    }

    // Explicitly exclude common comic/OS metadata files (case-insensitive)
    if file_name.eq_ignore_ascii_case("ComicInfo.xml")
        || file_name.eq_ignore_ascii_case("Thumbs.db")
    {
        return false;
    }

    // Check extension on filename component only (case-insensitive)
    let ext = match file_name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext,
        _ => return false,
    };

    ext.eq_ignore_ascii_case("jpg")
        || ext.eq_ignore_ascii_case("jpeg")
        || ext.eq_ignore_ascii_case("png")
        || ext.eq_ignore_ascii_case("webp")
        || ext.eq_ignore_ascii_case("gif")
        || ext.eq_ignore_ascii_case("bmp")
}

/// Extract image dimensions efficiently without full pixel buffer decompression when possible.
pub fn image_dimensions_from_bytes(bytes: &[u8]) -> Result<(u32, u32)> {
    if let Ok(reader) = ImageReader::new(Cursor::new(bytes)).with_guessed_format() {
        if let Ok(dims) = reader.into_dimensions() {
            return Ok(dims);
        }
    }
    let img = image::load_from_memory(bytes)
        .context("Failed to decode image from memory for dimensions")?;
    Ok((img.width(), img.height()))
}

/// Alphanumeric natural comparison for filenames (e.g. `page_2.jpg` < `page_10.jpg`).
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut a_chars = a.chars().peekable();
    let mut b_chars = b.chars().peekable();

    loop {
        match (a_chars.peek(), b_chars.peek()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(&ca), Some(&cb)) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let mut a_digits = String::new();
                    while let Some(&c) = a_chars.peek() {
                        if c.is_ascii_digit() {
                            a_digits.push(c);
                            a_chars.next();
                        } else {
                            break;
                        }
                    }

                    let mut b_digits = String::new();
                    while let Some(&c) = b_chars.peek() {
                        if c.is_ascii_digit() {
                            b_digits.push(c);
                            b_chars.next();
                        } else {
                            break;
                        }
                    }

                    let a_trimmed = a_digits.trim_start_matches('0');
                    let b_trimmed = b_digits.trim_start_matches('0');

                    let ord = match a_trimmed.len().cmp(&b_trimmed.len()) {
                        std::cmp::Ordering::Equal => a_trimmed.cmp(b_trimmed),
                        other => other,
                    };

                    match ord {
                        std::cmp::Ordering::Equal => {
                            match a_digits.len().cmp(&b_digits.len()) {
                                std::cmp::Ordering::Equal => continue,
                                other => return other,
                            }
                        }
                        other => return other,
                    }
                } else {
                    let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
                    if ord != std::cmp::Ordering::Equal {
                        return ord;
                    }
                    a_chars.next();
                    b_chars.next();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn test_cbz_container_in_memory() -> Result<()> {
        // Create a 100x200 portrait image (page_2)
        let portrait = image::RgbaImage::new(100, 200);
        let mut portrait_bytes = Vec::new();
        portrait.write_to(&mut Cursor::new(&mut portrait_bytes), image::ImageFormat::Png)?;

        // Create a 300x150 landscape image (page_10, double-page spread)
        let landscape = image::RgbaImage::new(300, 150);
        let mut landscape_bytes = Vec::new();
        landscape.write_to(&mut Cursor::new(&mut landscape_bytes), image::ImageFormat::Png)?;

        // Build in-memory zip, writing page_10 first to test sorting
        let mut zip_buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut zip_buf);
            let options = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);

            // 1. Add page_10.png first
            zip.start_file("page_10.png", options)?;
            zip.write_all(&landscape_bytes)?;

            // 2. Add page_2.png second
            zip.start_file("page_2.png", options)?;
            zip.write_all(&portrait_bytes)?;

            // 3. Add non-image file (should be ignored)
            zip.start_file("ComicInfo.xml", options)?;
            zip.write_all(b"<ComicInfo><Title>Test</Title></ComicInfo>")?;

            // 4. Add macOS junk file (should be ignored)
            zip.start_file("__MACOSX/._page_2.png", options)?;
            zip.write_all(b"junk")?;

            // 5. Add hidden file (should be ignored)
            zip.start_file(".DS_Store", options)?;
            zip.write_all(b"hidden")?;

            zip.finish()?;
        }

        let zip_bytes = zip_buf.into_inner();
        let container = CbzContainer::from_bytes(zip_bytes)?;

        // Check page count == 2 (non-images & macOS junk ignored)
        assert_eq!(container.page_count(), 2);

        // Check sorting: page_2.png must be index 0, page_10.png must be index 1
        assert_eq!(container.page_entries[0], "page_2.png");
        assert_eq!(container.page_entries[1], "page_10.png");

        // Verify page bytes
        let p0 = container.load_page_bytes(0)?;
        assert_eq!(p0, portrait_bytes);

        let p1 = container.load_page_bytes(1)?;
        assert_eq!(p1, landscape_bytes);

        // Verify cover bytes returns index 0
        let cover = container.load_cover_bytes()?;
        assert_eq!(cover, Some(portrait_bytes));

        // Verify dimensions: page 0 is (100, 200), page 1 is (300, 150)
        assert_eq!(container.get_page_dimensions(0)?, (100, 200));
        assert_eq!(container.get_page_dimensions(1)?, (300, 150));

        // Verify spread detection: page 0 is portrait (false), page 1 is landscape (true)
        assert!(!container.is_spread(0));
        assert!(container.is_spread(1));

        Ok(())
    }

    #[test]
    fn test_natural_sort_ordering() {
        let mut list = vec![
            "page_10.jpg",
            "page_1.jpg",
            "page_2.jpg",
            "page_20.jpg",
            "page_02.jpg",
        ];
        list.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            list,
            vec!["page_1.jpg", "page_2.jpg", "page_02.jpg", "page_10.jpg", "page_20.jpg"]
        );
    }

    #[test]
    fn test_is_valid_image_file_nested_and_filters() {
        // Valid nested paths & case-insensitive extensions
        assert!(is_valid_image_file("Chapter 01/001.jpg"));
        assert!(is_valid_image_file("Volume 1/Chapter 1.5/page_02.JPEG"));
        assert!(is_valid_image_file("Manhwa\\Ch01\\strip_01.WebP"));
        assert!(is_valid_image_file("ch1/003.PNG"));
        assert!(is_valid_image_file("ch1/004.gif"));
        assert!(is_valid_image_file("ch1/005.BMP"));

        // AVIF is unsupported and must be excluded
        assert!(!is_valid_image_file("ch1/006.avif"));
        assert!(!is_valid_image_file("ch1/007.AVIF"));

        // Directories & trailing separators
        assert!(!is_valid_image_file("Chapter 01/"));
        assert!(!is_valid_image_file("Chapter 01.jpg/"));
        assert!(!is_valid_image_file("Chapter 01\\"));
        assert!(!is_valid_image_file(""));

        // __MACOSX in any case/separator/depth
        assert!(!is_valid_image_file("__MACOSX/01.jpg"));
        assert!(!is_valid_image_file("__macosx\\01.jpg"));
        assert!(!is_valid_image_file("Series/__MACOSX/Ch1/01.png"));

        // Dotfiles and dot-folders
        assert!(!is_valid_image_file(".DS_Store"));
        assert!(!is_valid_image_file("Ch1/._01.jpg"));
        assert!(!is_valid_image_file(".hidden/01.jpg"));
        assert!(!is_valid_image_file("Series/.git/01.png"));

        // Metadata files & non-images
        assert!(!is_valid_image_file("ComicInfo.xml"));
        assert!(!is_valid_image_file("Ch1/comicinfo.XML"));
        assert!(!is_valid_image_file("Thumbs.db"));
        assert!(!is_valid_image_file("Ch1/THUMBS.DB"));
        assert!(!is_valid_image_file("folder.jpg/readme.txt"));
    }

    #[test]
    fn test_cbz_nested_manhwa_archive_with_directories() -> Result<()> {
        let img = image::RgbaImage::new(50, 100);
        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)?;

        let mut zip_buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut zip_buf);
            let options = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);

            // Explicit directory entries (common in local manhwa archives)
            zip.add_directory("Series Name/", options)?;
            zip.add_directory("Series Name/Chapter 1/", options)?;
            zip.add_directory("Series Name/Chapter 1.jpg/", options)?;

            // Nested images out of order
            zip.start_file("Series Name/Chapter 1/10.PNG", options)?;
            zip.write_all(&png_bytes)?;

            zip.start_file("Series Name/Chapter 1/2.png", options)?;
            zip.write_all(&png_bytes)?;

            // Metadata & junk files
            zip.start_file("Series Name/Chapter 1/Thumbs.db", options)?;
            zip.write_all(b"thumbs")?;
            zip.start_file("Series Name/comicinfo.xml", options)?;
            zip.write_all(b"<ComicInfo/>")?;
            zip.start_file("__macosx/Series Name/Chapter 1/._2.png", options)?;
            zip.write_all(b"mac")?;

            zip.finish()?;
        }

        let container = CbzContainer::from_bytes(zip_buf.into_inner())?;
        assert_eq!(container.page_count(), 2);
        assert_eq!(container.page_entries[0], "Series Name/Chapter 1/2.png");
        assert_eq!(container.page_entries[1], "Series Name/Chapter 1/10.PNG");
        Ok(())
    }

    #[test]
    fn test_cbz_extra_compression_codecs_bzip2_and_zstd() -> Result<()> {
        let img = image::RgbaImage::new(32, 48);
        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)?;

        let mut zip_buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut zip_buf);
            let bzip2_opts = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Bzip2);
            zip.start_file("01_bzip2.png", bzip2_opts)?;
            zip.write_all(&png_bytes)?;

            let zstd_opts = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Zstd);
            zip.start_file("02_zstd.png", zstd_opts)?;
            zip.write_all(&png_bytes)?;

            zip.finish()?;
        }

        let container = CbzContainer::from_bytes(zip_buf.into_inner())?;
        assert_eq!(container.page_count(), 2);
        assert_eq!(container.load_page_bytes(0)?, png_bytes);
        assert_eq!(container.load_page_bytes(1)?, png_bytes);
        Ok(())
    }
}
