use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use lru::LruCache;

use crate::formats::cbz::MAX_PAGE_BYTES;
use crate::formats::BookContainer;
use crate::types::TocItem;

const MAX_PDF_FILE_BYTES: u64 = 512 * 1024 * 1024;
const PDF_PAGE_CACHE_CAPACITY: usize = 12;
const DEFAULT_RENDER_SCALE: f32 = 2.0;
const MAX_RENDER_EDGE_PX: f32 = 2400.0;
const COVER_MAX_WIDTH_PX: f32 = 420.0;
const COVER_MAX_HEIGHT_PX: f32 = 640.0;
const MAX_COVER_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
struct PdfPageMeta {
    width_px: u32,
    height_px: u32,
    scale: f32,
}

pub struct PdfContainer {
    _path: Option<PathBuf>,
    pdf: Pdf,
    pages_meta: Vec<PdfPageMeta>,
    cache: Mutex<LruCache<usize, Vec<u8>>>,
}

impl PdfContainer {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let p = path.as_ref();
        if !p.exists() {
            anyhow::bail!("PDF file not found: {:?}", p);
        }

        let meta = std::fs::metadata(p)
            .with_context(|| format!("Failed to read metadata for PDF file {:?}", p))?;
        if !meta.is_file() {
            anyhow::bail!("PDF path is not a file: {:?}", p);
        }
        if meta.len() > MAX_PDF_FILE_BYTES {
            anyhow::bail!(
                "PDF file {:?} exceeds maximum supported file size ({} bytes)",
                p,
                MAX_PDF_FILE_BYTES
            );
        }

        let bytes =
            std::fs::read(p).with_context(|| format!("Failed to read PDF file {:?}", p))?;
        Self::from_bytes_with_path(bytes, Some(p.to_path_buf()))
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        Self::from_bytes_with_path(bytes, None)
    }

    fn from_bytes_with_path(bytes: Vec<u8>, path: Option<PathBuf>) -> Result<Self> {
        if bytes.is_empty() {
            anyhow::bail!("Invalid or empty PDF document");
        }
        if bytes.len() as u64 > MAX_PDF_FILE_BYTES {
            anyhow::bail!(
                "PDF document exceeds maximum supported file size ({} bytes)",
                MAX_PDF_FILE_BYTES
            );
        }

        let pdf = Pdf::new(Arc::new(bytes)).map_err(|err| match err {
            LoadPdfError::Decryption(_) => {
                anyhow::anyhow!("Password-protected or encrypted PDF files are not supported")
            }
            LoadPdfError::Invalid => {
                anyhow::anyhow!("Invalid or corrupt PDF file")
            }
        })?;

        let pages = pdf.pages();
        if pages.is_empty() {
            anyhow::bail!("PDF document contains no readable pages");
        }

        let mut pages_meta = Vec::with_capacity(pages.len());
        for page in pages.iter() {
            let (raw_w, raw_h) = page.render_dimensions();
            let scale = compute_render_scale(raw_w, raw_h);
            let w_pts = sanitize_dimension(raw_w);
            let h_pts = sanitize_dimension(raw_h);
            let width_px = ((w_pts * scale) as u16).max(1) as u32;
            let height_px = ((h_pts * scale) as u16).max(1) as u32;
            pages_meta.push(PdfPageMeta {
                width_px,
                height_px,
                scale,
            });
        }

        Ok(Self {
            _path: path,
            pdf,
            pages_meta,
            cache: Mutex::new(LruCache::new(
                NonZeroUsize::new(PDF_PAGE_CACHE_CAPACITY).unwrap(),
            )),
        })
    }

    fn render_page_png(&self, index: usize, scale: f32) -> Result<Vec<u8>> {
        let pages = self.pdf.pages();
        let page = pages.get(index).ok_or_else(|| {
            anyhow::anyhow!("Page index {} out of bounds (total: {})", index, pages.len())
        })?;

        // RenderCache contains Rc<RefCell<...>> (!Send), so keep it scoped to this call.
        let render_cache = RenderCache::new();
        let interpreter_settings = InterpreterSettings::default();
        let render_settings = RenderSettings::default();
        let pixmap_settings = PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        };

        let pixmap = hayro::render(
            page,
            &render_cache,
            &interpreter_settings,
            &render_settings,
            &pixmap_settings,
        );
        let png = pixmap
            .into_png()
            .with_context(|| format!("Failed to encode rendered PDF page #{} as PNG", index + 1))?;

        if png.len() as u64 > MAX_PAGE_BYTES {
            anyhow::bail!(
                "Rendered PDF page #{} exceeds maximum allowed page size ({} bytes)",
                index + 1,
                MAX_PAGE_BYTES
            );
        }

        Ok(png)
    }
}

