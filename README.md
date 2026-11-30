<<<<<<< HEAD
Solstice

A desktop manga and comic reader and downloader, written in Rust.

Rust Iced Show Image

</div>

Solstice lets you browse MangaDex, read chapters online, download them as CBZ files, and read your local collection. It is a native app built with Iced, with no WebView.

[!WARNING] Solstice is in early development (v0.2.0). Adding a folder or file again resets its reading progress, and opening the Library removes entries whose files are missing (for example, on an unplugged drive). See Known issues.

Features

Online

Browse popular and latest titles, or search MangaDex
Read chapters without saving the pages to disk
Download single or multiple chapters as .cbz
Pause, resume, and cancel downloads

Library

Import a folder, grouped into series
Search, filter to unread series, and track chapter progress
Right-click a series or chapter for more actions, including delete

Reader

Single page, double page, and auto-spread layouts
Right-to-left and left-to-right reading
Fit page, fit width, fit height, and 100% zoom
Page scrubber, chapter navigation, and fullscreen
Format support
Format	Status
CBZ, ZIP	Supported (JPEG, PNG, WebP, and GIF pages)
EPUB	Partial: files are imported, but don't yet open in the EPUB reader
CBR, RAR	Not supported yet (files may appear in the library)
PDF	Not supported yet (files may appear in the library)
Getting started
Requirements
A recent stable Rust toolchain, installed with rustup
A C compiler, used to build the bundled SQLite
Windows (primary target): the Microsoft C++ Build Tools
Linux: an XDG desktop portal, used for file dialogs
Build and run
bash
git clone https://github.com/Caly-sys/Solstice.git
cd Solstice
cargo run --release

The compiled program is in target/release/ (solstice.exe on Windows).

Usage
Reading online
Open Home and pick a title, or search for one.
Select a chapter to read it, or download it.
Follow your queue in Downloads.

Online browsing currently shows English chapters and titles rated safe or suggestive.

Adding local files

Click Folders in the top bar and choose a directory. This layout groups most reliably:

text
=======
<div align="center">

<img src="assets/icon_256.png" alt="Solstice icon" width="96">

# Solstice

**A desktop manga and comic reader and downloader, written in Rust.**

