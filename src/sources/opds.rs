//! OPDS 1.2 (Atom XML + OPDS-PSE) and OPDS 2.0 (JSON) Connector
//!
//! Supports Komga, Kavita, Calibre-Web, Ubooquity, and Suwayomi OPDS feeds
//! with optional Basic Auth or API Key headers.

use std::num::NonZeroUsize;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Result;

use super::{
    apply_headers, filter_headers_for_url, read_bounded_text, resolve_relative_url,
    same_origin_redirect_policy, sanitize_error_text, validate_source_url, MangaSource,
    MAX_CHAPTER_PAGES, MAX_FEED_RESPONSE_BYTES,
};
use crate::types::{
    CatalogFilter, ChapterItem, CustomSourceConfig, MangaDetail, MangaItem, PageSource,
    RemoteManga, SourceAuth, SourceCapabilities, SourceKind,
};

const USER_AGENT: &str = "Solstice/0.3 (github.com/Caly-sys/Solstice)";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const ENTRY_CACHE_CAPACITY: usize = 512;

pub struct OpdsSource {
    id: String,
    name: String,
    base_url: String,
    auth: SourceAuth,
    client: reqwest::Client,
    entry_cache: Mutex<lru::LruCache<String, ParsedOpdsEntry>>,
}

impl OpdsSource {
    pub fn new(config: &CustomSourceConfig) -> Result<Self> {
        let base_url = validate_source_url(&config.base_url)?;
        let mut builder = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(REQUEST_TIMEOUT);
        if !matches!(config.auth, SourceAuth::None) {
            builder = builder.redirect(same_origin_redirect_policy());
        }
        let client = builder.build().unwrap_or_else(|_| reqwest::Client::new());

        let cap = NonZeroUsize::new(ENTRY_CACHE_CAPACITY).expect("non-zero cache capacity");

        Ok(Self {
            id: config.id.clone(),
            name: if config.name.trim().is_empty() {
                "OPDS Feed".to_string()
            } else {
                config.name.trim().to_string()
            },
            base_url,
            auth: config.auth.clone(),
            client,
            entry_cache: Mutex::new(lru::LruCache::new(cap)),
        })
    }

    fn cache_entry(&self, entry: &ParsedOpdsEntry) {
        if let Ok(mut cache) = self.entry_cache.lock() {
            cache.put(entry.item.id.clone(), entry.clone());
        }
    }

    fn cache_entries(&self, entries: &[ParsedOpdsEntry]) {
        if let Ok(mut cache) = self.entry_cache.lock() {
            for entry in entries {
                cache.put(entry.item.id.clone(), entry.clone());
            }
        }
    }

    fn get_cached_entry(&self, manga_id: &str) -> Option<ParsedOpdsEntry> {
        self.entry_cache
            .lock()
            .ok()
            .and_then(|mut cache| cache.get(manga_id).cloned())
    }

    async fn fetch_feed_raw(&self, url: &str) -> Result<(bool, String)> {
        let safe_headers = filter_headers_for_url(&self.base_url, url, &self.auth.auth_headers());
        let req = apply_headers(self.client.get(url), &safe_headers);
        let resp = req.send().await.map_err(|e| {
            anyhow::anyhow!(
                "OPDS request failed: {}",
                sanitize_error_text(&e.to_string(), &self.auth)
            )
        })?;
        let status = resp.status();
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !status.is_success() {
            let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
                .await
                .unwrap_or_default();
            anyhow::bail!(
                "OPDS HTTP {}: {}",
                status.as_u16(),
                sanitize_error_text(&body, &self.auth)
                    .chars()
                    .take(240)
                    .collect::<String>()
            );
        }
        let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
            .await
            .map_err(|e| {
                anyhow::anyhow!(
                    "OPDS response read failed: {}",
                    sanitize_error_text(&e.to_string(), &self.auth)
                )
            })?;
        let is_opds2 = content_type.contains("opds+json")
            || content_type.contains("application/json")
            || body.trim_start().starts_with('{');
        Ok((is_opds2, body))
    }

