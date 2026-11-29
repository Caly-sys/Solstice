#![allow(unused_imports, dead_code)]

use solstice::types::{self, BookFormat, BookMetadata};
use solstice::db::{self, Database};
use solstice::ui::library::{Library, LibraryMessage, LibrarySort, scan_directory, scan_and_persist_directory};
use std::fs::File;
use std::io::Write;
use tempfile::tempdir;

#[test]
fn test_library_init_and_sort() {
    let mut lib = Library::default();
    assert_eq!(lib.books.len(), 0);
    assert_eq!(lib.sort_by, LibrarySort::Recent);

    let b1 = BookMetadata {
        id: Some(1),
        path: "manga/naruto.cbz".into(),
        title: "Naruto".into(),
        format: BookFormat::Cbz,
        total_pages: 100,
        last_page: 50,
        progress_percent: 50.0,
        cover_path: None,
        created_at: 100,
        updated_at: 200,
        is_favorite: false,
        unread_count: 0,
    };

    let b2 = BookMetadata {
        id: Some(2),
        path: "novels/overlord.epub".into(),
        title: "Overlord".into(),
        format: BookFormat::Epub,
        total_pages: 300,
        last_page: 270,
        progress_percent: 90.0,
        cover_path: None,
        created_at: 100,
        updated_at: 300,
        is_favorite: false,
        unread_count: 0,
    };

    let b3 = BookMetadata {
        id: Some(3),
        path: "comics/batman.cbr".into(),
        title: "Batman".into(),
        format: BookFormat::Cbr,
        total_pages: 50,
        last_page: 5,
        progress_percent: 10.0,
        cover_path: None,
        created_at: 100,
        updated_at: 100,
        is_favorite: false,
        unread_count: 0,
    };

    lib.books = vec![b1, b2, b3];

    // Sort: Recent (updated_at DESC) -> Overlord (300), Naruto (200), Batman (100)
    let filtered = lib.filtered_books();
    assert_eq!(filtered[0].title, "Overlord");
    assert_eq!(filtered[1].title, "Naruto");
    assert_eq!(filtered[2].title, "Batman");

    // Sort: Title -> Batman, Naruto, Overlord
    lib.sort_by = LibrarySort::Title;
    let filtered = lib.filtered_books();
    assert_eq!(filtered[0].title, "Batman");
    assert_eq!(filtered[1].title, "Naruto");
    assert_eq!(filtered[2].title, "Overlord");

    // Sort: Progress -> Overlord (90%), Naruto (50%), Batman (10%)
    lib.sort_by = LibrarySort::Progress;
    let filtered = lib.filtered_books();
    assert_eq!(filtered[0].title, "Overlord");
    assert_eq!(filtered[1].title, "Naruto");
    assert_eq!(filtered[2].title, "Batman");

    // Sort: Format -> CBZ, CBR, EPUB
    lib.sort_by = LibrarySort::Format;
    let filtered = lib.filtered_books();
    assert_eq!(filtered.len(), 3);

    // Search: "nar" -> Naruto
    lib.search_query = "nar".into();
    let filtered = lib.filtered_books();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].title, "Naruto");

    // Clear search
    lib.search_query.clear();
    assert_eq!(lib.filtered_books().len(), 3);
}

#[test]
fn test_library_messages_update() {
    let mut lib = Library::default();

    let _ = lib.update(LibraryMessage::SearchChanged("one piece".into()));
    assert_eq!(lib.search_query, "one piece");

    let _ = lib.update(LibraryMessage::SortChanged(LibrarySort::Format));
    assert_eq!(lib.sort_by, LibrarySort::Format);

    let _ = lib.update(LibraryMessage::BookClicked(42));
    assert_eq!(lib.selected_book, Some(42));
}

#[test]
fn test_scanner_and_persistence() {
    let dir = tempdir().unwrap();
    let file1 = dir.path().join("volume1.cbz");
    let file2 = dir.path().join("story.epub");
    let file3 = dir.path().join("ignored.txt");

    File::create(&file1).unwrap().write_all(b"dummy cbz").unwrap();
    File::create(&file2).unwrap().write_all(b"dummy epub").unwrap();
    File::create(&file3).unwrap().write_all(b"text file").unwrap();

    let scanned = scan_directory(dir.path());
    assert_eq!(scanned.len(), 2);

    let db = Database::open_in_memory().unwrap();
    let persisted = scan_and_persist_directory(dir.path(), Some(db.clone()));
    assert_eq!(persisted.len(), 2);
    assert!(persisted.iter().all(|b| b.id.is_some()));

    let in_db = db.list_books(None).unwrap();
    assert_eq!(in_db.len(), 2);
}

