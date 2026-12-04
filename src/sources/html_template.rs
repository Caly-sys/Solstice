//! Pure-Rust HTML Site Template Source Connector
//!
//! Scrapes standard manga site layouts (`WordPressMadara`, `WordPressMangaStream`/Themesia,
//! and configurable `CustomCss`) using `scraper` without launching a browser or executing scripts.

use std::collections::HashSet;
use std::num::NonZeroUsize;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Result;
use lru::LruCache;
use reqwest::header::HeaderMap;
use scraper::{ElementRef, Html, Selector};

use super::{
    apply_headers, filter_headers_for_url, read_bounded_text, resolve_relative_url, same_origin,
    same_origin_redirect_policy, sanitize_error_text, validate_source_url, MangaSource,
    MAX_CHAPTER_PAGES, MAX_FEED_RESPONSE_BYTES,
};
use crate::types::{
    CatalogFilter, CatalogSort, ChapterItem, CustomSourceConfig, HtmlSitePreset,
    HtmlTemplateConfig, MangaDetail, MangaItem, PageSource, RemoteManga, SourceAuth,
    SourceCapabilities, SourceKind,
};

const USER_AGENT: &str = concat!(
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Solstice/",
    env!("CARGO_PKG_VERSION")
);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const ITEM_CACHE_CAPACITY: usize = 512;

/// Parses and validates an optional HTML template JSON configuration string.
pub fn parse_html_template_config(raw: Option<&str>) -> Result<HtmlTemplateConfig> {
    let trimmed = raw.map(str::trim).unwrap_or("");
    let cfg: HtmlTemplateConfig = if trimmed.is_empty() {
        HtmlTemplateConfig::default()
    } else {
        serde_json::from_str(trimmed)
            .map_err(|e| anyhow::anyhow!("Invalid HTML template JSON config: {e}"))?
    };

    for (label, sel_opt) in [
        ("card_selector", cfg.card_selector.as_deref()),
        ("title_selector", cfg.title_selector.as_deref()),
        ("link_selector", cfg.link_selector.as_deref()),
        ("cover_selector", cfg.cover_selector.as_deref()),
        ("description_selector", cfg.description_selector.as_deref()),
        ("status_selector", cfg.status_selector.as_deref()),
        ("author_selector", cfg.author_selector.as_deref()),
        ("chapter_selector", cfg.chapter_selector.as_deref()),
        (
            "chapter_title_selector",
            cfg.chapter_title_selector.as_deref(),
        ),
        ("page_selector", cfg.page_selector.as_deref()),
    ] {
        if let Some(sel) = sel_opt.map(str::trim).filter(|s| !s.is_empty()) {
            Selector::parse(sel).map_err(|e| {
                anyhow::anyhow!("Invalid CSS selector for '{label}' ({sel}): {e:?}")
            })?;
        }
    }

    if let Some(ref referer) = cfg.referer {
        let trimmed_ref = referer.trim();
        if !trimmed_ref.is_empty() {
            validate_source_url(trimmed_ref)?;
        }
    }

    if cfg.preset == HtmlSitePreset::CustomCss {
        for (field, val) in [
            ("card_selector", &cfg.card_selector),
            ("chapter_selector", &cfg.chapter_selector),
            ("page_selector", &cfg.page_selector),
        ] {
            if val.as_deref().map(str::trim).is_none_or(|s| s.is_empty()) {
                anyhow::bail!("Custom CSS template requires '{field}' to be configured");
            }
        }
    }

    Ok(cfg)
}

/// Detects Cloudflare challenge responses from status codes, headers, or interstitial HTML.
pub fn detect_cloudflare_block(status: reqwest::StatusCode, headers: &HeaderMap, body: &str) -> bool {
    if headers.contains_key("cf-mitigated") {
        return true;
    }
    let body_lower = body.to_ascii_lowercase();
    let has_cf_marker = body_lower.contains("just a moment...")
        || body_lower.contains("challenge-platform")
        || body_lower.contains("cf-browser-verification")
        || body_lower.contains("_cf_chl_opt")
        || body_lower.contains("enable javascript and cookies to continue");

    has_cf_marker
        && (status == reqwest::StatusCode::FORBIDDEN
            || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
            || status == reqwest::StatusCode::TOO_MANY_REQUESTS
            || body_lower.contains("<title>just a moment"))
}

pub struct HtmlTemplateSource {
    id: String,
    name: String,
    base_url: String,
    template: HtmlTemplateConfig,
    auth: SourceAuth,
    auth_headers: Vec<(String, String)>,
    client: reqwest::Client,
    item_cache: Mutex<LruCache<String, MangaItem>>,
}

impl HtmlTemplateSource {
    pub fn new(config: &CustomSourceConfig) -> Result<Self> {
        let base_url = validate_source_url(&config.base_url)?;
        let template = parse_html_template_config(config.manifest_json.as_deref())?;

        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .redirect(same_origin_redirect_policy())
            .timeout(REQUEST_TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Ok(Self {
            id: config.id.clone(),
            name: config.name.clone(),
            base_url,
            template,
            auth: config.auth.clone(),
            auth_headers: config.auth.auth_headers(),
            client,
            item_cache: Mutex::new(LruCache::new(
                NonZeroUsize::new(ITEM_CACHE_CAPACITY).unwrap(),
            )),
        })
    }

    fn referer_url(&self) -> &str {
        self.template
            .referer
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.base_url)
    }

