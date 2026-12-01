use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use anyhow::{Context, Result};
use lru::LruCache;

use crate::formats::BookContainer;
use crate::types::{PageData, ReadingDirection, SpreadMode};

/// Default capacity for the in-memory page LRU cache.
pub const DEFAULT_CACHE_CAPACITY: usize = 16;

/// Pages to display in a viewport based on spread mode and reading direction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpreadPages {
    /// Single page view (portrait page or wide landscape spread).
    Single(usize),
    /// Dual page view: left page index and right page index.
    Double { left: usize, right: usize },
}

impl SpreadPages {
    /// Returns the page indices to display.
    pub fn indices(&self) -> Vec<usize> {
        match *self {
            SpreadPages::Single(idx) => vec![idx],
            SpreadPages::Double { left, right } => vec![left, right],
        }
    }

    /// Primary / anchor page index.
    pub fn current(&self) -> usize {
        match *self {
            SpreadPages::Single(idx) => idx,
            SpreadPages::Double { left, right } => left.min(right),
        }
    }
}

/// Asynchronous sliding-window page pipeline with LRU caching and cancellation tokens.
#[derive(Clone)]
pub struct PagePipeline {
    container: Arc<dyn BookContainer>,
    cache: Arc<tokio::sync::Mutex<LruCache<(usize, bool), PageData>>>,
    epoch: Arc<AtomicU64>,
}

impl PagePipeline {
    /// Create a new `PagePipeline` wrapping a `BookContainer`.
    pub fn new(container: Arc<dyn BookContainer>) -> Self {
        Self::with_capacity(container, DEFAULT_CACHE_CAPACITY)
    }

