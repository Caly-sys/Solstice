use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use anyhow::Result;
use epub::doc::{EpubDoc, NavPoint, ResourceItem, SpineItem};

use crate::formats::cbz::image_dimensions_from_bytes;
use crate::formats::BookContainer;
use crate::types::{EpubContentBlock, EpubSpineItem, TocItem};

/// Summary of a single EPUB spine item used to classify whether an EPUB is image-based (manga/comic).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpineItemAnalysis {
    pub is_image_resource: bool,
    pub image_count: usize,
    pub text_char_count: usize,
}

impl SpineItemAnalysis {
    /// Returns true if this spine item represents an image page (direct image resource,
    /// or an XHTML wrapper containing at least one image and minimal prose text).
    pub fn is_image_page(&self) -> bool {
        self.is_image_resource || (self.image_count > 0 && self.text_char_count < 150)
    }
}

/// Determine whether an EPUB is image-based (manga/comic) from its spine item analyses.
/// Returns true if there is at least one spine item and >= 60% of spine items are image pages.
pub fn detect_image_based_epub(analyses: &[SpineItemAnalysis]) -> bool {
    if analyses.is_empty() {
        return false;
    }
    let image_page_count = analyses.iter().filter(|a| a.is_image_page()).count();
    image_page_count * 5 >= analyses.len() * 3
}

pub struct EpubBookContainer {
    _path: PathBuf,
    doc: Mutex<EpubDoc<BufReader<File>>>,
    total_pages: usize,
    toc_items: Vec<TocItem>,
    spine_titles: Vec<String>,
    is_image_based: bool,
    image_pages: Vec<PathBuf>,
}

impl EpubBookContainer {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let p = path.as_ref();
        let mut doc = EpubDoc::new(p)
            .map_err(|e| anyhow::anyhow!("Failed to open EPUB document {:?}: {}", p, e))?;

        let total_pages = doc.get_num_chapters();
        let mut toc_items = extract_toc(&doc.toc, &doc.resources, &doc.spine);

        // Precompute spine chapter titles and analyze spine items for image-based EPUB detection
        let mut spine_titles = Vec::with_capacity(total_pages);
        let mut analyses = Vec::with_capacity(total_pages);
        let mut candidate_image_pages: Vec<PathBuf> = Vec::new();
        let mut seen_images: HashSet<PathBuf> = HashSet::new();
        let mut spine_to_image_index: Vec<Option<usize>> = Vec::with_capacity(total_pages);

        for i in 0..total_pages {
            let (spine_path, spine_mime, direct_path) = doc
                .spine
                .get(i)
                .and_then(|s| doc.resources.get(&s.idref))
                .map(|r| {
                    (
                        r.path.to_string_lossy().replace('\\', "/"),
                        r.mime.clone(),
                        Some(r.path.clone()),
                    )
                })
                .unwrap_or_else(|| (String::new(), String::new(), None));

            let toc_title = toc_items
                .iter()
                .find(|t| t.target_index == i)
                .map(|t| t.title.clone())
                .filter(|t| !t.is_empty());

            if spine_mime.starts_with("image/") {
                if let Some(img_path) = direct_path {
                    let img_idx = if seen_images.insert(img_path.clone()) {
                        let idx = candidate_image_pages.len();
                        candidate_image_pages.push(img_path);
                        Some(idx)
                    } else {
                        candidate_image_pages.iter().position(|x| x == &img_path)
                    };
                    spine_to_image_index.push(img_idx);
                    analyses.push(SpineItemAnalysis {
                        is_image_resource: true,
                        image_count: 1,
                        text_char_count: 0,
                    });
                } else {
                    spine_to_image_index.push(None);
                    analyses.push(SpineItemAnalysis {
                        is_image_resource: true,
                        image_count: 0,
                        text_char_count: 0,
                    });
                }
                spine_titles.push(toc_title.unwrap_or_else(|| format!("Chapter {}", i + 1)));
                continue;
            }

            let html_opt = if doc.set_current_chapter(i) {
                doc.get_current_str().map(|(html, _)| html)
            } else {
                None
            };

            let title = toc_title.unwrap_or_else(|| {
                html_opt
                    .as_deref()
                    .and_then(extract_html_title)
                    .unwrap_or_else(|| format!("Chapter {}", i + 1))
            });
            spine_titles.push(title);

            if let Some(html) = html_opt {
                let img_refs = extract_all_image_refs_in_html(&html);
                let mut resolved_paths = Vec::new();
                for href in &img_refs {
                    let resolved = resolve_epub_relative_path(&spine_path, href);
                    if let Some(matched) = lookup_resource_path(&doc.resources, &resolved) {
                        resolved_paths.push(matched);
                    }
                }

                let text_char_count = html_to_plain_text(&html).trim().chars().count();
                analyses.push(SpineItemAnalysis {
                    is_image_resource: false,
                    image_count: resolved_paths.len(),
                    text_char_count,
                });

                let mut first_img_idx = None;
                for img_path in resolved_paths {
                    if seen_images.insert(img_path.clone()) {
                        let idx = candidate_image_pages.len();
                        if first_img_idx.is_none() {
                            first_img_idx = Some(idx);
                        }
                        candidate_image_pages.push(img_path);
                    } else if first_img_idx.is_none() {
                        first_img_idx = candidate_image_pages.iter().position(|x| x == &img_path);
                    }
                }
                spine_to_image_index.push(first_img_idx);
            } else {
                spine_to_image_index.push(None);
                analyses.push(SpineItemAnalysis {
                    is_image_resource: false,
                    image_count: 0,
                    text_char_count: 0,
                });
            }
        }

