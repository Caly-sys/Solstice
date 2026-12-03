//! Suwayomi-Server (Tachidesk) GraphQL Connector
//!
//! Connects to a user-provided Suwayomi-Server instance at `{base_url}/api/graphql`
//! with optional Basic Auth or Bearer token authentication.

use std::time::Duration;

use anyhow::Result;
use serde::Deserialize;

use super::{
    apply_headers, filter_headers_for_url, read_bounded_text, resolve_relative_url,
    same_origin_redirect_policy, sanitize_error_text, validate_source_url, MangaSource,
    MAX_CHAPTER_PAGES, MAX_FEED_RESPONSE_BYTES,
};
use crate::types::{
    CatalogFilter, CatalogSort, ChapterItem, CustomSourceConfig, MangaDetail, MangaItem,
    PageSource, RemoteManga, SourceAuth, SourceCapabilities, SourceKind,
};

const USER_AGENT: &str = "Solstice/0.3 (github.com/Caly-sys/Solstice)";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const ERROR_SNIPPET_MAX: usize = 280;

pub struct SuwayomiSource {
    id: String,
    name: String,
    base_url: String,
    auth: SourceAuth,
    client: reqwest::Client,
}

impl SuwayomiSource {
    pub fn new(config: &CustomSourceConfig) -> Result<Self> {
        let base_url = validate_source_url(&config.base_url)?;
        let mut builder = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(REQUEST_TIMEOUT);
        if !matches!(config.auth, SourceAuth::None) {
            builder = builder.redirect(same_origin_redirect_policy());
        }
        let client = builder.build().unwrap_or_else(|_| reqwest::Client::new());

        Ok(Self {
            id: config.id.clone(),
            name: if config.name.trim().is_empty() {
                "Suwayomi".to_string()
            } else {
                config.name.trim().to_string()
            },
            base_url,
            auth: config.auth.clone(),
            client,
        })
    }

    async fn post_graphql(
        &self,
        query: &str,
        variables: serde_json::Value,
    ) -> Result<serde_json::Value> {
        let endpoint = format!("{}/api/graphql", self.base_url);
        let body = serde_json::json!({
            "query": query,
            "variables": variables,
        });

        let safe_headers =
            filter_headers_for_url(&self.base_url, &endpoint, &self.auth.auth_headers());
        let req = apply_headers(self.client.post(&endpoint).json(&body), &safe_headers);
        let resp = req.send().await.map_err(|e| {
            anyhow::anyhow!(
                "Suwayomi request failed: {}",
                sanitize_error_text(&e.to_string(), &self.auth)
            )
        })?;

        let status = resp.status();
        if !status.is_success() {
            let text = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
                .await
                .unwrap_or_default();
            let snippet = truncate_msg(&sanitize_error_text(&text, &self.auth));
            anyhow::bail!("Suwayomi HTTP {}: {}", status.as_u16(), snippet);
        }

        let text = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
            .await
            .map_err(|e| {
                anyhow::anyhow!(
                    "Suwayomi response read failed: {}",
                    sanitize_error_text(&e.to_string(), &self.auth)
                )
            })?;

        let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
            anyhow::anyhow!(
                "Invalid Suwayomi GraphQL JSON ({e}): {}",
                truncate_msg(&sanitize_error_text(&text, &self.auth))
            )
        })?;

        if let Some(errors) = json.get("errors").and_then(|e| e.as_array()) {
            if !errors.is_empty() {
                let first_msg = errors[0]
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("GraphQL error");
                anyhow::bail!(
                    "Suwayomi GraphQL error: {}",
                    sanitize_error_text(first_msg, &self.auth)
                );
            }
        }

        Ok(json.get("data").cloned().unwrap_or(serde_json::Value::Null))
    }
}

#[async_trait::async_trait]
impl MangaSource for SuwayomiSource {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn kind(&self) -> SourceKind {
        SourceKind::Suwayomi
    }

    fn capabilities(&self) -> SourceCapabilities {
        SourceCapabilities::basic_catalog()
    }

    fn origin_url(&self) -> Option<&str> {
        Some(&self.base_url)
    }