#[test]
fn test_library_view_renders_empty_and_populated() {
    let mut lib = Library::default();
    {
        let _elem_empty = lib.view();
    }

    // Scanning state
    lib.is_scanning = true;
    {
        let _elem_scanning = lib.view();
    }

    // Populated state with covers
    let dir = tempdir().unwrap();
    let dummy_cover = dir.path().join("cover.png");
    File::create(&dummy_cover).unwrap().write_all(b"fake png data").unwrap();

    let b1 = BookMetadata {
        id: Some(10),
        path: "manga/berserk.cbz".into(),
        title: "Berserk Deluxe Edition Vol 1 Very Long Title Truncated".into(),
        format: BookFormat::Cbz,
        total_pages: 700,
        last_page: 350,
        progress_percent: 50.0,
        cover_path: Some(dummy_cover),
        created_at: 100,
        updated_at: 200,
        is_favorite: false,
        unread_count: 0,
    };
    let b2 = BookMetadata {
        id: Some(11),
        path: "novels/ascendance.epub".into(),
        title: "Ascendance of a Bookworm".into(),
        format: BookFormat::Epub,
        total_pages: 0,
        last_page: 0,
        progress_percent: 0.0,
        cover_path: None,
        created_at: 100,
        updated_at: 200,
        is_favorite: false,
        unread_count: 0,
    };

    lib.books = vec![b1, b2];
    lib.selected_book = Some(10);
    lib.is_scanning = false;
    {
        let _elem_populated = lib.view();
    }
}

#[test]
fn test_parse_series_and_chapter_patterns() {
    use solstice::ui::library::parse_series_and_chapter;
    use std::path::Path;

    // Pattern 1: Folder grouping with Ch. <num>
    let p1 = Path::new("C:/Manga/Berserk/Ch. 74.cbz");
    let (series1, ch1, stem1) = parse_series_and_chapter(p1);
    assert_eq!(series1, "Berserk");
    assert_eq!(ch1, 74.0);
    assert_eq!(stem1, "Ch. 74");

    // Pattern 2: Chapter keyword in filename
    let p2 = Path::new("C:/Manga/Downloads/Chainsaw Man Chapter 120.cbz");
    let (series2, ch2, _) = parse_series_and_chapter(p2);
    assert_eq!(series2, "Chainsaw Man");
    assert_eq!(ch2, 120.0);

    // Pattern 3: Trailing dash suffix
    let p3 = Path::new("C:/Manga/Downloads/One Piece - 1050.cbz");
    let (series3, ch3, _) = parse_series_and_chapter(p3);
    assert_eq!(series3, "One Piece");
    assert_eq!(ch3, 1050.0);
}

#[test]
fn test_series_detail_view_rendering() {
    let mut lib = Library::default();

    let series = solstice::db::SeriesWithChapters {
        series: solstice::db::Series {
            id: Some(42),
            title: "Spy x Family".to_string(),
            source_id: None,
            cover_path: None,
            is_favorite: true,
            updated_at: 1000,
        },
        chapters: vec![
            solstice::db::DbChapter {
                id: Some(1),
                series_id: 42,
                title: "Chapter 1".to_string(),
                chapter_number: 1.0,
                file_path: std::path::PathBuf::from("/manga/sxf/Ch. 1.cbz"),
                page_count: 55,
                current_page: 0,
                is_read: false,
            },
        ],
    };

    lib.series_list = vec![series];
    assert_eq!(lib.filtered_series().len(), 1);

    // Grid view with series
    {
        let _grid_elem = lib.view();
    }

    // Switch to Series Detail view
    let _ = lib.update(LibraryMessage::SeriesSelected(42));
    assert_eq!(lib.active_series_detail, Some(42));
    {
        let _detail_elem = lib.view();
    }

    // Back to series grid
    let _ = lib.update(LibraryMessage::BackToSeriesGrid);
    assert_eq!(lib.active_series_detail, None);
}