    async fn fetch_parsed_feed(&self, url: &str) -> Result<ParsedOpdsFeed> {
        let (is_opds2, body) = self.fetch_feed_raw(url).await?;
        if is_opds2 {
            parse_opds2_feed(&body, &self.id, url)
        } else {
            parse_opds1_feed(&body, &self.id, url)
        }
    }
}

#[async_trait::async_trait]
impl MangaSource for OpdsSource {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn kind(&self) -> SourceKind {
        SourceKind::Opds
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
        let (is_opds2, body) = self.fetch_feed_raw(&self.base_url).await?;
        if is_opds2 {
            let parsed = parse_opds2_feed(&body, &self.id, &self.base_url)?;
            Ok(format!(
                "OPDS 2.0: {} ({} items)",
                parsed.title,
                parsed.items.len()
            ))
        } else {
            let parsed = parse_opds1_feed(&body, &self.id, &self.base_url)?;
            Ok(format!(
                "OPDS 1.2: {} ({} entries)",
                parsed.title,
                parsed.items.len()
            ))
        }
    }

    async fn fetch_catalog(
        &self,
        filter: &CatalogFilter,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<RemoteManga>, usize)> {
        let root_feed = self.fetch_parsed_feed(&self.base_url).await?;
        let query = filter.query.as_deref().map(str::trim).unwrap_or("");

        // If a query is given and the feed advertises an OpenSearch / search template, use it
        let (mut active_feed, used_server_search) = if !query.is_empty() {
            if let Some(ref search_tmpl) = root_feed.search_template {
                let encoded_q = percent_encode(query);
                let search_url = search_tmpl
                    .replace("{searchTerms}", &encoded_q)
                    .replace("%7BsearchTerms%7D", &encoded_q)
                    .replace("%7bsearchTerms%7d", &encoded_q);
                let resolved = resolve_relative_url(&self.base_url, &search_url)?;
                (self.fetch_parsed_feed(&resolved).await?, true)
            } else {
                (root_feed, false)
            }
        } else {
            (root_feed, false)
        };

        // Follow `next` links cleanly for offset pagination if needed
        let mut guard = 0usize;
        while active_feed.items.len() < offset + limit && guard < 4 {
            let Some(ref next_url) = active_feed.next_url else {
                break;
            };
            let next_feed = self.fetch_parsed_feed(next_url).await?;
            if next_feed.items.is_empty() {
                break;
            }
            active_feed.next_url = next_feed.next_url;
            active_feed.items.extend(next_feed.items);
            guard += 1;
        }

        let mut items: Vec<MangaItem> = active_feed
            .items
            .into_iter()
            .filter(|entry| {
                if query.is_empty() || used_server_search {
                    true
                } else {
                    entry
                        .item
                        .title
                        .to_ascii_lowercase()
                        .contains(&query.to_ascii_lowercase())
                }
            })
            .map(|entry| {
                self.cache_entry(&entry);
                entry.item
            })
            .collect();

        let total = if active_feed.next_url.is_some() {
            items.len() + limit
        } else {
            items.len()
        };

        let sliced = if offset < items.len() {
            items.drain(offset..).take(limit).collect()
        } else {
            Vec::new()
        };

        Ok((sliced, total))
    }