        let is_image_based =
            detect_image_based_epub(&analyses) && !candidate_image_pages.is_empty();
        let image_pages = if is_image_based {
            candidate_image_pages
        } else {
            Vec::new()
        };

        if is_image_based {
            let max_idx = image_pages.len().saturating_sub(1);
            for item in &mut toc_items {
                if let Some(mapped) = spine_to_image_index
                    .get(item.target_index)
                    .and_then(|opt| *opt)
                {
                    item.target_index = mapped;
                } else {
                    item.target_index = item.target_index.min(max_idx);
                }
            }
        }

        // Reset to first chapter
        let _ = doc.set_current_chapter(0);

        Ok(Self {
            _path: p.to_path_buf(),
            doc: Mutex::new(doc),
            total_pages,
            toc_items,
            spine_titles,
            is_image_based,
            image_pages,
        })
    }

    /// Returns true if this EPUB was detected as an image-based (manga/comic) EPUB.
    pub fn is_image_based(&self) -> bool {
        self.is_image_based
    }
}

impl BookContainer for EpubBookContainer {
    fn is_image_based(&self) -> bool {
        self.is_image_based
    }

    fn page_count(&self) -> usize {
        if self.is_image_based {
            self.image_pages.len()
        } else {
            self.total_pages
        }
    }

    fn load_page_bytes(&self, index: usize) -> Result<Vec<u8>> {
        if self.is_image_based {
            let img_path = self.image_pages.get(index).ok_or_else(|| {
                anyhow::anyhow!(
                    "Image page index {} out of bounds (total {})",
                    index,
                    self.image_pages.len()
                )
            })?;
            let mut doc = self
                .doc
                .lock()
                .map_err(|_| anyhow::anyhow!("Epub mutex poisoned"))?;
            if let Some(bytes) = doc.get_resource_by_path(img_path) {
                return Ok(bytes);
            }
            anyhow::bail!(
                "Failed to load image resource {:?} for EPUB page {}",
                img_path,
                index
            );
        }

        if index >= self.total_pages {
            anyhow::bail!(
                "Spine index {} out of bounds (total {})",
                index,
                self.total_pages
            );
        }

        let mut doc = self
            .doc
            .lock()
            .map_err(|_| anyhow::anyhow!("Epub mutex poisoned"))?;

        let spine_path = spine_resource_path(&doc, index);

        if !doc.set_current_chapter(index) {
            anyhow::bail!("Failed to seek to spine index {}", index);
        }

        // 1. If the current resource itself is an image, return its bytes directly
        if let Some(mime) = doc.get_current_mime() {
            if mime.starts_with("image/") {
                if let Some((bytes, _)) = doc.get_current() {
                    return Ok(bytes);
                }
            }
        }

        // 2. If it's an XHTML/HTML spine item, check if it displays a prominent image
        if let Some((html, _)) = doc.get_current_str() {
            if let Some(img_ref) = find_image_ref_in_html(&html) {
                let resolved = resolve_epub_relative_path(&spine_path, &img_ref);
                if let Some(target_path) = lookup_resource_path(&doc.resources, &resolved) {
                    if let Some(bytes) = doc.get_resource_by_path(&target_path) {
                        return Ok(bytes);
                    }
                }
            }
        }

        // 3. Fallback: return raw bytes of current spine item
        if let Some((bytes, _)) = doc.get_current() {
            return Ok(bytes);
        }

        // 4. Fallback for page 0: cover bytes
        if index == 0 {
            if let Some((cover_bytes, _)) = doc.get_cover() {
                return Ok(cover_bytes);
            }
        }

        anyhow::bail!("No bytes available for EPUB spine item at index {}", index)
    }