    fn request_headers_for(&self, target_url: &str) -> Vec<(String, String)> {
        let mut hdrs = filter_headers_for_url(&self.base_url, target_url, &self.auth_headers);
        hdrs.push(("Referer".to_string(), self.referer_url().to_string()));
        hdrs
    }

    fn resolve_same_origin_target(&self, raw_id_or_url: &str) -> Result<String> {
        let resolved = resolve_relative_url(&self.base_url, raw_id_or_url)?;
        if !same_origin(&self.base_url, &resolved) {
            anyhow::bail!(
                "Cross-origin target '{resolved}' is not allowed for HTML source '{}'",
                self.name
            );
        }
        Ok(resolved)
    }

    async fn fetch_html_page(&self, url: &str, referer: Option<&str>) -> Result<String> {
        let auth_only = filter_headers_for_url(&self.base_url, url, &self.auth_headers);
        let req = apply_headers(self.client.get(url), &auth_only)
            .header(
                reqwest::header::ACCEPT,
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header(
                reqwest::header::REFERER,
                referer.unwrap_or_else(|| self.referer_url()),
            );

        let resp = req
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("{}", sanitize_error_text(&e.to_string(), &self.auth)))?;

        let status = resp.status();
        let headers = resp.headers().clone();
        let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
            .await
            .map_err(|e| anyhow::anyhow!("{}", sanitize_error_text(&e.to_string(), &self.auth)))?;

        if detect_cloudflare_block(status, &headers, &body) {
            anyhow::bail!("Blocked by Cloudflare — try accessing via Suwayomi");
        }
        if !status.is_success() {
            anyhow::bail!(
                "{} returned HTTP {}",
                self.name,
                status.as_u16()
            );
        }

        Ok(body)
    }

    async fn post_form_html(
        &self,
        url: &str,
        form: &[(&str, &str)],
        referer: &str,
    ) -> Result<String> {
        if !same_origin(&self.base_url, url) {
            anyhow::bail!("Blocked cross-origin AJAX chapter request");
        }
        let auth_only = filter_headers_for_url(&self.base_url, url, &self.auth_headers);
        let mut req = apply_headers(self.client.post(url), &auth_only)
            .header(reqwest::header::REFERER, referer)
            .header("X-Requested-With", "XMLHttpRequest");

        if !form.is_empty() {
            req = req.form(form);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("{}", sanitize_error_text(&e.to_string(), &self.auth)))?;
        let status = resp.status();
        let headers = resp.headers().clone();
        let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
            .await
            .map_err(|e| anyhow::anyhow!("{}", sanitize_error_text(&e.to_string(), &self.auth)))?;

        if detect_cloudflare_block(status, &headers, &body) {
            anyhow::bail!("Blocked by Cloudflare — try accessing via Suwayomi");
        }
        if !status.is_success() {
            anyhow::bail!("AJAX chapters returned HTTP {}", status.as_u16());
        }
        Ok(body)
    }

    fn build_catalog_url(&self, filter: &CatalogFilter, limit: usize, offset: usize) -> Result<String> {
        let per_page = limit.max(1);
        let page = (offset / per_page) + 1;
        let query = filter
            .query
            .as_deref()
            .map(str::trim)
            .unwrap_or("");

        if !query.is_empty() {
            let encoded_q = percent_encode_query(query);
            if let Some(ref custom_search) = self.template.search_path {
                let expanded = custom_search
                    .replace("{query}", &encoded_q)
                    .replace("{page}", &page.to_string());
                return resolve_relative_url(&self.base_url, &expanded);
            }
            return match self.template.preset {
                HtmlSitePreset::WordPressMadara => {
                    let prefix = if page > 1 {
                        format!("/page/{page}/")
                    } else {
                        "/".to_string()
                    };
                    Ok(format!(
                        "{}{}?s={}&post_type=wp-manga",
                        self.base_url, prefix, encoded_q
                    ))
                }
                HtmlSitePreset::WordPressMangaStream => {
                    let prefix = if page > 1 {
                        format!("/page/{page}/")
                    } else {
                        "/".to_string()
                    };
                    Ok(format!("{}{}?s={}", self.base_url, prefix, encoded_q))
                }
                HtmlSitePreset::CustomCss => {
                    Ok(format!("{}/?s={}", self.base_url, encoded_q))
                }
            };
        }

        if let Some(ref custom_cat) = self.template.catalog_path {
            let expanded = custom_cat
                .replace("{page}", &page.to_string())
                .replace("{query}", "");
            return resolve_relative_url(&self.base_url, &expanded);
        }

        match self.template.preset {
            HtmlSitePreset::WordPressMadara => {
                let orderby = match filter.sort {
                    CatalogSort::Latest => "latest",
                    CatalogSort::TopRated => "rating",
                    CatalogSort::Popular | CatalogSort::NewFollows => "views",
                };
                Ok(format!(
                    "{}/?s=&post_type=wp-manga&paged={}&m_orderby={}",
                    self.base_url, page, orderby
                ))
            }
            HtmlSitePreset::WordPressMangaStream => {
                let order = match filter.sort {
                    CatalogSort::Latest => "update",
                    CatalogSort::TopRated => "rating",
                    CatalogSort::Popular | CatalogSort::NewFollows => "popular",
                };
                Ok(format!(
                    "{}/manga/?page={}&order={}",
                    self.base_url, page, order
                ))
            }
            HtmlSitePreset::CustomCss => Ok(self.base_url.clone()),
        }
    }