impl BookContainer for PdfContainer {
    fn page_count(&self) -> usize {
        self.pages_meta.len()
    }

    fn load_page_bytes(&self, index: usize) -> Result<Vec<u8>> {
        let meta = self.pages_meta.get(index).copied().ok_or_else(|| {
            anyhow::anyhow!(
                "Page index {} out of bounds (total: {})",
                index,
                self.pages_meta.len()
            )
        })?;

        {
            let mut cache = self
                .cache
                .lock()
                .map_err(|_| anyhow::anyhow!("PDF page cache mutex was poisoned"))?;
            if let Some(cached) = cache.get(&index) {
                return Ok(cached.clone());
            }
        }

        let png = self.render_page_png(index, meta.scale)?;

        let mut cache = self
            .cache
            .lock()
            .map_err(|_| anyhow::anyhow!("PDF page cache mutex was poisoned"))?;
        cache.put(index, png.clone());
        Ok(png)
    }

    fn load_cover_bytes(&self) -> Result<Option<Vec<u8>>> {
        if self.pages_meta.is_empty() {
            return Ok(None);
        }

        let pages = self.pdf.pages();
        let page0 = match pages.first() {
            Some(page) => page,
            None => return Ok(None),
        };

        let (raw_w, raw_h) = page0.render_dimensions();
        let cover_scale = compute_cover_scale(raw_w, raw_h);
        let png = self.render_page_png(0, cover_scale)?;
        if png.len() > MAX_COVER_BYTES {
            anyhow::bail!(
                "PDF cover image exceeds maximum cover size ({} bytes)",
                MAX_COVER_BYTES
            );
        }

        Ok(Some(png))
    }