    fn load_cover_bytes(&self) -> Result<Option<Vec<u8>>> {
        let mut doc = self
            .doc
            .lock()
            .map_err(|_| anyhow::anyhow!("Epub mutex poisoned"))?;

        // 1. Built-in EPUB cover discovery
        if let Some((bytes, _)) = doc.get_cover() {
            return Ok(Some(bytes));
        }

        // 2. Search resources for image items named or ID'd with 'cover'
        let mut cover_path = None;
        for (id, res) in &doc.resources {
            if res.mime.starts_with("image/") {
                let id_lower = id.to_ascii_lowercase();
                let path_lower = res.path.to_string_lossy().to_ascii_lowercase();
                if id_lower.contains("cover") || path_lower.contains("cover") {
                    cover_path = Some(res.path.clone());
                    break;
                }
            }
        }

        if let Some(path) = cover_path {
            if let Some(bytes) = doc.get_resource_by_path(&path) {
                return Ok(Some(bytes));
            }
        }

        // 3. Fallback: try first page
        drop(doc);
        if let Ok(bytes) = self.load_page_bytes(0) {
            return Ok(Some(bytes));
        }

        Ok(None)
    }

    fn get_page_dimensions(&self, index: usize) -> Result<(u32, u32)> {
        match self.load_page_bytes(index) {
            Ok(bytes) => {
                if let Ok(dims) = image_dimensions_from_bytes(&bytes) {
                    return Ok(dims);
                }
                // Default portrait page dimensions for non-image / text-based EPUB pages
                Ok((800, 1200))
            }
            Err(_) => Ok((800, 1200)),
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
        self.toc_items.clone()
    }

    fn load_epub_spine(&self, index: usize) -> Result<EpubSpineItem> {
        if index >= self.total_pages {
            anyhow::bail!(
                "Spine index {} out of bounds (total {})",
                index,
                self.total_pages
            );
        }

        let mut doc = self
            .doc
            .lock()
            .map_err(|_| anyhow::anyhow!("Epub mutex poisoned"))?;

        let spine_path = spine_resource_path(&doc, index);

        if !doc.set_current_chapter(index) {
            anyhow::bail!("Failed to set EPUB chapter index {}", index);
        }

        let content_html = match doc.get_current_str() {
            Some((html, _)) => html,
            None => match doc.get_current() {
                Some((bytes, _)) => String::from_utf8_lossy(&bytes).to_string(),
                None => anyhow::bail!("Failed to load spine content at index {}", index),
            },
        };

        let text_plain = html_to_plain_text(&content_html);
        let title = self.spine_titles.get(index).cloned().unwrap_or_else(|| {
            extract_html_title(&content_html).unwrap_or_else(|| format!("Chapter {}", index + 1))
        });

        let blocks = parse_html_to_blocks(&content_html, index, |href| {
            let resolved = resolve_epub_relative_path(&spine_path, href);
            if resolved.is_empty() {
                return None;
            }
            let matched_path = lookup_resource_path(&doc.resources, &resolved)?;
            let bytes = doc.get_resource_by_path(&matched_path)?;
            if bytes.is_empty() {
                return None;
            }
            Some((resolved, bytes))
        });

        Ok(EpubSpineItem {
            index,
            title,
            content_html,
            text_plain,
            blocks,
        })
    }
}

fn spine_resource_path(doc: &EpubDoc<BufReader<File>>, index: usize) -> String {
    doc.spine
        .get(index)
        .and_then(|s| doc.resources.get(&s.idref))
        .map(|r| r.path.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

/// Resolve an EPUB href relative to a spine item's archive path.
///
/// - Strips `#fragment` and `?query`.
/// - Percent-decodes `%XX` sequences (UTF-8 safe).
/// - Normalizes `\` to `/`.
/// - If `href` starts with `/`, resolves from archive root; otherwise resolves relative to
///   the directory of `spine_path`, collapsing `.` and `..` segments cleanly.
pub fn resolve_epub_relative_path(spine_path: &str, href: &str) -> String {
    let trimmed = href.trim();
    let without_fragment = trimmed.split('#').next().unwrap_or("");
    let without_query = without_fragment.split('?').next().unwrap_or("");
    if without_query.is_empty() {
        return String::new();
    }

    let decoded_href = percent_decode_utf8(without_query);
    let normalized_href = decoded_href.replace('\\', "/");
    let normalized_spine = spine_path.replace('\\', "/");

    let mut segments: Vec<&str> = Vec::new();
    if !normalized_href.starts_with('/') {
        let base_dir = match normalized_spine.rfind('/') {
            Some(pos) => &normalized_spine[..pos],
            None => "",
        };
        for seg in base_dir.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    segments.pop();
                }
                other => segments.push(other),
            }
        }
    }

