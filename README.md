<div align="center">

<img src="assets/icon_256.png" alt="Solstice icon" width="112">

# Solstice

**Read, download, and organize manga and comics on your desktop.**<br>
Written in Rust with Iced, plus an embedded WebView2 Sources Library.

[![Rust](https://img.shields.io/badge/Rust-2021-orange?style=flat-square&logo=rust)](https://www.rust-lang.org)
[![Iced](https://img.shields.io/badge/GUI-Iced%200.13-blue?style=flat-square)](https://github.com/iced-rs/iced)
[![MangaDex](https://img.shields.io/badge/Source-MangaDex-purple?style=flat-square)](https://mangadex.org)
[![License: MIT](https://img.shields.io/badge/License-MIT-green?style=flat-square)](LICENSE)

[Features](#features) • [Getting started](#getting-started) • [Usage](#usage) • [Shortcuts](#keyboard-shortcuts) • [Known issues](#known-issues)

<br>

<img src="assets/preview.png" width="100%">

</div>

> [!NOTE]
> Solstice v0.5.0 — pure-Rust desktop reader featuring a pop-out HakuNeko-style **Sources Library** window, pure-Rust HTML site templates (Madara, Themesia, Custom CSS), multi-source streaming (MangaDex, Suwayomi, OPDS, JSON manifests). This is Still in early development There might be bugs here and there.

## Features

### Online & Multi-Source

- Browse discovery shelves (Continue Reading, Most Follows, Most Popular, Latest Updates, Manhwa Spotlight, Top Rated) or search [MangaDex](https://mangadex.org)
- Pop-out **Sources Library** window with searchable, tag-filtered bundled connectors, remote catalog JSON sync, inline connection testing, and custom connector editing
- Add, test, enable/disable, and switch between **HTML Site Templates** (WordPress Madara, Themesia/MangaStream, and Custom CSS), **Suwayomi-Server**, **OPDS 1.2 / 2.0**, and **JSON Manifests**, with MangaDex pinned as the primary source
- Read chapters without saving pages to disk
- Download one or many chapters as `.cbz`
- Pause, resume, and cancel downloads

### Library

- Import a folder and have it grouped into series
- Search, filter to unread series, and track chapter progress
- Right-click a series or chapter to manage or delete it

### Reader

- Single page, double page, auto-spread, and **Long-Strip / Webtoon** layouts
- Right-to-left and left-to-right reading
- Fit page, fit width, fit height, 100% zoom, and auto-margin crop
- On-screen page controls, edge click zones, inline retry on failed pages, chapter navigation, and fullscreen

### Formats

| Format | Status | Notes |
| :--- | :---: | :--- |
| CBZ, ZIP | ![Supported](https://img.shields.io/badge/Supported-10b981?style=flat-square) | JPEG, PNG, WebP, and GIF pages |
| EPUB | ![Supported](https://img.shields.io/badge/Supported-10b981?style=flat-square) | Built-in EPUB reader with TOC and chapter progress |
| CBR, RAR | ![Supported](https://img.shields.io/badge/Supported-10b981?style=flat-square) | Unencrypted RAR4/RAR5 and ZIP-backed `.cbr` archives (password-protected unsupported) |
| PDF | ![Supported](https://img.shields.io/badge/Supported-10b981?style=flat-square) | Pure-Rust page rendering (hayro); password-protected PDFs unsupported |

## Getting started

You need:

- A recent stable Rust toolchain from [rustup](https://rustup.rs)
- A C compiler, used to build the bundled SQLite
- On **Windows** (the main target), the Microsoft C++ Build Tools (WebView2 runtime is included on Windows 10/11 for the pop-out Sources window)
- On **Linux**, an XDG desktop portal for file dialogs

Then build and run:

```bash
git clone https://github.com/Caly-sys/Solstice.git
cd Solstice
cargo run --release
```

The compiled program is in `target/release/` (`solstice.exe` on Windows).

## Usage

### Reading online

1. Open **Home** and pick a title, or search for one.
2. Select a chapter to read it, or download it.
3. Follow your queue in **Downloads**.

Online browsing defaults to English chapters (configurable in **Settings**) and titles rated *safe* or *suggestive*.

### Adding local files

Click **Folders** in the top bar and choose a directory. This layout groups most reliably:

```text
Manga/
├── Series A/
│   ├── Ch. 1.cbz
│   └── Ch. 2.cbz
└── Series B/
    ├── Ch. 1.cbz
    └── Ch. 2.cbz
```

- The folder name becomes the series title.
- Files placed directly in the selected folder are grouped by file name.
- Chapter numbers come from `Ch. N`, `Chapter N`, `Vol. N`, or `Title - N`. Other names count as chapter 1.

## Keyboard shortcuts

| Action | Keys |
| :--- | :--- |
| Next page | <kbd>→</kbd> <kbd>↓</kbd> <kbd>Page Down</kbd> <kbd>Space</kbd> <kbd>Enter</kbd> <kbd>D</kbd> <kbd>S</kbd> <kbd>J</kbd> |
| Previous page | <kbd>←</kbd> <kbd>↑</kbd> <kbd>Page Up</kbd> <kbd>Shift</kbd>+<kbd>Space</kbd> <kbd>Backspace</kbd> <kbd>A</kbd> <kbd>W</kbd> <kbd>K</kbd> |
| Next chapter | <kbd>End</kbd> <kbd>N</kbd> <kbd>]</kbd> |
| Previous chapter | <kbd>Home</kbd> <kbd>P</kbd> <kbd>[</kbd> |
| Single / double / long-strip | <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> |
| Switch reading direction | <kbd>R</kbd> |
| Show or hide controls | <kbd>O</kbd> <kbd>H</kbd>, or click the page |
| Fullscreen | <kbd>F11</kbd> <kbd>F</kbd> |
| Leave fullscreen or close the reader | <kbd>Esc</kbd> |

To swap <kbd>←</kbd> and <kbd>→</kbd>, choose **Inverted** under **Arrow Keys Navigation** in Settings.

## Known issues

- **Encrypted files**: Password-protected `.cbr`/`.rar` archives and `.pdf` documents cannot be opened yet.
- **EPUB styling**: EPUB chapters are rendered as plain formatted text with TOC navigation rather than full HTML/CSS layout.

## Development

```bash
cargo test
```

```text
src/
├── main.rs       # App state, message routing, shortcuts
├── ui/           # Iced views and pop-out WebView2 Sources window controller
├── sources/      # MangaSource trait, registry, MangaDex, HTML templates, catalog, Suwayomi, OPDS, JSON manifest
├── formats/      # Local archive and remote chapter readers
├── pipeline/     # Page loading and caching
├── downloader/   # Download queue and CBZ packaging
└── db/           # SQLite storage
assets/
├── source_catalog.json       # Bundled connector directory
└── sources_window/index.html # Embedded Sources Library UI
```

<details>
<summary><b>Where your data is stored</b></summary>

| System | Database and downloads | Cover cache |
| :--- | :--- | :--- |
| Windows | `%APPDATA%\solstice\solstice\data\` | `%LOCALAPPDATA%\solstice\solstice\cache\covers\` |
| Linux | `~/.local/share/solstice/` | `~/.cache/solstice/covers/` |
| macOS | `~/Library/Application Support/com.solstice.solstice/` | `~/Library/Caches/com.solstice.solstice/covers/` |

Downloads are saved as `downloads/<Series Title>/Ch. <number>.cbz`.

</details>

## Credits

- [MangaDex](https://mangadex.org) and its scanlation groups, for the content and public API
- [Iced](https://github.com/iced-rs/iced), [Tokio](https://tokio.rs), [rusqlite](https://github.com/rusqlite/rusqlite), and [image-rs](https://github.com/image-rs/image)
- [Lucide](https://lucide.dev) icons
-[Antigravit]. Really helped me in the making of this, u prob have figured it out by now, so yes "VibeCoded"

Solstice is an independent project and is not affiliated with MangaDex.

## License

[MIT](LICENSE) © 2026 Caly-sys