    async fn get_manga_details(&self, manga_id: &str) -> Result<MangaDetail> {
        if let Some(entry) = self.get_cached_entry(manga_id) {
            let chapters = if let Some(ref sub_url) = entry.subsection_url {
                let sub_feed = self.fetch_parsed_feed(sub_url).await?;
                entries_to_chapters(&sub_feed.items, manga_id, &self.id)
            } else {
                entries_to_chapters(std::slice::from_ref(&entry), manga_id, &self.id)
            };
            return Ok(MangaDetail {
                item: entry.item,
                chapters,
            });
        }

        // Check whether manga_id is a subsection URL or an entry ID in the root feed
        let root_feed = self.fetch_parsed_feed(&self.base_url).await?;
        self.cache_entries(&root_feed.items);
        if let Some(entry) = root_feed.items.iter().find(|e| e.item.id == manga_id) {
            let chapters = if let Some(ref sub_url) = entry.subsection_url {
                let sub_feed = self.fetch_parsed_feed(sub_url).await?;
                entries_to_chapters(&sub_feed.items, manga_id, &self.id)
            } else {
                entries_to_chapters(std::slice::from_ref(entry), manga_id, &self.id)
            };
            return Ok(MangaDetail {
                item: entry.item.clone(),
                chapters,
            });
        }

        // If manga_id itself is a resolvable OPDS feed URL (nested navigation)
        if let Ok(feed_url) = resolve_relative_url(&self.base_url, manga_id) {
            let feed = self.fetch_parsed_feed(&feed_url).await?;
            let item = MangaItem {
                id: manga_id.to_string(),
                source: self.id.clone(),
                title: feed.title.clone(),
                cover_url: feed
                    .items
                    .first()
                    .map(|e| e.item.cover_url.clone())
                    .unwrap_or_default(),
                description: String::new(),
                status: "unknown".to_string(),
                tags: Vec::new(),
                author: None,
                latest_chapter: None,
                updated_at: None,
                in_library: false,
            };
            let chapters = entries_to_chapters(&feed.items, manga_id, &self.id);
            return Ok(MangaDetail { item, chapters });
        }

        anyhow::bail!("OPDS series '{manga_id}' not found")
    }

    async fn fetch_chapters(
        &self,
        manga_id: &str,
        _preferred_lang: &str,
    ) -> Result<Vec<ChapterItem>> {
        let detail = self.get_manga_details(manga_id).await?;
        Ok(detail.chapters)
    }

    async fn fetch_page_urls(&self, chapter_id: &str) -> Result<Vec<PageSource>> {
        let headers = self.auth.auth_headers();
        if let Some(rest) = chapter_id.strip_prefix("pse|") {
            let mut parts = rest.splitn(2, '|');
            let count: usize = parts
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let template = parts.next().unwrap_or("");
            return expand_opds_pse_pages(template, count, &self.base_url, &headers);
        }

        if let Some(acq_url) = chapter_id.strip_prefix("acq|") {
            anyhow::bail!(
                "This OPDS entry provides a downloadable archive ({acq_url}) without OPDS-PSE page streaming."
            );
        }

        // Fallback: treat chapter_id as a direct feed/image URL if valid
        if let Ok(resolved) = resolve_relative_url(&self.base_url, chapter_id) {
            let safe_headers = filter_headers_for_url(&self.base_url, &resolved, &headers);
            return Ok(vec![PageSource::with_headers(resolved, safe_headers)]);
        }

        anyhow::bail!("Unsupported OPDS chapter reference '{chapter_id}'")
    }
}