    /// Create a new `PagePipeline` with a specified LRU cache capacity.
    pub fn with_capacity(container: Arc<dyn BookContainer>, capacity: usize) -> Self {
        let cap = NonZeroUsize::new(capacity.max(1))
            .unwrap_or_else(|| NonZeroUsize::new(16).expect("16 is non-zero"));

        Self {
            container,
            cache: Arc::new(tokio::sync::Mutex::new(LruCache::new(cap))),
            epoch: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Return cached page data (uncropped) if available, without blocking.
    pub fn get_cached_page(&self, index: usize) -> Option<PageData> {
        self.get_cached_page_with_crop(index, false)
    }

    /// Return cached page data for `(index, auto_crop)` if available, without blocking.
    pub fn get_cached_page_with_crop(&self, index: usize, auto_crop: bool) -> Option<PageData> {
        self.cache
            .try_lock()
            .ok()
            .and_then(|mut guard| guard.get(&(index, auto_crop)).cloned())
    }

    /// Return cached page data awaiting the cache lock if needed.
    pub async fn get_cached_page_async(&self, index: usize) -> Option<PageData> {
        let mut guard = self.cache.lock().await;
        guard.get(&(index, false)).cloned()
    }

    /// Check if a page index is currently cached without mutating LRU order.
    pub fn is_cached(&self, index: usize) -> bool {
        self.cache
            .try_lock()
            .map(|guard| guard.peek(&(index, false)).is_some())
            .unwrap_or(false)
    }

    /// Return current number of cached pages.
    pub fn cached_count(&self) -> usize {
        self.cache.try_lock().map(|guard| guard.len()).unwrap_or(0)
    }

    /// Load and decode a page (without auto-crop).
    pub async fn load_page(&self, index: usize) -> Result<PageData> {
        self.load_page_with_crop(index, false).await
    }

    /// Load, optionally auto-crop, and tile-split a page off the UI thread.
    pub async fn load_page_with_crop(&self, index: usize, auto_crop: bool) -> Result<PageData> {
        // Fast path: check if page is already cached for this crop mode
        {
            let mut guard = self.cache.lock().await;
            if let Some(page) = guard.get(&(index, auto_crop)) {
                return Ok(page.clone());
            }
        }

        // Slow path: decode + process via background blocking worker
        let container = Arc::clone(&self.container);
        let page_data = tokio::task::spawn_blocking(move || {
            Self::decode_page_from_container(&*container, index, auto_crop)
        })
        .await
        .map_err(|e| anyhow::anyhow!("Background decode task join error for page {index}: {e}"))??;

        // Store into cache
        {
            let mut guard = self.cache.lock().await;
            guard.put((index, auto_crop), page_data.clone());
        }

        Ok(page_data)
    }

    /// Request sliding-window pre-fetch in background around `current_page` (uncropped).
    pub fn request_window_prefetch(&self, current_page: usize) {
        self.request_window_prefetch_with_crop(current_page, false);
    }

    /// Request sliding-window pre-fetch in background around `current_page` with crop mode.
    ///
    /// Window: `[current.saturating_sub(2) ..= (current + 3).min(total.saturating_sub(1))]`.
    /// Rapid page turns invalidate older pre-fetch jobs via atomic epoch tokens.
    pub fn request_window_prefetch_with_crop(&self, current_page: usize, auto_crop: bool) {
        let total = self.container.page_count();
        if total == 0 {
            return;
        }

        // Invalidate in-flight tasks by incrementing generation epoch
        let task_epoch = self.epoch.fetch_add(1, Ordering::SeqCst) + 1;

        let this = self.clone();
        let fut = async move {
            this.run_prefetch(task_epoch, current_page, auto_crop).await;
        };

        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(fut);
        } else {
            // Fallback for execution outside active tokio runtime context
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    rt.block_on(fut);
                }
            });
        }
    }

    /// Async version of sliding-window prefetch, awaits until the current prefetch finishes or cancels.
    pub async fn prefetch_window_async(&self, current_page: usize) {
        let total = self.container.page_count();
        if total == 0 {
            return;
        }

        let task_epoch = self.epoch.fetch_add(1, Ordering::SeqCst) + 1;
        self.run_prefetch(task_epoch, current_page, false).await;
    }

    /// Execute the prefetch loop for the given epoch and current page index.
    async fn run_prefetch(&self, task_epoch: u64, current_page: usize, auto_crop: bool) {
        let total = self.container.page_count();
        if total == 0 {
            return;
        }

        let start = current_page.saturating_sub(2);
        let end = (current_page + 3).min(total.saturating_sub(1));

        // Prioritized order: current page, then forward neighbors, then backward neighbors
        let mut queue = Vec::with_capacity((end - start) + 1);
        if current_page >= start && current_page <= end {
            queue.push(current_page);
        }
        for p in (current_page + 1)..=end {
            if !queue.contains(&p) {
                queue.push(p);
            }
        }
        for p in (start..current_page).rev() {
            if !queue.contains(&p) {
                queue.push(p);
            }
        }

        for idx in queue {
            // Check cancellation before decoding
            if self.epoch.load(Ordering::SeqCst) != task_epoch {
                return;
            }

            // Skip if already in cache
            {
                let guard = self.cache.lock().await;
                if guard.peek(&(idx, auto_crop)).is_some() {
                    continue;
                }
            }

            let container = Arc::clone(&self.container);
            let decode_res = tokio::task::spawn_blocking(move || {
                Self::decode_page_from_container(&*container, idx, auto_crop)
            })
            .await;

            // Check cancellation after decode completed
            if self.epoch.load(Ordering::SeqCst) != task_epoch {
                return;
            }

            if let Ok(Ok(page_data)) = decode_res {
                let mut guard = self.cache.lock().await;
                guard.put((idx, auto_crop), page_data);
            }
        }
    }

    /// Check if a given page is a double-page spread (width > height).
    pub fn is_page_spread(&self, index: usize) -> bool {
        // Check cache first
        if let Ok(guard) = self.cache.try_lock() {
            if let Some(page) = guard.peek(&(index, false)).or_else(|| guard.peek(&(index, true))) {
                return page.is_spread;
            }
        }

        // Check container
        self.container.is_spread(index)
    }

    /// Calculate pages to display for `current_page` under given spread mode and reading direction.
    pub fn calculate_spread_pages(
        &self,
        current_page: usize,
        spread_mode: SpreadMode,
        reading_direction: ReadingDirection,
    ) -> SpreadPages {
        let total = self.container.page_count();
        if total == 0 || current_page >= total {
            return SpreadPages::Single(current_page);
        }

        // Single mode always displays one page
        if spread_mode == SpreadMode::Single {
            return SpreadPages::Single(current_page);
        }

        // If current page is a wide spread (width > height), display as a single spread
        if self.is_page_spread(current_page) {
            return SpreadPages::Single(current_page);
        }

        let next_page = current_page + 1;
        if next_page >= total {
            return SpreadPages::Single(current_page);
        }

        // In AutoSpread, if next page is wide spread, do not pair
        if spread_mode == SpreadMode::AutoSpread && self.is_page_spread(next_page) {
            return SpreadPages::Single(current_page);
        }

        // Double mode: pair current and next page
        match reading_direction {
            ReadingDirection::RightToLeft => {
                // Manga / RTL: Right side is current (first), Left side is next (second)
                SpreadPages::Double {
                    left: next_page,
                    right: current_page,
                }
            }
            ReadingDirection::LeftToRight => {
                // Western comics / LTR: Left side is current (first), Right side is next (second)
                SpreadPages::Double {
                    left: current_page,
                    right: next_page,
                }
            }
        }
    }

    /// Ergonomic alias for calculate_spread_pages.
    pub fn get_spread_pair(
        &self,
        current_page: usize,
        spread_mode: SpreadMode,
        reading_direction: ReadingDirection,
    ) -> SpreadPages {
        self.calculate_spread_pages(current_page, spread_mode, reading_direction)
    }

    /// Invalidate in-flight prefetch tasks and clear LRU cache.
    pub fn clear_cache(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.cache.try_lock() {
            guard.clear();
        }
    }

    /// Async cache clear.
    pub async fn clear_cache_async(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        let mut guard = self.cache.lock().await;
        guard.clear();
    }

    /// Current epoch generation number.
    pub fn current_epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    /// Helper to decode, optionally auto-crop, and vertically tile tall strips off the UI thread.
    pub fn decode_page_from_container(
        container: &dyn BookContainer,
        index: usize,
        auto_crop: bool,
    ) -> Result<PageData> {
        let bytes = container
            .load_page_bytes(index)
            .with_context(|| format!("Failed to load raw page bytes for page {index}"))?;

        if let Ok(processed) = crate::formats::image_ops::process_page_bytes(
            &bytes,
            auto_crop,
            crate::formats::image_ops::MAX_SAFE_TEXTURE_HEIGHT,
        ) {
            let mut page = PageData::new(
                index,
                processed.width,
                processed.height,
                processed.raw_bytes,
            );
            page.auto_cropped = auto_crop;
            page.tiles = processed.tiles;
            return Ok(page);
        }

        let (width, height) = match container.get_page_dimensions(index) {
            Ok((w, h)) if w > 0 && h > 0 => (w, h),
            _ => Self::sniff_dimensions(&bytes).unwrap_or((800, 1200)),
        };

        let mut page = PageData::new(index, width, height, bytes);
        page.auto_cropped = auto_crop;
        Ok(page)
    }

    /// Fast image header sniffing to determine width and height without full raster decoding.
    fn sniff_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
        if let Ok(reader) = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format() {
            if let Ok(dims) = reader.into_dimensions() {
                return Some(dims);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use crate::types::{EpubSpineItem, TocItem};

    /// Generates a valid test PNG in memory with specified dimensions and fill color.
    fn make_test_png(width: u32, height: u32, color: [u8; 3]) -> Vec<u8> {
        let mut img = image::RgbImage::new(width, height);
        for pixel in img.pixels_mut() {
            *pixel = image::Rgb(color);
        }
        let mut buf = Vec::new();
        img.write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("Failed to write test PNG");
        buf
    }

    /// Mock BookContainer for unit testing.
    struct MockContainer {
        pages: Vec<(u32, u32, Vec<u8>)>,
    }

    impl MockContainer {
        fn new(specs: Vec<(u32, u32, [u8; 3])>) -> Self {
            let pages = specs
                .into_iter()
                .map(|(w, h, c)| (w, h, make_test_png(w, h, c)))
                .collect();
            Self { pages }
        }
    }

    impl BookContainer for MockContainer {
        fn page_count(&self) -> usize {
            self.pages.len()
        }

        fn load_page_bytes(&self, index: usize) -> Result<Vec<u8>> {
            self.pages
                .get(index)
                .map(|(_, _, bytes)| bytes.clone())
                .ok_or_else(|| anyhow::anyhow!("Page index out of bounds: {index}"))
        }

        fn load_cover_bytes(&self) -> Result<Option<Vec<u8>>> {
            Ok(self.pages.first().map(|(_, _, bytes)| bytes.clone()))
        }

        fn get_page_dimensions(&self, index: usize) -> Result<(u32, u32)> {
            self.pages
                .get(index)
                .map(|(w, h, _)| (*w, *h))
                .ok_or_else(|| anyhow::anyhow!("Page index out of bounds: {index}"))
        }

        fn toc(&self) -> Vec<TocItem> {
            Vec::new()
        }

        fn load_epub_spine(&self, _index: usize) -> Result<EpubSpineItem> {
            anyhow::bail!("Mock container does not support epub spine")
        }
    }

    fn sample_specs() -> Vec<(u32, u32, [u8; 3])> {
        vec![
            (600, 900, [255, 0, 0]),    // Page 0: Portrait
            (600, 900, [0, 255, 0]),    // Page 1: Portrait
            (1800, 900, [0, 0, 255]),   // Page 2: Landscape / Wide spread (width > height)
            (600, 900, [255, 255, 0]),  // Page 3: Portrait
            (600, 900, [255, 0, 255]),  // Page 4: Portrait
            (600, 900, [0, 255, 255]),  // Page 5: Portrait
            (600, 900, [128, 128, 128]),// Page 6: Portrait
            (600, 900, [50, 50, 50]),   // Page 7: Portrait
        ]
    }

    #[tokio::test]
    async fn test_load_page_and_caching() {
        let container = Arc::new(MockContainer::new(sample_specs()));
        let pipeline = PagePipeline::new(container);

        assert_eq!(pipeline.cached_count(), 0);
        assert!(!pipeline.is_cached(0));

        let page0 = pipeline.load_page(0).await.expect("Failed to load page 0");
        assert_eq!(page0.page_index, 0);
        assert_eq!(page0.width, 600);
        assert_eq!(page0.height, 900);
        assert!(!page0.is_spread);

        // Verify it is cached
        assert_eq!(pipeline.cached_count(), 1);
        assert!(pipeline.is_cached(0));

        let cached = pipeline.get_cached_page(0).expect("Should find page 0 in cache");
        assert_eq!(cached.page_index, 0);
        assert_eq!(cached.width, 600);
    }

    #[tokio::test]
    async fn test_spread_detection() {
        let container = Arc::new(MockContainer::new(sample_specs()));
        let pipeline = PagePipeline::new(container);

        // Page 0: 600x900 -> not spread
        assert!(!pipeline.is_page_spread(0));
        // Page 2: 1800x900 -> spread
        assert!(pipeline.is_page_spread(2));
    }

    #[test]
    fn test_spread_pair_calculations() {
        let container = Arc::new(MockContainer::new(sample_specs()));
        let pipeline = PagePipeline::new(container);

        // 1. Single mode
        let single = pipeline.calculate_spread_pages(0, SpreadMode::Single, ReadingDirection::RightToLeft);
        assert_eq!(single, SpreadPages::Single(0));

        // 2. Wide page (Page 2) under Double mode -> displays as single spread
        let wide = pipeline.calculate_spread_pages(2, SpreadMode::Double, ReadingDirection::RightToLeft);
        assert_eq!(wide, SpreadPages::Single(2));

        // 3. Double mode Manga (RTL): Right is current (0), Left is next (1)
        let rtl_double = pipeline.calculate_spread_pages(0, SpreadMode::Double, ReadingDirection::RightToLeft);
        assert_eq!(
            rtl_double,
            SpreadPages::Double {
                left: 1,
                right: 0,
            }
        );

        // 4. Double mode Western (LTR): Left is current (0), Right is next (1)
        let ltr_double = pipeline.calculate_spread_pages(0, SpreadMode::Double, ReadingDirection::LeftToRight);
        assert_eq!(
            ltr_double,
            SpreadPages::Double {
                left: 0,
                right: 1,
            }
        );

        // 5. AutoSpread: Page 1 next page is Page 2 (which is wide) -> should not pair
        let auto_spread = pipeline.calculate_spread_pages(1, SpreadMode::AutoSpread, ReadingDirection::RightToLeft);
        assert_eq!(auto_spread, SpreadPages::Single(1));

        // 6. Last page (Page 7) has no next page -> Single
        let last_page = pipeline.calculate_spread_pages(7, SpreadMode::Double, ReadingDirection::RightToLeft);
        assert_eq!(last_page, SpreadPages::Single(7));
    }

    #[tokio::test]
    async fn test_sliding_window_prefetch() {
        let container = Arc::new(MockContainer::new(sample_specs()));
        let pipeline = PagePipeline::new(container);

        // Request prefetch around current_page = 3
        // Window: [3 - 2 = 1 ..= min(3 + 3, 7) = 6] -> pages 1, 2, 3, 4, 5, 6
        pipeline.prefetch_window_async(3).await;

        assert!(!pipeline.is_cached(0), "Page 0 should not be in window");
        assert!(pipeline.is_cached(1), "Page 1 should be cached");
        assert!(pipeline.is_cached(2), "Page 2 should be cached");
        assert!(pipeline.is_cached(3), "Page 3 should be cached");
        assert!(pipeline.is_cached(4), "Page 4 should be cached");
        assert!(pipeline.is_cached(5), "Page 5 should be cached");
        assert!(pipeline.is_cached(6), "Page 6 should be cached");
        assert!(!pipeline.is_cached(7), "Page 7 should not be in window");
    }

    #[tokio::test]
    async fn test_cancellation_epoch_advance() {
        let container = Arc::new(MockContainer::new(sample_specs()));
        let pipeline = PagePipeline::new(container);

        let ep0 = pipeline.current_epoch();
        assert_eq!(ep0, 0);

        pipeline.request_window_prefetch(2);
        let ep1 = pipeline.current_epoch();
        assert_eq!(ep1, 1);

        // Rapid turn: request again
        pipeline.request_window_prefetch(5);
        let ep2 = pipeline.current_epoch();
        assert_eq!(ep2, 2);

        // Invalidate completely
        pipeline.clear_cache();
        let ep3 = pipeline.current_epoch();
        assert_eq!(ep3, 3);
        assert_eq!(pipeline.cached_count(), 0);
    }
}
