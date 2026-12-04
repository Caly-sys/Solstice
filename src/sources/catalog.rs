//! Bundled and Remote Source Catalog Manager
//!
//! Provides a HakuNeko-style searchable/tag-filterable catalog of connectors
//! bundled in the binary (`assets/source_catalog.json`) and optionally synced
//! from a user-configured remote JSON index.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;

use super::{
    html_template::parse_html_template_config, json_manifest::parse_and_validate_manifest,
    read_bounded_text, sanitize_cache_segment, validate_source_url, write_file_atomic,
    MAX_FEED_RESPONSE_BYTES, PRIMARY_SOURCE_ID,
};
use crate::types::{
    CatalogEntry, CustomSourceConfig, SourceAuth, SourceCatalogIndex, SourceKind,
};

const BUNDLED_CATALOG_JSON: &str = include_str!("../../assets/source_catalog.json");
const CATALOG_CACHE_FILENAME: &str = "source_catalog_cache.json";
const CATALOG_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const USER_AGENT: &str = concat!("Solstice/", env!("CARGO_PKG_VERSION"));

/// Returns the path where a synced remote catalog is cached inside `cache_dir`.
pub fn catalog_cache_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join(CATALOG_CACHE_FILENAME)
}

/// Loads the built-in catalog compiled into the executable via `include_str!`.
pub fn bundled_catalog() -> SourceCatalogIndex {
    parse_and_sanitize_catalog(BUNDLED_CATALOG_JSON).unwrap_or_default()
}

/// Parses raw catalog JSON and enforces ID, URL, and manifest validity constraints.
pub fn parse_and_sanitize_catalog(raw_json: &str) -> Result<SourceCatalogIndex> {
    let parsed: SourceCatalogIndex = serde_json::from_str(raw_json)
        .map_err(|e| anyhow::anyhow!("Invalid source catalog JSON: {e}"))?;

    let mut clean_sources = Vec::with_capacity(parsed.sources.len());
    for mut entry in parsed.sources {
        let trimmed_id = entry.id.trim();
        if trimmed_id.is_empty() || trimmed_id.eq_ignore_ascii_case(PRIMARY_SOURCE_ID) {
            continue;
        }
        if entry.name.trim().is_empty() || entry.kind == SourceKind::MangaDex {
            continue;
        }
        let Ok(normalized_url) = validate_source_url(&entry.base_url) else {
            continue;
        };
        entry.base_url = normalized_url;
        entry.id = sanitize_catalog_id(trimmed_id);
        entry.name = entry.name.trim().to_string();

        if let Some(ref raw_manifest) = entry.manifest_json {
            let valid = match entry.kind {
                SourceKind::JsonManifest => parse_and_validate_manifest(raw_manifest).is_ok(),
                SourceKind::HtmlTemplate => parse_html_template_config(Some(raw_manifest)).is_ok(),
                _ => true,
            };
            if !valid {
                continue;
            }
        }

        // Normalize tags to lowercase unique values preserving order
        let mut normalized_tags = Vec::new();
        for tag in &entry.tags {
            let t = tag.trim().to_ascii_lowercase();
            if !t.is_empty() && !normalized_tags.contains(&t) {
                normalized_tags.push(t);
            }
        }
        entry.tags = normalized_tags;
        clean_sources.push(entry);
    }

    Ok(SourceCatalogIndex {
        version: parsed.version.max(1),
        name: if parsed.name.trim().is_empty() {
            "Solstice Connector Catalog".to_string()
        } else {
            parsed.name
        },
        updated_at: parsed.updated_at,
        sources: clean_sources,
    })
}

/// Loads the bundled catalog merged with any valid cached remote catalog from `cache_dir`.
pub fn load_effective_catalog(cache_dir: Option<&Path>) -> SourceCatalogIndex {
    let base = bundled_catalog();
    let Some(dir) = cache_dir else {
        return base;
    };
    let cache_file = catalog_cache_path(dir);
    let Ok(raw) = std::fs::read_to_string(&cache_file) else {
        return base;
    };
    match parse_and_sanitize_catalog(&raw) {
        Ok(remote) => merge_catalogs(base, remote),
        Err(_) => base,
    }
}

