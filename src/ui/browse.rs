//! Solstice Browse & Discovery Hub View (MangaDex Default Source)
//!
//! Comix-inspired multi-shelf Discovery Hub + paginated Catalog Grid.
//! Features:
//! - Full-height vertical scrollable Discovery Home with 6 ordered shelves:
//!   1. Continue Reading (hidden when empty)
//!   2. Most Follows · New Comics (ranked #1–#15)
//!   3. Latest Updates (inline Hot | New segmented toggle)
//!   4. Most Popular (ranked #1–#15)
//!   5. Manhwa & Webtoon Spotlight
//!   6. Top Rated
//! - Horizontal scrollable shelves with `<` / `>` stepping buttons and `View All`
//! - Paginated Catalog Grid (Search / View All / Format Filter) with viewport auto-load
//!   and explicit centered "Load More" button for ultrawide/4K displays.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use iced::widget::{
    button, column, container, row, scrollable, text, text_input, Space,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Task};

use crate::sources::PRIMARY_SOURCE_ID;
use crate::types::{
    BrowseMode, CatalogFilter, CatalogSort, ContinueReadingItem, DiscoverySectionKind, MangaItem,
    OriginLangFilter, SourceCapabilities, SourceSummary,
};
use crate::ui::components::manga_card::{self, CardMessage};
use crate::ui::icons;
use crate::ui::theme;

const AUTO_LOAD_SCROLL_THRESHOLD: f32 = 0.85;
const DISCOVERY_SKELETON_COUNT: usize = 8;
const CATALOG_SKELETON_COUNT: usize = 12;
const SHELF_GAP_PX: f32 = 14.0;
const HORIZONTAL_PADDING_PX: f32 = 40.0;

// ============================================================================
// RESPONSIVE SHELF SLICING & SCROLLABLE ID HELPERS
// ============================================================================

/// Computes how many discovery cards fit cleanly across a Browse pane of `pane_width` pixels.
pub fn cards_per_shelf(pane_width: f32) -> usize {
    let available = (pane_width - HORIZONTAL_PADDING_PX).max(manga_card::DISCOVERY_CARD_WIDTH);
    (((available + SHELF_GAP_PX) / (manga_card::DISCOVERY_CARD_WIDTH + SHELF_GAP_PX)).floor()
        as usize)
        .clamp(1, 12)
}

/// Steps a windowed shelf offset backward (`delta < 0`) or forward (`delta > 0`), clamped cleanly.
pub fn step_shelf_offset(current: usize, total: usize, visible: usize, delta: isize) -> usize {
    let max_offset = total.saturating_sub(visible);
    let step = (visible.saturating_sub(1).max(1)) as isize;
    let next = (current.min(max_offset) as isize).saturating_add(delta.saturating_mul(step));
    next.clamp(0, max_offset as isize) as usize
}

/// Returns the deterministic `scrollable::Id` for the main vertical Browse/Discovery scroll container.
pub fn browse_vertical_scrollable_id() -> scrollable::Id {
    scrollable::Id::new("solstice_browse_vertical_scroll")
}

// ============================================================================
// CATEGORY & MESSAGES
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BrowseCategory {
    #[default]
    Popular,
    Latest,
}

#[derive(Debug, Clone)]
pub enum BrowseMessage {
    // Legacy / compatibility variants
    SearchChanged(String),
    SearchSubmit,
    CategorySelected(BrowseCategory),
    ItemsLoaded(Vec<MangaItem>),
    CoverCached { manga_id: String, path: PathBuf },
    MangaSelected(String),
    LoadFailed(String),
    CardAction(CardMessage),

    // Discovery Hub & Paginated Catalog variants
    GoDiscoveryHome,
    RefreshDiscovery,
    SelectOriginFilter(OriginLangFilter),
    OpenViewAll { title: String, filter: CatalogFilter },
    ToggleLatestHot(bool),
    StepShelfPage { section: DiscoverySectionKind, delta: isize },
    SelectSource(String),
    ToggleSourceDropdown,
    OpenManageSources,
    CatalogScrolled(scrollable::Viewport),
    LoadMoreCatalog,
    ContinueReadingSelected(ContinueReadingItem),
    DiscoveryShelfLoaded { section: DiscoverySectionKind, items: Vec<MangaItem> },
    DiscoveryShelfFailed { section: DiscoverySectionKind, error: String },
    CatalogPageLoaded { offset: usize, items: Vec<MangaItem>, total: usize },
    CatalogLoadFailed(String),
    ContinueReadingLoaded(Vec<ContinueReadingItem>),
}

// ============================================================================
// VIEW STATE
// ============================================================================

pub struct BrowseView {
    pub mode: BrowseMode,
    pub viewport_width: f32,
    pub shelf_offsets: HashMap<DiscoverySectionKind, usize>,
    pub active_source_id: String,
    pub available_sources: Vec<SourceSummary>,
    pub source_dropdown_open: bool,
    pub origin_filter: OriginLangFilter,
    pub latest_hot: bool,
    pub continue_reading: Vec<ContinueReadingItem>,
    pub shelves: HashMap<DiscoverySectionKind, Vec<MangaItem>>,
    pub loading_shelves: HashSet<DiscoverySectionKind>,
    pub shelf_errors: HashMap<DiscoverySectionKind, String>,
    pub catalog_items: Vec<MangaItem>,
    pub catalog_total: usize,
    pub cached_covers: HashMap<String, PathBuf>,
    pub search_query: String,
    pub category: BrowseCategory,
    pub is_loading: bool,
    pub error_message: Option<String>,
    pub items: Vec<MangaItem>,
}

impl Default for BrowseView {
    fn default() -> Self {
        Self {
            mode: BrowseMode::DiscoveryHome,
            viewport_width: 1240.0,
            shelf_offsets: HashMap::new(),
            active_source_id: PRIMARY_SOURCE_ID.to_string(),
            available_sources: Vec::new(),
            source_dropdown_open: false,
            origin_filter: OriginLangFilter::All,
            latest_hot: true,
            continue_reading: Vec::new(),
            shelves: HashMap::new(),
            loading_shelves: HashSet::new(),
            shelf_errors: HashMap::new(),
            catalog_items: Vec::new(),
            catalog_total: 0,
            cached_covers: HashMap::new(),
            search_query: String::new(),
            category: BrowseCategory::Popular,
            is_loading: false,
            error_message: None,
            items: Vec::new(),
        }
    }
}

impl BrowseView {
    /// Returns the active source summary if registered.
    pub fn active_source_summary(&self) -> Option<&SourceSummary> {
        self.available_sources
            .iter()
            .find(|s| s.id == self.active_source_id)
    }

    /// Returns active source capabilities (defaults to full MangaDex capabilities when unset).
    pub fn active_capabilities(&self) -> SourceCapabilities {
        self.active_source_summary()
            .map(|s| s.capabilities)
            .unwrap_or_else(SourceCapabilities::full)
    }

    /// Returns the number of cards displayed per horizontal shelf slice at current width.
    pub fn visible_cards_per_shelf(&self) -> usize {
        cards_per_shelf(self.viewport_width)
    }

    fn section_item_count(&self, section: DiscoverySectionKind) -> usize {
        if section == DiscoverySectionKind::ContinueReading {
            self.continue_reading.len()
        } else {
            self.shelves.get(&section).map_or(0, Vec::len)
        }
    }
    /// Returns the currently selected Latest Updates shelf kind (`Hot` vs `New`).
    pub fn active_latest_section(&self) -> DiscoverySectionKind {
        if self.latest_hot {
            DiscoverySectionKind::LatestUpdatesHot
        } else {
            DiscoverySectionKind::LatestUpdatesNew
        }
    }

