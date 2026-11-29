<div align="center">

<img src="assets/logo.png" width="96" alt="Solstice Logo" />

# Solstice

**A high-performance, pure-Rust desktop reader and downloader for Manga, Comics, and Light Novels.**

[![Rust](https://img.shields.io/badge/edition-Rust%202021-orange.svg?style=flat-square&logo=rust)](https://www.rust-lang.org)
[![GUI](https://img.shields.io/badge/GUI-Iced%200.13-blue.svg?style=flat-square)](https://github.com/iced-rs/iced)
[![Source](https://img.shields.io/badge/Source-MangaDex%20v5-purple.svg?style=flat-square)](https://api.mangadex.org)
[![License](https://img.shields.io/badge/license-MIT-green.svg?style=flat-square)](LICENSE)

*Obsidian celestial aesthetic • Direct online streaming • Offline CBZ packaging • Zero WebView overhead*

[Features](#-key-features) • [Preview](#-preview) • [Controls & Shortcuts](#-controls--shortcuts) • [Architecture](#-architecture) • [Building](#-building-from-source)

</div>

---

## ✨ Key Features

### 📖 High-Performance Reader Canvas
- **Smart Double-Spread Rendering**: Intelligently renders portrait pages side-by-side while automatically expanding wide double-page spreads across the full viewport.
- **Bi-Directional Reading**: Full support for Japanese Right-to-Left (RTL) manga flow and Western Left-to-Right (LTR) comics.
- **Sliding-Window LRU Pipeline**: Asynchronous background prefetcher decodes upcoming pages (`[current - 2 ..= current + 3]`) into memory ahead of time for instantaneous page turns.
- **Fluid Zoom Modes**: Supports **Fit Page**, **Fit Width**, **Fit Height**, and **100% Pixel Original** view modes.
- **EPUB & Novel Reading**: Native EPUB reader with Table of Contents extraction, responsive font size scaling, and clean typography.

### 🌐 Modular Online Streaming (Zero-Disk Footprint)
- **Instant Online Reading**: Click any chapter in a series detail view to stream pages directly into memory via `RemoteChapterContainer` without writing temporary archives to disk.
- **Extensible `SourceProvider` Trait**: Built around a modular source abstraction with **MangaDex v5** (including `at-home` streaming, metadata resolution, and language filtering) out of the box.
- **Rate-Limit Aware & Self-Healing**: Semaphore-governed requests (max 3 concurrent page fetches) respect API limits and automatically refresh expired image tokens on HTTP 404/410 responses.

### ⚡ Mihon-Style Chapter Downloader
- **Automatic CBZ Packaging**: Concurrently fetches pages, verifies byte integrity, and packages chapters into clean `.cbz` archives (`<Series Title>/Ch. <num>.cbz`).
- **Background Queue Management**: Pause, resume, retry failed downloads, and clear completed tasks.
- **Automatic Series Indexing**: Immediately indexes downloaded titles and chapters into the local SQLite library with cached cover art.

### 🗃️ Unified Local Library
- **Hierarchical Series Grouping**: Organizes local and downloaded `.cbz`, `.cbr`, `.epub`, and `.pdf` files into grouped series cards with cover thumbnails and chapter progress counts.
- **Right-Click Context Menu**: Pinpoint series management—toggle favorites, mark chapters as read/unread, open folders in your file manager, or cleanly delete from disk and SQLite.
- **Safe Filesystem Operations**: Releases open archive handles before removal and ensures non-empty parent directories are never recursively deleted.

### 🎨 Celestial Obsidian Aesthetic
- **Custom Frameless Title Bar**: Integrated 38px frameless window with native dragging, online source status indicator, and custom minimize, maximize/restore, and close controls.
- **Dynamic Dark / Light Themes**: Deep obsidian purple (`#0B0B14`) dark mode or crisp daylight (`#F8F7FC`) light mode with an instant one-click sidebar toggle.
- **Embedded Vector Icons**: Crisp Lucide SVG vector icons compiled directly into the binary with dynamic theme tinting.
- **Silent Native Desktop Experience**: Built with `#![windows_subsystem = "windows"]` and zero external WebView or runtime DLL dependencies.

---

## 📸 Preview

<div align="center">
  <img src="assets/preview.png" alt="Solstice Browse View" width="100%" />
</div>

---

## ⌨️ Controls & Shortcuts

| Action | Primary Shortcut | Alternative / Vim |
| :--- | :--- | :--- |
| **Next Page** | `Right Arrow` | `D`, `S`, `J`, `Space`, `Enter`, `Page Down` |
| **Previous Page** | `Left Arrow` | `A`, `W`, `K`, `Shift + Space`, `Backspace`, `Page Up` |
| **Next Chapter** | `End` | `N`, `]` |
| **Previous Chapter** | `Home` | `P`, `[` |
| **Single Page View** | `1` | — |
| **Double Page View** | `2` | — |
| **Reverse Reading Direction** | `R` | Reader HUD toggle |
| **Toggle OSD / Controls HUD** | `O` | `H`, Left Click on Canvas |
| **Toggle Fullscreen** | `F11` | `F` |
| **Exit Reader / Back** | `Escape` | Header Back Button |

> **Note on Arrow Keys:** You can invert horizontal arrow key behavior in **Settings** (`Invert Arrow Key Navigation`) to match your preferred reading orientation.

---

## 🛠️ Architecture

```text
Solstice Architecture
├── src/main.rs             # Application entrypoint & Windows subsystem configuration
├── src/ui/                 # Iced UI components & views
│   ├── shell.rs            # Custom frameless titlebar, rail navigation, modals
│   ├── manga.rs            # High-performance canvas manga viewer & HUD
│   ├── epub.rs             # EPUB flow-layout reader & TOC drawer
│   ├── browse.rs           # Online source popular, latest & search grid
│   ├── library.rs          # Local series cards, chapter view, context menu
│   ├── downloads.rs        # Concurrent download queue & progress tracking
│   └── theme.rs            # Obsidian celestial design system (Dark & Light)
├── src/pipeline/           # Async image decoding & LRU cache prefetcher
├── src/downloader/         # Multi-worker page downloader & CBZ archiver
├── src/sources/            # Modular SourceProvider trait & MangaDex v5 client
├── src/formats/            # CBZ, CBR, EPUB, PDF & Remote streaming abstractions
└── src/db/                 # SQLite database (WAL mode) with progress persistence