    fn get_page_dimensions(&self, index: usize) -> Result<(u32, u32)> {
        let meta = self.pages_meta.get(index).ok_or_else(|| {
            anyhow::anyhow!(
                "Page index {} out of bounds (total: {})",
                index,
                self.pages_meta.len()
            )
        })?;
        Ok((meta.width_px, meta.height_px))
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

fn sanitize_dimension(val: f32) -> f32 {
    if val.is_finite() && val > 0.0 {
        val
    } else {
        1.0
    }
}

fn compute_render_scale(raw_w: f32, raw_h: f32) -> f32 {
    let w = sanitize_dimension(raw_w);
    let h = sanitize_dimension(raw_h);
    let max_edge = w.max(h);
    let min_scale = (1.0 / w).max(1.0 / h);
    let max_u16_scale = (u16::MAX as f32 - 1.0) / max_edge;
    DEFAULT_RENDER_SCALE
        .min(MAX_RENDER_EDGE_PX / max_edge)
        .max(min_scale)
        .min(max_u16_scale)
}

fn compute_cover_scale(raw_w: f32, raw_h: f32) -> f32 {
    let w = sanitize_dimension(raw_w);
    let h = sanitize_dimension(raw_h);
    let max_edge = w.max(h);
    let min_scale = (1.0 / w).max(1.0 / h);
    let max_u16_scale = (u16::MAX as f32 - 1.0) / max_edge;
    (COVER_MAX_WIDTH_PX / w)
        .min(COVER_MAX_HEIGHT_PX / h)
        .min(DEFAULT_RENDER_SCALE)
        .max(min_scale)
        .min(max_u16_scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    fn build_two_page_test_pdf() -> Vec<u8> {
        let stream0 = b"0.2 0.3 0.8 rg 40 40 200 300 re f";
        let stream1 = b"0.8 0.2 0.2 rg 100 100 4000 2000 re f";

        let obj1 = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
        let obj2 = b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_vec();
        let obj3 = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 5 0 R >>".to_vec();
        let obj4 =
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 5000 3000] /Contents 6 0 R >>".to_vec();

        let mut obj5 = format!("<< /Length {} >>\nstream\n", stream0.len()).into_bytes();
        obj5.extend_from_slice(stream0);
        obj5.extend_from_slice(b"\nendstream");

        let mut obj6 = format!("<< /Length {} >>\nstream\n", stream1.len()).into_bytes();
        obj6.extend_from_slice(stream1);
        obj6.extend_from_slice(b"\nendstream");

        let objects = [obj1, obj2, obj3, obj4, obj5, obj6];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::with_capacity(objects.len());

        for (i, body) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            let header = format!("{} 0 obj\n", i + 1);
            pdf.extend_from_slice(header.as_bytes());
            pdf.extend_from_slice(body);
            pdf.extend_from_slice(b"\nendobj\n");
        }

        let xref_offset = pdf.len();
        let mut trailer = format!(
            "xref\n0 {}\n0000000000 65535 f \n",
            objects.len() + 1
        );
        for offset in offsets {
            let _ = writeln!(trailer, "{:010} 00000 n ", offset);
        }
        let _ = write!(
            trailer,
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objects.len() + 1,
            xref_offset
        );
        pdf.extend_from_slice(trailer.as_bytes());
        pdf
    }

    #[test]
    fn test_pdf_renders_pages_dimensions_cover_and_caches() -> Result<()> {
        let pdf_bytes = build_two_page_test_pdf();
        let container = PdfContainer::from_bytes(pdf_bytes)?;

        assert_eq!(container.page_count(), 2);

        // Page 0: 612x792 at 2.0x -> 1224x1584
        let dims0 = container.get_page_dimensions(0)?;
        assert_eq!(dims0, (1224, 1584));
        assert!(!container.is_spread(0));

        // Page 1: 5000x3000 clamped so longest edge <= 2400 -> 2400x1440
        let dims1 = container.get_page_dimensions(1)?;
        assert!(dims1.0.max(dims1.1) <= 2400);
        assert_eq!(dims1, (2400, 1440));
        assert!(container.is_spread(1));

        // Rasterize both pages and verify PNG decoding
        let page0_png = container.load_page_bytes(0)?;
        let decoded0 = image::load_from_memory(&page0_png)?;
        assert_eq!((decoded0.width(), decoded0.height()), dims0);

        // Repeat call hits LRU cache
        let page0_cached = container.load_page_bytes(0)?;
        assert_eq!(page0_cached, page0_png);

        let page1_png = container.load_page_bytes(1)?;
        let decoded1 = image::load_from_memory(&page1_png)?;
        assert_eq!((decoded1.width(), decoded1.height()), dims1);

        // Cover thumbnail fits <= 420x640
        let cover_png = container.load_cover_bytes()?.expect("cover present");
        let cover_img = image::load_from_memory(&cover_png)?;
        assert!(cover_img.width() <= 420 && cover_img.height() <= 640);

        assert!(container.load_page_bytes(2).is_err());
        Ok(())
    }

    #[test]
    fn test_pdf_rejects_empty_and_corrupt_bytes() {
        assert!(PdfContainer::from_bytes(Vec::new()).is_err());
        let err = PdfContainer::from_bytes(b"not a pdf at all".to_vec())
            .err()
            .expect("expected error on corrupt bytes");
        assert!(err.to_string().contains("Invalid or corrupt PDF"));
    }
}
