pub mod cbz;
pub mod cbr;
pub mod epub_format;
pub mod image_ops;
pub mod pdf_format;
pub mod remote;

pub use remote::RemoteChapterContainer;

use std::path::Path;
use anyhow::Result;
use crate::types::{BookFormat, EpubSpineItem, TocItem};

pub trait BookContainer: Send + Sync {
    /// Return the total number of pages / spine items.
    fn page_count(&self) -> usize;

    /// Load the raw image/content bytes for a specific page index.
    fn load_page_bytes(&self, index: usize) -> Result<Vec<u8>>;

    /// Load the cover image bytes if available.
    fn load_cover_bytes(&self) -> Result<Option<Vec<u8>>>;

    /// Get dimensions (width, height) of a given page.
    fn get_page_dimensions(&self, index: usize) -> Result<(u32, u32)>;

    /// Check if the page is a double-page spread (width > height).
    fn is_spread(&self, index: usize) -> bool {
        if let Ok((w, h)) = self.get_page_dimensions(index) {
            w > h
        } else {
            false
        }
    }

    /// Return table of contents if available.
    fn toc(&self) -> Vec<TocItem> {
        Vec::new()
    }

    /// Whether this book should be rendered as page images (true for CBZ/manga/image-based EPUBs;
    /// false for reflowable text EPUBs).
    fn is_image_based(&self) -> bool {
        true
    }

    /// Return EPUB spine item content if this is an EPUB book.
    fn load_epub_spine(&self, _index: usize) -> Result<EpubSpineItem> {
        anyhow::bail!("This book container does not support EPUB spine loading")
    }
}

pub fn open_book<P: AsRef<Path>>(path: P) -> Result<(Box<dyn BookContainer>, BookFormat)> {
    let path_ref = path.as_ref();
    let format = BookFormat::from_path(path_ref)
        .ok_or_else(|| anyhow::anyhow!("Unsupported book format for {:?}", path_ref))?;

    let container: Box<dyn BookContainer> = match format {
        BookFormat::Cbz => Box::new(cbz::CbzContainer::open(path_ref)?),
        BookFormat::Epub => Box::new(epub_format::EpubBookContainer::open(path_ref)?),
        BookFormat::Cbr => anyhow::bail!("CBR/RAR archives are not yet supported — please convert to CBZ"),
        BookFormat::Pdf => anyhow::bail!("PDF books are not yet supported"),
    };

    Ok((container, format))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn test_unsupported_format() {
        match open_book(Path::new("unknown_file.txt")) {
            Err(e) => assert!(e.to_string().contains("Unsupported book format")),
            Ok(_) => panic!("Expected error for unsupported format"),
        }
    }

    #[test]
    fn test_cbr_container_stub_errors() -> Result<()> {
        let temp = NamedTempFile::new()?;
        let path = temp.path().with_extension("cbr");
        std::fs::copy(temp.path(), &path)?;

        match open_book(&path) {
            Err(e) => assert!(e.to_string().contains("CBR/RAR archives are not yet supported")),
            Ok(_) => panic!("Expected open_book to reject CBR format"),
        }

        let container = cbr::CbrContainer::open(&path)?;
        assert_eq!(container.page_count(), 0);
        assert!(!container.is_spread(0));
        assert!(container.toc().is_empty());

        let err_page = container.load_page_bytes(0).unwrap_err().to_string();
        assert!(err_page.contains("CBR archives require unrar conversion to CBZ; unrar support scheduled for Phase 2"));

        let err_cover = container.load_cover_bytes().unwrap_err().to_string();
        assert!(err_cover.contains("CBR archives require unrar conversion to CBZ; unrar support scheduled for Phase 2"));

        let err_dim = container.get_page_dimensions(0).unwrap_err().to_string();
        assert!(err_dim.contains("CBR archives require unrar conversion to CBZ; unrar support scheduled for Phase 2"));

        let _ = std::fs::remove_file(path);
        Ok(())
    }

    #[test]
    fn test_pdf_container_stub_errors() -> Result<()> {
        let temp = NamedTempFile::new()?;
        let path = temp.path().with_extension("pdf");
        std::fs::copy(temp.path(), &path)?;

        match open_book(&path) {
            Err(e) => assert!(e.to_string().contains("PDF books are not yet supported")),
            Ok(_) => panic!("Expected open_book to reject PDF format"),
        }

        let container = pdf_format::PdfContainer::open(&path)?;
        assert_eq!(container.page_count(), 0);
        assert!(!container.is_spread(0));
        assert!(container.toc().is_empty());

        let err_page = container.load_page_bytes(0).unwrap_err().to_string();
        assert!(err_page.contains("PDF rendering will be available in Phase 2"));

        let err_cover = container.load_cover_bytes().unwrap_err().to_string();
        assert!(err_cover.contains("PDF rendering will be available in Phase 2"));

        let err_dim = container.get_page_dimensions(0).unwrap_err().to_string();
        assert!(err_dim.contains("PDF rendering will be available in Phase 2"));

        let _ = std::fs::remove_file(path);
        Ok(())
    }
}