    pub fn parse_catalog_html(&self, html: &str, page_url: &str) -> Result<Vec<RemoteManga>> {
        let doc = Html::parse_document(html);
        let card_sel = compile_selector(
            self.template.card_selector.as_deref(),
            match self.template.preset {
                HtmlSitePreset::WordPressMadara => {
                    ".c-tabs-item__content, .page-item-detail, .manga__item"
                }
                HtmlSitePreset::WordPressMangaStream => ".bs .bsx, .bsx, .utao .uta",
                HtmlSitePreset::CustomCss => "article, .manga-card, .series-card",
            },
        )?;
        let link_sel = compile_selector(
            self.template.link_selector.as_deref(),
            match self.template.preset {
                HtmlSitePreset::WordPressMadara => {
                    ".post-title a, .item-thumb a, .tab-thumb a, h3 a, h4 a, h5 a, a"
                }
                HtmlSitePreset::WordPressMangaStream => "a",
                HtmlSitePreset::CustomCss => "a",
            },
        )?;
        let title_sel = compile_selector(
            self.template.title_selector.as_deref(),
            match self.template.preset {
                HtmlSitePreset::WordPressMadara => ".post-title a, .post-title, h3, h4",
                HtmlSitePreset::WordPressMangaStream => ".tt, .ntitle, h2, h3",
                HtmlSitePreset::CustomCss => "h2, h3, .title",
            },
        )?;
        let cover_sel = compile_selector(
            self.template.cover_selector.as_deref(),
            ".tab-thumb img, .item-thumb img, .limit img, img",
        )?;

        let mut seen = HashSet::new();
        let mut items = Vec::new();

        for card in doc.select(&card_sel) {
            let link_el = card.select(&link_sel).next().or_else(|| {
                if card.value().name() == "a" {
                    Some(card)
                } else {
                    None
                }
            });
            let Some(link_el) = link_el else {
                continue;
            };
            let Some(href) = link_el.value().attr("href") else {
                continue;
            };
            let Ok(resolved_url) = resolve_relative_url(page_url, href) else {
                continue;
            };
            if !same_origin(&self.base_url, &resolved_url) || !seen.insert(resolved_url.clone()) {
                continue;
            }

            let title = extract_title_from_card(&card, &title_sel, &link_el);
            if title.is_empty() {
                continue;
            }

            let cover_url = card
                .select(&cover_sel)
                .next()
                .and_then(|img| extract_image_attr(&img, self.template.page_attr.as_deref()))
                .and_then(|src| resolve_relative_url(page_url, &src).ok())
                .unwrap_or_default();

            items.push(RemoteManga {
                id: resolved_url,
                source: self.id.clone(),
                title,
                cover_url,
                description: String::new(),
                status: String::new(),
                tags: Vec::new(),
                author: None,
                latest_chapter: None,
                updated_at: None,
                in_library: false,
            });
        }

        if let Ok(mut cache) = self.item_cache.lock() {
            for item in &items {
                cache.put(item.id.clone(), item.clone());
            }
        }

        Ok(items)
    }

    pub fn parse_detail_html(
        &self,
        html: &str,
        manga_url: &str,
        fallback: Option<&MangaItem>,
    ) -> Result<MangaDetail> {
        let doc = Html::parse_document(html);

        let title_sel = compile_selector(
            self.template.title_selector.as_deref(),
            match self.template.preset {
                HtmlSitePreset::WordPressMadara => ".post-title h1, .post-title h2, h1",
                HtmlSitePreset::WordPressMangaStream => "h1.entry-title, .infox h1, h1",
                HtmlSitePreset::CustomCss => "h1, .title",
            },
        )?;
        let desc_sel = compile_selector(
            self.template.description_selector.as_deref(),
            match self.template.preset {
                HtmlSitePreset::WordPressMadara => {
                    ".description-summary .summary__content, .summary__content p, .summary__content"
                }
                HtmlSitePreset::WordPressMangaStream => {
                    ".entry-content p, .synp .entry-content, .wd-full .entry-content"
                }
                HtmlSitePreset::CustomCss => ".description, .summary, p",
            },
        )?;
        let status_sel = compile_selector(
            self.template.status_selector.as_deref(),
            match self.template.preset {
                HtmlSitePreset::WordPressMadara => ".post-status .summary-content",
                HtmlSitePreset::WordPressMangaStream => ".tsinfo .imptdt i, .spe span",
                HtmlSitePreset::CustomCss => ".status",
            },
        )?;
        let author_sel = compile_selector(
            self.template.author_selector.as_deref(),
            match self.template.preset {
                HtmlSitePreset::WordPressMadara => ".author-content a, .author-content",
                HtmlSitePreset::WordPressMangaStream => ".fmed span, .tsinfo .imptdt a",
                HtmlSitePreset::CustomCss => ".author",
            },
        )?;
        let cover_sel = compile_selector(
            self.template.cover_selector.as_deref(),
            match self.template.preset {
                HtmlSitePreset::WordPressMadara => ".summary_image img, img",
                HtmlSitePreset::WordPressMangaStream => ".thumb img, img",
                HtmlSitePreset::CustomCss => "img",
            },
        )?;

        let title = collect_text(&doc, &title_sel)
            .filter(|t| !t.is_empty())
            .or_else(|| fallback.map(|f| f.title.clone()))
            .unwrap_or_else(|| "Untitled Series".to_string());

        let description = doc
            .select(&desc_sel)
            .map(|el| normalize_whitespace(&el.text().collect::<Vec<_>>().join(" ")))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");

        let status = collect_text(&doc, &status_sel)
            .or_else(|| fallback.map(|f| f.status.clone()))
            .unwrap_or_default();

        let author = collect_text(&doc, &author_sel)
            .filter(|a| !a.is_empty())
            .or_else(|| fallback.and_then(|f| f.author.clone()));

        let cover_url = doc
            .select(&cover_sel)
            .next()
            .and_then(|img| extract_image_attr(&img, self.template.page_attr.as_deref()))
            .and_then(|src| resolve_relative_url(manga_url, &src).ok())
            .filter(|u| !u.is_empty() && !is_placeholder_image_url(u))
            .or_else(|| fallback.map(|f| f.cover_url.clone()))
            .unwrap_or_default();

        let chapters = self.parse_chapters_fragment(html, manga_url)?;

        let item = MangaItem {
            id: manga_url.to_string(),
            source: self.id.clone(),
            title,
            cover_url,
            description,
            status,
            tags: fallback.map(|f| f.tags.clone()).unwrap_or_default(),
            author,
            latest_chapter: chapters.last().map(|c| c.chapter_number.clone()),
            updated_at: None,
            in_library: false,
        };

        Ok(MangaDetail { item, chapters })
    }