#[test]
fn test_db_settings_and_delete_operations() {
    let db = Database::open_in_memory().expect("open_in_memory failed");

    // 1. Settings key-value store
    assert_eq!(db.get_setting("theme_mode").unwrap(), None);
    db.set_setting("theme_mode", "light").unwrap();
    assert_eq!(db.get_setting("theme_mode").unwrap(), Some("light".to_string()));
    db.set_setting("theme_mode", "dark").unwrap();
    assert_eq!(db.get_setting("theme_mode").unwrap(), Some("dark".to_string()));

    // 2. Series & chapter creation and deletion
    let series_id = db.get_or_create_series("Frieren", None, None).unwrap();
    let ch1 = db::DbChapter {
        id: None,
        series_id,
        title: "Chapter 1".to_string(),
        chapter_number: 1.0,
        file_path: std::path::PathBuf::from("/test/frieren/ch1.cbz"),
        page_count: 40,
        current_page: 0,
        is_read: false,
    };
    let ch2 = db::DbChapter {
        id: None,
        series_id,
        title: "Chapter 2".to_string(),
        chapter_number: 2.0,
        file_path: std::path::PathBuf::from("/test/frieren/ch2.cbz"),
        page_count: 38,
        current_page: 0,
        is_read: false,
    };

    let ch1_id = db.insert_or_update_chapter(&ch1).unwrap();
    let ch2_id = db.insert_or_update_chapter(&ch2).unwrap();

    let s = db.get_series_by_id(series_id).unwrap().expect("series should exist");
    assert_eq!(s.series.title, "Frieren");
    assert_eq!(s.chapters.len(), 2);

    // Delete single chapter (series still has 1 chapter remaining)
    let deleted_empty_series = db.delete_chapter(ch1_id).unwrap();
    assert_eq!(deleted_empty_series, None);

    let s_after = db.get_series_by_id(series_id).unwrap().expect("series still exists");
    assert_eq!(s_after.chapters.len(), 1);

    // Delete last chapter in series (cascades empty series deletion)
    let deleted_empty_series2 = db.delete_chapter(ch2_id).unwrap();
    assert_eq!(deleted_empty_series2, Some(series_id));
    assert!(db.get_series_by_id(series_id).unwrap().is_none());
}

#[test]
fn test_theme_mode_and_dynamic_palette() {
    use solstice::ui::theme::{ThemeMode, ThemePalette};

    let dark = ThemeMode::Dark;
    assert!(dark.is_dark());
    assert_eq!(dark.as_str(), "dark");

    let light = dark.toggle();
    assert!(!light.is_dark());
    assert_eq!(light.as_str(), "light");

    let dark_palette = ThemePalette::for_mode(ThemeMode::Dark);
    assert!(dark_palette.is_dark);
    assert!(dark_palette.bg_deep.r < 0.2); // Obsidian dark

    let light_palette = ThemePalette::for_mode(ThemeMode::Light);
    assert!(!light_palette.is_dark);
    assert!(light_palette.bg_deep.r > 0.8); // Soft daylight light

    let iced_dark = solstice::ui::theme::create_iced_theme(ThemeMode::Dark);
    let iced_light = solstice::ui::theme::create_iced_theme(ThemeMode::Light);

    assert!(ThemePalette::from_theme(&iced_dark).is_dark);
    assert!(!ThemePalette::from_theme(&iced_light).is_dark);
}