    for seg in normalized_href.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }

    segments.join("/")
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Look up an EPUB resource path from `doc.resources` using exact match first,
/// followed by case-insensitive key/path matching and path-boundary suffix fallback.
pub fn lookup_resource_path(
    resources: &HashMap<String, ResourceItem>,
    resolved_path: &str,
) -> Option<PathBuf> {
    let entries: Vec<(&str, &Path)> = resources
        .iter()
        .map(|(id, res)| (id.as_str(), res.path.as_path()))
        .collect();
    lookup_resource_in_entries(&entries, resolved_path)
}

fn lookup_resource_in_entries(entries: &[(&str, &Path)], resolved_path: &str) -> Option<PathBuf> {
    let normalized = resolved_path.replace('\\', "/");
    let target = normalized.trim_start_matches('/');
    if target.is_empty() {
        return None;
    }

    // 1. Exact path match
    for &(_, path) in entries {
        let p = path.to_string_lossy().replace('\\', "/");
        if p.trim_start_matches('/') == target {
            return Some(path.to_path_buf());
        }
    }

    // 2. Exact resource key match
    for &(id, path) in entries {
        if id == target {
            return Some(path.to_path_buf());
        }
    }

    // 3. Case-insensitive path or key match
    let target_lower = target.to_ascii_lowercase();
    for &(id, path) in entries {
        let p = path.to_string_lossy().replace('\\', "/");
        let p_lower = p.trim_start_matches('/').to_ascii_lowercase();
        if p_lower == target_lower || id.to_ascii_lowercase() == target_lower {
            return Some(path.to_path_buf());
        }
    }

    // 4. Case-insensitive path-boundary suffix fallback
    let suffix = format!("/{}", target_lower);
    for &(_, path) in entries {
        let p = path.to_string_lossy().replace('\\', "/");
        let p_lower = p.trim_start_matches('/').to_ascii_lowercase();
        if p_lower.ends_with(&suffix) {
            return Some(path.to_path_buf());
        }
    }

    None
}

/// Recursively extract TOC items from EPUB NavPoints.
fn extract_toc(
    nav_points: &[NavPoint],
    resources: &HashMap<String, ResourceItem>,
    spine: &[SpineItem],
) -> Vec<TocItem> {
    let mut items = Vec::new();
    traverse_nav_points(nav_points, 0, resources, spine, &mut items);
    items
}

fn traverse_nav_points(
    points: &[NavPoint],
    level: usize,
    resources: &HashMap<String, ResourceItem>,
    spine: &[SpineItem],
    out: &mut Vec<TocItem>,
) {
    for pt in points {
        let content_str = pt.content.to_string_lossy();
        let path_part = content_str.split('#').next().unwrap_or("").trim();

        let target_index = spine
            .iter()
            .position(|s| {
                if let Some(res) = resources.get(&s.idref) {
                    let res_path_str = res.path.to_string_lossy();
                    res_path_str == path_part
                        || res_path_str.ends_with(path_part)
                        || path_part.ends_with(res_path_str.as_ref())
                } else {
                    false
                }
            })
            .unwrap_or(0);

        out.push(TocItem {
            title: pt.label.trim().to_string(),
            target_index,
            level,
        });

        traverse_nav_points(&pt.children, level + 1, resources, spine, out);
    }
}

/// Inspect HTML for `<title>` or `<h1>`..`<h3>` header text.
pub fn extract_html_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();

    for tag in &["<title>", "<h1>", "<h2>", "<h3>"] {
        if let Some(start) = lower.find(tag) {
            let content_start = start + tag.len();
            let close_tag = format!("</{}", &tag[1..]);
            if let Some(end) = lower[content_start..].find(&close_tag) {
                let title_slice = &html[content_start..content_start + end];
                let cleaned = html_to_plain_text(title_slice).trim().to_string();
                if !cleaned.is_empty() {
                    return Some(cleaned);
                }
            }
        }
    }
    None
}

/// Extract an HTML attribute value from the inner text of an opening tag (without `<` and `>`).
fn extract_html_attr(tag_content: &str, attr_names: &[&str]) -> Option<String> {
    let lower = tag_content.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for &attr in attr_names {
        let attr_lower = attr.to_ascii_lowercase();
        let mut search_from = 0;
        while let Some(rel_pos) = lower[search_from..].find(&attr_lower) {
            let pos = search_from + rel_pos;
            search_from = pos + attr_lower.len();

            if pos == 0 || !bytes[pos - 1].is_ascii_whitespace() {
                continue;
            }

            let mut idx = pos + attr_lower.len();
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if idx >= bytes.len() || bytes[idx] != b'=' {
                continue;
            }
            idx += 1;

            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if idx >= bytes.len() {
                continue;
            }

            let quote = bytes[idx];
            if quote == b'"' || quote == b'\'' {
                let val_start = idx + 1;
                if let Some(rel_end) = tag_content[val_start..].find(quote as char) {
                    return Some(tag_content[val_start..val_start + rel_end].to_string());
                }
            } else {
                let val_start = idx;
                let rel_end = tag_content[val_start..]
                    .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
                    .unwrap_or(tag_content.len() - val_start);
                return Some(tag_content[val_start..val_start + rel_end].to_string());
            }
        }
    }
    None
}

