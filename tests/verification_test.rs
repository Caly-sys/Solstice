#![allow(dead_code, unused_imports)]

use solstice::types;
use solstice::ui::epub;
use solstice::ui::manga;

use std::sync::Arc;

#[test]
fn test_manga_reader_full_lifecycle() {
    let mut reader = manga::MangaReader::new(1, 100, 0);
    assert_eq!(reader.total_pages, 100);
    assert_eq!(reader.current_page, 0);

    // Initial view rendering with no pages loaded (placeholder check)
    let _ = reader.view();

    // Load page 0
    let page0 = types::PageData {
        page_index: 0,
        width: 800,
        height: 1200,
        is_spread: false,
        raw_bytes: Arc::new(vec![0; 64]),
    };
    let _ = reader.update(manga::MangaMessage::PageLoaded(page0));
    assert_eq!(reader.current_pages_data.len(), 1);
    let _ = reader.view();

    // Load page 1
    let page1 = types::PageData {
        page_index: 1,
        width: 800,
        height: 1200,
        is_spread: false,
        raw_bytes: Arc::new(vec![0; 64]),
    };
    let _ = reader.update(manga::MangaMessage::PageLoaded(page1));

    // Test Double Spread Mode with RTL (manga default)
    let _ = reader.update(manga::MangaMessage::ToggleSpreadMode);
    assert_eq!(reader.spread_mode, types::SpreadMode::Double);
    // In RTL double spread, visual order is [current_page + 1, current_page] = [1, 0]
    assert_eq!(reader.pages_to_display(), vec![1, 0]);
    let _ = reader.view();

    // Test LTR Double Spread Mode
    let _ = reader.update(manga::MangaMessage::ToggleDirection);
    assert_eq!(reader.direction, types::ReadingDirection::LeftToRight);
    // In LTR double spread, visual order is [current_page, current_page + 1] = [0, 1]
    assert_eq!(reader.pages_to_display(), vec![0, 1]);
    let _ = reader.view();

    // Test Wide Spread automatic single render
    let spread_page = types::PageData {
        page_index: 0,
        width: 1600,
        height: 1200,
        is_spread: true,
        raw_bytes: Arc::new(vec![0; 64]),
    };
    let _ = reader.update(manga::MangaMessage::PageLoaded(spread_page));
    // Even in Double spread mode, wide page renders as single!
    assert_eq!(reader.pages_to_display(), vec![0]);
    let _ = reader.view();

    // Test Zoom Modes
    let _ = reader.update(manga::MangaMessage::SetZoom(types::ZoomMode::FitWidth));
    let _ = reader.view();
    let _ = reader.update(manga::MangaMessage::SetZoom(types::ZoomMode::FitHeight));
    let _ = reader.view();
    let _ = reader.update(manga::MangaMessage::SetZoom(types::ZoomMode::Original));
    let _ = reader.view();
    let _ = reader.update(manga::MangaMessage::SetZoom(types::ZoomMode::FitPage));
    let _ = reader.view();

    // Test OSD toggle
    assert!(reader.show_osd);
    let _ = reader.update(manga::MangaMessage::ToggleOsd);
    assert!(!reader.show_osd);
    let _ = reader.view(); // Clean immersive canvas without OSD
    let _ = reader.update(manga::MangaMessage::ToggleOsd);
    assert!(reader.show_osd);

    // Test Scrubber navigation
    let _ = reader.update(manga::MangaMessage::GoToPage(45));
    assert_eq!(reader.current_page, 45);
    // In double spread mode, NextPage steps by 2
    let _ = reader.update(manga::MangaMessage::NextPage);
    assert_eq!(reader.current_page, 47);
    let _ = reader.update(manga::MangaMessage::PrevPage);
    assert_eq!(reader.current_page, 45);

    // Switch back to single mode and test step by 1
    let _ = reader.update(manga::MangaMessage::ToggleSpreadMode); // Double -> AutoSpread
    let _ = reader.update(manga::MangaMessage::ToggleSpreadMode); // AutoSpread -> Single
    assert_eq!(reader.spread_mode, types::SpreadMode::Single);
    let _ = reader.update(manga::MangaMessage::NextPage);
    assert_eq!(reader.current_page, 46);
    let _ = reader.update(manga::MangaMessage::PrevPage);
    assert_eq!(reader.current_page, 45);
}