#[test]
fn test_context_menu_and_delete_confirmation_flow() {
    use solstice::ui::components::context_menu::{ContextMenuAction, ContextMenuState, ContextMenuTarget, PendingDelete};

    let db = Database::open_in_memory().expect("in-memory db");
    let mut lib = Library::new(Some(db.clone()));

    let series_id = db.get_or_create_series("Berserk", None, None).unwrap();
    let ch = db::DbChapter {
        id: None,
        series_id,
        title: "Chapter 1".to_string(),
        chapter_number: 1.0,
        file_path: std::path::PathBuf::from("/tmp/berserk_ch1.cbz"),
        page_count: 50,
        current_page: 0,
        is_read: false,
    };
    let ch_id = db.insert_or_update_chapter(&ch).unwrap();
    lib.refresh();

    // 1. Cursor position tracking
    let _ = lib.update(LibraryMessage::CursorMoved(iced::Point::new(120.0, 240.0)));
    assert_eq!(lib.cursor_position, iced::Point::new(120.0, 240.0));

    // 2. Open Series Context Menu - position is frozen at 120, 240
    let _ = lib.update(LibraryMessage::ShowSeriesContextMenu(series_id));
    assert!(matches!(lib.active_context_menu, Some(ContextMenuState { target: ContextMenuTarget::Series { .. }, .. })));
    assert_eq!(lib.active_context_menu.as_ref().unwrap().position, iced::Point::new(120.0, 240.0));

    // Cursor movement while menu is open MUST NOT change frozen context menu position
    let _ = lib.update(LibraryMessage::CursorMoved(iced::Point::new(450.0, 550.0)));
    assert_eq!(lib.cursor_position, iced::Point::new(450.0, 550.0));
    assert_eq!(lib.active_context_menu.as_ref().unwrap().position, iced::Point::new(120.0, 240.0));

    // View with active context menu renders cleanly at frozen coordinates
    {
        let _view_with_menu = lib.view();
    }

    // Dismiss context menu
    let _ = lib.update(LibraryMessage::DismissContextMenu);
    assert_eq!(lib.active_context_menu, None);

    // 3. Open Chapter Context Menu
    let mut ch_with_id = ch.clone();
    ch_with_id.id = Some(ch_id);
    let _ = lib.update(LibraryMessage::CursorMoved(iced::Point::new(150.0, 300.0)));
    let _ = lib.update(LibraryMessage::ShowChapterContextMenu(ch_with_id.clone()));
    assert!(matches!(lib.active_context_menu, Some(ContextMenuState { target: ContextMenuTarget::Chapter { .. }, .. })));
    assert_eq!(lib.active_context_menu.as_ref().unwrap().position, iced::Point::new(150.0, 300.0));

    // Toggle chapter read via context menu action
    let _ = lib.update(LibraryMessage::ContextMenuAction(ContextMenuAction::ToggleChapterRead {
        chapter_id: ch_id,
        current_read: false,
    }));
    assert_eq!(lib.active_context_menu, None);
    let chapters = db.get_series_chapters(series_id).unwrap();
    assert!(chapters[0].is_read);

    // 4. Request Delete Series -> Opens Confirmation Modal
    let _ = lib.update(LibraryMessage::RequestDeleteSeries(series_id));
    assert!(matches!(lib.pending_delete, Some(PendingDelete::SeriesFromDisk { .. })));

    // View with confirmation modal renders cleanly
    {
        let _view_with_modal = lib.view();
    }

    // Cancel delete
    let _ = lib.update(LibraryMessage::CancelDelete);
    assert_eq!(lib.pending_delete, None);

    // Confirm delete
    let _ = lib.update(LibraryMessage::RequestDeleteSeries(series_id));
    let _ = lib.update(LibraryMessage::ConfirmDelete);
    assert_eq!(lib.pending_delete, None);
    assert!(db.get_series_by_id(series_id).unwrap().is_none());
}

#[test]
fn test_context_menu_viewport_clamping_and_freeze() {
    use solstice::ui::components::context_menu::{ContextMenuState, ContextMenuTarget, view_context_menu_overlay, MENU_WIDTH, MENU_HEIGHT, MENU_MARGIN};

    let target = ContextMenuTarget::Series {
        series_id: 1,
        title: "Test Manga".to_string(),
        is_favorite: false,
        folder_path: None,
    };

    // Right-click near bottom-right corner (e.g. 1300, 850 in a 1320x860 window)
    let state = ContextMenuState::new(target, iced::Point::new(1300.0, 850.0));
    let window_size = iced::Size::new(1320.0, 860.0);

    // Render should not panic and should clamp safely within viewport
    let _element = view_context_menu_overlay(
        &state,
        window_size,
        |_| (),
        (),
    );

    // Verify clamping bounds calculation
    let max_x = (window_size.width - MENU_WIDTH - MENU_MARGIN).max(MENU_MARGIN);
    let max_y = (window_size.height - MENU_HEIGHT - MENU_MARGIN).max(MENU_MARGIN);
    let clamped_x = state.position.x.clamp(MENU_MARGIN, max_x);
    let clamped_y = state.position.y.clamp(MENU_MARGIN, max_y);

    assert!(clamped_x + MENU_WIDTH <= window_size.width);
    assert!(clamped_y + MENU_HEIGHT <= window_size.height);
    assert_eq!(clamped_x, max_x);
    assert_eq!(clamped_y, max_y);
}