[![Rust](https://img.shields.io/badge/Rust-2021-orange?style=flat-square&logo=rust)](https://www.rust-lang.org)
[![Iced](https://img.shields.io/badge/GUI-Iced%200.13-blue?style=flat-square)](https://github.com/iced-rs/iced)
[![License: MIT](https://img.shields.io/badge/license-MIT-green?style=flat-square)](LICENSE)

</div>

Solstice lets you browse [MangaDex](https://mangadex.org), read chapters online, download them as CBZ files, and read your local collection. It is a native app built with [Iced](https://github.com/iced-rs/iced), with no WebView.

> [!WARNING]
> Solstice is in early development (v0.2.0). Adding a folder or file again resets its reading progress, and opening the Library removes entries whose files are missing (for example, on an unplugged drive). See [Known issues](#known-issues).

## Features

**Online**
- Browse popular and latest titles, or search MangaDex
- Read chapters without saving the pages to disk
- Download single or multiple chapters as `.cbz`
- Pause, resume, and cancel downloads

**Library**
- Import a folder, grouped into series
- Search, filter to unread series, and track chapter progress
- Right-click a series or chapter for more actions, including delete

**Reader**
- Single page, double page, and auto-spread layouts
- Right-to-left and left-to-right reading
- Fit page, fit width, fit height, and 100% zoom
- Page scrubber, chapter navigation, and fullscreen

## Format support

| Format | Status |
| :--- | :--- |
| CBZ, ZIP | Supported (JPEG, PNG, WebP, and GIF pages) |
| EPUB | Partial: files are imported, but don't yet open in the EPUB reader |
| CBR, RAR | Not supported yet (files may appear in the library) |
| PDF | Not supported yet (files may appear in the library) |

## Getting started

### Requirements

- A recent stable Rust toolchain, installed with [rustup](https://rustup.rs)
- A C compiler, used to build the bundled SQLite
- **Windows** (primary target): the Microsoft C++ Build Tools
- **Linux**: an XDG desktop portal, used for file dialogs

### Build and run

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

Online browsing currently shows English chapters and titles rated *safe* or *suggestive*.

### Adding local files

Click **Folders** in the top bar and choose a directory. This layout groups most reliably:

```text
>>>>>>> 1a3bc3b (Readme Update)
Manga/
├── Series A/
│   ├── Ch. 1.cbz
│   └── Ch. 2.cbz
└── Series B/
    ├── Ch. 1.cbz
    └── Ch. 2.cbz
<<<<<<< HEAD
The folder name becomes the series title.
Files placed directly in the selected folder are grouped by file name instead.
Chapter numbers are read from Ch. N, Chapter N, Vol. N, or Title - N. Other names are treated as chapter 1.
Keyboard shortcuts
Action	Keys
Next page	→ ↓ Page Down Space Enter D S J
Previous page	← ↑ Page Up Shift+Space Backspace A W K
Next chapter	End N ]
Previous chapter	Home P [
Single / double page	1 / 2
Switch reading direction	R
Show or hide controls	O H, or click the page
Fullscreen	F11 F
Leave fullscreen, or close the reader	Esc

To swap what ← and → do, choose Inverted under Arrow Keys Navigation in Settings.

Where your data is stored
System	Database and downloads	Cover cache
Windows	%APPDATA%\solstice\solstice\data\	%LOCALAPPDATA%\solstice\solstice\cache\covers\
Linux	~/.local/share/solstice/	~/.cache/solstice/covers/
macOS	~/Library/Application Support/com.solstice.solstice/	~/Library/Caches/com.solstice.solstice/covers/

Downloads are saved as downloads/<Series Title>/Ch. <number>.cbz.

Known issues

Library and progress

Re-adding a folder or file resets its reading progress.
Entries for missing files are removed, along with their progress.
The Favorites tab doesn't show favorited series.
In double-page mode, a chapter may not be marked as read.
Deleting a series from disk also removes cover.jpg and cover.png from its folder.

Online and downloads

Only 100 chapters are loaded per series, and Next chapter moves to an older one.
Resuming a download starts the chapter again, and the queue is lost on exit.
Different releases of the same chapter number overwrite each other.
Add to Library on a title's page isn't saved.

Settings

Language, reading direction, and concurrent downloads have no effect yet.
A custom download folder resets when the app restarts.
Development
bash
cargo test
text
=======
```

- The folder name becomes the series title.
- Files placed directly in the selected folder are grouped by file name instead.
- Chapter numbers are read from `Ch. N`, `Chapter N`, `Vol. N`, or `Title - N`. Other names are treated as chapter 1.

## Keyboard shortcuts

| Action | Keys |
| :--- | :--- |
| Next page | `→` `↓` `Page Down` `Space` `Enter` `D` `S` `J` |
| Previous page | `←` `↑` `Page Up` `Shift`+`Space` `Backspace` `A` `W` `K` |
| Next chapter | `End` `N` `]` |
| Previous chapter | `Home` `P` `[` |
| Single / double page | `1` / `2` |
| Switch reading direction | `R` |
| Show or hide controls | `O` `H`, or click the page |
| Fullscreen | `F11` `F` |
| Leave fullscreen, or close the reader | `Esc` |

To swap what `←` and `→` do, choose **Inverted** under **Arrow Keys Navigation** in Settings.

## Where your data is stored

| System | Database and downloads | Cover cache |
| :--- | :--- | :--- |
| Windows | `%APPDATA%\solstice\solstice\data\` | `%LOCALAPPDATA%\solstice\solstice\cache\covers\` |
| Linux | `~/.local/share/solstice/` | `~/.cache/solstice/covers/` |
| macOS | `~/Library/Application Support/com.solstice.solstice/` | `~/Library/Caches/com.solstice.solstice/covers/` |

Downloads are saved as `downloads/<Series Title>/Ch. <number>.cbz`.

## Known issues

**Library and progress**
- Re-adding a folder or file resets its reading progress.
- Entries for missing files are removed, along with their progress.
- The Favorites tab doesn't show favorited series.
- In double-page mode, a chapter may not be marked as read.
- Deleting a series from disk also removes `cover.jpg` and `cover.png` from its folder.

**Online and downloads**
- Only 100 chapters are loaded per series, and **Next chapter** moves to an older one.
- Resuming a download starts the chapter again, and the queue is lost on exit.
- Different releases of the same chapter number overwrite each other.
- **Add to Library** on a title's page isn't saved.

**Settings**
- Language, reading direction, and concurrent downloads have no effect yet.
- A custom download folder resets when the app restarts.

## Development

```bash
cargo test
```

```text
>>>>>>> 1a3bc3b (Readme Update)
src/
├── main.rs       # App state, message routing, shortcuts
├── ui/           # Iced views and components
├── sources/      # SourceProvider trait and MangaDex client
├── formats/      # Local archive and remote chapter readers
├── pipeline/     # Page loading and caching
├── downloader/   # Download queue and CBZ packaging
└── db/           # SQLite storage
<<<<<<< HEAD

To add an online source, implement the SourceProvider trait in src/sources/ and register it in SourceRegistry. The app currently uses only the default source, so selecting between sources also needs UI work.

Credits
MangaDex and its scanlation groups, for the content and public API
Iced, Tokio, rusqlite, and image-rs
Lucide icons

Solstice is an independent project and is not affiliated with MangaDex.

License

MIT © 2026 Caly-sys
=======
```

To add an online source, implement the `SourceProvider` trait in `src/sources/` and register it in `SourceRegistry`. The app currently uses only the default source, so selecting between sources also needs UI work.

## Credits

- [MangaDex](https://mangadex.org) and its scanlation groups, for the content and public API
- [Iced](https://github.com/iced-rs/iced), [Tokio](https://tokio.rs), [rusqlite](https://github.com/rusqlite/rusqlite), and [image-rs](https://github.com/image-rs/image)
- [Lucide](https://lucide.dev) icons

Solstice is an independent project and is not affiliated with MangaDex.

## License

[MIT](LICENSE) © 2026 Caly-sys
>>>>>>> 1a3bc3b (Readme Update)