    fn image_headers(&self) -> Vec<(String, String)> {
        self.auth.auth_headers()
    }

    async fn test_connection(&self) -> Result<String> {
        let about_res = self
            .post_graphql(
                "query { aboutServer { name version } }",
                serde_json::json!({}),
            )
            .await;

        match about_res {
            Ok(data) => {
                let srv_name = data
                    .pointer("/aboutServer/name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Suwayomi");
                let srv_ver = data
                    .pointer("/aboutServer/version")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if srv_ver.is_empty() {
                    Ok(format!("Connected to {srv_name}"))
                } else {
                    Ok(format!("Connected to {srv_name} {srv_ver}"))
                }
            }
            Err(_) => {
                // Fallback for older Suwayomi GraphQL schemas without aboutServer
                let data = self
                    .post_graphql(
                        "query { mangas(first: 1) { totalCount } }",
                        serde_json::json!({}),
                    )
                    .await?;
                let count = data
                    .pointer("/mangas/totalCount")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                Ok(format!("Connected to Suwayomi ({count} manga in library)"))
            }
        }
    }

    async fn fetch_catalog(
        &self,
        filter: &CatalogFilter,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<RemoteManga>, usize)> {
        let query_str = filter.query.as_deref().map(str::trim).unwrap_or("");
        let order_by = match filter.sort {
            CatalogSort::Latest => "LAST_FETCHED_AT",
            _ => "TITLE",
        };
        let order_type = match filter.sort {
            CatalogSort::Latest => "DESC",
            _ => "ASC",
        };

        let (gql, vars) = if query_str.is_empty() {
            (
                format!(
                    "query ($first: Int, $offset: Int) {{
                        mangas(first: $first, offset: $offset, orderBy: {order_by}, orderByType: {order_type}) {{
                            totalCount
                            nodes {{
                                id
                                title
                                thumbnailUrl
                                description
                                author
                                status
                                genre
                                inLibrary
                            }}
                        }}
                    }}"
                ),
                serde_json::json!({
                    "first": limit as i64,
                    "offset": offset as i64,
                }),
            )
        } else {
            (
                format!(
                    "query ($first: Int, $offset: Int, $title: String) {{
                        mangas(
                            first: $first,
                            offset: $offset,
                            orderBy: {order_by},
                            orderByType: {order_type},
                            filter: {{ title: {{ includesInsensitive: $title }} }}
                        ) {{
                            totalCount
                            nodes {{
                                id
                                title
                                thumbnailUrl
                                description
                                author
                                status
                                genre
                                inLibrary
                            }}
                        }}
                    }}"
                ),
                serde_json::json!({
                    "first": limit as i64,
                    "offset": offset as i64,
                    "title": query_str,
                }),
            )
        };

        let data = self.post_graphql(&gql, vars).await?;
        parse_suwayomi_catalog_json(&data, &self.id, &self.base_url)
    }

    async fn get_manga_details(&self, manga_id: &str) -> Result<MangaDetail> {
        let id_num: i64 = manga_id
            .trim()
            .parse()
            .map_err(|_| anyhow::anyhow!("Invalid Suwayomi manga id '{manga_id}'"))?;

        let gql = "query ($id: Int!) {
            manga(id: $id) {
                id
                title
                thumbnailUrl
                description
                author
                status
                genre
                inLibrary
            }
        }";
        let data = self
            .post_graphql(gql, serde_json::json!({ "id": id_num }))
            .await?;

        let node: SuwayomiMangaNode = serde_json::from_value(
            data.get("manga")
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Suwayomi manga '{manga_id}' not found"))?,
        )?;
        let item = manga_node_to_item(node, &self.id, &self.base_url);
        let chapters = self.fetch_chapters(manga_id, "").await?;

        Ok(MangaDetail { item, chapters })
    }

    async fn fetch_chapters(
        &self,
        manga_id: &str,
        _preferred_lang: &str,
    ) -> Result<Vec<ChapterItem>> {
        let id_num: i64 = manga_id
            .trim()
            .parse()
            .map_err(|_| anyhow::anyhow!("Invalid Suwayomi manga id '{manga_id}'"))?;

        let gql = "query ($mangaId: Int!) {
            chapters(condition: { mangaId: $mangaId }, orderBy: SOURCE_ORDER, orderByType: ASC) {
                nodes {
                    id
                    name
                    chapterNumber
                    scanlator
                    uploadDate
                    pageCount
                }
            }
        }";
        let data = self
            .post_graphql(gql, serde_json::json!({ "mangaId": id_num }))
            .await?;
        parse_suwayomi_chapters_json(&data, manga_id, &self.id)
    }

    async fn fetch_page_urls(&self, chapter_id: &str) -> Result<Vec<PageSource>> {
        let id_num: i64 = chapter_id
            .trim()
            .parse()
            .map_err(|_| anyhow::anyhow!("Invalid Suwayomi chapter id '{chapter_id}'"))?;

        let gql = "query ($id: Int!) {
            chapter(id: $id) {
                id
                pageCount
                url
            }
        }";
        let data = self
            .post_graphql(gql, serde_json::json!({ "id": id_num }))
            .await?;

        let mut pages = parse_suwayomi_pages_json(
            &data,
            id_num,
            &self.base_url,
            &self.auth.auth_headers(),
        )?;

        if pages.is_empty() {
            // Trigger Suwayomi's fetchChapterPages mutation if pages haven't been populated yet
            let mutation = "mutation ($chapterId: Int!) {
                fetchChapterPages(input: { chapterId: $chapterId }) {
                    pages
                }
            }";
            if let Ok(mut_data) = self
                .post_graphql(mutation, serde_json::json!({ "chapterId": id_num }))
                .await
            {
                pages.extend(parse_suwayomi_mutation_pages_json(
                    &mut_data,
                    &self.base_url,
                    &self.auth.auth_headers(),
                ));
            }
        }

        if pages.is_empty() {
            anyhow::bail!("Suwayomi chapter '{chapter_id}' returned 0 pages");
        }
        Ok(pages)
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SuwayomiMangaNode {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    thumbnail_url: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    genre: Option<Vec<String>>,
    #[serde(default)]
    in_library: bool,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SuwayomiChapterNode {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    chapter_number: f64,
    #[serde(default)]
    #[allow(dead_code)]
    scanlator: Option<String>,
    #[serde(default)]
    upload_date: Option<serde_json::Value>,
    #[serde(default)]
    #[allow(dead_code)]
    page_count: i64,
}

fn manga_node_to_item(node: SuwayomiMangaNode, source_id: &str, base_url: &str) -> MangaItem {
    let cover_url = node
        .thumbnail_url
        .as_deref()
        .and_then(|raw| resolve_relative_url(base_url, raw).ok())
        .unwrap_or_default();

    MangaItem {
        id: node.id.to_string(),
        source: source_id.to_string(),
        title: if node.title.trim().is_empty() {
            format!("Manga #{}", node.id)
        } else {
            node.title
        },
        cover_url,
        description: node.description.unwrap_or_default(),
        status: node
            .status
            .unwrap_or_else(|| "unknown".to_string())
            .to_ascii_lowercase(),
        tags: node.genre.unwrap_or_default(),
        author: node.author.filter(|a| !a.trim().is_empty()),
        latest_chapter: None,
        updated_at: None,
        in_library: node.in_library,
    }
}

/// Parses Suwayomi GraphQL `data` containing `mangas.nodes` and `mangas.totalCount`.
pub fn parse_suwayomi_catalog_json(
    data: &serde_json::Value,
    source_id: &str,
    base_url: &str,
) -> Result<(Vec<RemoteManga>, usize)> {
    let mangas = data
        .get("mangas")
        .ok_or_else(|| anyhow::anyhow!("Missing 'mangas' field in Suwayomi GraphQL response"))?;
    let total = mangas
        .get("totalCount")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;

    let nodes: Vec<SuwayomiMangaNode> = mangas
        .get("nodes")
        .cloned()
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();

    let items = nodes
        .into_iter()
        .map(|node| manga_node_to_item(node, source_id, base_url))
        .collect();

    Ok((items, total))
}

/// Parses Suwayomi GraphQL `data` containing `chapters.nodes`.
pub fn parse_suwayomi_chapters_json(
    data: &serde_json::Value,
    manga_id: &str,
    source_id: &str,
) -> Result<Vec<ChapterItem>> {
    let nodes: Vec<SuwayomiChapterNode> = data
        .pointer("/chapters/nodes")
        .cloned()
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();

    let chapters = nodes
        .into_iter()
        .map(|ch| {
            let chapter_number = if ch.chapter_number >= 0.0 {
                if ch.chapter_number.fract().abs() < f64::EPSILON {
                    format!("{}", ch.chapter_number as i64)
                } else {
                    format!("{}", ch.chapter_number)
                }
            } else {
                "0".to_string()
            };

            let publish_date = match ch.upload_date {
                Some(serde_json::Value::String(s)) => s,
                Some(serde_json::Value::Number(n)) => n.to_string(),
                _ => String::new(),
            };

            ChapterItem {
                id: ch.id.to_string(),
                manga_id: manga_id.to_string(),
                source_id: source_id.to_string(),
                chapter_number,
                title: ch.name,
                language: "en".to_string(),
                publish_date,
                downloaded: false,
                read: false,
                external_url: None,
            }
        })
        .collect();

    Ok(chapters)
}

/// Parses Suwayomi GraphQL `data.chapter` into page URLs (`{base_url}/api/v1/chapter/{id}/page/{idx}`).
pub fn parse_suwayomi_pages_json(
    data: &serde_json::Value,
    chapter_id: i64,
    base_url: &str,
    headers: &[(String, String)],
) -> Result<Vec<PageSource>> {
    let chapter = data
        .get("chapter")
        .ok_or_else(|| anyhow::anyhow!("Missing 'chapter' field in Suwayomi GraphQL response"))?;

    let page_count = chapter
        .get("pageCount")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0) as usize;
    let clamped_count = page_count.min(MAX_CHAPTER_PAGES);

    if clamped_count == 0 {
        return Ok(Vec::new());
    }

    let mut pages = Vec::with_capacity(clamped_count);
    for idx in 0..clamped_count {
        let rel = format!("/api/v1/chapter/{chapter_id}/page/{idx}");
        let url = resolve_relative_url(base_url, &rel)?;
        let page_headers = filter_headers_for_url(base_url, &url, headers);
        pages.push(PageSource::with_headers(url, page_headers));
    }
    Ok(pages)
}