    pub fn parse_chapters_fragment(&self, html: &str, base_page_url: &str) -> Result<Vec<ChapterItem>> {
        let doc = Html::parse_document(html);
        let ch_sel = compile_selector(
            self.template.chapter_selector.as_deref(),
            match self.template.preset {
                HtmlSitePreset::WordPressMadara => ".wp-manga-chapter a, li.wp-manga-chapter a",
                HtmlSitePreset::WordPressMangaStream => "#chapterlist li a, .eplister ul li a",
                HtmlSitePreset::CustomCss => "a",
            },
        )?;
        let title_sel = self
            .template
            .chapter_title_selector
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(Selector::parse)
            .transpose()
            .map_err(|e| anyhow::anyhow!("Invalid chapter_title_selector: {e:?}"))?;

        let mut seen = HashSet::new();
        let mut parsed = Vec::new();

        for anchor in doc.select(&ch_sel) {
            let link_el = if anchor.value().name() == "a" {
                anchor
            } else if let Some(inner) = Selector::parse("a")
                .ok()
                .and_then(|s| anchor.select(&s).next())
            {
                inner
            } else {
                continue;
            };
            let Some(href) = link_el.value().attr("href") else {
                continue;
            };
            if href.trim() == "#" {
                continue;
            }
            let Ok(resolved_url) = resolve_relative_url(base_page_url, href) else {
                continue;
            };
            if !same_origin(&self.base_url, &resolved_url) || !seen.insert(resolved_url.clone()) {
                continue;
            }

            let raw_title = title_sel
                .as_ref()
                .and_then(|ts| anchor.select(ts).next())
                .map(|el| el.text().collect::<Vec<_>>().join(" "))
                .unwrap_or_else(|| anchor.text().collect::<Vec<_>>().join(" "));
            let title = normalize_whitespace(&raw_title);
            let ch_num = extract_chapter_number(&title)
                .unwrap_or_else(|| (parsed.len() + 1).to_string());

            parsed.push(ChapterItem {
                id: resolved_url,
                manga_id: base_page_url.to_string(),
                source_id: self.id.clone(),
                chapter_number: ch_num,
                title,
                language: "en".to_string(),
                publish_date: String::new(),
                downloaded: false,
                read: false,
                external_url: None,
            });
        }

        // Most Madara & Themesia sites list newest chapter at the top; normalize ascending.
        if parsed.len() > 1 {
            let first = parsed.first().and_then(|c| c.chapter_number.parse::<f64>().ok());
            let last = parsed.last().and_then(|c| c.chapter_number.parse::<f64>().ok());
            if let (Some(a), Some(b)) = (first, last) {
                if a > b {
                    parsed.reverse();
                }
            }
        }

        Ok(parsed)
    }

    pub fn parse_pages_html(&self, html: &str, chapter_url: &str) -> Result<Vec<PageSource>> {
        let doc = Html::parse_document(html);
        let page_sel = compile_selector(
            self.template.page_selector.as_deref(),
            match self.template.preset {
                HtmlSitePreset::WordPressMadara => {
                    ".reading-content img, .page-break img, .wp-manga-chapter-img"
                }
                HtmlSitePreset::WordPressMangaStream => "#readerarea img",
                HtmlSitePreset::CustomCss => "img",
            },
        )?;

        let mut seen = HashSet::new();
        let mut urls = Vec::new();

        for img in doc.select(&page_sel) {
            let Some(raw_src) = extract_image_attr(&img, self.template.page_attr.as_deref()) else {
                continue;
            };
            if raw_src.starts_with("data:") || is_placeholder_image_url(&raw_src) {
                continue;
            }
            let Ok(resolved) = resolve_relative_url(chapter_url, &raw_src) else {
                continue;
            };
            if seen.insert(resolved.clone()) {
                urls.push(resolved);
                if urls.len() >= MAX_CHAPTER_PAGES {
                    break;
                }
            }
        }

        // Themesia `ts_reader.run(...)` JSON array fallback
        if urls.is_empty() && self.template.preset == HtmlSitePreset::WordPressMangaStream {
            for ts_url in extract_ts_reader_images(html) {
                if let Ok(resolved) = resolve_relative_url(chapter_url, &ts_url) {
                    if seen.insert(resolved.clone()) {
                        urls.push(resolved);
                        if urls.len() >= MAX_CHAPTER_PAGES {
                            break;
                        }
                    }
                }
            }
        }

        if urls.is_empty() {
            anyhow::bail!("No readable page images found on chapter page");
        }

        let headers = self.request_headers_for(chapter_url);
        Ok(urls
            .into_iter()
            .map(|url| {
                let per_img_headers = filter_image_headers(&self.base_url, &url, &self.auth_headers, &headers);
                PageSource::with_headers(url, per_img_headers)
            })
            .collect())
    }
}

