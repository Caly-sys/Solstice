pub mod mangadex;

use std::collections::HashMap;
use std::sync::Arc;

use crate::types::{ChapterItem, MangaDetail, MangaItem};
pub use mangadex::MangaDexProvider;

/// Abstract source provider trait for online manga repositories.
#[async_trait::async_trait]
pub trait SourceProvider: Send + Sync {
    /// Identifier name of the source (e.g. "mangadex").
    fn name(&self) -> &'static str;

    /// Retrieve top/popular manga for a given page.
    async fn get_popular(&self, page: u32) -> anyhow::Result<Vec<MangaItem>>;

    /// Retrieve newly updated / latest manga for a given page.
    async fn get_latest(&self, page: u32) -> anyhow::Result<Vec<MangaItem>>;

    /// Search manga titles with query string and pagination.
    async fn search(&self, query: &str, page: u32) -> anyhow::Result<Vec<MangaItem>>;

    /// Retrieve full manga detail including metadata and chapters.
    async fn get_manga_details(&self, manga_id: &str) -> anyhow::Result<MangaDetail>;

    /// Retrieve chapters list for a given manga ID and optional language code.
    async fn get_chapters(&self, manga_id: &str, lang: Option<&str>) -> anyhow::Result<Vec<ChapterItem>>;

    /// Retrieve page image URLs for a chapter.
    async fn get_page_urls(&self, chapter_id: &str) -> anyhow::Result<Vec<String>>;
}

/// Registry holding active `SourceProvider` implementations.
#[derive(Clone)]
pub struct SourceRegistry {
    sources: HashMap<String, Arc<dyn SourceProvider>>,
    default_source: String,
}

impl SourceRegistry {
    /// Creates a new `SourceRegistry` pre-populated with MangaDex.
    pub fn new() -> Self {
        let mut registry = Self {
            sources: HashMap::new(),
            default_source: "mangadex".to_string(),
        };
        registry.register(Arc::new(MangaDexProvider::new()));
        registry
    }

    /// Registers a new source provider.
    pub fn register(&mut self, source: Arc<dyn SourceProvider>) {
        self.sources.insert(source.name().to_string(), source);
    }

    /// Retrieves a source provider by name.
    pub fn get(&self, name: &str) -> Option<Arc<dyn SourceProvider>> {
        self.sources.get(name).cloned()
    }

    /// Retrieves the default source provider (MangaDex).
    pub fn default_source(&self) -> Arc<dyn SourceProvider> {
        self.sources
            .get(&self.default_source)
            .cloned()
            .unwrap_or_else(|| Arc::new(MangaDexProvider::new()))
    }

    /// Returns the list of registered source provider names.
    pub fn list_sources(&self) -> Vec<String> {
        self.sources.keys().cloned().collect()
    }
}

impl Default for SourceRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Convenience factory returning the default `SourceProvider` (MangaDex).
pub fn default_source() -> Arc<dyn SourceProvider> {
    Arc::new(MangaDexProvider::new())
}
