# 🌌 Solstice

<div align="center">

**A high-performance, pure-Rust desktop reader and downloader for Manga, Comics, and Light Novels.**

[![Rust](https://img.shields.io/badge/language-Rust%202021-orange.svg?style=flat-square&logo=rust)](https://www.rust-lang.org)
[![GUI](https://img.shields.io/badge/GUI-Iced%200.13-blue.svg?style=flat-square)](https://github.com/iced-rs/iced)
[![Source](https://img.shields.io/badge/Source-MangaDex%20v5-purple.svg?style=flat-square)](https://api.mangadex.org)
[![License](https://img.shields.io/badge/license-MIT-green.svg?style=flat-square)](LICENSE)

*Obsidian celestial glass aesthetic • Direct online streaming • Offline CBZ packaging • Zero CMD window*

[Features](#-key-features) • [Installation](#-quick-start) • [Controls & Shortcuts](#-controls--shortcuts) • [Architecture](#-architecture) • [Building](#-building-from-source)

</div>

---

## ✨ Key Features

### 📖 High-Performance Reader Canvas
* **Smart Double-Spread Rendering**: Intelligently renders portrait pages side-by-side while automatically expanding wide splash art across full viewports.
* **Bi-Directional Reading**: Full support for Japanese Right-to-Left (RTL) manga flow and Western Left-to-Right (LTR) comics.
* **Sliding-Window LRU Pipeline**: Asynchronous background prefetcher decodes upcoming pages into memory ahead of time for instantaneous page turns.
* **Fluid Zoom Modes**: Fit Page, Fit Width, and 1:1 Pixel Original view modes.
* **EPUB & Novel Reading**: Native EPUB reader with Table of Contents extraction, responsive font size scaling, and clean typography.

### 🌐 Direct MangaDex Streaming (Zero-Disk Footprint)
* **Instant Online Reading**: Click any chapter in MangaDex detail to read immediately in memory via the MangaDex At-Home server network.
* **Rate-Limit Aware**: Semaphore-governed requests (max 3 concurrent page fetches) respecting MangaDex community API limits.
* **Auto-Token Recovery**: Seamlessly catches expired HTTP 404/410 tokens and refreshes image URLs on the fly.

### ⚡ Mihon-Style Chapter Downloader
* **Automatic CBZ Packaging**: Concurrently fetches pages, verifies byte integrity, and packages them into clean `.cbz` archives on disk.
* **Background Queue Management**: Pause, resume, retry failed downloads, and clear finished tasks.
* **Automatic Series Indexing**: Immediately indexes downloaded titles and chapters into the local SQLite library with cached cover thumbnails.

### 🗃️ Unified Local Library
* **Hierarchical Series Grouping**: Organizes loose or structured `.cbz`, `.cbr`, `.epub`, and `.pdf` files into grouped series cards with progress indicators.
* **Right-Click Context Menu**: Pinpoint series management—toggle favorites, mark chapters as read/unread, open folders in Windows Explorer, or safely delete from disk.
* **Safe Filesystem Operations**: Directory removal safely ensures non-empty parent folders are never recursively deleted.

### 🎨 Celestial Obsidian Aesthetic
* **Custom Frameless Title Bar**: Integrated frameless window with native dragging, minimize, maximize/restore, and close buttons.
* **Dynamic Dark / Light Themes**: Deep obsidian purple glass (`#0B0B14`) dark mode or crisp daylight (`#F8F7FC`) light mode with an instant one-click toggle.
* **Embedded Vector Icons**: Handcrafted Lucide SVG vector icons compiled directly into the binary with pixel-perfect centering.
* **No Console Window**: Built with `#![windows_subsystem = "windows"]` for a silent, native Windows desktop experience with zero CMD prompt popups.

---

## 🚀 Quick Start

### Running the Standalone Executable
1. Download **`solstice.exe`** from the [Latest Release](https://github.com/kelvinsyahputra25-cyber/Solstice-sys/releases).
2. Double-click `solstice.exe` to launch. No dependencies, runtimes, or command prompts required.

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

> **Note on Arrow Keys:** You can invert horizontal arrow key behavior in **Settings** (`Invert Arrow Key Navigation`) to match your preferred manga reading orientation.

---

## 🛠️ Architecture

```
Solstice Architecture
├── src/main.rs             # Application entrypoint & Windows subsystem configuration
├── src/ui/                 # Iced UI components & views
│   ├── shell.rs            # Custom frameless titlebar, rail navigation, modals
│   ├── manga.rs            # High-performance canvas manga viewer & HUD
│   ├── epub.rs             # EPUB flow-layout reader & TOC drawer
│   ├── browse.rs           # MangaDex popular, latest & search grid
│   ├── library.rs          # Local series cards, chapter view, context menu
│   ├── downloads.rs        # Concurrent download queue & progress tracking
│   └── theme.rs            # Obsidian celestial design system (Dark & Light)
├── src/pipeline/           # Async image decoding & LRU cache prefetcher
├── src/downloader/         # Multi-worker page downloader & CBZ archiver
├── src/sources/            # MangaDex API v5 client & rate-limiter
├── src/formats/            # CBZ, CBR, EPUB, PDF & Remote streaming abstractions
└── src/db/                 # SQLite database (WAL mode) with progress persistence
```

---

## 🔨 Building from Source

### Prerequisites
* [Rust](https://rustup.rs/) (1.80+ recommended)
* `git`

### Compile Release Binary
```bash
# Clone the repository
git clone https://github.com/kelvinsyahputra25-cyber/Solstice-sys.git
cd Solstice-sys

# Build optimized release binary
cargo build --release
```
The compiled executable will be located at `target/release/solstice.exe`.

---

## 📄 License

Solstice is released under the **MIT License**. See [`ABOUT.md`](ABOUT.md) for full architecture notes and third-party acknowledgements.
