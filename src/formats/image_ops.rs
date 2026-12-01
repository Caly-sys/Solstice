use std::io::Cursor;
use std::sync::Arc;

use anyhow::{Context, Result};
use image::{DynamicImage, ImageFormat, ImageReader, RgbImage};

use crate::types::PageTile;

/// Maximum safe single-texture height for GPU/software upload on desktop backends.
pub const MAX_SAFE_TEXTURE_HEIGHT: u32 = 8192;

/// Configuration for automatic white/near-white margin cropping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropConfig {
    /// Pixels with luminance >= this threshold (0..=255) are treated as margin background.
    pub luminance_threshold: u8,
    /// Fraction of pixels in a row/column allowed to be darker than `luminance_threshold`
    /// while still treating the row/column as margin (tolerates scanner dust/noise).
    pub noise_tolerance_ratio: f32,
    /// Padding (in pixels) preserved around the detected content bounding box.
    pub breathing_margin_px: u32,
    /// Minimum ratio (0.0..=1.0) of original width and height that detected content must span;
    /// if the content box is smaller, cropping is aborted to protect blank/minimalist pages.
    pub min_content_ratio: f32,
}

impl Default for CropConfig {
    fn default() -> Self {
        Self {
            luminance_threshold: 245,
            noise_tolerance_ratio: 0.01,
            breathing_margin_px: 3,
            min_content_ratio: 0.10,
        }
    }
}

/// Output of off-UI-thread page preprocessing (auto-crop and/or tall-strip tiling).
#[derive(Debug, Clone)]
pub struct ProcessedPage {
    pub width: u32,
    pub height: u32,
    pub raw_bytes: Vec<u8>,
    pub tiles: Vec<PageTile>,
    pub was_cropped: bool,
}

/// Fast integer Rec. 601 luminance approximation in `0..=255`.
#[inline]
fn pixel_luminance(r: u8, g: u8, b: u8) -> u8 {
    ((77u32 * r as u32 + 150u32 * g as u32 + 29u32 * b as u32) >> 8) as u8
}

/// Detect the content bounding box `(x, y, width, height)` by scanning inward from all
/// four edges of `img`.
///
/// Returns `None` if:
/// - the image has zero width or height,
/// - no content pixels are found (blank page),
/// - the detected content box shrinks below `config.min_content_ratio` of width or height, or
/// - no meaningful margin would be removed after applying `config.breathing_margin_px`.
pub fn detect_content_bounds(img: &RgbImage, config: &CropConfig) -> Option<(u32, u32, u32, u32)> {
    let w = img.width();
    let h = img.height();
    if w == 0 || h == 0 {
        return None;
    }

    let raw = img.as_raw();
    let stride = (w as usize) * 3;
    let threshold = config.luminance_threshold;
    let noise_ratio = config.noise_tolerance_ratio.clamp(0.0, 1.0);
    let max_row_noise = ((w as f32) * noise_ratio).floor() as u32;

    let row_has_content = |y: u32| -> bool {
        let row_start = (y as usize) * stride;
        let mut dark_count: u32 = 0;
        for x in 0..(w as usize) {
            let idx = row_start + x * 3;
            if pixel_luminance(raw[idx], raw[idx + 1], raw[idx + 2]) < threshold {
                dark_count += 1;
                if dark_count > max_row_noise {
                    return true;
                }
            }
        }
        false
    };

    // Scan top-down
    let mut top = None;
    for y in 0..h {
        if row_has_content(y) {
            top = Some(y);
            break;
        }
    }
    let top = top?;

    // Scan bottom-up
    let mut bottom = top;
    for y in (top..h).rev() {
        if row_has_content(y) {
            bottom = y;
            break;
        }
    }

    let band_h = bottom - top + 1;
    let max_col_noise = ((band_h as f32) * noise_ratio).floor() as u32;

    let col_has_content = |x: u32| -> bool {
        let col_offset = (x as usize) * 3;
        let mut dark_count: u32 = 0;
        for y in top..=bottom {
            let idx = (y as usize) * stride + col_offset;
            if pixel_luminance(raw[idx], raw[idx + 1], raw[idx + 2]) < threshold {
                dark_count += 1;
                if dark_count > max_col_noise {
                    return true;
                }
            }
        }
        false
    };

    // Scan left-to-right within the vertical content band
    let mut left = None;
    for x in 0..w {
        if col_has_content(x) {
            left = Some(x);
            break;
        }
    }
    let left = left?;

    // Scan right-to-left within the vertical content band
    let mut right = left;
    for x in (left..w).rev() {
        if col_has_content(x) {
            right = x;
            break;
        }
    }

    // Abort on minimalist/near-blank pages before adding breathing margin
    let raw_content_w = right - left + 1;
    let raw_content_h = bottom - top + 1;
    let min_ratio = config.min_content_ratio.clamp(0.0, 1.0);
    if (raw_content_w as f32) < (w as f32) * min_ratio
        || (raw_content_h as f32) < (h as f32) * min_ratio
    {
        return None;
    }

    // Apply breathing margin clamped to image bounds
    let x0 = left.saturating_sub(config.breathing_margin_px);
    let y0 = top.saturating_sub(config.breathing_margin_px);
    let x1 = right.saturating_add(config.breathing_margin_px).min(w - 1);
    let y1 = bottom.saturating_add(config.breathing_margin_px).min(h - 1);

    let crop_w = x1 - x0 + 1;
    let crop_h = y1 - y0 + 1;

    // Abort if no meaningful margin would be cropped
    if x0 == 0 && y0 == 0 && crop_w == w && crop_h == h {
        return None;
    }

    Some((x0, y0, crop_w, crop_h))
}