#[async_trait::async_trait]
impl MangaSource for HtmlTemplateSource {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn kind(&self) -> SourceKind {
        SourceKind::HtmlTemplate
    }

    fn capabilities(&self) -> SourceCapabilities {
        SourceCapabilities::basic_catalog()
    }

    fn origin_url(&self) -> Option<&str> {
        Some(&self.base_url)
    }

    fn image_headers(&self) -> Vec<(String, String)> {
        let mut hdrs = self.auth_headers.clone();
        hdrs.push(("Referer".to_string(), self.referer_url().to_string()));
        hdrs
    }

    fn image_headers_for_url(&self, target_url: &str) -> Vec<(String, String)> {
        let mut hdrs = filter_headers_for_url(&self.base_url, target_url, &self.auth_headers);
        hdrs.push(("Referer".to_string(), self.referer_url().to_string()));
        hdrs
    }

    async fn test_connection(&self) -> Result<String> {
        let catalog_url = self.build_catalog_url(&CatalogFilter::default(), 24, 0)?;
        let html = self.fetch_html_page(&catalog_url, None).await?;
        let items = self.parse_catalog_html(&html, &catalog_url)?;
        Ok(format!(
            "Connected ({} template, {} series detected on page 1)",
            self.template.preset.display_label(),
            items.len()
        ))
    }

    async fn fetch_catalog(
        &self,
        filter: &CatalogFilter,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<RemoteManga>, usize)> {
        let query = filter.query.as_deref().map(str::trim).unwrap_or("");
        let unpaginated_custom = self
            .template
            .catalog_path
            .as_deref()
            .is_some_and(|p| !p.contains("{page}"));
        let client_side_search = !query.is_empty()
            && self.template.preset == HtmlSitePreset::CustomCss
            && self.template.search_path.is_none()
            && self.template.catalog_path.is_some();

        if (query.is_empty() && unpaginated_custom) || client_side_search {
            let url = self.build_catalog_url(&CatalogFilter::default(), limit, 0)?;
            let html = self.fetch_html_page(&url, None).await?;
            let mut items = self.parse_catalog_html(&html, &url)?;
            if client_side_search {
                let q_lower = query.to_ascii_lowercase();
                items.retain(|m| m.title.to_ascii_lowercase().contains(&q_lower));
            }
            let total = items.len();
            let page_items = items
                .into_iter()
                .skip(offset)
                .take(limit.max(1))
                .collect();
            return Ok((page_items, total));
        }

        let url = self.build_catalog_url(filter, limit, offset)?;
        let html = self.fetch_html_page(&url, None).await?;
        let items = self.parse_catalog_html(&html, &url)?;
        let total = if items.len() >= limit.max(1) {
            offset + items.len() + limit.max(1)
        } else {
            offset + items.len()
        };
        Ok((items, total))
    }

    async fn get_manga_details(&self, manga_id: &str) -> Result<MangaDetail> {
        let manga_url = self.resolve_same_origin_target(manga_id)?;
        let html = self.fetch_html_page(&manga_url, Some(&self.base_url)).await?;

        let cached = self
            .item_cache
            .lock()
            .ok()
            .and_then(|mut c| c.get(&manga_url).cloned());

        let mut detail = self.parse_detail_html(&html, &manga_url, cached.as_ref())?;

        // Madara AJAX chapter loading fallback if no inline chapters were present
        if detail.chapters.is_empty()
            && self.template.preset == HtmlSitePreset::WordPressMadara
            && self.template.use_ajax_chapters.unwrap_or(true)
        {
            let ajax_url = format!("{}/ajax/chapters/", manga_url.trim_end_matches('/'));
            if let Ok(fragment) = self.post_form_html(&ajax_url, &[], &manga_url).await {
                if let Ok(ajax_chapters) = self.parse_chapters_fragment(&fragment, &manga_url) {
                    if !ajax_chapters.is_empty() {
                        detail.chapters = ajax_chapters;
                    }
                }
            }
            if detail.chapters.is_empty() {
                if let Some(post_id) = extract_madara_holder_id(&html) {
                    let admin_ajax = format!("{}/wp-admin/admin-ajax.php", self.base_url);
                    if let Ok(fragment) = self
                        .post_form_html(
                            &admin_ajax,
                            &[("action", "manga_get_chapters"), ("manga", &post_id)],
                            &manga_url,
                        )
                        .await
                    {
                        if let Ok(ajax_chapters) =
                            self.parse_chapters_fragment(&fragment, &manga_url)
                        {
                            detail.chapters = ajax_chapters;
                        }
                    }
                }
            }
        }

        detail.item.latest_chapter = detail.chapters.last().map(|c| c.chapter_number.clone());
        Ok(detail)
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
        let chapter_url = self.resolve_same_origin_target(chapter_id)?;
        let html = self
            .fetch_html_page(&chapter_url, Some(&self.base_url))
            .await?;
        self.parse_pages_html(&html, &chapter_url)
    }
}