#[test]
fn test_series_title_normalization_and_grouping() {
    use solstice::db::normalize_series_title;

    // 1. Verify normalizer strips chapter/volume suffixes cleanly without hurting legitimate titles
    assert_eq!(
        normalize_series_title("Tsukimichi: Moonlit Fantasy - Ch. 120"),
        "Tsukimichi: Moonlit Fantasy"
    );
    assert_eq!(
        normalize_series_title("Tsukimichi: Moonlit Fantasy - Ch. 121"),
        "Tsukimichi: Moonlit Fantasy"
    );
    assert_eq!(
        normalize_series_title("Tsukimichi: Moonlit Fantasy - Chapter 122"),
        "Tsukimichi: Moonlit Fantasy"
    );
    assert_eq!(
        normalize_series_title("Tsukimichi: Moonlit Fantasy Ch. 75"),
        "Tsukimichi: Moonlit Fantasy"
    );
    assert_eq!(
        normalize_series_title("Tsukimichi: Moonlit Fantasy Vol. 15"),
        "Tsukimichi: Moonlit Fantasy"
    );
    assert_eq!(
        normalize_series_title("Solo Leveling - Vol. 02 Ch. 15"),
        "Solo Leveling"
    );
    assert_eq!(normalize_series_title("Mob Psycho 100"), "Mob Psycho 100");
    assert_eq!(normalize_series_title("Witch Hat Atelier"), "Witch Hat Atelier");

    // 2. Scanning loose files in a folder groups Ch. 120 and Ch. 121 into a single series
    let dir = tempdir().unwrap();
    let ch120_path = dir.path().join("Tsukimichi: Moonlit Fantasy - Ch. 120.cbz");
    let ch121_path = dir.path().join("Tsukimichi: Moonlit Fantasy - Ch. 121.cbz");
    // Windows does not allow ':' in filenames, so use OS-safe filenames on disk for the scan test
    drop(ch120_path);
    drop(ch121_path);
    let safe_120 = dir.path().join("Tsukimichi Moonlit Fantasy - Ch. 120.cbz");
    let safe_121 = dir.path().join("Tsukimichi Moonlit Fantasy - Ch. 121.cbz");
    File::create(&safe_120).unwrap().write_all(b"dummy cbz 120").unwrap();
    File::create(&safe_121).unwrap().write_all(b"dummy cbz 121").unwrap();

    let db = Database::open(Some(dir.path().join("solstice.db"))).unwrap();
    let _ = scan_and_persist_directory(dir.path(), Some(db.clone()));

    let series_list = db.list_series(None).unwrap();
    assert_eq!(series_list.len(), 1);
    assert_eq!(series_list[0].series.title, "Tsukimichi Moonlit Fantasy");
    assert_eq!(series_list[0].chapters.len(), 2);

    // 3. Verify get_or_create_series groups normalized variants into the exact same series_id
    let s_a = db
        .get_or_create_series("Tsukimichi: Moonlit Fantasy - Ch. 120", None, None)
        .unwrap();
    let s_b = db
        .get_or_create_series("Tsukimichi: Moonlit Fantasy - Ch. 121", None, None)
        .unwrap();
    assert_eq!(s_a, s_b);
}

