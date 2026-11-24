use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use anyhow::Result;
use epub::doc::{EpubDoc, NavPoint, ResourceItem, SpineItem};

use crate::formats::cbz::image_dimensions_from_bytes;
use crate::formats::BookContainer;
use crate::types::{EpubSpineItem, TocItem};

pub struct EpubBookContainer {
    _path: PathBuf,
    doc: Mutex<EpubDoc<BufReader<File>>>,
    total_pages: usize,
    toc_items: Vec<TocItem>,
    spine_titles: Vec<String>,
}

impl EpubBookContainer {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let p = path.as_ref();
        let mut doc = EpubDoc::new(p)
            .map_err(|e| anyhow::anyhow!("Failed to open EPUB document {:?}: {}", p, e))?;

        let total_pages = doc.get_num_chapters();
        let toc_items = extract_toc(&doc.toc, &doc.resources, &doc.spine);

        // Precompute spine chapter titles
        let mut spine_titles = Vec::with_capacity(total_pages);
        for i in 0..total_pages {
            // Check if TOC gives a title for this index
            let toc_title = toc_items.iter().find(|t| t.target_index == i).map(|t| t.title.clone());
            let title = match toc_title {
                Some(t) if !t.is_empty() => t,
                _ => {
                    // Try to inspect HTML title if readily available
                    if doc.set_current_chapter(i) {
                        if let Some((html, _)) = doc.get_current_str() {
                            extract_html_title(&html).unwrap_or_else(|| format!("Chapter {}", i + 1))
                        } else {
                            format!("Chapter {}", i + 1)
                        }
                    } else {
                        format!("Chapter {}", i + 1)
                    }
                }
            };
            spine_titles.push(title);
        }

        // Reset to first chapter
        let _ = doc.set_current_chapter(0);

        Ok(Self {
            _path: p.to_path_buf(),
            doc: Mutex::new(doc),
            total_pages,
            toc_items,
            spine_titles,
        })
    }
}

impl BookContainer for EpubBookContainer {
    fn page_count(&self) -> usize {
        self.total_pages
    }

    fn load_page_bytes(&self, index: usize) -> Result<Vec<u8>> {
        if index >= self.total_pages {
            anyhow::bail!("Spine index {} out of bounds (total {})", index, self.total_pages);
        }

        let mut doc = self.doc.lock()
            .map_err(|_| anyhow::anyhow!("Epub mutex poisoned"))?;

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

        // 2. If it's an XHTML/HTML spine item, check if it displays a single prominent image
        // (common in manga and comic EPUBs)
        if let Some((html, _)) = doc.get_current_str() {
            if let Some(img_ref) = find_image_ref_in_html(&html) {
                let clean_name = img_ref.trim_start_matches("./");
                let matched_path = doc.resources.values().find_map(|res| {
                    let path_str = res.path.to_string_lossy();
                    if path_str == clean_name || path_str.ends_with(clean_name) {
                        Some(res.path.clone())
                    } else {
                        None
                    }
                });

                if let Some(target_path) = matched_path {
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
        let mut doc = self.doc.lock()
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

        // 3. Fallback: try first spine page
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
            anyhow::bail!("Spine index {} out of bounds (total {})", index, self.total_pages);
        }

        let mut doc = self.doc.lock()
            .map_err(|_| anyhow::anyhow!("Epub mutex poisoned"))?;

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

        Ok(EpubSpineItem {
            index,
            title,
            content_html,
            text_plain,
        })
    }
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

        let target_index = spine.iter().position(|s| {
            if let Some(res) = resources.get(&s.idref) {
                let res_path_str = res.path.to_string_lossy();
                res_path_str == path_part
                    || res_path_str.ends_with(path_part)
                    || path_part.ends_with(res_path_str.as_ref())
            } else {
                false
            }
        }).unwrap_or(0);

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

/// Find referenced image path from `<img>` or `<image>` tag in HTML.
pub fn find_image_ref_in_html(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let img_pos = lower.find("<img").or_else(|| lower.find("<image"))?;
    let slice = &html[img_pos..];
    let tag_end = slice.find('>')?;
    let tag_slice = &slice[..tag_end];

    for attr in &["src=\"", "src='", "xlink:href=\"", "xlink:href='", "href=\"", "href='"] {
        if let Some(pos) = tag_slice.to_ascii_lowercase().find(attr) {
            let val_start = pos + attr.len();
            let quote_char = if attr.contains('\'') { '\'' } else { '"' };
            if let Some(val_end) = tag_slice[val_start..].find(quote_char) {
                let path = &tag_slice[val_start..val_start + val_end];
                return Some(path.to_string());
            }
        }
    }
    None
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
            let mut entity = String::new();
            let mut j = i + 1;
            while j < chars.len()
                && j < i + 10
                && chars[j] != ';'
                && chars[j] != '<'
                && chars[j] != '&'
                && !chars[j].is_whitespace()
            {
                entity.push(chars[j]);
                j += 1;
            }
            if j < chars.len() && chars[j] == ';' {
                match entity.as_str() {
                    "nbsp" => result.push(' '),
                    "amp" => result.push('&'),
                    "lt" => result.push('<'),
                    "gt" => result.push('>'),
                    "quot" => result.push('"'),
                    "apos" => result.push('\''),
                    "mdash" => result.push('—'),
                    "ndash" => result.push('–'),
                    "hellip" => result.push('…'),
                    s if s.starts_with('#') => {
                        let decoded = if s.starts_with("#x") || s.starts_with("#X") {
                            u32::from_str_radix(&s[2..], 16).ok().and_then(char::from_u32)
                        } else {
                            s[1..].parse::<u32>().ok().and_then(char::from_u32)
                        };
                        if let Some(ch) = decoded {
                            result.push(ch);
                        } else {
                            result.push('&');
                            result.push_str(&entity);
                            result.push(';');
                        }
                    }
                    _ => {
                        result.push('&');
                        result.push_str(&entity);
                        result.push(';');
                    }
                }
                i = j + 1;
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
}