/// Automatically crop margins from `img` using `config`.
/// Returns `img` untouched if `detect_content_bounds` returns `None`.
pub fn auto_crop_image(img: DynamicImage, config: &CropConfig) -> DynamicImage {
    let bounds = match &img {
        DynamicImage::ImageRgb8(rgb) => detect_content_bounds(rgb, config),
        _ => {
            let rgb = img.to_rgb8();
            detect_content_bounds(&rgb, config)
        }
    };

    if let Some((x, y, w, h)) = bounds {
        img.crop_imm(x, y, w, h)
    } else {
        img
    }
}

/// Vertically slice an ultra-tall image (e.g. webtoon strip) into tiles whose heights
/// do not exceed `max_tile_height`.
///
/// If `img.height() <= max_tile_height`, returns a single-element `Vec` containing a clone of `img`.
pub fn split_tall_strip(img: &DynamicImage, max_tile_height: u32) -> Vec<DynamicImage> {
    let max_h = if max_tile_height == 0 {
        MAX_SAFE_TEXTURE_HEIGHT
    } else {
        max_tile_height
    };

    let width = img.width();
    let total_height = img.height();

    if total_height <= max_h {
        return vec![img.clone()];
    }

    let tile_count = total_height.div_ceil(max_h) as usize;
    let mut tiles = Vec::with_capacity(tile_count);
    let mut y = 0;
    while y < total_height {
        let tile_h = (total_height - y).min(max_h);
        tiles.push(img.crop_imm(0, y, width, tile_h));
        y += tile_h;
    }
    tiles
}

/// Encode a `DynamicImage` into PNG or JPEG bytes.
/// Uses JPEG when the source format was JPEG or when the image has no alpha channel and wasn't PNG;
/// uses PNG otherwise to preserve transparency and lossless PNG sources.
fn encode_image(img: &DynamicImage, preferred_format: Option<ImageFormat>) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    let use_jpeg = matches!(preferred_format, Some(ImageFormat::Jpeg))
        || (!matches!(preferred_format, Some(ImageFormat::Png)) && !img.color().has_alpha());

    if use_jpeg {
        if let DynamicImage::ImageRgb8(rgb) = img {
            rgb.write_to(&mut Cursor::new(&mut buf), ImageFormat::Jpeg)
                .context("Failed to encode image as JPEG")?;
        } else {
            img.to_rgb8()
                .write_to(&mut Cursor::new(&mut buf), ImageFormat::Jpeg)
                .context("Failed to encode image as JPEG")?;
        }
    } else {
        img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .context("Failed to encode image as PNG")?;
    }

    Ok(buf)
}