/// Merges a remote catalog overlay onto the base bundled catalog by `entry.id`.
pub fn merge_catalogs(base: SourceCatalogIndex, overlay: SourceCatalogIndex) -> SourceCatalogIndex {
    let mut order: Vec<String> = Vec::with_capacity(base.sources.len() + overlay.sources.len());
    let mut by_id: HashMap<String, CatalogEntry> = HashMap::new();

    for entry in base.sources {
        let id = entry.id.clone();
        if by_id.insert(id.clone(), entry).is_none() {
            order.push(id);
        }
    }

    for entry in overlay.sources {
        let id = entry.id.clone();
        if by_id.insert(id.clone(), entry).is_none() {
            order.push(id);
        }
    }

    let merged_sources = order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect();

    SourceCatalogIndex {
        version: overlay.version.max(base.version),
        name: if !overlay.name.trim().is_empty() {
            overlay.name
        } else {
            base.name
        },
        updated_at: if !overlay.updated_at.trim().is_empty() {
            overlay.updated_at
        } else {
            base.updated_at
        },
        sources: merged_sources,
    }
}

/// Downloads and validates a remote catalog repository JSON index, caches it cleanly,
/// and returns the merged effective catalog.
pub async fn sync_catalog_repo(repo_url: &str, cache_dir: &Path) -> Result<SourceCatalogIndex> {
    let validated = validate_source_url(repo_url)?;
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(CATALOG_REQUEST_TIMEOUT)
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let resp = client
        .get(&validated)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Catalog sync network error: {e}"))?;

    if !resp.status().is_success() {
        anyhow::bail!(
            "Catalog repository returned HTTP {}",
            resp.status().as_u16()
        );
    }

    let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
        .await
        .map_err(|e| anyhow::anyhow!("Failed reading catalog response: {e}"))?;

    let remote_catalog = parse_and_sanitize_catalog(&body)?;
    if remote_catalog.sources.is_empty() {
        anyhow::bail!("Remote catalog contained no valid source definitions");
    }

    let sanitized_cache_json = serde_json::to_string_pretty(&remote_catalog)?;
    let target = catalog_cache_path(cache_dir);
    write_file_atomic(&target, sanitized_cache_json.as_bytes()).await?;

    Ok(merge_catalogs(bundled_catalog(), remote_catalog))
}

/// Converts a catalog entry into an installable `CustomSourceConfig` while guaranteeing
/// the generated ID never collides with `"mangadex"`.
pub fn entry_to_custom_config(
    entry: &CatalogEntry,
    existing: &[CustomSourceConfig],
) -> Result<CustomSourceConfig> {
    if entry.kind == SourceKind::MangaDex {
        anyhow::bail!("MangaDex is already registered as the primary built-in source");
    }
    let normalized_url = validate_source_url(&entry.base_url)?;
    let id = ensure_safe_install_id(&entry.id, &entry.name, existing);

    Ok(CustomSourceConfig {
        id,
        name: entry.name.trim().to_string(),
        kind: entry.kind,
        base_url: normalized_url,
        auth: SourceAuth::None,
        manifest_json: entry.manifest_json.clone(),
        enabled: true,
    })
}

fn sanitize_catalog_id(raw: &str) -> String {
    let safe = sanitize_cache_segment(raw.trim()).to_ascii_lowercase();
    if safe.is_empty() || safe == PRIMARY_SOURCE_ID {
        "custom-source".to_string()
    } else {
        safe
    }
}