#[test]
fn test_epub_reader_full_lifecycle() {
    let toc = vec![
        types::TocItem {
            title: "Prologue".to_string(),
            target_index: 0,
            level: 0,
        },
        types::TocItem {
            title: "Chapter 1: The Beginning".to_string(),
            target_index: 1,
            level: 0,
        },
        types::TocItem {
            title: "Chapter 1.1: The Encounter".to_string(),
            target_index: 2,
            level: 1,
        },
    ];

    let mut reader = epub::EpubReader::new(1, 10, 0, toc);
    assert_eq!(reader.total_spines, 10);
    assert_eq!(reader.current_spine, 0);
    assert_eq!(reader.current_chapter_title(), "Prologue");

    // Initial view rendering with no spine loaded
    let _ = reader.view();

    // Load spine 0 with plain text
    let spine0 = types::EpubSpineItem {
        index: 0,
        title: "Prologue: Starlight".to_string(),
        content_html: "<p>HTML prologue</p>".to_string(),
        text_plain: "Deep in the celestial night, whispers echoed across the obsidian sky.\n\nA single star flickered into brilliance.".to_string(),
    };
    let _ = reader.update(epub::EpubMessage::SpineLoaded(spine0));
    assert_eq!(reader.current_chapter_title(), "Prologue: Starlight");
    let paras = reader.parse_paragraphs();
    assert_eq!(paras.len(), 2);
    assert_eq!(paras[0], "Deep in the celestial night, whispers echoed across the obsidian sky.");
    let _ = reader.view();

    // Load spine 1 with HTML content only
    let _ = reader.update(epub::EpubMessage::NextChapter);
    assert_eq!(reader.current_spine, 1);
    let spine1 = types::EpubSpineItem {
        index: 1,
        title: "Chapter 1".to_string(),
        content_html: "<div><h1>Chapter 1</h1><p>The dawn brought violet hues to the horizon.</p><p>A quiet melody began to play.</p></div>".to_string(),
        text_plain: String::new(),
    };
    let _ = reader.update(epub::EpubMessage::SpineLoaded(spine1));
    let html_paras = reader.parse_paragraphs();
    assert!(html_paras.len() >= 2);
    let _ = reader.view();

    // Test Font Size scaling
    let _ = reader.update(epub::EpubMessage::IncreaseFontSize);
    assert_eq!(reader.font_size, 20.0);
    let _ = reader.update(epub::EpubMessage::IncreaseFontSize);
    assert_eq!(reader.font_size, 22.0);
    let _ = reader.update(epub::EpubMessage::DecreaseFontSize);
    assert_eq!(reader.font_size, 20.0);
    let _ = reader.view();

    // Test TOC Drawer
    assert!(!reader.show_toc);
    let _ = reader.update(epub::EpubMessage::ToggleToc);
    assert!(reader.show_toc);
    let _ = reader.view(); // View with TOC sidebar open

    // Test selecting a chapter from TOC
    let _ = reader.update(epub::EpubMessage::GoToChapter(2));
    assert_eq!(reader.current_spine, 2);
    assert!(!reader.show_toc); // Closed drawer upon selection
    let _ = reader.view();
}

#[test]
fn test_manga_reader_local_chapter_progression_and_boundary_checks() {
    use solstice::db::DbChapter;
    use std::path::PathBuf;

    let chapters = vec![
        DbChapter {
            id: Some(1),
            series_id: 10,
            title: "Chapter 1: The Awakening".to_string(),
            chapter_number: 1.0,
            file_path: PathBuf::from("/manga/ch1.cbz"),
            page_count: 20,
            current_page: 0,
            is_read: true,
        },
        DbChapter {
            id: Some(2),
            series_id: 10,
            title: "Chapter 2: The Journey".to_string(),
            chapter_number: 2.0,
            file_path: PathBuf::from("/manga/ch2.cbz"),
            page_count: 25,
            current_page: 0,
            is_read: false,
        },
        DbChapter {
            id: Some(3),
            series_id: 10,
            title: "Chapter 3: The Finale".to_string(),
            chapter_number: 3.0,
            file_path: PathBuf::from("/manga/ch3.cbz"),
            page_count: 30,
            current_page: 0,
            is_read: false,
        },
    ];

    // Case 1: Middle chapter (index 1) - has both prev and next
    let reader = manga::MangaReader::new(0, 25, 0).with_local_chapter_info(
        manga::LocalChapterInfo {
            series_id: 10,
            series_title: "Frieren: Beyond Journey's End".to_string(),
            chapter_index: 1,
            all_chapters: chapters.clone(),
        },
    );

    assert!(reader.has_prev_chapter());
    assert!(reader.has_next_chapter());
    assert!(reader.is_at_start());
    assert!(!reader.is_at_end());

    // Test view rendering with LocalChapterInfo
    let _ = reader.view();

    // At last page
    let mut reader_at_end = reader.clone();
    let _ = reader_at_end.update(manga::MangaMessage::GoToPage(24));
    assert!(!reader_at_end.is_at_start());
    assert!(reader_at_end.is_at_end());
    let _ = reader_at_end.view();

    // Case 2: First chapter (index 0) - no prev chapter, has next chapter
    let reader_first = manga::MangaReader::new(0, 20, 0).with_local_chapter_info(
        manga::LocalChapterInfo {
            series_id: 10,
            series_title: "Frieren: Beyond Journey's End".to_string(),
            chapter_index: 0,
            all_chapters: chapters.clone(),
        },
    );
    assert!(!reader_first.has_prev_chapter());
    assert!(reader_first.has_next_chapter());

    // Case 3: Last chapter (index 2) - has prev chapter, no next chapter
    let reader_last = manga::MangaReader::new(0, 30, 29).with_local_chapter_info(
        manga::LocalChapterInfo {
            series_id: 10,
            series_title: "Frieren: Beyond Journey's End".to_string(),
            chapter_index: 2,
            all_chapters: chapters.clone(),
        },
    );
    assert!(reader_last.has_prev_chapter());
    assert!(!reader_last.has_next_chapter());
    assert!(reader_last.is_at_end());
}