/// Combined off-UI-thread helper for preprocessing raw page bytes:
/// - Fast path: if `!auto_crop` and sniffed height <= `max_tile_height`, skips full decode and
///   re-encoding, returning the original bytes and dimensions with empty `tiles`.
/// - Otherwise decodes via `ImageReader::with_guessed_format()`, optionally applies auto-margin
///   cropping, and vertically tiles into `PageTile`s if height exceeds `max_tile_height`.
pub fn process_page_bytes(
    bytes: &[u8],
    auto_crop: bool,
    max_tile_height: u32,
) -> Result<ProcessedPage> {
    process_page_bytes_with_config(bytes, auto_crop, &CropConfig::default(), max_tile_height)
}

/// Same as [`process_page_bytes`], with an explicit [`CropConfig`].
pub fn process_page_bytes_with_config(
    bytes: &[u8],
    auto_crop: bool,
    crop_config: &CropConfig,
    max_tile_height: u32,
) -> Result<ProcessedPage> {
    let max_h = if max_tile_height == 0 {
        MAX_SAFE_TEXTURE_HEIGHT
    } else {
        max_tile_height
    };

    // Fast path: avoid full decode and re-encode when no cropping or tiling is needed
    if !auto_crop {
        if let Ok(reader) = ImageReader::new(Cursor::new(bytes)).with_guessed_format() {
            if let Ok((w, h)) = reader.into_dimensions() {
                if h <= max_h {
                    return Ok(ProcessedPage {
                        width: w,
                        height: h,
                        raw_bytes: bytes.to_vec(),
                        tiles: Vec::new(),
                        was_cropped: false,
                    });
                }
            }
        }
    }

    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .context("Failed to guess image format for page bytes")?;
    let detected_format = reader.format();
    let mut img = reader
        .decode()
        .context("Failed to decode image bytes for page processing")?;

    let mut was_cropped = false;
    if auto_crop {
        let bounds = match &img {
            DynamicImage::ImageRgb8(rgb) => detect_content_bounds(rgb, crop_config),
            _ => {
                let rgb = img.to_rgb8();
                detect_content_bounds(&rgb, crop_config)
            }
        };
        if let Some((x, y, w, h)) = bounds {
            img = img.crop_imm(x, y, w, h);
            was_cropped = true;
        }
    }

    let width = img.width();
    let height = img.height();

    if height > max_h {
        let tile_imgs = split_tall_strip(&img, max_h);
        let mut tiles = Vec::with_capacity(tile_imgs.len());
        for tile_img in tile_imgs {
            let tw = tile_img.width();
            let th = tile_img.height();
            let tile_bytes = encode_image(&tile_img, detected_format)?;
            tiles.push(PageTile {
                width: tw,
                height: th,
                raw_bytes: Arc::new(tile_bytes),
            });
        }

        // Preserve original bytes when uncropped; when cropped and tiled, avoid re-encoding
        // an oversized full-strip texture since callers render from `tiles`.
        let raw_bytes = if was_cropped {
            Vec::new()
        } else {
            bytes.to_vec()
        };

        return Ok(ProcessedPage {
            width,
            height,
            raw_bytes,
            tiles,
            was_cropped,
        });
    }

    let raw_bytes = if was_cropped {
        encode_image(&img, detected_format)?
    } else {
        bytes.to_vec()
    };

    Ok(ProcessedPage {
        width,
        height,
        raw_bytes,
        tiles: Vec::new(),
        was_cropped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn make_white_rgb(w: u32, h: u32) -> RgbImage {
        RgbImage::from_pixel(w, h, Rgb([255, 255, 255]))
    }

    #[test]
    fn test_detect_content_bounds_crops_white_margins() {
        let mut img = make_white_rgb(200, 300);
        // Draw a dark 100x160 content box at (50, 70)
        for y in 70..230 {
            for x in 50..150 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }

        let cfg = CropConfig {
            breathing_margin_px: 3,
            ..CropConfig::default()
        };
        let bounds = detect_content_bounds(&img, &cfg).expect("expected crop bounds");
        assert_eq!(bounds, (47, 67, 106, 166));
    }

    #[test]
    fn test_detect_content_bounds_aborts_on_blank_and_minimalist_pages() {
        let blank = make_white_rgb(200, 300);
        assert_eq!(detect_content_bounds(&blank, &CropConfig::default()), None);

        // Minimalist page with tiny 4x4 mark (< 10% of 200x300)
        let mut minimalist = make_white_rgb(200, 300);
        for y in 148..152 {
            for x in 98..102 {
                minimalist.put_pixel(x, y, Rgb([0, 0, 0]));
            }
        }
        assert_eq!(
            detect_content_bounds(&minimalist, &CropConfig::default()),
            None
        );
    }

    #[test]
    fn test_detect_content_bounds_tolerates_sparse_noise() {
        let mut img = make_white_rgb(200, 200);
        // Single dust pixel in margin (1 / 200 = 0.5% <= 1% tolerance)
        img.put_pixel(5, 5, Rgb([0, 0, 0]));
        // Real content block at (40..160, 40..160)
        for y in 40..160 {
            for x in 40..160 {
                img.put_pixel(x, y, Rgb([30, 30, 30]));
            }
        }

        let bounds = detect_content_bounds(&img, &CropConfig::default())
            .expect("expected crop ignoring single dust pixel");
        assert_eq!(bounds, (37, 37, 126, 126));
    }

    #[test]
    fn test_split_tall_strip() {
        let short = DynamicImage::ImageRgb8(make_white_rgb(100, 500));
        let single = split_tall_strip(&short, 1000);
        assert_eq!(single.len(), 1);
        assert_eq!((single[0].width(), single[0].height()), (100, 500));

        let tall = DynamicImage::ImageRgb8(make_white_rgb(100, 2500));
        let tiles = split_tall_strip(&tall, 1000);
        assert_eq!(tiles.len(), 3);
        assert_eq!(tiles[0].height(), 1000);
        assert_eq!(tiles[1].height(), 1000);
        assert_eq!(tiles[2].height(), 500);
    }

    #[test]
    fn test_process_page_bytes_fast_path_and_tiling() -> Result<()> {
        let mut img = make_white_rgb(100, 250);
        for y in 50..200 {
            for x in 20..80 {
                img.put_pixel(x, y, Rgb([10, 10, 10]));
            }
        }
        let mut png_bytes = Vec::new();
        DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)?;

        // Fast path: no auto-crop, height <= max_tile_height -> original bytes preserved
        let fast = process_page_bytes(&png_bytes, false, 1000)?;
        assert!(!fast.was_cropped);
        assert!(fast.tiles.is_empty());
        assert_eq!((fast.width, fast.height), (100, 250));
        assert_eq!(fast.raw_bytes, png_bytes);

        // Auto-crop path
        let cropped = process_page_bytes(&png_bytes, true, 1000)?;
        assert!(cropped.was_cropped);
        assert!(cropped.tiles.is_empty());
        assert_eq!((cropped.width, cropped.height), (66, 156));

        // Tiling path
        let tiled = process_page_bytes(&png_bytes, false, 100)?;
        assert!(!tiled.was_cropped);
        assert_eq!(tiled.tiles.len(), 3);
        assert_eq!(tiled.tiles[0].height, 100);
        assert_eq!(tiled.tiles[1].height, 100);
        assert_eq!(tiled.tiles[2].height, 50);

        Ok(())
    }
}