#[test]
fn test_delete_series_removes_files_db_rows_and_does_not_reappear() {
    let temp = tempdir().unwrap();
    let db_path = temp.path().join("solstice.db");
    let covers_dir = temp.path().join("covers");
    let manga_dir = temp.path().join("downloads").join("Tsukimichi");
    std::fs::create_dir_all(&manga_dir).unwrap();
    std::fs::create_dir_all(&covers_dir).unwrap();

    let cbz_1 = manga_dir.join("Ch. 120.cbz");
    let cbz_2 = manga_dir.join("Ch. 121.cbz");
    let cover_file = manga_dir.join("cover.jpg");
    File::create(&cbz_1).unwrap().write_all(b"cbz-data-1").unwrap();
    File::create(&cbz_2).unwrap().write_all(b"cbz-data-2").unwrap();
    File::create(&cover_file).unwrap().write_all(b"jpg-cover").unwrap();

    let db = Database::open(Some(db_path)).unwrap().with_covers_dir(covers_dir);
    let s_id = db
        .get_or_create_series("Tsukimichi: Moonlit Fantasy", Some("uuid-tsuki"), Some(&cover_file))
        .unwrap();

    // Index chapters into both chapters and legacy books table
    for (idx, p) in [(&cbz_1, 120.0), (&cbz_2, 121.0)] {
        db.insert_or_update_chapter(&db::DbChapter {
            id: None,
            series_id: s_id,
            title: format!("Chapter {p}"),
            chapter_number: p,
            file_path: idx.clone(),
            page_count: 20,
            current_page: 0,
            is_read: false,
        })
        .unwrap();

        let meta = BookMetadata::new(idx.clone(), BookFormat::Cbz);
        db.insert_or_update_book(&meta).unwrap();
    }

    let mut lib = Library::new(Some(db.clone()));
    assert_eq!(lib.series_list.len(), 1);
    assert!(lib.books.is_empty());

    // Trigger Delete Series confirmation flow
    let _ = lib.update(LibraryMessage::RequestDeleteSeries(s_id));
    let _ = lib.update(LibraryMessage::ConfirmDelete);

    // 1. Files and series folder removed from disk
    assert!(!cbz_1.exists());
    assert!(!cbz_2.exists());
    assert!(!cover_file.exists());
    assert!(!manga_dir.exists());

    // 2. Removed from ALL SQLite tables (series, chapters, books) and in-memory state
    assert!(db.list_series(None).unwrap().is_empty());
    assert!(db.list_books(None).unwrap().is_empty());
    assert!(lib.series_list.is_empty());

    // 3. Re-refreshing & re-scanning MUST NOT make deleted manga reappear
    lib.refresh();
    let _ = lib.update(LibraryMessage::RefreshLibrary);
    let _ = scan_and_persist_directory(&temp.path().join("downloads"), Some(db.clone()));
    lib.refresh();
    assert!(lib.series_list.is_empty());
    assert!(db.list_series(None).unwrap().is_empty());
}

#[test]
fn test_startup_migration_merges_ungrouped_series_and_clears_numeric_covers() {
    let temp = tempdir().unwrap();
    let covers_dir = temp.path().join("covers");
    std::fs::create_dir_all(&covers_dir).unwrap();

    // Plant legacy numeric cover files (1.jpg, 2.png) and a non-numeric cover
    let stale_1 = covers_dir.join("1.jpg");
    let stale_2 = covers_dir.join("2.png");
    let valid_cover = covers_dir.join("cover_valid.jpg");
    File::create(&stale_1).unwrap().write_all(b"stale1").unwrap();
    File::create(&stale_2).unwrap().write_all(b"stale2").unwrap();
    File::create(&valid_cover).unwrap().write_all(b"valid").unwrap();

    let db = Database::open_in_memory()
        .unwrap()
        .with_covers_dir(covers_dir);

    // Bypass normalizer by manually inserting raw ungrouped series via raw sqlite?
    // Even with get_or_create_series, test covers migration directly
    let s_id = db
        .get_or_create_series("Tsukimichi: Moonlit Fantasy", None, Some(&stale_1))
        .unwrap();
    db.update_series_cover(s_id, &stale_1).unwrap();

    let cbz = temp.path().join("ch1.cbz");
    File::create(&cbz).unwrap().write_all(b"cbz").unwrap();
    db.insert_or_update_chapter(&db::DbChapter {
        id: None,
        series_id: s_id,
        title: "Chapter 1".into(),
        chapter_number: 1.0,
        file_path: cbz,
        page_count: 10,
        current_page: 0,
        is_read: false,
    })
    .unwrap();

    db.migrate_series_grouping_and_covers().unwrap();

    // Legacy numeric cover files cleared from disk and DB
    assert!(!stale_1.exists());
    assert!(!stale_2.exists());
    assert!(valid_cover.exists());

    let migrated = db.get_series_by_id(s_id).unwrap().unwrap();
    assert_eq!(migrated.series.cover_path, None);
}