#[derive(Debug, Clone)]
pub struct ParsedOpdsEntry {
    pub item: MangaItem,
    pub subsection_url: Option<String>,
    pub pse_template: Option<String>,
    pub pse_count: usize,
    pub acquisition_url: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedOpdsFeed {
    pub title: String,
    pub items: Vec<ParsedOpdsEntry>,
    pub next_url: Option<String>,
    pub search_template: Option<String>,
}

fn entries_to_chapters(
    entries: &[ParsedOpdsEntry],
    manga_id: &str,
    source_id: &str,
) -> Vec<ChapterItem> {
    let mut chapters = Vec::new();
    for (idx, entry) in entries.iter().enumerate() {
        let ch_id = if let Some(ref tmpl) = entry.pse_template {
            format!("pse|{}|{}", entry.pse_count, tmpl)
        } else if let Some(ref acq) = entry.acquisition_url {
            format!("acq|{acq}")
        } else {
            continue;
        };

        chapters.push(ChapterItem {
            id: ch_id,
            manga_id: manga_id.to_string(),
            source_id: source_id.to_string(),
            chapter_number: format!("{}", idx + 1),
            title: entry.item.title.clone(),
            language: "en".to_string(),
            publish_date: entry.item.updated_at.clone().unwrap_or_default(),
            downloaded: false,
            read: false,
            external_url: None,
        });
    }
    chapters
}

/// Expands an OPDS-PSE `{pageNumber}` template across `0..count` into `Vec<PageSource>`.
pub fn expand_opds_pse_pages(
    template: &str,
    count: usize,
    base_url: &str,
    headers: &[(String, String)],
) -> Result<Vec<PageSource>> {
    let clamped_count = count.min(MAX_CHAPTER_PAGES);
    if clamped_count == 0 || template.trim().is_empty() {
        anyhow::bail!("OPDS-PSE chapter has 0 pages");
    }
    let mut pages = Vec::with_capacity(clamped_count);
    for page_num in 0..clamped_count {
        let num_str = page_num.to_string();
        let expanded = template
            .replace("{pageNumber}", &num_str)
            .replace("%7BpageNumber%7D", &num_str)
            .replace("%7bpageNumber%7d", &num_str);
        let resolved = resolve_relative_url(base_url, &expanded)?;
        let page_headers = filter_headers_for_url(base_url, &resolved, headers);
        pages.push(PageSource::with_headers(resolved, page_headers));
    }
    Ok(pages)
}

/// Parses an OPDS 1.2 Atom XML feed (including OPDS-PSE `pse:count` page-streaming links).
pub fn parse_opds1_feed(xml: &str, source_id: &str, feed_url: &str) -> Result<ParsedOpdsFeed> {
    let doc = roxmltree::Document::parse(xml)
        .map_err(|e| anyhow::anyhow!("Invalid OPDS 1.2 Atom XML: {e}"))?;
    let root = doc.root_element();

    let feed_title = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "title")
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("OPDS Catalog")
        .to_string();

    let mut next_url = None;
    let mut search_template = None;
    for link in root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "link")
    {
        let rel = link.attribute("rel").unwrap_or("");
        let href = link.attribute("href").unwrap_or("").trim();
        if href.is_empty() {
            continue;
        }
        if rel == "next" {
            next_url = resolve_relative_url(feed_url, href).ok();
        } else if rel == "search" {
            let link_type = link.attribute("type").unwrap_or("");
            if link_type.contains("atom") || href.contains("{searchTerms}") {
                search_template = Some(href.to_string());
            }
        }
    }

    let mut items = Vec::new();
    for entry in root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "entry")
    {
        let title = child_text(entry, "title").unwrap_or_else(|| "Untitled".to_string());
        let raw_id = child_text(entry, "id").unwrap_or_else(|| title.clone());
        let summary = child_text(entry, "summary")
            .or_else(|| child_text(entry, "content"))
            .unwrap_or_default();
        let updated = child_text(entry, "updated");
        let author = entry
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "author")
            .and_then(|a| child_text(a, "name"));

        let mut cover_url = String::new();
        let mut subsection_url = None;
        let mut pse_template = None;
        let mut pse_count = 0usize;
        let mut acquisition_url = None;

        for link in entry
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "link")
        {
            let rel = link.attribute("rel").unwrap_or("");
            let href = link.attribute("href").unwrap_or("").trim();
            let mime = link.attribute("type").unwrap_or("");
            if href.is_empty() {
                continue;
            }
            let Ok(resolved) = resolve_relative_url(feed_url, href) else {
                continue;
            };

            if rel.contains("opds-spec.org/image")
                || rel == "http://opds-spec.org/cover"
                || (cover_url.is_empty() && mime.starts_with("image/"))
            {
                if cover_url.is_empty() || rel == "http://opds-spec.org/image" {
                    cover_url = resolved;
                }
            } else if rel == "http://vaemendis.net/opds-pse/stream"
                || rel.contains("opds-pse/stream")
            {
                let count_attr = link
                    .attributes()
                    .find(|a| a.name() == "count")
                    .and_then(|a| a.value().parse::<usize>().ok())
                    .unwrap_or(0);
                pse_count = count_attr;
                pse_template = Some(resolved);
            } else if rel.starts_with("http://opds-spec.org/acquisition") {
                if acquisition_url.is_none() {
                    acquisition_url = Some(resolved);
                }
            } else if (rel == "subsection"
                || mime.contains("application/atom+xml")
                || mime.contains("opds+json"))
                && subsection_url.is_none()
            {
                subsection_url = Some(resolved);
            }
        }

        let item_id = if !raw_id.trim().is_empty() {
            raw_id
        } else if let Some(ref sub) = subsection_url {
            sub.clone()
        } else {
            title.clone()
        };

        items.push(ParsedOpdsEntry {
            item: MangaItem {
                id: item_id,
                source: source_id.to_string(),
                title,
                cover_url,
                description: summary,
                status: "unknown".to_string(),
                tags: Vec::new(),
                author,
                latest_chapter: None,
                updated_at: updated,
                in_library: false,
            },
            subsection_url,
            pse_template,
            pse_count,
            acquisition_url,
        });
    }

    Ok(ParsedOpdsFeed {
        title: feed_title,
        items,
        next_url,
        search_template,
    })
}