fn compile_selector(custom: Option<&str>, default_sel: &str) -> Result<Selector> {
    let raw = custom
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_sel);
    Selector::parse(raw).map_err(|e| anyhow::anyhow!("Invalid CSS selector '{raw}': {e:?}"))
}

fn filter_image_headers(
    base_url: &str,
    img_url: &str,
    auth_headers: &[(String, String)],
    all_headers: &[(String, String)],
) -> Vec<(String, String)> {
    if auth_headers.is_empty() || same_origin(base_url, img_url) {
        all_headers.to_vec()
    } else {
        // Strip auth headers cross-origin, retain only Referer
        all_headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("referer"))
            .cloned()
            .collect()
    }
}

fn extract_image_attr(el: &ElementRef<'_>, preferred_attr: Option<&str>) -> Option<String> {
    let candidates = [
        preferred_attr.unwrap_or(""),
        "data-src",
        "data-lazy-src",
        "data-full-url",
        "data-original",
        "src",
        "data-srcset",
        "srcset",
    ];
    for attr in candidates {
        if attr.is_empty() {
            continue;
        }
        if let Some(val) = el.value().attr(attr) {
            let trimmed = val.trim();
            if trimmed.is_empty() {
                continue;
            }
            if attr.ends_with("srcset") {
                if let Some(first) = trimmed
                    .split(',')
                    .next()
                    .and_then(|s| s.split_whitespace().next())
                {
                    if !first.is_empty() {
                        return Some(first.to_string());
                    }
                }
            } else {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn extract_title_from_card(
    card: &ElementRef<'_>,
    title_sel: &Selector,
    link_el: &ElementRef<'_>,
) -> String {
    if let Some(el) = card.select(title_sel).next() {
        let t = normalize_whitespace(&el.text().collect::<Vec<_>>().join(" "));
        if !t.is_empty() {
            return t;
        }
    }
    if let Some(attr_title) = link_el.value().attr("title") {
        let t = normalize_whitespace(attr_title);
        if !t.is_empty() {
            return t;
        }
    }
    normalize_whitespace(&link_el.text().collect::<Vec<_>>().join(" "))
}

fn collect_text(doc: &Html, selector: &Selector) -> Option<String> {
    doc.select(selector)
        .next()
        .map(|el| normalize_whitespace(&el.text().collect::<Vec<_>>().join(" ")))
        .filter(|s| !s.is_empty())
}

fn normalize_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            b => {
                use std::fmt::Write;
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

fn extract_chapter_number(label: &str) -> Option<String> {
    let tokens: Vec<&str> = label
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
        .filter(|s| !s.is_empty())
        .collect();
    for (i, tok) in tokens.iter().enumerate() {
        if matches!(
            tok.to_ascii_lowercase().as_str(),
            "ch" | "chapter" | "ep" | "episode"
        ) {
            if let Some(next) = tokens.get(i + 1) {
                let cleaned = next.trim_end_matches('.');
                if cleaned.chars().any(|c| c.is_ascii_digit())
                    && cleaned.chars().all(|c| c.is_ascii_digit() || c == '.')
                {
                    return Some(cleaned.to_string());
                }
            }
        }
    }
    for tok in tokens {
        let cleaned = tok.trim_end_matches('.');
        if !cleaned.is_empty()
            && cleaned.chars().any(|c| c.is_ascii_digit())
            && cleaned.chars().all(|c| c.is_ascii_digit() || c == '.')
        {
            return Some(cleaned.to_string());
        }
    }
    None
}

fn is_placeholder_image_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("bg_transparency.png")
        || lower.contains("blank.gif")
        || lower.contains("histats.com")
}

fn extract_madara_holder_id(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    let sel =
        Selector::parse(r#"div[id^="manga-chapters-holder"][data-id], [id^="manga-chapters-holder"][data-id]"#)
            .ok()?;
    doc.select(&sel)
        .next()
        .and_then(|el| el.value().attr("data-id"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Extracts image URLs from Themesia `ts_reader.run({...})` inline scripts without executing JS.
pub fn extract_ts_reader_images(html: &str) -> Vec<String> {
    let doc = Html::parse_document(html);
    let Ok(script_sel) = Selector::parse("script") else {
        return Vec::new();
    };

    for script in doc.select(&script_sel) {
        let text = script.text().collect::<Vec<_>>().join("");
        let Some(pos) = text.find("ts_reader.run") else {
            continue;
        };
        let rest = &text[pos..];
        let Some(open_brace) = rest.find('{') else {
            continue;
        };
        if let Some(json_slice) = extract_balanced_json_object(&rest[open_brace..]) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_slice) {
                if let Some(sources) = val.get("sources").and_then(|v| v.as_array()) {
                    for src in sources {
                        if let Some(imgs) = src.get("images").and_then(|v| v.as_array()) {
                            let collected: Vec<String> = imgs
                                .iter()
                                .filter_map(|v| v.as_str())
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .collect();
                            if !collected.is_empty() {
                                return collected;
                            }
                        }
                    }
                }
            }
        }
    }
    Vec::new()
}

fn extract_balanced_json_object(s: &str) -> Option<&str> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escape = false;

    for (idx, ch) in s.char_indices() {
        if in_string {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&s[..=idx]);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_html_source(manifest_json: Option<&str>) -> HtmlTemplateSource {
        let cfg = CustomSourceConfig {
            id: "test-html".to_string(),
            name: "Test HTML".to_string(),
            kind: SourceKind::HtmlTemplate,
            base_url: "https://manga.example.org".to_string(),
            auth: SourceAuth::None,
            manifest_json: manifest_json.map(str::to_string),
            enabled: true,
        };
        HtmlTemplateSource::new(&cfg).expect("valid html template config")
    }

    #[test]
    fn test_madara_catalog_detail_and_pages_parsing() {
        let src = make_html_source(Some(r#"{"preset":"WordPressMadara"}"#));

        let catalog_html = r#"
            <html><body>
                <div class="c-tabs-item__content">
                    <div class="tab-thumb"><a href="/manga/solo-blade/"><img data-src="/wp-content/uploads/cover1.jpg"></a></div>
                    <div class="post-title"><h3><a href="/manga/solo-blade/">Solo Blade</a></h3></div>
                </div>
                <div class="c-tabs-item__content">
                    <div class="tab-thumb"><a href="https://evil.other.com/phish"><img src="https://evil.other.com/x.jpg"></a></div>
                    <div class="post-title"><h3><a href="https://evil.other.com/phish">Cross Origin</a></h3></div>
                </div>
            </body></html>
        "#;
        let catalog = src
            .parse_catalog_html(catalog_html, "https://manga.example.org/?s=&post_type=wp-manga")
            .unwrap();
        assert_eq!(catalog.len(), 1);
        assert_eq!(catalog[0].title, "Solo Blade");
        assert_eq!(catalog[0].id, "https://manga.example.org/manga/solo-blade/");
        assert_eq!(
            catalog[0].cover_url,
            "https://manga.example.org/wp-content/uploads/cover1.jpg"
        );

        let detail_html = r#"
            <html><body>
                <div class="post-title"><h1>Solo Blade</h1></div>
                <div class="summary_image"><img data-lazy-src="/wp-content/uploads/cover1-hd.jpg"></div>
                <div class="author-content"><a href="/author/kim">Kim Author</a></div>
                <div class="post-status"><div class="summary-content">OnGoing</div></div>
                <div class="description-summary"><div class="summary__content"><p>A hunter awakens.</p></div></div>
                <ul class="main version-chap">
                    <li class="wp-manga-chapter"><a href="/manga/solo-blade/chapter-2/">Chapter 2 - Rise</a></li>
                    <li class="wp-manga-chapter"><a href="/manga/solo-blade/chapter-1/">Chapter 1 - Start</a></li>
                </ul>
            </body></html>
        "#;
        let detail = src
            .parse_detail_html(
                detail_html,
                "https://manga.example.org/manga/solo-blade/",
                None,
            )
            .unwrap();
        assert_eq!(detail.item.title, "Solo Blade");
        assert_eq!(detail.item.author.as_deref(), Some("Kim Author"));
        assert_eq!(detail.item.status, "OnGoing");
        assert_eq!(detail.chapters.len(), 2);
        // Normalized to ascending order
        assert_eq!(detail.chapters[0].chapter_number, "1");
        assert_eq!(detail.chapters[1].chapter_number, "2");

        let reader_html = r#"
            <div class="reading-content">
                <div class="page-break"><img data-src="https://cdn.example.org/ch1/001.jpg"></div>
                <div class="page-break"><img data-lazy-src="/uploads/ch1/002.webp"></div>
            </div>
        "#;
        let pages = src
            .parse_pages_html(
                reader_html,
                "https://manga.example.org/manga/solo-blade/chapter-1/",
            )
            .unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].url, "https://cdn.example.org/ch1/001.jpg");
        assert_eq!(
            pages[1].url,
            "https://manga.example.org/uploads/ch1/002.webp"
        );
        assert!(pages[0]
            .headers
            .iter()
            .any(|(k, v)| k == "Referer" && v == "https://manga.example.org"));
    }

    #[test]
    fn test_themesia_ts_reader_fallback_and_chapters() {
        let src = make_html_source(Some(r#"{"preset":"WordPressMangaStream"}"#));

        let detail_html = r#"
            <h1 class="entry-title">Star Knight</h1>
            <div class="thumb"><img src="/covers/starknight.jpg"></div>
            <div id="chapterlist">
                <ul>
                    <li><a href="/star-knight-chapter-10/">Chapter 10</a></li>
                    <li><a href="/star-knight-chapter-9/">Chapter 9</a></li>
                </ul>
            </div>
        "#;
        let detail = src
            .parse_detail_html(detail_html, "https://manga.example.org/manga/star-knight/", None)
            .unwrap();
        assert_eq!(detail.chapters.len(), 2);
        assert_eq!(detail.chapters[0].chapter_number, "9");
        assert_eq!(detail.chapters[1].chapter_number, "10");

        let reader_html = r#"
            <html><body>
                <div id="readerarea"></div>
                <script>
                    ts_reader.run({"post_id":123,"sources":[{"source":"Default","images":["https://img.example.org/p1.jpg","https://img.example.org/p2.png"]}]});
                </script>
            </body></html>
        "#;
        let pages = src
            .parse_pages_html(
                reader_html,
                "https://manga.example.org/star-knight-chapter-9/",
            )
            .unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].url, "https://img.example.org/p1.jpg");
        assert_eq!(pages[1].url, "https://img.example.org/p2.png");
    }

    #[test]
    fn test_custom_css_selectors_and_validation() {
        let bad = parse_html_template_config(Some(r#"{"preset":"CustomCss"}"#));
        assert!(bad.is_err(), "CustomCss without selectors must be rejected");

        let custom = r#"{
            "preset": "CustomCss",
            "card_selector": ".comic-tile",
            "link_selector": "a.tile-link",
            "title_selector": ".tile-title",
            "cover_selector": "img",
            "chapter_selector": ".ep-row a",
            "page_selector": ".strip img",
            "page_attr": "data-url"
        }"#;
        let src = make_html_source(Some(custom));

        let cat_html = r#"
            <div class="comic-tile">
                <a class="tile-link" href="/series/neon-fox">
                    <img src="/img/fox.png">
                    <span class="tile-title">Neon Fox</span>
                </a>
            </div>
        "#;
        let items = src
            .parse_catalog_html(cat_html, "https://manga.example.org/list")
            .unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Neon Fox");

        let page_html = r#"
            <div class="strip">
                <img data-url="/pages/1.webp">
                <img data-url="/pages/2.webp">
            </div>
        "#;
        let pages = src
            .parse_pages_html(page_html, "https://manga.example.org/series/neon-fox/1")
            .unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].url, "https://manga.example.org/pages/1.webp");
    }

    #[test]
    fn test_cloudflare_challenge_detection() {
        let mut headers = HeaderMap::new();
        headers.insert("cf-mitigated", "challenge".parse().unwrap());
        assert!(detect_cloudflare_block(
            reqwest::StatusCode::FORBIDDEN,
            &headers,
            ""
        ));

        let empty_headers = HeaderMap::new();
        let cf_html = "<html><head><title>Just a moment...</title></head><body><script src='/cdn-cgi/challenge-platform/h/b/orchestrate/chl_page/v1'></script></body></html>";
        assert!(detect_cloudflare_block(
            reqwest::StatusCode::FORBIDDEN,
            &empty_headers,
            cf_html
        ));
        assert!(!detect_cloudflare_block(
            reqwest::StatusCode::OK,
            &empty_headers,
            "<html><body><title>Normal Manga Page</title></body></html>"
        ));
    }

    #[tokio::test]
    async fn test_unpaginated_custom_css_pagination_search_and_placeholder_filtering() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let _ = stream.read(&mut buf).await;
                    let body = r#"
                        <html><body>
                            <ul class="webtoon_list">
                                <li><a href="/en/s1"><img src="/c1.jpg"><strong class="title">Alpha Tower</strong></a></li>
                                <li><a href="/en/s2"><img src="/c2.jpg"><strong class="title">Beta Blade</strong></a></li>
                                <li><a href="/en/s3"><img src="/c3.jpg"><strong class="title">Gamma Tower</strong></a></li>
                            </ul>
                        </body></html>
                    "#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        let custom_manifest = r##"{
            "preset": "CustomCss",
            "catalog_path": "/en/genres",
            "card_selector": "ul.webtoon_list li",
            "link_selector": "a",
            "title_selector": "strong.title",
            "cover_selector": "img",
            "chapter_selector": "li a",
            "page_selector": "#_imageList img",
            "page_attr": "data-url"
        }"##;
        let cfg = CustomSourceConfig {
            id: "webtoon-local-test".to_string(),
            name: "Webtoon Test".to_string(),
            kind: SourceKind::HtmlTemplate,
            base_url: format!("http://{addr}"),
            auth: SourceAuth::None,
            manifest_json: Some(custom_manifest.to_string()),
            enabled: true,
        };
        let src = HtmlTemplateSource::new(&cfg).unwrap();

        let (p2, total) = src.fetch_catalog(&CatalogFilter::default(), 2, 2).await.unwrap();
        assert_eq!(total, 3);
        assert_eq!(p2.len(), 1);
        assert_eq!(p2[0].title, "Gamma Tower");

        let search_filter = CatalogFilter {
            query: Some("tower".to_string()),
            ..Default::default()
        };
        let (found, found_total) = src.fetch_catalog(&search_filter, 24, 0).await.unwrap();
        assert_eq!(found_total, 2);
        assert_eq!(found.len(), 2);

        let reader_html = r#"
            <div id="_imageList">
                <img src="https://static.example.com/bg_transparency.png" data-url="https://cdn.example.com/1.jpg">
                <img src="https://static.example.com/bg_transparency.png">
                <img src="https://s10.histats.com/pixel.gif">
            </div>
        "#;
        let pages = src
            .parse_pages_html(reader_html, &format!("http://{addr}/en/s1/ep1"))
            .unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].url, "https://cdn.example.com/1.jpg");

        let madara_id = extract_madara_holder_id(
            r#"<div id="manga-chapters-holder-991" data-id="991"></div>"#,
        );
        assert_eq!(madara_id.as_deref(), Some("991"));

        server.abort();
    }
}