    /// Marks all online discovery shelves as loading and clears prior shelf errors.
    pub fn mark_all_shelves_loading(&mut self) {
        self.shelf_errors.clear();
        for section in [
            DiscoverySectionKind::MostFollowsNew,
            DiscoverySectionKind::MostPopular,
            DiscoverySectionKind::LatestUpdatesHot,
            DiscoverySectionKind::LatestUpdatesNew,
            DiscoverySectionKind::TopRated,
            DiscoverySectionKind::ManhwaSpotlight,
        ] {
            self.loading_shelves.insert(section);
        }
    }

    /// Checks whether a scroll viewport at `relative_y` should trigger auto-loading the next page.
    pub fn should_auto_load_more(&self, relative_y: f32) -> bool {
        match &self.mode {
            BrowseMode::CatalogGrid {
                has_more,
                is_loading_more,
                ..
            } => *has_more && !*is_loading_more && relative_y >= AUTO_LOAD_SCROLL_THRESHOLD,
            BrowseMode::DiscoveryHome => false,
        }
    }

    /// Atomically guards against duplicate pagination requests.
    /// Returns `Some((filter, offset))` and marks `is_loading_more = true` when a next page can be fetched.
    pub fn begin_load_more(&mut self) -> Option<(CatalogFilter, usize)> {
        if let BrowseMode::CatalogGrid {
            filter,
            offset,
            has_more,
            is_loading_more,
            ..
        } = &mut self.mode
        {
            if !*has_more || *is_loading_more {
                return None;
            }
            *is_loading_more = true;
            return Some((filter.clone(), *offset));
        }
        None
    }