/// Extract all image references (`<img>` and SVG `<image>`) from HTML in document order.
pub fn extract_all_image_refs_in_html(html: &str) -> Vec<String> {
    let mut refs = Vec::new();
    let chars: Vec<char> = html.chars().collect();
    let mut i = 0;
    let mut skip_depth: usize = 0;

    while i < chars.len() {
        if chars[i] == '<' {
            // Skip HTML comments
            if i + 3 < chars.len()
                && chars[i + 1] == '!'
                && chars[i + 2] == '-'
                && chars[i + 3] == '-'
            {
                i += 4;
                while i + 2 < chars.len() {
                    if chars[i] == '-' && chars[i + 1] == '-' && chars[i + 2] == '>' {
                        i += 3;
                        break;
                    }
                    i += 1;
                }
                continue;
            }

            let (raw_tag, next_i) = read_html_tag(&chars, i);
            i = next_i;

            let trimmed = raw_tag.trim();
            let is_closing = trimmed.starts_with('/');
            let is_self_closing = trimmed.ends_with('/');
            let body = trimmed.trim_start_matches('/').trim_end_matches('/');
            let tag_base = body
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();

            if tag_base == "script" || tag_base == "style" {
                if is_closing {
                    skip_depth = skip_depth.saturating_sub(1);
                } else if !is_self_closing {
                    skip_depth += 1;
                }
            } else if skip_depth == 0 && !is_closing && (tag_base == "img" || tag_base == "image") {
                if let Some(src) = extract_html_attr(body, &["src", "xlink:href", "href"]) {
                    let src_trimmed = src.trim();
                    if !src_trimmed.is_empty() {
                        refs.push(src_trimmed.to_string());
                    }
                }
            }
            continue;
        }
        i += 1;
    }

    refs
}

/// Find the first referenced image path from `<img>` or `<image>` tag in HTML.
pub fn find_image_ref_in_html(html: &str) -> Option<String> {
    extract_all_image_refs_in_html(html).into_iter().next()
}

/// Parse EPUB XHTML into ordered `EpubContentBlock`s (`Heading`, `Paragraph`, `Image`).
pub fn parse_html_to_blocks<F>(
    html: &str,
    spine_index: usize,
    mut resolve_image: F,
) -> Vec<EpubContentBlock>
where
    F: FnMut(&str) -> Option<(String, Vec<u8>)>,
{
    let mut blocks: Vec<EpubContentBlock> = Vec::new();
    let mut current_text = String::new();
    let mut active_heading: Option<u8> = None;
    let mut skip_depth: usize = 0;
    let mut img_counter: usize = 0;

    let chars: Vec<char> = html.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c == '<' {
            // Skip HTML comments <!-- ... -->
            if i + 3 < chars.len()
                && chars[i + 1] == '!'
                && chars[i + 2] == '-'
                && chars[i + 3] == '-'
            {
                i += 4;
                while i + 2 < chars.len() {
                    if chars[i] == '-' && chars[i + 1] == '-' && chars[i + 2] == '>' {
                        i += 3;
                        break;
                    }
                    i += 1;
                }
                continue;
            }

            let (raw_tag, next_i) = read_html_tag(&chars, i);
            i = next_i;

            let trimmed = raw_tag.trim();
            if trimmed.starts_with('!') || trimmed.starts_with('?') {
                continue;
            }

            let is_closing = trimmed.starts_with('/');
            let is_self_closing = trimmed.ends_with('/');
            let body = trimmed.trim_start_matches('/').trim_end_matches('/');
            let tag_base = body
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();

            if tag_base == "head" || tag_base == "script" || tag_base == "style" {
                if is_closing {
                    skip_depth = skip_depth.saturating_sub(1);
                } else if !is_self_closing {
                    skip_depth += 1;
                }
                continue;
            }

            if skip_depth > 0 {
                continue;
            }

            match tag_base.as_str() {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    let level = tag_base.as_bytes()[1] - b'0';
                    if is_closing {
                        flush_block_text(&mut blocks, &mut current_text, active_heading);
                        active_heading = None;
                    } else {
                        flush_block_text(&mut blocks, &mut current_text, active_heading);
                        if !is_self_closing {
                            active_heading = Some(level);
                        }
                    }
                }
                "img" | "image" if !is_closing => {
                    if let Some(src) = extract_html_attr(body, &["src", "xlink:href", "href"]) {
                        let alt = extract_html_attr(body, &["alt"])
                            .map(|a| decode_html_entities(&a))
                            .unwrap_or_default();
                        if let Some((resolved_key, bytes)) = resolve_image(&src) {
                            flush_block_text(&mut blocks, &mut current_text, active_heading);
                            let key =
                                format!("spine-{}-img-{}-{}", spine_index, img_counter, resolved_key);
                            img_counter += 1;
                            blocks.push(EpubContentBlock::Image {
                                key,
                                alt,
                                bytes: Arc::new(bytes),
                            });
                        }
                    }
                }
                "p" | "div" | "blockquote" | "li" | "tr" | "hr" | "section" | "article"
                | "figure" | "figcaption" => {
                    flush_block_text(&mut blocks, &mut current_text, active_heading);
                }
                "br" if !current_text.is_empty() && !current_text.ends_with('\n') => {
                    current_text.push('\n');
                }
                _ => {}
            }
            continue;
        }

        if skip_depth > 0 {
            i += 1;
            continue;
        }

        if c == '&' {
            if let Some((decoded, next_i)) = decode_entity_at(&chars, i) {
                current_text.push(decoded);
                i = next_i;
                continue;
            }
        }

        current_text.push(c);
        i += 1;
    }

    flush_block_text(&mut blocks, &mut current_text, active_heading);
    blocks
}

