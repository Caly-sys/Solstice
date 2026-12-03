# About Solstice

## 🌌 Project Overview

**Solstice** is a modern, lightweight, pure-Rust desktop application engineered for reading, organizing, and downloading manga, comic books, and light novels.

Designed with an emphasis on speed, memory efficiency, and visual refinement, Solstice eliminates the bloat and latency common to Electron-based readers. Built from the ground up on the **Iced** GUI framework, **Tokio** asynchronous runtime, and **SQLite** (in Write-Ahead Logging mode), Solstice provides a native Windows desktop experience with zero external runtime dependencies.

---

## ⚙️ Technical Architecture & Design Decisions

### 1. Pure Rust & Native Windows Subsystem
* Configured with `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` to run as a native Win32 GUI program without attaching or displaying a background command prompt (`cmd.exe`).
* All user interface assets, including SVG icons, are compiled directly into the binary via `include_bytes!`, producing a portable single-binary distribution.

### 2. High-Performance Sliding-Window Pipeline
* **Asynchronous Image Decoding:** Image parsing and dimension detection are offloaded to `tokio::task::spawn_blocking` to ensure 60fps UI responsiveness.
* **LRU Caching:** Pages are indexed in a memory-bounded LRU cache with generation epochs that gracefully cancel stale decode jobs when rapid page turns occur.
* **Intelligent Double Spreads:** Automatically differentiates between portrait single pages and double-page landscape spreads (`width > height`), pairing consecutive pages accurately according to reading direction (RTL or LTR).

### 3. MangaDex API Integration & Private Streaming
* Direct chapter reading communicates with MangaDex At-Home server nodes over HTTPS.
* Pages are streamed directly to RAM with no temporary files written to disk, respecting user privacy and preserving SSD longevity.
* Concurrency semaphores limit page downloads to adhere to community rate limits (max 3 concurrent stream requests, max 4 download workers).
* Automatic token refresh recovery handles expired CDN tokens (HTTP 404/410).

### 4. Database & Storage Architecture
* Built with `rusqlite` using SQLite `PRAGMA journal_mode = WAL` and `PRAGMA synchronous = NORMAL`.
* Persists reading history, bookmarks, chapter progress, user preferences, and cached series metadata across sessions.
* Cover art is cached locally as optimized JPEG/PNG files in the platform cache directory.

---

## 🎨 Visual Identity & Celestial Design

* **Colors:** Deep obsidian base (`#0B0B14`), semi-transparent glass card surfaces (`#121124`), subtle borders (`#1F1B2E`), and vivid celestial violet accents (`#7C3AED` / `#9C6CFF`).
* **Frameless Title Bar:** Custom 38px titlebar integrating application branding, drag-to-move window interaction, MangaDex server connectivity status, and Windows minimize/maximize/close controls.
* **Vector Glyphs:** 35+ Lucide SVG icons rendered via `iced::widget::svg` with exact dynamic color tints for active and inactive states.

---

## 📜 Acknowledgements & Third-Party Credits

Solstice is made possible by open-source libraries and services:
* [Iced](https://github.com/iced-rs/iced) — Cross-platform GUI library for Rust
* [Tokio](https://tokio.rs/) — Asynchronous runtime for the Rust programming language
* [MangaDex](https://mangadex.org) — Open manga community providing the public REST API v5
* [Lucide Icons](https://lucide.dev) — Clean and consistent open-source icon toolkit
* [rusqlite](https://github.com/rusqlite/rusqlite) — Ergonomic SQLite wrapper for Rust
* [image-rs](https://github.com/image-rs/image) — Pure Rust imaging library
* [hayro](https://github.com/LaurenzV/hayro) — Pure Rust PDF rasterizer
* [unrar-ng](https://crates.io/crates/unrar-ng) — Statically linked UnRAR archive reader (RAR decompression subject to the WinRAR/UnRAR license terms)

---

## ⚖️ License

Copyright (c) 2026 Caly-sys.
Licensed under the [MIT License](https://opensource.org/licenses/MIT).