fn ensure_safe_install_id(raw_id: &str, name: &str, _existing: &[CustomSourceConfig]) -> String {
    let candidate = if !raw_id.trim().is_empty() {
        sanitize_catalog_id(raw_id)
    } else {
        sanitize_catalog_id(name)
    };
    if candidate == PRIMARY_SOURCE_ID {
        "custom-mangadex".to_string()
    } else {
        candidate
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::build_source_from_config;

    #[test]
    fn test_bundled_catalog_parses_validates_and_builds_all_sources() {
        let catalog = bundled_catalog();
        assert!(
            catalog.sources.len() >= 5,
            "Bundled catalog should include rich starter connectors"
        );

        let all_tags: Vec<&str> = catalog
            .sources
            .iter()
            .flat_map(|s| s.tags.iter().map(String::as_str))
            .collect();
        for required_tag in [
            "english",
            "indonesian",
            "japanese",
            "multi-lingual",
            "manga",
            "webtoon",
            "opds",
            "api",
            "madara",
            "themesia",
        ] {
            assert!(
                all_tags.contains(&required_tag),
                "Missing starter catalog tag: {required_tag}"
            );
        }

        let mut seen_ids = std::collections::HashSet::new();
        for entry in &catalog.sources {
            assert_ne!(entry.id, PRIMARY_SOURCE_ID);
            assert!(
                seen_ids.insert(entry.id.clone()),
                "Duplicate catalog entry id: {}",
                entry.id
            );
            assert!(validate_source_url(&entry.base_url).is_ok());
            let cfg = entry_to_custom_config(entry, &[]).expect("catalog entry must build config");
            let built = build_source_from_config(&cfg);
            assert!(
                built.is_ok(),
                "Catalog entry '{}' failed to construct MangaSource: {:?}",
                entry.id,
                built.err()
            );
        }
    }

    #[test]
    fn test_parse_catalog_ignores_unknown_extra_fields() {
        let json = r#"{
            "version": 2,
            "name": "External Repo",
            "extra_top_key": "ignored",
            "sources": [
                {
                    "id": "external-site",
                    "name": "External Site",
                    "base_url": "https://external.example.org",
                    "kind": "html_template",
                    "nsfw": true,
                    "custom_meta": { "mirror": 1 },
                    "tags": ["English", "Madara"]
                }
            ]
        }"#;

        let parsed = parse_and_sanitize_catalog(json).expect("catalog with extra fields parses");
        assert_eq!(parsed.sources.len(), 1);
        assert_eq!(parsed.sources[0].id, "external-site");
        assert_eq!(parsed.sources[0].tags, vec!["english", "madara"]);
    }

    #[test]
    fn test_parse_catalog_rejects_mangadex_and_invalid_urls() {
        let malicious = r#"{
            "version": 1,
            "name": "Untrusted Repo",
            "sources": [
                {
                    "id": "mangadex",
                    "name": "Fake MangaDex",
                    "base_url": "https://evil.example.com",
                    "kind": "opds",
                    "tags": ["english"]
                },
                {
                    "id": "bad-scheme",
                    "name": "File Scheme",
                    "base_url": "file:///C:/Windows/System32",
                    "kind": "opds"
                },
                {
                    "id": "valid-opds",
                    "name": "Clean OPDS",
                    "base_url": "https://opds.example.org/catalog/",
                    "kind": "opds",
                    "tags": ["English", "OPDS"]
                }
            ]
        }"#;

        let parsed = parse_and_sanitize_catalog(malicious).expect("should parse valid subset");
        assert_eq!(parsed.sources.len(), 1);
        assert_eq!(parsed.sources[0].id, "valid-opds");
        assert_eq!(
            parsed.sources[0].base_url,
            "https://opds.example.org/catalog"
        );
        assert_eq!(parsed.sources[0].tags, vec!["english", "opds"]);
    }

    #[test]
    fn test_merge_and_cache_catalog_roundtrip() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache_dir = tmp.path();

        let initial = load_effective_catalog(Some(cache_dir));
        let base_count = initial.sources.len();

        let remote_json = r#"{
            "version": 2,
            "name": "Remote Index",
            "updated_at": "2026-12-04",
            "sources": [
                {
                    "id": "community-madara",
                    "name": "Community Scan Site",
                    "base_url": "https://community.example.net",
                    "kind": "html_template",
                    "tags": ["english", "madara"],
                    "language": "English",
                    "manifest_json": { "preset": "WordPressMadara" }
                }
            ]
        }"#;
        std::fs::write(catalog_cache_path(cache_dir), remote_json).expect("write cache");

        let merged = load_effective_catalog(Some(cache_dir));
        assert_eq!(merged.sources.len(), base_count + 1);
        assert!(merged.sources.iter().any(|s| s.id == "community-madara"));
    }
}