    pub fn update(&mut self, message: BrowseMessage) -> Task<BrowseMessage> {
        match message {
            BrowseMessage::SearchChanged(q) => {
                self.search_query = q;
                Task::none()
            }
            BrowseMessage::SearchSubmit => {
                let trimmed = self.search_query.trim().to_string();
                let caps = self.active_capabilities();
                if trimmed.is_empty() && caps.supports_discovery_shelves {
                    self.mode = BrowseMode::DiscoveryHome;
                    self.is_loading = false;
                    self.error_message = None;
                    self.source_dropdown_open = false;
                    return Task::none();
                }

                let title = if trimmed.is_empty() {
                    self.active_source_summary()
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| "Catalog".to_string())
                } else {
                    format!("Search: \"{}\"", trimmed)
                };

                self.mode = BrowseMode::CatalogGrid {
                    title,
                    filter: CatalogFilter {
                        sort: CatalogSort::Popular,
                        origin_lang: self.origin_filter,
                        query: if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed)
                        },
                    },
                    offset: 0,
                    has_more: false,
                    is_loading_more: true,
                };
                self.catalog_items.clear();
                self.catalog_total = 0;
                self.is_loading = true;
                self.error_message = None;
                self.source_dropdown_open = false;
                scrollable::snap_to(
                    browse_vertical_scrollable_id(),
                    scrollable::RelativeOffset { x: 0.0, y: 0.0 },
                )
            }
            BrowseMessage::CategorySelected(cat) => {
                self.category = cat;
                self.is_loading = true;
                self.error_message = None;
                Task::none()
            }
            BrowseMessage::ItemsLoaded(items) => {
                self.items = items;
                self.is_loading = false;
                self.error_message = None;
                if let BrowseMode::CatalogGrid {
                    offset,
                    has_more,
                    is_loading_more,
                    ..
                } = &mut self.mode
                {
                    if self.catalog_items.is_empty() && !self.items.is_empty() {
                        self.catalog_items = self.items.clone();
                        self.catalog_total = self.catalog_items.len();
                        *offset = self.catalog_items.len();
                        *has_more = false;
                        *is_loading_more = false;
                    }
                }
                Task::none()
            }
            BrowseMessage::CoverCached { manga_id, path } => {
                self.cached_covers.insert(manga_id, path);
                Task::none()
            }
            BrowseMessage::MangaSelected(_) => Task::none(),
            BrowseMessage::LoadFailed(err) => {
                self.is_loading = false;
                self.error_message = Some(err);
                if let BrowseMode::CatalogGrid {
                    is_loading_more, ..
                } = &mut self.mode
                {
                    *is_loading_more = false;
                }
                Task::none()
            }
            BrowseMessage::CardAction(card_msg) => match card_msg {
                CardMessage::OpenOnline(id) => Task::done(BrowseMessage::MangaSelected(id)),
                _ => Task::none(),
            },
            BrowseMessage::GoDiscoveryHome => {
                self.mode = BrowseMode::DiscoveryHome;
                self.is_loading = false;
                self.error_message = None;
                self.source_dropdown_open = false;
                self.shelf_offsets.clear();
                scrollable::snap_to(
                    browse_vertical_scrollable_id(),
                    scrollable::RelativeOffset { x: 0.0, y: 0.0 },
                )
            }
            BrowseMessage::RefreshDiscovery => {
                self.error_message = None;
                self.source_dropdown_open = false;
                match &mut self.mode {
                    BrowseMode::DiscoveryHome => {
                        self.shelf_offsets.clear();
                        self.mark_all_shelves_loading();
                    }
                    BrowseMode::CatalogGrid {
                        offset,
                        has_more,
                        is_loading_more,
                        ..
                    } => {
                        *offset = 0;
                        *has_more = false;
                        *is_loading_more = true;
                        self.catalog_items.clear();
                        self.catalog_total = 0;
                        self.is_loading = true;
                    }
                }
                Task::none()
            }
            BrowseMessage::SelectOriginFilter(origin) => {
                self.origin_filter = origin;
                match &mut self.mode {
                    BrowseMode::CatalogGrid {
                        title,
                        filter,
                        offset,
                        has_more,
                        is_loading_more,
                    } => {
                        filter.origin_lang = origin;
                        if filter.query.is_none()
                            && matches!(
                                title.as_str(),
                                "All Comics" | "Manga" | "Manhwa" | "Manhua"
                            )
                        {
                            *title = origin_catalog_title(origin).to_string();
                        }
                        *offset = 0;
                        *has_more = false;
                        *is_loading_more = true;
                        self.catalog_items.clear();
                        self.catalog_total = 0;
                        self.is_loading = true;
                        self.error_message = None;
                        scrollable::snap_to(
                            browse_vertical_scrollable_id(),
                            scrollable::RelativeOffset { x: 0.0, y: 0.0 },
                        )
                    }
                    BrowseMode::DiscoveryHome => {
                        if origin == OriginLangFilter::All {
                            self.error_message = None;
                            Task::none()
                        } else {
                            self.mode = BrowseMode::CatalogGrid {
                                title: origin_catalog_title(origin).to_string(),
                                filter: CatalogFilter {
                                    sort: CatalogSort::Popular,
                                    origin_lang: origin,
                                    query: None,
                                },
                                offset: 0,
                                has_more: false,
                                is_loading_more: true,
                            };
                            self.catalog_items.clear();
                            self.catalog_total = 0;
                            self.is_loading = true;
                            self.error_message = None;
                            scrollable::snap_to(
                                browse_vertical_scrollable_id(),
                                scrollable::RelativeOffset { x: 0.0, y: 0.0 },
                            )
                        }
                    }
                }
            }
            BrowseMessage::OpenViewAll { title, filter } => {
                self.origin_filter = filter.origin_lang;
                self.mode = BrowseMode::CatalogGrid {
                    title,
                    filter,
                    offset: 0,
                    has_more: false,
                    is_loading_more: true,
                };
                self.catalog_items.clear();
                self.catalog_total = 0;
                self.is_loading = true;
                self.error_message = None;
                scrollable::snap_to(
                    browse_vertical_scrollable_id(),
                    scrollable::RelativeOffset { x: 0.0, y: 0.0 },
                )
            }
            BrowseMessage::ToggleLatestHot(is_hot) => {
                self.latest_hot = is_hot;
                self.shelf_offsets.remove(&DiscoverySectionKind::LatestUpdatesHot);
                self.shelf_offsets.remove(&DiscoverySectionKind::LatestUpdatesNew);
                Task::none()
            }
            BrowseMessage::StepShelfPage { section, delta } => {
                let total = self.section_item_count(section);
                let visible = self.visible_cards_per_shelf();
                let current = *self.shelf_offsets.get(&section).unwrap_or(&0);
                let next = step_shelf_offset(current, total, visible, delta);
                self.shelf_offsets.insert(section, next);
                Task::none()
            }
            BrowseMessage::ToggleSourceDropdown => {
                self.source_dropdown_open = !self.source_dropdown_open;
                Task::none()
            }
            BrowseMessage::SelectSource(source_id) => {
                self.active_source_id = source_id;
                self.source_dropdown_open = false;
                self.shelf_offsets.clear();
                Task::none()
            }
            BrowseMessage::OpenManageSources => {
                self.source_dropdown_open = false;
                Task::none()
            }
            BrowseMessage::CatalogScrolled(viewport) => {
                if self.should_auto_load_more(viewport.relative_offset().y) {
                    Task::done(BrowseMessage::LoadMoreCatalog)
                } else {
                    Task::none()
                }
            }
            BrowseMessage::LoadMoreCatalog => {
                let _ = self.begin_load_more();
                Task::none()
            }
            BrowseMessage::ContinueReadingSelected(_) => Task::none(),
            BrowseMessage::DiscoveryShelfLoaded { section, items } => {
                self.loading_shelves.remove(&section);
                self.shelf_errors.remove(&section);
                self.shelves.insert(section, items);
                Task::none()
            }
            BrowseMessage::DiscoveryShelfFailed { section, error } => {
                self.loading_shelves.remove(&section);
                self.shelf_errors.insert(section, error);
                Task::none()
            }
            BrowseMessage::CatalogPageLoaded {
                offset,
                items,
                total,
            } => {
                let raw_count = items.len();
                let received_empty = raw_count == 0;
                self.is_loading = false;
                self.error_message = None;
                self.catalog_total = total;

                if offset == 0 {
                    let mut seen = HashSet::with_capacity(raw_count);
                    let mut deduped = Vec::with_capacity(raw_count);
                    for item in items {
                        if seen.insert(item.id.clone()) {
                            deduped.push(item);
                        }
                    }
                    self.catalog_items = deduped;
                } else {
                    let mut seen: HashSet<String> =
                        self.catalog_items.iter().map(|m| m.id.clone()).collect();
                    for item in items {
                        if seen.insert(item.id.clone()) {
                            self.catalog_items.push(item);
                        }
                    }
                }

                if let BrowseMode::CatalogGrid {
                    offset: mode_offset,
                    has_more,
                    is_loading_more,
                    ..
                } = &mut self.mode
                {
                    let next_offset = if offset == 0 {
                        raw_count
                    } else {
                        offset.saturating_add(raw_count)
                    };
                    *mode_offset = next_offset;
                    *has_more = next_offset < total && !received_empty;
                    *is_loading_more = false;
                }
                Task::none()
            }
            BrowseMessage::CatalogLoadFailed(err) => {
                self.is_loading = false;
                self.error_message = Some(err);
                if let BrowseMode::CatalogGrid {
                    is_loading_more, ..
                } = &mut self.mode
                {
                    *is_loading_more = false;
                }
                Task::none()
            }
            BrowseMessage::ContinueReadingLoaded(items) => {
                self.continue_reading = items;
                Task::none()
            }
        }
    }

    // ========================================================================
    // VIEW RENDERING
    // ========================================================================

    pub fn view(&self) -> Element<'_, BrowseMessage> {
        let top_bar = self.render_top_discovery_bar();

        let main_scroll: Element<'_, BrowseMessage> = match &self.mode {
            BrowseMode::DiscoveryHome => {
                let home_content = self.render_discovery_home();
                scrollable(home_content)
                    .id(browse_vertical_scrollable_id())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(theme::celestial_scrollable)
                    .into()
            }
            BrowseMode::CatalogGrid {
                has_more,
                is_loading_more,
                ..
            } => {
                let grid_content = self.render_catalog_grid(*has_more, *is_loading_more);
                scrollable(grid_content)
                    .id(browse_vertical_scrollable_id())
                    .on_scroll(BrowseMessage::CatalogScrolled)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(theme::celestial_scrollable)
                    .into()
            }
        };

        let header_wrapper = container(top_bar)
            .width(Length::Fill)
            .padding(iced::Padding {
                top: 10.0,
                bottom: 8.0,
                left: 20.0,
                right: 20.0,
            })
            .style(theme::deep_container);

        let header_divider = container(Space::with_height(Length::Fixed(1.0)))
            .width(Length::Fill)
            .height(Length::Fixed(1.0))
            .style(|_t| container::Style {
                background: Some(Background::Color(theme::BORDER_SUBTLE)),
                ..Default::default()
            });

        let clipped_scroll = container(main_scroll)
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true);

        let mut body = column![header_wrapper, header_divider]
            .width(Length::Fill)
            .height(Length::Fill);

        if self.source_dropdown_open {
            body = body.push(
                container(self.render_source_dropdown_panel())
                    .width(Length::Fill)
                    .padding(iced::Padding {
                        top: 8.0,
                        bottom: 4.0,
                        left: 20.0,
                        right: 20.0,
                    })
                    .style(theme::deep_container),
            );
        }

        body = body.push(clipped_scroll);

        container(body)
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true)
            .style(theme::deep_container)
            .into()
    }

    // ========================================================================
    // TOP DISCOVERY BAR
    // ========================================================================

    fn render_top_discovery_bar(&self) -> Element<'_, BrowseMessage> {
        let caps = self.active_capabilities();
        let active_summary = self.active_source_summary();
        let source_name = active_summary
            .map(|s| s.name.as_str())
            .unwrap_or("MangaDex");
        let is_primary = active_summary
            .map(|s| s.is_primary)
            .unwrap_or_else(|| self.active_source_id == PRIMARY_SOURCE_ID);

        let mut left_group = row![].spacing(8).align_y(Alignment::Center);

        if let BrowseMode::CatalogGrid { title, .. } = &self.mode {
            if caps.supports_discovery_shelves {
                let back_btn = button(
                    row![
                        icons::icon_chevron_left_colored(13.0, theme::TEXT_PRIMARY),
                        text("Discover").size(12).color(theme::TEXT_PRIMARY),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .style(theme::celestial_button)
                .padding(iced::Padding {
                    top: 5.0,
                    bottom: 5.0,
                    left: 8.0,
                    right: 10.0,
                })
                .on_press(BrowseMessage::GoDiscoveryHome);

                left_group = left_group.push(back_btn);
            } else {
                left_group = left_group.push(container(icons::icon_globe_colored(
                    15.0,
                    theme::ACCENT_LAVENDER,
                )));
            }

            left_group = left_group.push(
                text(title.clone())
                    .size(14)
                    .color(theme::TEXT_PRIMARY)
                    .shaping(text::Shaping::Advanced),
            );

            if self.catalog_total > 0 {
                left_group = left_group.push(
                    container(
                        text(format!("{} titles", self.catalog_total))
                            .size(11)
                            .color(theme::TEXT_MUTED),
                    )
                    .padding(iced::Padding {
                        top: 2.0,
                        bottom: 2.0,
                        left: 6.0,
                        right: 6.0,
                    }),
                );
            }
        } else {
            left_group = left_group
                .push(container(icons::icon_sparkles_colored(
                    15.0,
                    theme::ACCENT_LAVENDER,
                )))
                .push(text("Discover").size(15).color(theme::TEXT_PRIMARY));
        }

        let mut bar_row = row![left_group]
            .spacing(8)
            .align_y(Alignment::Center);

        if caps.supports_origin_filter {
            let mut origin_row = row![].spacing(4).align_y(Alignment::Center);
            for origin in [
                OriginLangFilter::All,
                OriginLangFilter::Manga,
                OriginLangFilter::Manhwa,
                OriginLangFilter::Manhua,
            ] {
                let is_selected = self.origin_filter == origin;
                let pill = button(text(origin.label()).size(12).color(if is_selected {
                    Color::WHITE
                } else {
                    theme::TEXT_SECONDARY
                }))
                .style(if is_selected {
                    theme::active_tab_button
                } else {
                    theme::ghost_button
                })
                .padding(iced::Padding {
                    top: 4.0,
                    bottom: 4.0,
                    left: 10.0,
                    right: 10.0,
                })
                .on_press(BrowseMessage::SelectOriginFilter(origin));

                origin_row = origin_row.push(pill);
            }
            bar_row = bar_row
                .push(Space::with_width(Length::Fixed(8.0)))
                .push(origin_row);
        }

        bar_row = bar_row.push(Space::with_width(Length::Fill));

        if caps.supports_search {
            let search_placeholder = format!("Search {}...", source_name);
            let search_input = text_input(&search_placeholder, &self.search_query)
                .on_input(BrowseMessage::SearchChanged)
                .on_submit(BrowseMessage::SearchSubmit)
                .style(theme::celestial_input)
                .width(Length::Fixed(210.0))
                .padding([5, 10]);
            bar_row = bar_row.push(search_input);
        }

        // Interactive Source Switcher pill
        let mut switcher_row = row![
            container(icons::icon_globe_colored(12.0, theme::ACCENT_LAVENDER)),
            text(source_name.to_string())
                .size(11)
                .color(theme::TEXT_PRIMARY)
                .shaping(text::Shaping::Advanced),
        ]
        .spacing(5)
        .align_y(Alignment::Center);

        if is_primary {
            switcher_row = switcher_row.push(
                container(text("Primary").size(10).color(theme::ACCENT_LAVENDER))
                    .padding(iced::Padding {
                        top: 1.0,
                        bottom: 1.0,
                        left: 5.0,
                        right: 5.0,
                    })
                    .style(|_t| container::Style {
                        background: Some(Background::Color(theme::from_hex_alpha(0x7C3AED, 0.20))),
                        border: Border {
                            color: theme::from_hex_alpha(0xA78BFA, 0.45),
                            width: 1.0,
                            radius: iced::border::Radius::from(4.0),
                        },
                        text_color: Some(theme::ACCENT_LAVENDER),
                        shadow: iced::Shadow::default(),
                    }),
            );
        }

        switcher_row = switcher_row.push(container(icons::icon_sliders_colored(
            11.0,
            theme::ACCENT_LAVENDER,
        )));

        let source_btn = button(switcher_row)
            .style(theme::celestial_button)
            .padding(iced::Padding {
                top: 4.0,
                bottom: 4.0,
                left: 8.0,
                right: 8.0,
            })
            .on_press(BrowseMessage::OpenManageSources);

        let quick_switch_btn = button(icons::icon_chevron_right(13.0))
            .style(if self.source_dropdown_open {
                theme::active_tab_button
            } else {
                theme::ghost_button
            })
            .padding(5)
            .on_press(BrowseMessage::ToggleSourceDropdown);

        let refresh_btn = button(icons::icon_refresh_colored(14.0, theme::ICON_INACTIVE))
            .style(theme::ghost_button)
            .padding(5)
            .on_press(BrowseMessage::RefreshDiscovery);

        bar_row = bar_row
            .push(source_btn)
            .push(quick_switch_btn)
            .push(refresh_btn);

        container(bar_row)
            .width(Length::Fill)
            .padding(iced::Padding {
                top: 8.0,
                bottom: 8.0,
                left: 12.0,
                right: 12.0,
            })
            .style(theme::stats_filter_bar_container)
            .into()
    }

    fn render_source_dropdown_panel(&self) -> Element<'_, BrowseMessage> {
        let mut items_col = column![].spacing(6).width(Length::Fill);

        let fallback_primary = SourceSummary {
            id: PRIMARY_SOURCE_ID.to_string(),
            name: "MangaDex".to_string(),
            kind: crate::types::SourceKind::MangaDex,
            is_primary: true,
            capabilities: SourceCapabilities::full(),
        };

        let sources: Vec<&SourceSummary> = if self.available_sources.is_empty() {
            vec![&fallback_primary]
        } else {
            self.available_sources.iter().collect()
        };

        let mut source_pills = row![].spacing(8).align_y(Alignment::Center);
        for src in sources {
            let is_active = src.id == self.active_source_id;
            let badge_label = if src.is_primary {
                "Primary"
            } else {
                src.kind.display_label()
            };

            let mut pill_inner = row![
                container(icons::icon_globe_colored(
                    12.0,
                    if is_active {
                        Color::WHITE
                    } else {
                        theme::ACCENT_LAVENDER
                    }
                )),
                text(src.name.clone())
                    .size(12)
                    .color(if is_active {
                        Color::WHITE
                    } else {
                        theme::TEXT_PRIMARY
                    })
                    .shaping(text::Shaping::Advanced),
                container(
                    text(badge_label)
                        .size(10)
                        .color(if is_active {
                            Color::WHITE
                        } else {
                            theme::ACCENT_LAVENDER
                        }),
                )
                .padding([2, 6])
                .style(|_t| container::Style {
                    background: Some(Background::Color(theme::from_hex_alpha(0x0A090F, 0.45))),
                    border: Border {
                        color: theme::BORDER_SUBTLE,
                        width: 1.0,
                        radius: iced::border::Radius::from(4.0),
                    },
                    text_color: Some(theme::TEXT_SECONDARY),
                    shadow: iced::Shadow::default(),
                }),
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            if is_active {
                pill_inner = pill_inner.push(container(icons::icon_check_colored(11.0, Color::WHITE)));
            }

            let btn = button(pill_inner)
                .style(if is_active {
                    theme::primary_button
                } else {
                    theme::celestial_button
                })
                .padding([6, 10])
                .on_press(BrowseMessage::SelectSource(src.id.clone()));

            source_pills = source_pills.push(btn);
        }

        let manage_btn = button(
            row![
                container(icons::icon_plus_colored(12.0, theme::ACCENT_LAVENDER)),
                text("Add / Manage Sources")
                    .size(12)
                    .color(theme::ACCENT_LAVENDER),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .style(theme::ghost_button)
        .padding([6, 10])
        .on_press(BrowseMessage::OpenManageSources);

        items_col = items_col.push(
            row![
                text("Browse Source:").size(12).color(theme::TEXT_MUTED),
                source_pills,
                Space::with_width(Length::Fill),
                manage_btn,
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );

        container(items_col)
            .width(Length::Fill)
            .padding([10, 12])
            .style(|_t| container::Style {
                background: Some(Background::Color(theme::BG_SURFACE)),
                border: Border {
                    color: theme::BORDER_SUBTLE,
                    width: 1.0,
                    radius: iced::border::Radius::from(theme::RADIUS_BUTTON),
                },
                text_color: Some(theme::TEXT_PRIMARY),
                shadow: iced::Shadow::default(),
            })
            .into()
    }

    // ========================================================================
    // DISCOVERY HOME (MULTI-SHELF VERTICAL SCROLL)
    // ========================================================================

    fn render_discovery_home(&self) -> Element<'_, BrowseMessage> {
        let mut sections = column![].spacing(26).width(Length::Fill);

        // 1. Continue Reading (skip gracefully if empty)
        if !self.continue_reading.is_empty() {
            sections = sections.push(self.render_continue_reading_shelf());
        }

        // 2. Most Follows · New Comics (#1-#15 rank badges)
        sections = sections.push(self.render_manga_shelf(
            DiscoverySectionKind::MostFollowsNew,
            "Most Follows · New Comics",
            icons::icon_sparkles_colored(15.0, theme::ACCENT_LAVENDER),
            true,
            None,
            CatalogFilter {
                sort: CatalogSort::NewFollows,
                origin_lang: OriginLangFilter::All,
                query: None,
            },
        ));

        let caps = self.active_capabilities();

        // 3. Latest Updates (inline Hot | New segmented toggle when supported)
        let latest_section = self.active_latest_section();
        sections = sections.push(self.render_manga_shelf(
            latest_section,
            "Latest Updates",
            icons::icon_history_colored(15.0, theme::ACCENT_LAVENDER),
            false,
            if caps.supports_hot_toggle {
                Some(self.render_latest_toggle())
            } else {
                None
            },
            CatalogFilter {
                sort: CatalogSort::Latest,
                origin_lang: OriginLangFilter::All,
                query: None,
            },
        ));

        // 4. Most Popular (#1-#15 rank badges)
        sections = sections.push(self.render_manga_shelf(
            DiscoverySectionKind::MostPopular,
            "Most Popular",
            icons::icon_star_colored(15.0, theme::ACCENT_LAVENDER),
            true,
            None,
            CatalogFilter {
                sort: CatalogSort::Popular,
                origin_lang: OriginLangFilter::All,
                query: None,
            },
        ));

        // 5. Manhwa & Webtoon Spotlight
        sections = sections.push(self.render_manga_shelf(
            DiscoverySectionKind::ManhwaSpotlight,
            "Manhwa & Webtoon Spotlight",
            icons::icon_globe_colored(15.0, theme::ACCENT_LAVENDER),
            false,
            None,
            CatalogFilter {
                sort: CatalogSort::Popular,
                origin_lang: OriginLangFilter::Manhwa,
                query: None,
            },
        ));

        // 6. Top Rated
        sections = sections.push(self.render_manga_shelf(
            DiscoverySectionKind::TopRated,
            "Top Rated",
            icons::icon_star_colored(15.0, theme::SUCCESS_STAR),
            false,
            None,
            CatalogFilter {
                sort: CatalogSort::TopRated,
                origin_lang: OriginLangFilter::All,
                query: None,
            },
        ));

        container(sections)
            .width(Length::Fill)
            .padding(iced::Padding {
                top: 8.0,
                bottom: 32.0,
                left: 20.0,
                right: 20.0,
            })
            .into()
    }

    fn render_continue_reading_shelf(&self) -> Element<'_, BrowseMessage> {
        let section = DiscoverySectionKind::ContinueReading;
        let total = self.continue_reading.len();
        let visible = self.visible_cards_per_shelf();
        let max_start = total.saturating_sub(visible);
        let start = (*self.shelf_offsets.get(&section).unwrap_or(&0)).min(max_start);
        let end = (start + visible).min(total);

        let header = row![
            icons::icon_book_colored(15.0, theme::ACCENT_LAVENDER),
            text("Continue Reading")
                .size(16)
                .color(theme::TEXT_PRIMARY),
            Space::with_width(Length::Fill),
            self.render_shelf_step_controls(section, total),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let mut cards = row![].spacing(14).align_y(Alignment::Start);
        for item in &self.continue_reading[start..end] {
            let cached_cover = item.cover_path.as_deref().or_else(|| {
                item.remote_manga_id
                    .as_deref()
                    .and_then(|id| self.cached_covers.get(id).map(|p| p.as_path()))
            });
            cards = cards.push(manga_card::view_continue_reading_card(
                item,
                cached_cover,
                BrowseMessage::ContinueReadingSelected(item.clone()),
            ));
        }

        let shelf_row = container(cards)
            .width(Length::Fill)
            .clip(true)
            .padding(iced::Padding {
                top: 2.0,
                bottom: 6.0,
                left: 0.0,
                right: 0.0,
            });

        column![header, shelf_row]
            .spacing(10)
            .width(Length::Fill)
            .into()
    }

    fn render_latest_toggle(&self) -> Element<'_, BrowseMessage> {
        let hot_btn = button(text("Hot").size(11).color(if self.latest_hot {
            Color::WHITE
        } else {
            theme::TEXT_SECONDARY
        }))
        .style(if self.latest_hot {
            segmented_active_button
        } else {
            segmented_inactive_button
        })
        .padding(iced::Padding {
            top: 3.0,
            bottom: 3.0,
            left: 10.0,
            right: 10.0,
        })
        .on_press(BrowseMessage::ToggleLatestHot(true));

        let new_btn = button(text("New").size(11).color(if !self.latest_hot {
            Color::WHITE
        } else {
            theme::TEXT_SECONDARY
        }))
        .style(if !self.latest_hot {
            segmented_active_button
        } else {
            segmented_inactive_button
        })
        .padding(iced::Padding {
            top: 3.0,
            bottom: 3.0,
            left: 10.0,
            right: 10.0,
        })
        .on_press(BrowseMessage::ToggleLatestHot(false));

        container(row![hot_btn, new_btn].spacing(2).align_y(Alignment::Center))
            .padding(2)
            .style(|_t| container::Style {
                background: Some(Background::Color(theme::BG_SURFACE)),
                border: Border {
                    color: theme::BORDER_SUBTLE,
                    width: 1.0,
                    radius: iced::border::Radius::from(theme::RADIUS_BUTTON),
                },
                text_color: Some(theme::TEXT_PRIMARY),
                shadow: iced::Shadow::default(),
            })
            .into()
    }

    fn render_shelf_step_controls(
        &self,
        section: DiscoverySectionKind,
        total: usize,
    ) -> Element<'_, BrowseMessage> {
        let visible = self.visible_cards_per_shelf();
        let max_start = total.saturating_sub(visible);
        let start = (*self.shelf_offsets.get(&section).unwrap_or(&0)).min(max_start);
        let can_prev = start > 0;
        let can_next = start + visible < total;

        let prev_btn = button(icons::icon_chevron_left_colored(
            14.0,
            if can_prev {
                theme::TEXT_PRIMARY
            } else {
                theme::ICON_INACTIVE
            },
        ))
        .style(theme::celestial_button)
        .padding(iced::Padding {
            top: 4.0,
            bottom: 4.0,
            left: 6.0,
            right: 6.0,
        })
        .on_press_maybe(can_prev.then_some(BrowseMessage::StepShelfPage { section, delta: -1 }));

        let next_btn = button(icons::icon_chevron_right_colored(
            14.0,
            if can_next {
                theme::TEXT_PRIMARY
            } else {
                theme::ICON_INACTIVE
            },
        ))
        .style(theme::celestial_button)
        .padding(iced::Padding {
            top: 4.0,
            bottom: 4.0,
            left: 6.0,
            right: 6.0,
        })
        .on_press_maybe(can_next.then_some(BrowseMessage::StepShelfPage { section, delta: 1 }));

        let mut controls = row![].spacing(6).align_y(Alignment::Center);
        if total > visible {
            let end = (start + visible).min(total);
            controls = controls.push(
                text(format!("{}-{}/{}", start + 1, end, total))
                    .size(11)
                    .color(theme::TEXT_MUTED),
            );
        }
        controls.push(prev_btn).push(next_btn).into()
    }

    fn render_manga_shelf<'a>(
        &'a self,
        section: DiscoverySectionKind,
        title: &'a str,
        leading_icon: iced::widget::svg::Svg<'static, iced::Theme>,
        ranked: bool,
        inline_control: Option<Element<'a, BrowseMessage>>,
        view_all_filter: CatalogFilter,
    ) -> Element<'a, BrowseMessage> {
        let mut header_left = row![
            container(leading_icon),
            text(title).size(16).color(theme::TEXT_PRIMARY),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        if let Some(ctrl) = inline_control {
            header_left = header_left
                .push(Space::with_width(Length::Fixed(6.0)))
                .push(ctrl);
        }

        let shelf_items = self.shelves.get(&section);
        let total = shelf_items.map_or(0, Vec::len);

        let view_all_btn = button(
            row![
                text("View All").size(12).color(theme::ACCENT_LAVENDER),
                icons::icon_chevron_right_colored(12.0, theme::ACCENT_LAVENDER),
            ]
            .spacing(3)
            .align_y(Alignment::Center),
        )
        .style(theme::ghost_button)
        .padding(iced::Padding {
            top: 4.0,
            bottom: 4.0,
            left: 8.0,
            right: 6.0,
        })
        .on_press(BrowseMessage::OpenViewAll {
            title: title.to_string(),
            filter: view_all_filter,
        });

        let header = row![
            header_left,
            Space::with_width(Length::Fill),
            self.render_shelf_step_controls(section, total),
            view_all_btn,
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let is_loading = self.loading_shelves.contains(&section);
        let shelf_err = self.shelf_errors.get(&section);
        let visible = self.visible_cards_per_shelf();

        let body: Element<'a, BrowseMessage> = if let Some(items) = shelf_items.filter(|v| !v.is_empty()) {
            let max_start = items.len().saturating_sub(visible);
            let start = (*self.shelf_offsets.get(&section).unwrap_or(&0)).min(max_start);
            let end = (start + visible).min(items.len());

            let mut cards = row![].spacing(14).align_y(Alignment::Start);
            for (rel_idx, item) in items[start..end].iter().enumerate() {
                let abs_idx = start + rel_idx;
                let rank = if ranked && abs_idx < 15 {
                    Some(abs_idx + 1)
                } else {
                    None
                };
                let cached = self.cached_covers.get(&item.id).map(|p| p.as_path());
                cards = cards.push(manga_card::view_discovery_card(
                    item,
                    rank,
                    cached,
                    BrowseMessage::MangaSelected(item.id.clone()),
                ));
            }

            container(cards)
                .width(Length::Fill)
                .clip(true)
                .padding(iced::Padding {
                    top: 2.0,
                    bottom: 6.0,
                    left: 0.0,
                    right: 0.0,
                })
                .into()
        } else if is_loading {
            let skel_count = visible.min(DISCOVERY_SKELETON_COUNT);
            let mut skeletons = row![].spacing(14).align_y(Alignment::Start);
            for _ in 0..skel_count {
                skeletons = skeletons.push(render_discovery_skeleton_card());
            }

            container(skeletons)
                .width(Length::Fill)
                .clip(true)
                .padding(iced::Padding {
                    top: 2.0,
                    bottom: 6.0,
                    left: 0.0,
                    right: 0.0,
                })
                .into()
        } else if let Some(err) = shelf_err {
            container(
                row![
                    icons::icon_x_colored(16.0, theme::ACCENT_DANGER),
                    text(format!("Failed to load {}: {}", title, err))
                        .size(12)
                        .color(theme::TEXT_MUTED),
                    Space::with_width(Length::Fill),
                    button(text("Retry").size(11).color(Color::WHITE))
                        .style(theme::celestial_button)
                        .padding([4, 10])
                        .on_press(BrowseMessage::RefreshDiscovery),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([14, 16])
            .style(theme::surface_container)
            .into()
        } else {
            container(
                row![
                    icons::icon_globe_colored(15.0, theme::ICON_INACTIVE),
                    text("No titles loaded yet.")
                        .size(12)
                        .color(theme::TEXT_MUTED),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([16, 16])
            .style(theme::surface_container)
            .into()
        };

        column![header, body]
            .spacing(10)
            .width(Length::Fill)
            .into()
    }

    // ========================================================================
    // PAGINATED CATALOG GRID MODE
    // ========================================================================

    fn render_catalog_grid(
        &self,
        has_more: bool,
        is_loading_more: bool,
    ) -> Element<'_, BrowseMessage> {
        if self.is_loading && self.catalog_items.is_empty() {
            let mut skeleton_grid = row![].spacing(14);
            for _ in 0..CATALOG_SKELETON_COUNT {
                skeleton_grid = skeleton_grid.push(render_discovery_skeleton_card());
            }

            return container(skeleton_grid.wrap())
                .width(Length::Fill)
                .padding(iced::Padding {
                    top: 10.0,
                    bottom: 24.0,
                    left: 20.0,
                    right: 20.0,
                })
                .into();
        }

        if let Some(ref err) = self.error_message {
            if self.catalog_items.is_empty() {
                let source_name = self
                    .active_source_summary()
                    .map(|s| s.name.as_str())
                    .unwrap_or("source");
                return container(
                    column![
                        icons::icon_x_colored(32.0, theme::ACCENT_DANGER),
                        Space::with_height(Length::Fixed(8.0)),
                        text(format!("Could not load catalog from {source_name}"))
                            .size(15)
                            .color(theme::TEXT_PRIMARY),
                        text(err).size(12).color(theme::TEXT_MUTED),
                        Space::with_height(Length::Fixed(14.0)),
                        row![
                            button(text("Try Again").size(12).color(Color::WHITE))
                                .style(theme::primary_button)
                                .padding([6, 14])
                                .on_press(BrowseMessage::RefreshDiscovery),
                            button(text("Back to Discover").size(12).color(theme::TEXT_PRIMARY))
                                .style(theme::celestial_button)
                                .padding([6, 14])
                                .on_press(BrowseMessage::GoDiscoveryHome),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    ]
                    .align_x(Alignment::Center),
                )
                .center_x(Length::Fill)
                .padding([64, 20])
                .into();
            }
        }

        if self.catalog_items.is_empty() {
            return container(
                column![
                    icons::icon_search_colored(34.0, theme::ICON_INACTIVE),
                    Space::with_height(Length::Fixed(10.0)),
                    text("No manga found")
                        .size(15)
                        .color(theme::TEXT_PRIMARY),
                    text("Try a different search term or format filter.")
                        .size(12)
                        .color(theme::TEXT_MUTED),
                    Space::with_height(Length::Fixed(14.0)),
                    button(text("Back to Discover").size(12).color(theme::TEXT_PRIMARY))
                        .style(theme::celestial_button)
                        .padding([6, 14])
                        .on_press(BrowseMessage::GoDiscoveryHome),
                ]
                .align_x(Alignment::Center),
            )
            .center_x(Length::Fill)
            .padding([64, 20])
            .into();
        }

        let mut grid = row![].spacing(14);
        for item in &self.catalog_items {
            let cached = self.cached_covers.get(&item.id).map(|p| p.as_path());
            let card = manga_card::view_discovery_card(
                item,
                None,
                cached,
                BrowseMessage::MangaSelected(item.id.clone()),
            );
            grid = grid.push(card);
        }

        let mut content = column![grid.wrap()].spacing(18).width(Length::Fill);

        if let Some(ref err) = self.error_message {
            content = content.push(
                container(
                    row![
                        icons::icon_x_colored(14.0, theme::ACCENT_DANGER),
                        text(format!("Failed to load more: {}", err))
                            .size(12)
                            .color(theme::TEXT_MUTED),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .center_x(Length::Fill)
                .padding([8, 12])
                .style(theme::surface_container),
            );
        }

        // Explicit centered pagination footer (always reachable on ultrawide/4K screens)
        let footer: Element<'_, BrowseMessage> = if is_loading_more {
            container(
                row![
                    icons::icon_refresh_colored(13.0, theme::ACCENT_LAVENDER),
                    text("Loading more...")
                        .size(12)
                        .color(theme::TEXT_SECONDARY),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([8, 18])
            .style(theme::surface_container)
            .into()
        } else if has_more {
            let count_label = if self.catalog_total > 0 {
                format!(
                    "Showing {} of {}",
                    self.catalog_items.len(),
                    self.catalog_total
                )
            } else {
                format!("Showing {} titles", self.catalog_items.len())
            };

            column![
                button(text("Load More").size(13).color(Color::WHITE))
                    .style(theme::primary_button)
                    .padding([8, 24])
                    .on_press(BrowseMessage::LoadMoreCatalog),
                text(count_label).size(11).color(theme::TEXT_MUTED),
            ]
            .spacing(6)
            .align_x(Alignment::Center)
            .into()
        } else {
            text(format!("Showing all {} titles", self.catalog_items.len()))
                .size(11)
                .color(theme::TEXT_MUTED)
                .into()
        };

        content = content.push(
            container(footer)
                .center_x(Length::Fill)
                .padding(iced::Padding {
                    top: 6.0,
                    bottom: 24.0,
                    left: 0.0,
                    right: 0.0,
                }),
        );

        container(content)
            .width(Length::Fill)
            .padding(iced::Padding {
                top: 10.0,
                bottom: 20.0,
                left: 20.0,
                right: 20.0,
            })
            .into()
    }
}

// ============================================================================
// HELPERS & SKELETONS
// ============================================================================

fn origin_catalog_title(origin: OriginLangFilter) -> &'static str {
    match origin {
        OriginLangFilter::All => "All Comics",
        OriginLangFilter::Manga => "Manga",
        OriginLangFilter::Manhwa => "Manhwa",
        OriginLangFilter::Manhua => "Manhua",
    }
}

fn render_discovery_skeleton_card<'a>() -> Element<'a, BrowseMessage> {
    let cover_skeleton = container(
        icons::icon_sparkles_colored(24.0, theme::from_hex_alpha(0x8B5CF6, 0.32)),
    )
    .width(Length::Fixed(manga_card::DISCOVERY_CARD_WIDTH))
    .height(Length::Fixed(manga_card::DISCOVERY_COVER_HEIGHT))
    .center_x(Length::Fixed(manga_card::DISCOVERY_CARD_WIDTH))
    .center_y(Length::Fixed(manga_card::DISCOVERY_COVER_HEIGHT))
    .style(|_t| container::Style {
        background: Some(Background::Color(theme::BG_CARD)),
        border: Border {
            color: theme::BORDER_SUBTLE,
            width: 1.0,
            radius: iced::border::Radius::from(theme::RADIUS_CARD),
        },
        text_color: Some(theme::TEXT_MUTED),
        shadow: iced::Shadow::default(),
    });

    let title_bar = container(Space::with_height(Length::Fixed(11.0)))
        .width(Length::Fixed(manga_card::DISCOVERY_CARD_WIDTH - 24.0))
        .height(Length::Fixed(11.0))
        .style(|_t| container::Style {
            background: Some(Background::Color(theme::from_hex(0x221E33))),
            border: Border {
                radius: iced::border::Radius::from(4.0),
                ..Default::default()
            },
            ..Default::default()
        });

    let sub_bar = container(Space::with_height(Length::Fixed(9.0)))
        .width(Length::Fixed(92.0))
        .height(Length::Fixed(9.0))
        .style(|_t| container::Style {
            background: Some(Background::Color(theme::from_hex_alpha(0x221E33, 0.6))),
            border: Border {
                radius: iced::border::Radius::from(3.0),
                ..Default::default()
            },
            ..Default::default()
        });

    column![
        cover_skeleton,
        Space::with_height(Length::Fixed(8.0)),
        title_bar,
        Space::with_height(Length::Fixed(5.0)),
        sub_bar,
    ]
    .width(Length::Fixed(manga_card::DISCOVERY_CARD_WIDTH))
    .into()
}

fn segmented_active_button(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => theme::ACCENT_PURPLE_HOVER,
        _ => theme::ACCENT_PURPLE,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: Color::WHITE,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: iced::border::Radius::from(4.0),
        },
        shadow: iced::Shadow::default(),
    }
}

fn segmented_inactive_button(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let (bg, text_color) = match status {
        button::Status::Hovered => (theme::BG_HOVER, theme::TEXT_PRIMARY),
        button::Status::Pressed => (theme::BG_CARD, theme::ACCENT_LAVENDER),
        _ => (Color::TRANSPARENT, theme::TEXT_SECONDARY),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: iced::border::Radius::from(4.0),
        },
        shadow: iced::Shadow::default(),
    }
}

// ============================================================================
// UNIT TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manga(id: &str) -> MangaItem {
        MangaItem {
            id: id.to_string(),
            source: "mangadex".to_string(),
            title: format!("Title {}", id),
            cover_url: String::new(),
            description: String::new(),
            status: "ongoing".to_string(),
            tags: Vec::new(),
            author: None,
            latest_chapter: Some("Ch. 1".to_string()),
            updated_at: None,
            in_library: false,
        }
    }

    fn enter_catalog_grid(view: &mut BrowseView) {
        let _ = view.update(BrowseMessage::OpenViewAll {
            title: "Most Popular".to_string(),
            filter: CatalogFilter {
                sort: CatalogSort::Popular,
                origin_lang: OriginLangFilter::All,
                query: None,
            },
        });
    }

    #[test]
    fn catalog_pagination_deduplicates_items_and_updates_offset_and_has_more() {
        let mut view = BrowseView::default();
        enter_catalog_grid(&mut view);

        // Page 1 (offset 0): 3 unique items out of total 7
        let _ = view.update(BrowseMessage::CatalogPageLoaded {
            offset: 0,
            items: vec![sample_manga("a"), sample_manga("b"), sample_manga("c")],
            total: 7,
        });

        assert_eq!(view.catalog_items.len(), 3);
        assert_eq!(view.catalog_total, 7);
        match &view.mode {
            BrowseMode::CatalogGrid {
                offset,
                has_more,
                is_loading_more,
                ..
            } => {
                assert_eq!(*offset, 3);
                assert!(*has_more);
                assert!(!*is_loading_more);
            }
            _ => panic!("expected CatalogGrid mode"),
        }

        // Page 2 (offset 3): 3 raw items containing duplicate "b" and "d" -> advances offset by raw count (3 + 3 = 6)
        let _ = view.update(BrowseMessage::CatalogPageLoaded {
            offset: 3,
            items: vec![sample_manga("b"), sample_manga("d"), sample_manga("d")],
            total: 7,
        });

        let ids: Vec<&str> = view.catalog_items.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b", "c", "d"]);
        match &view.mode {
            BrowseMode::CatalogGrid {
                offset,
                has_more,
                is_loading_more,
                ..
            } => {
                assert_eq!(*offset, 6);
                assert!(*has_more);
                assert!(!*is_loading_more);
            }
            _ => panic!("expected CatalogGrid mode"),
        }

        // Page 3 (offset 6): final item "e" reaches total 7
        let _ = view.update(BrowseMessage::CatalogPageLoaded {
            offset: 6,
            items: vec![sample_manga("e")],
            total: 7,
        });

        let ids: Vec<&str> = view.catalog_items.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b", "c", "d", "e"]);
        match &view.mode {
            BrowseMode::CatalogGrid {
                offset,
                has_more,
                is_loading_more,
                ..
            } => {
                assert_eq!(*offset, 7);
                assert!(!*has_more);
                assert!(!*is_loading_more);
            }
            _ => panic!("expected CatalogGrid mode"),
        }
    }

    #[test]
    fn catalog_pagination_advances_offset_by_raw_page_size_despite_duplicates() {
        let mut view = BrowseView::default();
        enter_catalog_grid(&mut view);

        // 24 raw items returned by server, with 4 duplicates -> 20 unique items in catalog_items
        let mut page1: Vec<MangaItem> = (0..20)
            .map(|i| sample_manga(&format!("m-{i}")))
            .collect();
        for dup in 0..4 {
            page1.push(sample_manga(&format!("m-{dup}")));
        }
        assert_eq!(page1.len(), 24);

        let _ = view.update(BrowseMessage::CatalogPageLoaded {
            offset: 0,
            items: page1,
            total: 48,
        });

        assert_eq!(view.catalog_items.len(), 20);
        match &view.mode {
            BrowseMode::CatalogGrid {
                offset,
                has_more,
                is_loading_more,
                ..
            } => {
                assert_eq!(
                    *offset, 24,
                    "offset must advance by raw server count (24), not deduped length (20)"
                );
                assert!(*has_more);
                assert!(!*is_loading_more);
            }
            _ => panic!("expected CatalogGrid mode"),
        }

        let (_, next_request_offset) = view.begin_load_more().expect("should request next page");
        assert_eq!(next_request_offset, 24);
    }

    #[test]
    fn has_more_becomes_false_when_backend_returns_empty_page() {
        let mut view = BrowseView::default();
        enter_catalog_grid(&mut view);

        let _ = view.update(BrowseMessage::CatalogPageLoaded {
            offset: 0,
            items: vec![sample_manga("a"), sample_manga("b")],
            total: 50,
        });

        // Simulate empty next page despite total=50
        let _ = view.update(BrowseMessage::CatalogPageLoaded {
            offset: 2,
            items: Vec::new(),
            total: 50,
        });

        match &view.mode {
            BrowseMode::CatalogGrid {
                offset,
                has_more,
                is_loading_more,
                ..
            } => {
                assert_eq!(*offset, 2);
                assert!(!*has_more);
                assert!(!*is_loading_more);
            }
            _ => panic!("expected CatalogGrid mode"),
        }
    }

    #[test]
    fn duplicate_load_more_is_guarded_while_loading() {
        let mut view = BrowseView::default();
        enter_catalog_grid(&mut view);

        let _ = view.update(BrowseMessage::CatalogPageLoaded {
            offset: 0,
            items: vec![sample_manga("a"), sample_manga("b")],
            total: 10,
        });

        assert!(view.should_auto_load_more(0.90));
        assert!(!view.should_auto_load_more(0.50));

        // First LoadMore succeeds and flips is_loading_more = true
        let first = view.begin_load_more();
        assert!(first.is_some());
        let (_, offset) = first.unwrap();
        assert_eq!(offset, 2);

        // Subsequent auto-load check or LoadMoreCatalog while loading is blocked
        assert!(!view.should_auto_load_more(0.95));
        assert!(view.begin_load_more().is_none());

        // Sending LoadMoreCatalog message while already loading remains guarded
        let _ = view.update(BrowseMessage::LoadMoreCatalog);
        match &view.mode {
            BrowseMode::CatalogGrid {
                is_loading_more, ..
            } => assert!(*is_loading_more),
            _ => panic!("expected CatalogGrid mode"),
        }

        // Failure resets is_loading_more so the user can retry
        let _ = view.update(BrowseMessage::CatalogLoadFailed("timeout".to_string()));
        assert!(view.should_auto_load_more(0.90));
        assert!(view.begin_load_more().is_some());
    }

    #[test]
    fn responsive_cards_per_shelf_and_offset_clamping() {
        assert_eq!(cards_per_shelf(240.0), 1);
        assert!(cards_per_shelf(1320.0) >= 6);
        assert!(cards_per_shelf(1920.0) >= 9);
        assert_eq!(cards_per_shelf(4000.0), 12);

        // 15 items, 6 visible -> max_offset = 9, step = 5
        assert_eq!(step_shelf_offset(0, 15, 6, -1), 0);
        assert_eq!(step_shelf_offset(0, 15, 6, 1), 5);
        assert_eq!(step_shelf_offset(5, 15, 6, 1), 9);
        assert_eq!(step_shelf_offset(9, 15, 6, 1), 9);
        assert_eq!(step_shelf_offset(9, 15, 6, -1), 4);
        assert_eq!(step_shelf_offset(4, 15, 6, -1), 0);
    }

    #[test]
    fn capability_aware_custom_source_hides_discovery_and_renders_cleanly() {
        let mut view = BrowseView {
            active_source_id: "opds-local".to_string(),
            available_sources: vec![
                SourceSummary {
                    id: PRIMARY_SOURCE_ID.to_string(),
                    name: "MangaDex".to_string(),
                    kind: crate::types::SourceKind::MangaDex,
                    is_primary: true,
                    capabilities: SourceCapabilities::full(),
                },
                SourceSummary {
                    id: "opds-local".to_string(),
                    name: "Komga OPDS".to_string(),
                    kind: crate::types::SourceKind::Opds,
                    is_primary: false,
                    capabilities: SourceCapabilities::basic_catalog(),
                },
            ],
            mode: BrowseMode::CatalogGrid {
                title: "Komga OPDS".to_string(),
                filter: CatalogFilter::default(),
                offset: 0,
                has_more: false,
                is_loading_more: false,
            },
            source_dropdown_open: true,
            ..Default::default()
        };

        // Capabilities reflect the OPDS source
        assert!(!view.active_capabilities().supports_discovery_shelves);
        assert!(!view.active_capabilities().supports_origin_filter);
        assert!(view.active_capabilities().supports_search);

        // Render with dropdown open and StepShelfPage message
        {
            let _el = view.view();
        }
        let _ = view.update(BrowseMessage::SearchChanged(String::new()));
        let _ = view.update(BrowseMessage::SearchSubmit);
        // Submitting empty search when discovery shelves are unsupported keeps CatalogGrid active
        assert!(matches!(view.mode, BrowseMode::CatalogGrid { .. }));
    }
}