fn read_html_tag(chars: &[char], start: usize) -> (String, usize) {
    let mut tag = String::new();
    let mut i = start + 1;
    let mut in_quote: Option<char> = None;

    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = in_quote {
            if ch == q {
                in_quote = None;
            }
            tag.push(ch);
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
            tag.push(ch);
        } else if ch == '>' {
            return (tag, i + 1);
        } else {
            tag.push(ch);
        }
        i += 1;
    }

    (tag, i)
}

fn flush_block_text(
    blocks: &mut Vec<EpubContentBlock>,
    current_text: &mut String,
    active_heading: Option<u8>,
) {
    let cleaned = normalize_block_text(current_text);
    current_text.clear();
    if cleaned.is_empty() {
        return;
    }
    if let Some(level) = active_heading {
        blocks.push(EpubContentBlock::Heading {
            level,
            text: cleaned,
        });
    } else {
        blocks.push(EpubContentBlock::Paragraph(cleaned));
    }
}

fn normalize_block_text(s: &str) -> String {
    let mut lines = Vec::new();
    for raw_line in s.split('\n') {
        let mut line = String::new();
        let mut prev_space = false;
        for ch in raw_line.chars() {
            if ch.is_whitespace() {
                if !line.is_empty() && !prev_space {
                    line.push(' ');
                    prev_space = true;
                }
            } else {
                line.push(ch);
                prev_space = false;
            }
        }
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            lines.push(trimmed.to_string());
        }
    }
    lines.join("\n")
}