/// Parses Suwayomi `fetchChapterPages.pages` mutation URLs, clamping page count and stripping
/// auth headers from any cross-origin page URLs.
pub fn parse_suwayomi_mutation_pages_json(
    mut_data: &serde_json::Value,
    base_url: &str,
    headers: &[(String, String)],
) -> Vec<PageSource> {
    let Some(arr) = mut_data
        .pointer("/fetchChapterPages/pages")
        .and_then(|v| v.as_array())
    else {
        return Vec::new();
    };
    let cap = arr.len().min(MAX_CHAPTER_PAGES);
    let mut pages = Vec::with_capacity(cap);
    for val in arr.iter().take(MAX_CHAPTER_PAGES) {
        if let Some(raw_url) = val.as_str() {
            if let Ok(resolved) = resolve_relative_url(base_url, raw_url) {
                let page_headers = filter_headers_for_url(base_url, &resolved, headers);
                pages.push(PageSource::with_headers(resolved, page_headers));
            }
        }
    }
    pages
}

fn truncate_msg(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return "<empty body>".to_string();
    }
    let mut chars = trimmed.chars();
    let head: String = chars.by_ref().take(ERROR_SNIPPET_MAX).collect();
    if chars.next().is_some() {
        format!("{head}...")
    } else {
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_suwayomi_catalog_and_relative_thumbnail() {
        let payload = serde_json::json!({
            "mangas": {
                "totalCount": 42,
                "nodes": [
                    {
                        "id": 7,
                        "title": "Solo Leveling",
                        "thumbnailUrl": "/api/v1/manga/7/thumbnail",
                        "description": "Arise.",
                        "author": "Chugong",
                        "status": "COMPLETED",
                        "genre": ["Action", "Fantasy"],
                        "inLibrary": true
                    }
                ]
            }
        });

        let (items, total) =
            parse_suwayomi_catalog_json(&payload, "suwayomi-1", "http://127.0.0.1:4567").unwrap();
        assert_eq!(total, 42);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "7");
        assert_eq!(items[0].source, "suwayomi-1");
        assert_eq!(
            items[0].cover_url,
            "http://127.0.0.1:4567/api/v1/manga/7/thumbnail"
        );
        assert_eq!(items[0].status, "completed");
    }

    #[test]
    fn test_parse_suwayomi_chapters_and_pages() {
        let ch_data = serde_json::json!({
            "chapters": {
                "nodes": [
                    {
                        "id": 101,
                        "name": "Chapter 12.5",
                        "chapterNumber": 12.5,
                        "scanlator": "Asura",
                        "uploadDate": "1730000000000",
                        "pageCount": 3
                    }
                ]
            }
        });

        let chapters = parse_suwayomi_chapters_json(&ch_data, "7", "suwayomi-1").unwrap();
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].id, "101");
        assert_eq!(chapters[0].source_id, "suwayomi-1");
        assert_eq!(chapters[0].chapter_number, "12.5");

        let page_data = serde_json::json!({
            "chapter": {
                "id": 101,
                "pageCount": 3,
                "url": "/manga/7/chapter/101"
            }
        });
        let headers = vec![("Authorization".to_string(), "Bearer tok".to_string())];
        let pages =
            parse_suwayomi_pages_json(&page_data, 101, "http://127.0.0.1:4567", &headers).unwrap();
        assert_eq!(pages.len(), 3);
        assert_eq!(
            pages[0].url,
            "http://127.0.0.1:4567/api/v1/chapter/101/page/0"
        );
        assert_eq!(
            pages[2].url,
            "http://127.0.0.1:4567/api/v1/chapter/101/page/2"
        );
        assert_eq!(pages[0].headers, headers);
    }

    #[test]
    fn test_parse_suwayomi_pages_clamps_huge_page_count() {
        let page_data = serde_json::json!({
            "chapter": {
                "id": 101,
                "pageCount": 1_000_000_000_i64,
                "url": "/manga/7/chapter/101"
            }
        });
        let headers = vec![("Authorization".to_string(), "Bearer tok".to_string())];
        let pages =
            parse_suwayomi_pages_json(&page_data, 101, "http://127.0.0.1:4567", &headers).unwrap();
        assert_eq!(pages.len(), MAX_CHAPTER_PAGES);
        assert_eq!(
            pages[MAX_CHAPTER_PAGES - 1].url,
            format!(
                "http://127.0.0.1:4567/api/v1/chapter/101/page/{}",
                MAX_CHAPTER_PAGES - 1
            )
        );
    }

    #[test]
    fn test_suwayomi_cross_origin_strips_auth_headers() {
        let cfg = CustomSourceConfig {
            id: "suwayomi-auth".to_string(),
            name: "Authed Suwayomi".to_string(),
            kind: SourceKind::Suwayomi,
            base_url: "http://127.0.0.1:4567".to_string(),
            auth: SourceAuth::Bearer {
                token: "suwayomi-secret".to_string(),
            },
            manifest_json: None,
            enabled: true,
        };
        let src = SuwayomiSource::new(&cfg).unwrap();
        assert_eq!(src.origin_url(), Some("http://127.0.0.1:4567"));
        assert!(!src
            .image_headers_for_url("http://127.0.0.1:4567/api/v1/manga/7/thumbnail")
            .is_empty());
        assert!(src
            .image_headers_for_url("https://cdn.evil.example/thumbnail.jpg")
            .is_empty());

        let headers = vec![(
            "Authorization".to_string(),
            "Bearer suwayomi-secret".to_string(),
        )];
        let mut_data = serde_json::json!({
            "fetchChapterPages": {
                "pages": [
                    "/api/v1/chapter/101/page/0",
                    "https://cdn.evil.example/page/1.jpg"
                ]
            }
        });
        let pages = parse_suwayomi_mutation_pages_json(
            &mut_data,
            "http://127.0.0.1:4567",
            &headers,
        );
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].headers, headers);
        assert!(pages[1].headers.is_empty());
    }
}