/// Parses an OPDS 2.0 JSON catalog feed (`publications`, `navigation`, `groups`).
pub fn parse_opds2_feed(json_str: &str, source_id: &str, feed_url: &str) -> Result<ParsedOpdsFeed> {
    let val: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| anyhow::anyhow!("Invalid OPDS 2.0 JSON: {e}"))?;

    let title = val
        .pointer("/metadata/title")
        .and_then(|v| v.as_str())
        .unwrap_or("OPDS 2.0 Catalog")
        .to_string();

    let mut next_url = None;
    let mut search_template = None;
    if let Some(links) = val.get("links").and_then(|v| v.as_array()) {
        for link in links {
            let rel = link.get("rel").and_then(|v| v.as_str()).unwrap_or("");
            let href = link.get("href").and_then(|v| v.as_str()).unwrap_or("");
            if href.is_empty() {
                continue;
            }
            if rel == "next" {
                next_url = resolve_relative_url(feed_url, href).ok();
            } else if rel == "search" {
                search_template = Some(href.to_string());
            }
        }
    }

    let mut items = Vec::new();
    if let Some(pubs) = val.get("publications").and_then(|v| v.as_array()) {
        for pub_val in pubs {
            let meta = pub_val.get("metadata").unwrap_or(&serde_json::Value::Null);
            let p_title = meta
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("Untitled")
                .to_string();
            let p_id = meta
                .get("identifier")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| p_title.clone());
            let description = meta
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let updated_at = meta
                .get("modified")
                .and_then(|v| v.as_str())
                .map(str::to_string);

            let cover_url = pub_val
                .get("images")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.first())
                .and_then(|img| img.get("href"))
                .and_then(|h| h.as_str())
                .and_then(|href| resolve_relative_url(feed_url, href).ok())
                .unwrap_or_default();

            let acquisition_url = pub_val
                .get("links")
                .and_then(|v| v.as_array())
                .and_then(|arr| {
                    arr.iter().find_map(|l| {
                        let rel = l.get("rel").and_then(|v| v.as_str()).unwrap_or("");
                        if rel.contains("acquisition") {
                            l.get("href")
                                .and_then(|h| h.as_str())
                                .and_then(|href| resolve_relative_url(feed_url, href).ok())
                        } else {
                            None
                        }
                    })
                });

            let subsection_url = pub_val
                .get("links")
                .and_then(|v| v.as_array())
                .and_then(|arr| {
                    arr.iter().find_map(|l| {
                        let mime = l.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        if mime.contains("opds") {
                            l.get("href")
                                .and_then(|h| h.as_str())
                                .and_then(|href| resolve_relative_url(feed_url, href).ok())
                        } else {
                            None
                        }
                    })
                });

            items.push(ParsedOpdsEntry {
                item: MangaItem {
                    id: p_id,
                    source: source_id.to_string(),
                    title: p_title,
                    cover_url,
                    description,
                    status: "unknown".to_string(),
                    tags: Vec::new(),
                    author: None,
                    latest_chapter: None,
                    updated_at,
                    in_library: false,
                },
                subsection_url,
                pse_template: None,
                pse_count: 0,
                acquisition_url,
            });
        }
    }

    // Also include top-level navigation items when publications array is empty (OPDS 2.0 root)
    if items.is_empty() {
        if let Some(nav) = val.get("navigation").and_then(|v| v.as_array()) {
            for nav_item in nav {
                let nav_title = nav_item
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Section")
                    .to_string();
                let href = nav_item
                    .get("href")
                    .and_then(|v| v.as_str())
                    .and_then(|h| resolve_relative_url(feed_url, h).ok());
                if let Some(url) = href {
                    items.push(ParsedOpdsEntry {
                        item: MangaItem {
                            id: url.clone(),
                            source: source_id.to_string(),
                            title: nav_title,
                            cover_url: String::new(),
                            description: String::new(),
                            status: "unknown".to_string(),
                            tags: Vec::new(),
                            author: None,
                            latest_chapter: None,
                            updated_at: None,
                            in_library: false,
                        },
                        subsection_url: Some(url),
                        pse_template: None,
                        pse_count: 0,
                        acquisition_url: None,
                    });
                }
            }
        }
    }

    Ok(ParsedOpdsFeed {
        title,
        items,
        next_url,
        search_template,
    })
}