fn decode_entity_at(chars: &[char], amp_index: usize) -> Option<(char, usize)> {
    let mut entity = String::new();
    let mut j = amp_index + 1;
    while j < chars.len()
        && j < amp_index + 10
        && chars[j] != ';'
        && chars[j] != '<'
        && chars[j] != '&'
        && !chars[j].is_whitespace()
    {
        entity.push(chars[j]);
        j += 1;
    }
    if j >= chars.len() || chars[j] != ';' {
        return None;
    }

    let decoded = match entity.as_str() {
        "nbsp" => Some(' '),
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "mdash" => Some('—'),
        "ndash" => Some('–'),
        "hellip" => Some('…'),
        "ldquo" => Some('“'),
        "rdquo" => Some('”'),
        "lsquo" => Some('‘'),
        "rsquo" => Some('’'),
        s if s.starts_with('#') => {
            if s.starts_with("#x") || s.starts_with("#X") {
                u32::from_str_radix(&s[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            } else {
                s[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
        }
        _ => None,
    }?;

    Some((decoded, j + 1))
}

fn decode_html_entities(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '&' {
            if let Some((decoded, next_i)) = decode_entity_at(&chars, i) {
                out.push(decoded);
                i = next_i;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Convert HTML content to readable plain text.
/// Strips script and style tags completely, transforms block tags to newlines, and decodes HTML entities.
pub fn html_to_plain_text(html: &str) -> String {
    let mut result = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut current_tag = String::new();
    let mut skip_content_depth: usize = 0;
    let mut is_closing_tag = false;

    let chars: Vec<char> = html.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '<' {
            in_tag = true;
            current_tag.clear();
            is_closing_tag = false;
            if i + 1 < chars.len() && chars[i + 1] == '/' {
                is_closing_tag = true;
                i += 1;
            }
            i += 1;
            continue;
        }

        if in_tag {
            if c == '>' {
                in_tag = false;
                let tag_name = current_tag
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let tag_base = tag_name.trim_end_matches('/');

                if tag_base == "script" || tag_base == "style" {
                    if is_closing_tag {
                        skip_content_depth = skip_content_depth.saturating_sub(1);
                    } else if !current_tag.ends_with('/') {
                        skip_content_depth += 1;
                    }
                } else if skip_content_depth == 0 {
                    match tag_base {
                        "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "tr" => {
                            if !result.ends_with("\n\n") && !result.is_empty() {
                                if result.ends_with('\n') {
                                    result.push('\n');
                                } else {
                                    result.push_str("\n\n");
                                }
                            }
                        }
                        "br" | "hr" | "li" if !result.ends_with('\n') && !result.is_empty() => {
                            result.push('\n');
                        }
                        _ => {}
                    }
                }
                i += 1;
                continue;
            } else {
                current_tag.push(c);
                i += 1;
                continue;
            }
        }

        if skip_content_depth > 0 {
            i += 1;
            continue;
        }

        if c == '&' {
            if let Some((decoded, next_i)) = decode_entity_at(&chars, i) {
                result.push(decoded);
                i = next_i;
                continue;
            }
        }

        result.push(c);
        i += 1;
    }

    clean_plain_text(&result)
}

fn clean_plain_text(s: &str) -> String {
    let mut out = String::new();
    let mut empty_line_count = 0;

    for line in s.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            empty_line_count += 1;
            if empty_line_count <= 1 && !out.is_empty() {
                out.push('\n');
            }
        } else {
            empty_line_count = 0;
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(trimmed);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_html_to_plain_text() {
        let sample_html = r#"
            <!DOCTYPE html>
            <html>
            <head>
                <style>body { font-size: 14px; color: #333; }</style>
                <title>Chapter 1: The Awakening</title>
            </head>
            <body>
                <h1>Chapter 1: The Awakening</h1>
                <p>It was a dark &amp; stormy night.&nbsp;Rain battered the window.</p>
                <p>A sudden flash of lightning illuminated the room&#58;</p>
                <div>&ldquo;Who&rsquo;s there?&rdquo; she whispered.</div>
            </body>
            </html>
        "#;

        let plain = html_to_plain_text(sample_html);
        assert!(!plain.contains("font-size"));
        assert!(plain.contains("Chapter 1: The Awakening"));
        assert!(plain.contains("It was a dark & stormy night. Rain battered the window."));
        assert!(plain.contains("A sudden flash of lightning illuminated the room:"));
    }

    #[test]
    fn test_extract_html_title() {
        let sample = "<html><head><title>My Novel Title</title></head><body><h1>Heading</h1></body></html>";
        assert_eq!(extract_html_title(sample), Some("My Novel Title".to_string()));

        let sample_no_title = "<html><body><h2>Chapter Subtitle</h2></body></html>";
        assert_eq!(extract_html_title(sample_no_title), Some("Chapter Subtitle".to_string()));
    }

    #[test]
    fn test_find_image_ref_in_html() {
        let html1 = r#"<div><img src="images/cover.jpg" alt="cover"/></div>"#;
        assert_eq!(find_image_ref_in_html(html1), Some("images/cover.jpg".to_string()));

        let html2 = r#"<svg><image xlink:href="images/page_001.png"/></svg>"#;
        assert_eq!(find_image_ref_in_html(html2), Some("images/page_001.png".to_string()));
    }

    #[test]
    fn test_resolve_epub_relative_path() {
        assert_eq!(
            resolve_epub_relative_path("OEBPS/Text/ch1.xhtml", "../Images/001.jpg"),
            "OEBPS/Images/001.jpg"
        );
        assert_eq!(
            resolve_epub_relative_path("OEBPS/Text/ch1.xhtml", "../Images/page%2001.jpg?width=800#top"),
            "OEBPS/Images/page 01.jpg"
        );
        assert_eq!(
            resolve_epub_relative_path("OEBPS/Text/ch1.xhtml", "/Images/cover.png#frag"),
            "Images/cover.png"
        );
        assert_eq!(
            resolve_epub_relative_path("ch1.xhtml", "./images/./001.webp?v=2"),
            "images/001.webp"
        );
        assert_eq!(
            resolve_epub_relative_path("OEBPS\\Text\\ch1.xhtml", "..\\Images\\caf%C3%A9.png"),
            "OEBPS/Images/café.png"
        );
    }

    #[test]
    fn test_lookup_resource_path_case_insensitive_fallback() {
        let p1 = PathBuf::from("OEBPS/Images/Page_001.JPG");
        let entries = vec![("img-001", p1.as_path())];

        assert_eq!(
            lookup_resource_in_entries(&entries, "OEBPS/Images/Page_001.JPG"),
            Some(PathBuf::from("OEBPS/Images/Page_001.JPG"))
        );
        assert_eq!(
            lookup_resource_in_entries(&entries, "oebps/images/page_001.jpg"),
            Some(PathBuf::from("OEBPS/Images/Page_001.JPG"))
        );
        assert_eq!(
            lookup_resource_in_entries(&entries, "IMG-001"),
            Some(PathBuf::from("OEBPS/Images/Page_001.JPG"))
        );
    }

    #[test]
    fn test_detect_image_based_epub() {
        // Empty spine -> false
        assert!(!detect_image_based_epub(&[]));

        // Manga EPUB: 4 image wrapper XHTML pages + 1 colophon text page (80% >= 60%) -> true
        let manga_spine = vec![
            SpineItemAnalysis { is_image_resource: false, image_count: 1, text_char_count: 10 },
            SpineItemAnalysis { is_image_resource: false, image_count: 1, text_char_count: 0 },
            SpineItemAnalysis { is_image_resource: true, image_count: 1, text_char_count: 0 },
            SpineItemAnalysis { is_image_resource: false, image_count: 1, text_char_count: 25 },
            SpineItemAnalysis { is_image_resource: false, image_count: 0, text_char_count: 400 },
        ];
        assert!(detect_image_based_epub(&manga_spine));

        // Light novel EPUB: 1 illustration page + 4 long prose chapters (20% < 60%) -> false
        let novel_spine = vec![
            SpineItemAnalysis { is_image_resource: false, image_count: 1, text_char_count: 12 },
            SpineItemAnalysis { is_image_resource: false, image_count: 1, text_char_count: 3500 },
            SpineItemAnalysis { is_image_resource: false, image_count: 0, text_char_count: 4200 },
            SpineItemAnalysis { is_image_resource: false, image_count: 2, text_char_count: 2800 },
            SpineItemAnalysis { is_image_resource: false, image_count: 0, text_char_count: 5000 },
        ];
        assert!(!detect_image_based_epub(&novel_spine));

        // Boundary: 3/5 = 60% -> true; 2/5 = 40% -> false
        let boundary_60 = vec![
            SpineItemAnalysis { is_image_resource: false, image_count: 1, text_char_count: 0 },
            SpineItemAnalysis { is_image_resource: false, image_count: 1, text_char_count: 0 },
            SpineItemAnalysis { is_image_resource: false, image_count: 1, text_char_count: 0 },
            SpineItemAnalysis { is_image_resource: false, image_count: 0, text_char_count: 500 },
            SpineItemAnalysis { is_image_resource: false, image_count: 0, text_char_count: 500 },
        ];
        assert!(detect_image_based_epub(&boundary_60));
    }

    #[test]
    fn test_parse_html_to_blocks_preserves_order() {
        let html = r#"
            <html>
            <head><title>Ignored Title</title><style>p { color: red; }</style></head>
            <body>
                <h1>Chapter 1</h1>
                <p>First paragraph with &amp; entity.</p>
                <div><img src="../Images/illus_01.jpg" alt="Hero &amp; sword"/></div>
                <p>Second paragraph after image.</p>
            </body>
            </html>
        "#;

        let blocks = parse_html_to_blocks(html, 0, |href| {
            let resolved = resolve_epub_relative_path("OEBPS/Text/ch1.xhtml", href);
            Some((resolved, vec![1, 2, 3, 4]))
        });

        assert_eq!(blocks.len(), 4);
        match &blocks[0] {
            EpubContentBlock::Heading { level, text } => {
                assert_eq!(*level, 1);
                assert_eq!(text, "Chapter 1");
            }
            other => panic!("Expected Heading, got {:?}", other),
        }
        match &blocks[1] {
            EpubContentBlock::Paragraph(text) => {
                assert_eq!(text, "First paragraph with & entity.");
            }
            other => panic!("Expected Paragraph, got {:?}", other),
        }
        match &blocks[2] {
            EpubContentBlock::Image { key, alt, bytes } => {
                assert!(key.contains("OEBPS/Images/illus_01.jpg"));
                assert_eq!(alt, "Hero & sword");
                assert_eq!(bytes.as_slice(), &[1, 2, 3, 4]);
            }
            other => panic!("Expected Image, got {:?}", other),
        }
        match &blocks[3] {
            EpubContentBlock::Paragraph(text) => {
                assert_eq!(text, "Second paragraph after image.");
            }
            other => panic!("Expected Paragraph, got {:?}", other),
        }
    }
}