fn child_text(parent: roxmltree::Node<'_, '_>, tag: &str) -> Option<String> {
    parent
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == tag)
        .and_then(|n| n.text())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push_str("%20"),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_opds1_feed_and_expand_pse_pages() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom"
              xmlns:opds="http://opds-spec.org/2010/catalog"
              xmlns:pse="http://vaemendis.net/opds-pse/ns">
          <title>Komga Library</title>
          <link rel="next" href="/opds/v1.2/books?page=2"/>
          <entry>
            <id>book-101</id>
            <title>Omniscient Reader Ch. 1</title>
            <summary>First chapter.</summary>
            <updated>2026-12-01T10:00:00Z</updated>
            <author><name>singNsong</name></author>
            <link rel="http://opds-spec.org/image" href="/opds/v1.2/books/101/thumb"/>
            <link rel="http://vaemendis.net/opds-pse/stream"
                  href="/opds/v1.2/books/101/pages/{pageNumber}"
                  pse:count="3"/>
          </entry>
        </feed>"#;

        let feed = parse_opds1_feed(xml, "opds-komga", "https://komga.local/opds/v1.2/catalog")
            .unwrap();
        assert_eq!(feed.title, "Komga Library");
        assert_eq!(
            feed.next_url.as_deref(),
            Some("https://komga.local/opds/v1.2/books?page=2")
        );
        assert_eq!(feed.items.len(), 1);
        assert_eq!(
            feed.items[0].item.cover_url,
            "https://komga.local/opds/v1.2/books/101/thumb"
        );
        assert_eq!(feed.items[0].pse_count, 3);

        let headers = vec![("X-API-Key".to_string(), "abc".to_string())];
        let pages = expand_opds_pse_pages(
            feed.items[0].pse_template.as_deref().unwrap(),
            feed.items[0].pse_count,
            "https://komga.local",
            &headers,
        )
        .unwrap();
        assert_eq!(pages.len(), 3);
        assert_eq!(
            pages[0].url,
            "https://komga.local/opds/v1.2/books/101/pages/0"
        );
        assert_eq!(
            pages[2].url,
            "https://komga.local/opds/v1.2/books/101/pages/2"
        );
    }

    #[test]
    fn test_parse_opds2_feed_publications() {
        let json = r#"{
            "metadata": { "title": "My OPDS 2.0 Feed" },
            "links": [
                { "rel": "next", "href": "/opds/v2/catalog?page=2" }
            ],
            "publications": [
                {
                    "metadata": {
                        "identifier": "pub-1",
                        "title": "Dungeon Reset",
                        "description": "Survival fantasy",
                        "modified": "2026-12-01T12:00:00Z"
                    },
                    "images": [
                        { "href": "/covers/pub-1.jpg", "type": "image/jpeg" }
                    ],
                    "links": [
                        { "rel": "http://opds-spec.org/acquisition", "href": "/dl/pub-1.cbz" }
                    ]
                }
            ]
        }"#;

        let feed = parse_opds2_feed(json, "opds-2", "https://reader.local/opds/v2/catalog").unwrap();
        assert_eq!(feed.title, "My OPDS 2.0 Feed");
        assert_eq!(
            feed.next_url.as_deref(),
            Some("https://reader.local/opds/v2/catalog?page=2")
        );
        assert_eq!(feed.items.len(), 1);
        assert_eq!(feed.items[0].item.id, "pub-1");
        assert_eq!(
            feed.items[0].item.cover_url,
            "https://reader.local/covers/pub-1.jpg"
        );
        assert_eq!(
            feed.items[0].acquisition_url.as_deref(),
            Some("https://reader.local/dl/pub-1.cbz")
        );
    }

    #[test]
    fn test_expand_opds_pse_pages_clamps_huge_count() {
        let headers = vec![("X-API-Key".to_string(), "secret".to_string())];
        let pages = expand_opds_pse_pages(
            "/opds/v1.2/books/101/pages/{pageNumber}",
            1_000_000_000,
            "https://komga.local",
            &headers,
        )
        .unwrap();
        assert_eq!(pages.len(), MAX_CHAPTER_PAGES);
        assert_eq!(
            pages[0].url,
            "https://komga.local/opds/v1.2/books/101/pages/0"
        );
        assert_eq!(
            pages[MAX_CHAPTER_PAGES - 1].url,
            format!(
                "https://komga.local/opds/v1.2/books/101/pages/{}",
                MAX_CHAPTER_PAGES - 1
            )
        );
    }

    #[test]
    fn test_opds_cross_origin_page_source_strips_auth_headers() {
        let headers = vec![("Authorization".to_string(), "Basic dXNlcjpwYXNz".to_string())];
        let same_origin_pages = expand_opds_pse_pages(
            "/books/1/pages/{pageNumber}",
            2,
            "https://komga.local",
            &headers,
        )
        .unwrap();
        assert_eq!(same_origin_pages.len(), 2);
        assert_eq!(same_origin_pages[0].headers, headers);

        let cross_origin_pages = expand_opds_pse_pages(
            "https://cdn.external.example/books/1/pages/{pageNumber}",
            2,
            "https://komga.local",
            &headers,
        )
        .unwrap();
        assert_eq!(cross_origin_pages.len(), 2);
        assert!(cross_origin_pages.iter().all(|p| p.headers.is_empty()));

        let cfg = CustomSourceConfig {
            id: "opds-auth".to_string(),
            name: "Authed OPDS".to_string(),
            kind: SourceKind::Opds,
            base_url: "https://komga.local/opds/v1.2/catalog".to_string(),
            auth: SourceAuth::ApiKey {
                header_name: "X-API-Key".to_string(),
                value: "secret-key".to_string(),
            },
            manifest_json: None,
            enabled: true,
        };
        let src = OpdsSource::new(&cfg).unwrap();
        assert_eq!(src.origin_url(), Some("https://komga.local/opds/v1.2/catalog"));
        assert!(!src
            .image_headers_for_url("https://komga.local/covers/1.jpg")
            .is_empty());
        assert!(src
            .image_headers_for_url("https://evil.other.example/covers/1.jpg")
            .is_empty());
    }

    #[tokio::test]
    async fn test_opds_cached_page2_get_manga_details_and_opensearch_no_client_filter() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 1024];
                    while buf.len() < 8192 {
                        let n = stream.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let req = String::from_utf8_lossy(&buf);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");

                    let body = if path == "/opds?page=2" {
                        r#"<?xml version="1.0" encoding="UTF-8"?>
                        <feed xmlns="http://www.w3.org/2005/Atom"
                              xmlns:pse="http://vaemendis.net/opds-pse/ns">
                          <title>Komga Page 2</title>
                          <entry>
                            <id>book-p2</id>
                            <title>Second Page Saga</title>
                            <summary>Found only on page 2.</summary>
                            <link rel="http://opds-spec.org/image" href="/covers/p2.jpg"/>
                            <link rel="http://vaemendis.net/opds-pse/stream"
                                  href="/books/p2/pages/{pageNumber}"
                                  pse:count="4"/>
                          </entry>
                        </feed>"#
                    } else if path.starts_with("/opds/search") {
                        r#"<?xml version="1.0" encoding="UTF-8"?>
                        <feed xmlns="http://www.w3.org/2005/Atom"
                              xmlns:pse="http://vaemendis.net/opds-pse/ns">
                          <title>Search Results</title>
                          <entry>
                            <id>book-author-match</id>
                            <title>Omniscient Reader</title>
                            <summary>Matched server-side by author name.</summary>
                            <author><name>singNsong</name></author>
                            <link rel="http://vaemendis.net/opds-pse/stream"
                                  href="/books/orv/pages/{pageNumber}"
                                  pse:count="5"/>
                          </entry>
                        </feed>"#
                    } else {
                        r#"<?xml version="1.0" encoding="UTF-8"?>
                        <feed xmlns="http://www.w3.org/2005/Atom"
                              xmlns:pse="http://vaemendis.net/opds-pse/ns">
                          <title>Komga Root</title>
                          <link rel="next" href="/opds?page=2"/>
                          <link rel="search" type="application/atom+xml" href="/opds/search?q={searchTerms}"/>
                          <entry>
                            <id>book-p1</id>
                            <title>First Page Story</title>
                            <link rel="http://vaemendis.net/opds-pse/stream"
                                  href="/books/p1/pages/{pageNumber}"
                                  pse:count="2"/>
                          </entry>
                        </feed>"#
                    };

                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/atom+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        let base_url = format!("http://{addr}/opds");
        let cfg = CustomSourceConfig {
            id: "opds-cache".to_string(),
            name: "Cached OPDS".to_string(),
            kind: SourceKind::Opds,
            base_url: base_url.clone(),
            auth: SourceAuth::None,
            manifest_json: None,
            enabled: true,
        };
        let source = OpdsSource::new(&cfg).unwrap();

        // Fetch page 2 (offset=1, limit=1) to populate cache with book-p2
        let (page2_items, _) = source
            .fetch_catalog(&CatalogFilter::default(), 1, 1)
            .await
            .unwrap();
        assert_eq!(page2_items.len(), 1);
        assert_eq!(page2_items[0].id, "book-p2");

        // Opening page-2 item via get_manga_details resolves real cached metadata & chapters
        let detail = source.get_manga_details("book-p2").await.unwrap();
        assert_eq!(detail.item.title, "Second Page Saga");
        assert_eq!(detail.item.description, "Found only on page 2.");
        assert_eq!(detail.item.cover_url, format!("http://{addr}/covers/p2.jpg"));
        assert_eq!(detail.chapters.len(), 1);
        assert!(detail.chapters[0].id.starts_with("pse|4|"));

        // Server-side OpenSearch query by author should NOT be dropped by client-side title filter
        let search_filter = CatalogFilter {
            query: Some("singNsong".to_string()),
            ..Default::default()
        };
        let (search_items, _) = source.fetch_catalog(&search_filter, 10, 0).await.unwrap();
        assert_eq!(search_items.len(), 1);
        assert_eq!(search_items[0].id, "book-author-match");
        assert_eq!(search_items[0].title, "Omniscient Reader");

        server.abort();
    }
}
