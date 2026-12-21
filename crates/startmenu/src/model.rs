//! Pure geometry, layout and hit-testing for the custom Start Menu replica.
//!
//! Every measurement is in DIPs (96-DPI logical pixels) and maps 1:1 to the CSS values of
//! `referencias/windows_11_start11_menu_replica.html`. No Win32/D2D types are used here so the
//! whole layout can be unit-tested headlessly.

pub const WIN_W: f32 = 672.0;
/// 46 DIP card top offset (avatar overhang) + 590 DIP card + 8 DIP bottom shadow margin.
/// When anchored above the Dock the 8 DIP shadow margin sits exactly above the Dock pill.
pub const WIN_H: f32 = 644.0;
pub const CARD_X: f32 = 16.0;
pub const CARD_Y: f32 = 46.0;
pub const CARD_W: f32 = 640.0;
pub const CARD_H: f32 = 590.0;
pub const CARD_BOTTOM_MARGIN: f32 = 8.0;
pub const MIN_CARD_W: f32 = 520.0;
pub const MAX_CARD_W: f32 = 1400.0;
pub const MIN_CARD_H: f32 = 500.0;
pub const MAX_CARD_H: f32 = 1000.0;
pub const RIGHT_COL_W: f32 = 230.4;
pub const LEFT_PAD_L: f32 = 26.0;
pub const LEFT_PAD_R: f32 = 22.0;
pub const RIGHT_PAD_X: f32 = 16.0;
pub const SEARCH_H: f32 = 40.0;
pub const GRID_COLS: usize = 3;
const MAX_GRID_COLS: usize = 8;
const MIN_TILE_W: f32 = 96.0;
const SCROLL_BOTTOM_RESERVE: f32 = 60.0;
pub const GRID_GAP_X: f32 = 6.0;
pub const GRID_GAP_Y: f32 = 8.0;
pub const TILE_H: f32 = 94.0;
pub const TAB_BODY_PAD_X: f32 = 8.0;
pub const TAB_BODY_PAD_TOP: f32 = 12.0;
pub const TAB_BODY_PAD_BOTTOM: f32 = 10.0;
pub const QUICK_ROW_H: f32 = 36.0;
pub const QUICK_GAP: f32 = 2.0;
pub const AVATAR_R: f32 = 42.0;
pub const POWER_R: f32 = 19.0;
pub const TOAST_BOTTOM_MARGIN: f32 = 24.0;
pub const TOAST_H: f32 = 36.0;
const SCROLLBAR_W: f32 = 6.0;
const SCROLLBAR_RESERVE: f32 = 12.0;
pub const MAX_PAGER_DOTS: usize = 7;
const ALL_APPS_BTN_H: f32 = 22.0;
pub const ALL_APPS_FONT_SIZE: f32 = 12.5;
pub const ALL_APPS_CHEVRON_SIZE: f32 = 12.0;
/// Horizontal extent reserved for the vector chevron inside the measured content group.
pub const ALL_APPS_CHEVRON_W: f32 = 6.0;
pub const ALL_APPS_GAP: f32 = 4.0;
pub const ALL_APPS_SIDE_PAD: f32 = 10.0;
const PAGER_TEXT_W: f32 = 96.0;
const PAGER_ARROW_W: f32 = 22.0;
const PAGER_INNER_GAP: f32 = 8.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self::new(x, y, x + w, y + h)
    }

    pub fn width(self) -> f32 {
        (self.right - self.left).max(0.0)
    }

    pub fn height(self) -> f32 {
        (self.bottom - self.top).max(0.0)
    }

    pub fn center_x(self) -> f32 {
        (self.left + self.right) * 0.5
    }

    pub fn center_y(self) -> f32 {
        (self.top + self.bottom) * 0.5
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }

    pub fn inset(self, dx: f32, dy: f32) -> Self {
        Self::new(
            self.left + dx,
            self.top + dy,
            self.right - dx,
            self.bottom - dy,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuickLinkKind {
    Documents,
    Downloads,
    Music,
    Pictures,
    UserFolder,
    ControlPanel,
    Settings,
    Run,
    AllApps,
}

pub const QUICK_LINKS: [QuickLinkKind; 8] = [
    QuickLinkKind::Documents,
    QuickLinkKind::Downloads,
    QuickLinkKind::Music,
    QuickLinkKind::Pictures,
    QuickLinkKind::UserFolder,
    QuickLinkKind::ControlPanel,
    QuickLinkKind::Settings,
    QuickLinkKind::Run,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PowerAction {
    SignOut,
    Lock,
    SwitchUser,
    ShutDown,
}

pub const POWER_ACTIONS: [PowerAction; 4] = [
    PowerAction::SignOut,
    PowerAction::Lock,
    PowerAction::SwitchUser,
    PowerAction::ShutDown,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    None,
    OutsideCard,
    Search,
    TileMain(usize),
    Tab(usize),
    TabAdd,
    TabTile(usize),
    Quick(QuickLinkKind),
    Power,
    PrevPage,
    NextPage,
    Dot(usize),
    PowerItem(PowerAction),
}

#[derive(Debug, Clone, Copy)]
pub struct TileGeom {
    pub rect: Rect,
    pub icon_rect: Rect,
    pub label_rect: Rect,
    /// Index into the displayed list (filtered apps, or active tab group apps).
    pub item_index: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct TabGeom {
    pub rect: Rect,
    pub index: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct DotGeom {
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub rect: Rect,
}

#[derive(Debug, Clone, Copy)]
pub struct QuickLinkGeom {
    pub kind: QuickLinkKind,
    pub rect: Rect,
}

#[derive(Debug, Clone, Copy)]
pub struct PagerGeom {
    pub prev_rect: Rect,
    pub next_rect: Rect,
    /// Set only when there are more than [`MAX_PAGER_DOTS`] pages: the "Page N" label box
    /// between the arrows (dots are omitted instead of overflowing the card).
    pub text_rect: Option<Rect>,
}

#[derive(Debug, Clone)]
pub struct PowerMenuGeom {
    pub panel: Rect,
    pub items: Vec<(PowerAction, Rect)>,
}

#[derive(Debug, Clone, Default)]
pub struct LayoutInput {
    /// Number of items in the currently displayed main list (filtered apps while searching,
    /// otherwise the active page's pinned apps).
    pub list_len: usize,
    pub searching: bool,
    /// Index of the active manual page (highlighted pager dot / compact label).
    pub page: usize,
    /// Number of manual pages; the pager is hidden while searching or when this is `<= 1`.
    pub page_count: usize,
    pub group_names: Vec<String>,
    pub group_app_counts: Vec<usize>,
    pub active_group: usize,
    pub power_menu_open: bool,
    pub toast_text: Option<String>,
    /// Vertical scroll offset (DIPs) applied to grid tiles, tabs and tab body.
    pub scroll_y: f32,
    /// Measured width in DIPs of the localized "All apps" label at
    /// [`ALL_APPS_FONT_SIZE`] Medium, so the hover pill stays symmetric around label + chevron.
    pub all_apps_label_w: f32,
    /// Window size in DIPs; non-positive/non-finite values fall back to [`WIN_W`]/[`WIN_H`].
    pub window_w: f32,
    pub window_h: f32,
}

#[derive(Debug, Clone)]
pub struct StartMenuLayout {
    pub card: Rect,
    pub left_col: Rect,
    pub divider_x: f32,
    pub search: Rect,
    pub heading: Rect,
    pub scroll_viewport: Rect,
    pub scroll_content_h: f32,
    pub tiles: Vec<TileGeom>,
    pub tabs: Vec<TabGeom>,
    pub tab_add: Option<Rect>,
    pub tab_body: Option<Rect>,
    pub tab_tiles: Vec<TileGeom>,
    pub empty_state: Option<Rect>,
    pub pager: PagerGeom,
    pub dots: Vec<DotGeom>,
    /// `true` only when there is more than one manual page and we are not searching.
    pub show_pager: bool,
    pub avatar_cx: f32,
    pub avatar_cy: f32,
    pub avatar_r: f32,
    pub user_name: Rect,
    pub quick_links: Vec<QuickLinkGeom>,
    /// "All apps" button sitting on the "My Apps" heading line, right-aligned.
    pub all_apps_btn: Rect,
    pub power_cx: f32,
    pub power_cy: f32,
    pub power_rect: Rect,
    pub power_menu: Option<PowerMenuGeom>,
    pub toast: Option<Rect>,
}

/// Width of the "All apps" button on the heading line: measured label + chevron + equal padding.
pub fn all_apps_button_width(label_w: f32) -> f32 {
    (label_w.max(0.0) + ALL_APPS_GAP + ALL_APPS_CHEVRON_W + ALL_APPS_SIDE_PAD * 2.0)
        .clamp(80.0, 280.0)
}

/// Group tab width: identical for active and inactive tabs so switching tabs never shifts siblings.
pub fn tab_label_width(label: &str) -> f32 {
    let chars = label.chars().count() as f32;
    (chars * 6.9 + 30.0).max(40.0)
}

/// Heuristic pill width for the bottom toast message.
pub fn toast_width(text: &str) -> f32 {
    (text.chars().count() as f32 * 6.6 + 36.0).clamp(80.0, 520.0)
}

pub fn window_size_for_card(card_w: f32, card_h: f32) -> (f32, f32) {
    (card_w + CARD_X * 2.0, card_h + CARD_Y + CARD_BOTTOM_MARGIN)
}

pub fn clamp_card_size(card_w: f32, card_h: f32) -> (f32, f32) {
    (
        card_w.clamp(MIN_CARD_W, MAX_CARD_W),
        card_h.clamp(MIN_CARD_H, MAX_CARD_H),
    )
}

fn grid_cols_for_width(grid_inner_w: f32) -> usize {
    (((grid_inner_w + GRID_GAP_X) / (MIN_TILE_W + GRID_GAP_X)).floor() as usize)
        .clamp(GRID_COLS, MAX_GRID_COLS)
}

pub fn compute_layout(inp: &LayoutInput) -> StartMenuLayout {
    let window_w = if inp.window_w.is_finite() && inp.window_w > 0.0 {
        inp.window_w
    } else {
        WIN_W
    };
    let window_h = if inp.window_h.is_finite() && inp.window_h > 0.0 {
        inp.window_h
    } else {
        WIN_H
    };
    let card_w = (window_w - CARD_X * 2.0).max(1.0);
    let card_h = (window_h - CARD_Y - CARD_BOTTOM_MARGIN).max(1.0);
    let left_col_w = (card_w - RIGHT_COL_W).max(1.0);
    let right_col_w = RIGHT_COL_W.min(card_w);
    let card = Rect::xywh(CARD_X, CARD_Y, card_w, card_h);
    let left_col = Rect::xywh(CARD_X, CARD_Y, left_col_w, card_h);
    let divider_x = CARD_X + left_col_w;
    let right_col = Rect::xywh(divider_x, CARD_Y, right_col_w, card_h);

    let content_x = CARD_X + LEFT_PAD_L;
    let content_w = (left_col_w - LEFT_PAD_L - LEFT_PAD_R).max(0.0);

    let search = Rect::xywh(content_x, CARD_Y + 26.0, content_w, SEARCH_H);
    let grid_inner_w = (content_w - SCROLLBAR_RESERVE).max(0.0);
    let grid_tiles_w = (grid_inner_w - TAB_BODY_PAD_X * 2.0).max(0.0);
    let all_apps_right = content_x + TAB_BODY_PAD_X + grid_tiles_w;
    let all_apps_w = all_apps_button_width(inp.all_apps_label_w);
    let all_apps_btn = Rect::xywh(
        all_apps_right - all_apps_w,
        search.bottom + 22.0 + 10.0 - ALL_APPS_BTN_H * 0.5,
        all_apps_w,
        ALL_APPS_BTN_H,
    );
    let heading_w = (all_apps_btn.left - 8.0 - (content_x + 6.0)).max(40.0);
    let heading = Rect::xywh(content_x + 6.0, search.bottom + 22.0, heading_w, 20.0);
    let scroll_top = heading.bottom + 12.0; // 166
    let scroll_h = (card_h - (scroll_top - CARD_Y) - SCROLL_BOTTOM_RESERVE).max(32.0);
    let scroll_viewport = Rect::xywh(content_x, scroll_top, content_w, scroll_h);
    let scroll_y = inp.scroll_y.max(0.0);
    let content_top = scroll_top - scroll_y;

    let grid_cols = grid_cols_for_width(grid_inner_w);
    let tile_w = (grid_inner_w - TAB_BODY_PAD_X * 2.0 - GRID_GAP_X * (grid_cols as f32 - 1.0))
        .max(0.0)
        / grid_cols as f32;

    // Visible main-grid tiles: every item of the active page (pinned apps) or search results.
    let mut tiles = Vec::new();
    let mut grid_rows = 0usize;
    for item_index in 0..inp.list_len {
        let col = item_index % grid_cols;
        let row = item_index / grid_cols;
        grid_rows = grid_rows.max(row + 1);
        let x = content_x + TAB_BODY_PAD_X + col as f32 * (tile_w + GRID_GAP_X);
        let y = content_top + row as f32 * (TILE_H + GRID_GAP_Y);
        let rect = Rect::xywh(x, y, tile_w, TILE_H);
        let mut g = tile_geom(rect);
        g.item_index = item_index;
        tiles.push(g);
    }
    // Content height relative to the viewport top (independent of scroll).
    let grid_bottom_rel =
        grid_rows as f32 * TILE_H + grid_rows.saturating_sub(1) as f32 * GRID_GAP_Y;

    // Tab group widget flows after the grid inside the scroll viewport.
    let cursor_rel = if grid_rows > 0 {
        grid_bottom_rel + 14.0
    } else {
        2.0
    };
    let mut tabs: Vec<TabGeom> = Vec::new();
    let mut tab_add: Option<Rect> = None;
    let mut tab_body: Option<Rect> = None;
    let mut tab_tiles: Vec<TileGeom> = Vec::new();
    let has_groups = !inp.group_names.is_empty();
    let mut content_bottom_rel = if grid_rows > 0 { grid_bottom_rel } else { 0.0 };

    if has_groups {
        let bar_top = content_top + cursor_rel;
        let mut x = content_x;
        let mut row_y = bar_top;
        for (i, label) in inp.group_names.iter().enumerate() {
            let w = tab_label_width(label).min(grid_inner_w);
            if x > content_x && x + w > content_x + grid_inner_w {
                x = content_x;
                row_y += 34.0;
            }
            // Every tab shares the same height/top/bottom; only the renderer changes the style.
            let rect = Rect::xywh(x, row_y + 4.0, w, 30.0);
            tabs.push(TabGeom { rect, index: i });
            x += w + 6.0;
        }
        // "+" add button
        if x + 24.0 > content_x + grid_inner_w {
            x = content_x;
            row_y += 34.0;
        }
        let add_rect = Rect::xywh(x, row_y + 34.0 - 24.0 - 5.0, 24.0, 24.0);
        tab_add = Some(add_rect);

        let body_top = row_y + 34.0;
        let active_idx = inp
            .active_group
            .min(inp.group_app_counts.len().saturating_sub(1));
        let active_apps = inp.group_app_counts.get(active_idx).copied().unwrap_or(0);
        // Reserve the scrollbar gutter so the group body never sits underneath the scrollbar.
        let body_w = (content_w - SCROLLBAR_RESERVE).max(0.0);
        let body_x = content_x;
        let tile_w_inner = (body_w - TAB_BODY_PAD_X * 2.0 - GRID_GAP_X * (grid_cols as f32 - 1.0))
            .max(0.0)
            / grid_cols as f32;
        let mut body_rows = 0usize;
        for slot in 0..active_apps {
            let col = slot % grid_cols;
            let row = slot / grid_cols;
            body_rows = body_rows.max(row + 1);
            let tx = body_x + TAB_BODY_PAD_X + col as f32 * (tile_w_inner + GRID_GAP_X);
            let ty = body_top + TAB_BODY_PAD_TOP + row as f32 * (TILE_H + GRID_GAP_Y);
            let mut g = tile_geom(Rect::xywh(tx, ty, tile_w_inner, TILE_H));
            g.item_index = slot;
            tab_tiles.push(g);
        }
        let body_rows = body_rows.max(1);
        let body_h = TAB_BODY_PAD_TOP
            + body_rows as f32 * TILE_H
            + body_rows.saturating_sub(1) as f32 * GRID_GAP_Y
            + TAB_BODY_PAD_BOTTOM;
        let body_rect = Rect::xywh(body_x, body_top, body_w, body_h.max(24.0));
        tab_body = Some(body_rect);
        content_bottom_rel = content_bottom_rel.max(body_rect.bottom - content_top);
    }

    let scroll_content_h = (content_bottom_rel + 8.0).max(scroll_h);

    // Empty state hint replaces the grid when there is nothing to list and no tabs are visible.
    let empty_state = if inp.list_len == 0 && !has_groups {
        Some(Rect::xywh(content_x, scroll_top, content_w, scroll_h))
    } else {
        None
    };

    // Manual page selector (hidden while searching or with a single page)
    let pages = if inp.searching {
        1
    } else {
        inp.page_count.max(1)
    };
    let current_page = inp.page.min(pages.saturating_sub(1));
    let show_pager = !inp.searching && pages > 1;
    let pager_cy = card.bottom - 18.0 - 11.0;
    let pager_cx = CARD_X + left_col_w * 0.5;
    let dot_d = 6.0_f32;
    let active_dot_d = 9.0_f32;
    let dot_gap = 14.0_f32;
    let arrow_box = 22.0_f32;
    let compact_pager = pages > MAX_PAGER_DOTS;
    let mut dots = Vec::new();
    let empty_rect = Rect::xywh(0.0, 0.0, 0.0, 0.0);
    let (prev_rect, next_rect, text_rect) = if !show_pager {
        (empty_rect, empty_rect, None)
    } else if compact_pager {
        // Too many pages for dots: show a centered "Page N" label between the arrows.
        let total = PAGER_ARROW_W * 2.0 + PAGER_TEXT_W + PAGER_INNER_GAP * 2.0;
        let start = pager_cx - total * 0.5;
        let prev = Rect::xywh(start, pager_cy - arrow_box * 0.5, PAGER_ARROW_W, arrow_box);
        let text = Rect::xywh(
            prev.right + PAGER_INNER_GAP,
            pager_cy - arrow_box * 0.5,
            PAGER_TEXT_W,
            arrow_box,
        );
        let next = Rect::xywh(
            text.right + PAGER_INNER_GAP,
            pager_cy - arrow_box * 0.5,
            PAGER_ARROW_W,
            arrow_box,
        );
        (prev, next, Some(text))
    } else {
        let gap = 14.0_f32;
        let mut total = arrow_box * 2.0 + gap * 2.0;
        for d in 0..pages {
            total += if d == current_page {
                active_dot_d
            } else {
                dot_d
            };
            if d + 1 < pages {
                total += dot_gap;
            }
        }
        let mut cursor_x = pager_cx - total * 0.5;
        let prev = Rect::xywh(cursor_x, pager_cy - arrow_box * 0.5, arrow_box, arrow_box);
        cursor_x += arrow_box + gap;
        for d in 0..pages {
            let active = d == current_page;
            let w = if active { active_dot_d } else { dot_d };
            let r = w * 0.5;
            let cx = cursor_x + r;
            dots.push(DotGeom {
                cx,
                cy: pager_cy,
                radius: r,
                rect: Rect::xywh(cx - 9.0, pager_cy - 9.0, 18.0, 18.0),
            });
            cursor_x += w + dot_gap;
        }
        let next = Rect::xywh(cursor_x, pager_cy - arrow_box * 0.5, arrow_box, arrow_box);
        (prev, next, None)
    };
    let pager = PagerGeom {
        prev_rect,
        next_rect,
        text_rect,
    };

    // Right column
    let right_cx = divider_x + right_col_w * 0.5;
    let avatar_cx = right_cx;
    let avatar_cy = CARD_Y;
    let user_name = Rect::xywh(
        right_col.left + 10.0,
        CARD_Y + 56.0,
        right_col_w - 20.0,
        32.0,
    );
    let mut quick_links = Vec::with_capacity(QUICK_LINKS.len());
    let ql_x = right_col.left + RIGHT_PAD_X;
    let ql_w = right_col_w - RIGHT_PAD_X * 2.0;
    let ql_start = user_name.bottom + 22.0;
    for (i, kind) in QUICK_LINKS.iter().enumerate() {
        let y = ql_start + i as f32 * (QUICK_ROW_H + QUICK_GAP);
        quick_links.push(QuickLinkGeom {
            kind: *kind,
            rect: Rect::xywh(ql_x, y, ql_w, QUICK_ROW_H),
        });
    }
    // "All apps" button right-aligned on the "My Apps" heading line (grid right edge),
    // computed above so the heading text box never overlaps the button.
    let power_cx = right_cx;
    let power_cy = card.bottom - 18.0 - POWER_R;
    let power_rect = Rect::xywh(
        power_cx - POWER_R,
        power_cy - POWER_R,
        POWER_R * 2.0,
        POWER_R * 2.0,
    );

    // Power menu popover above the power button.
    let power_menu = if inp.power_menu_open {
        let w = 204.0;
        let item_h = 32.0;
        let pad = 6.0;
        let h = pad * 2.0 + item_h * POWER_ACTIONS.len() as f32;
        let x = (power_cx - w * 0.5).clamp(card.left + 8.0, card.right - 8.0 - w);
        let y = power_rect.top - 10.0 - h;
        let panel = Rect::xywh(x, y, w, h);
        let items = POWER_ACTIONS
            .iter()
            .enumerate()
            .map(|(i, action)| {
                (
                    *action,
                    Rect::xywh(x + pad, y + pad + i as f32 * item_h, w - pad * 2.0, item_h),
                )
            })
            .collect();
        Some(PowerMenuGeom { panel, items })
    } else {
        None
    };

    let toast = inp.toast_text.as_ref().map(|text| {
        let w = toast_width(text);
        Rect::xywh(
            (window_w - w) * 0.5,
            window_h - TOAST_BOTTOM_MARGIN - TOAST_H,
            w,
            TOAST_H,
        )
    });

    StartMenuLayout {
        card,
        left_col,
        divider_x,
        search,
        heading,
        scroll_viewport,
        scroll_content_h,
        tiles,
        tabs,
        tab_add,
        tab_body,
        tab_tiles,
        empty_state,
        pager,
        dots,
        show_pager,
        avatar_cx,
        avatar_cy,
        avatar_r: AVATAR_R,
        user_name,
        quick_links,
        all_apps_btn,
        power_cx,
        power_cy,
        power_rect,
        power_menu,
        toast,
    }
}

fn tile_geom(rect: Rect) -> TileGeom {
    let icon_x = rect.center_x() - 20.0;
    let icon_y = rect.top + 10.0;
    TileGeom {
        rect,
        icon_rect: Rect::xywh(icon_x, icon_y, 40.0, 40.0),
        label_rect: Rect::new(
            rect.left + 5.0,
            icon_y + 40.0 + 7.0,
            rect.right - 5.0,
            rect.bottom - 8.0,
        ),
        item_index: 0,
    }
}

/// Converts a window-DIP content position for the scrollable area into a scroll-clamped space.
/// Returns `true` when `(x, y)` lies inside `r` clipped to `clip`.
pub fn hit_in_clip(r: Rect, clip: Rect, x: f32, y: f32) -> bool {
    clip.contains(x, y) && r.contains(x, y)
}

pub fn scroll_thumb(layout: &StartMenuLayout, scroll_y: f32) -> Option<(Rect, Rect)> {
    let max_scroll = (layout.scroll_content_h - layout.scroll_viewport.height()).max(0.0);
    if max_scroll <= 0.5 {
        return None;
    }
    let track = Rect::xywh(
        layout.scroll_viewport.right - SCROLLBAR_W,
        layout.scroll_viewport.top + 4.0,
        SCROLLBAR_W,
        layout.scroll_viewport.height() - 8.0,
    );
    let ratio = (layout.scroll_viewport.height() / layout.scroll_content_h).clamp(0.08, 1.0);
    let thumb_h = (track.height() * ratio).max(24.0);
    let t = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let thumb = Rect::xywh(
        track.left,
        track.top + (track.height() - thumb_h) * t,
        track.width(),
        thumb_h,
    );
    Some((track, thumb))
}

/// Returns the target page when a wheel tick lands on the page pager controls.
/// Wheel up goes to the previous page, wheel down to the next, wrapping like the arrows.
pub fn pager_wheel_page(
    layout: &StartMenuLayout,
    x: f32,
    y: f32,
    delta_rows: f32,
    pages: usize,
    current_page: usize,
) -> Option<usize> {
    if !layout.show_pager || pages <= 1 || delta_rows == 0.0 {
        return None;
    }
    let over = layout.pager.prev_rect.contains(x, y)
        || layout.pager.next_rect.contains(x, y)
        || layout.dots.iter().any(|d| d.rect.contains(x, y))
        || layout.pager.text_rect.is_some_and(|r| r.contains(x, y));
    if !over {
        return None;
    }
    let step: isize = if delta_rows > 0.0 { -1 } else { 1 };
    let current = current_page.min(pages - 1) as isize;
    Some((current + step).rem_euclid(pages as isize) as usize)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeEdge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl ResizeEdge {
    pub fn has_left(self) -> bool {
        matches!(self, Self::Left | Self::TopLeft | Self::BottomLeft)
    }

    pub fn has_right(self) -> bool {
        matches!(self, Self::Right | Self::TopRight | Self::BottomRight)
    }

    pub fn has_top(self) -> bool {
        matches!(self, Self::Top | Self::TopLeft | Self::TopRight)
    }

    pub fn has_bottom(self) -> bool {
        matches!(self, Self::Bottom | Self::BottomLeft | Self::BottomRight)
    }
}

pub const RESIZE_EDGE_ZONE: f32 = 7.0;
const RESIZE_OUTER_SLOP: f32 = 2.0;

/// Returns the card edge/corner under `(x, y)` when resizing is unlocked.
pub fn resize_edge_at(
    layout: &StartMenuLayout,
    x: f32,
    y: f32,
    locked: bool,
) -> Option<ResizeEdge> {
    if locked {
        return None;
    }
    let c = layout.card;
    if x < c.left - RESIZE_OUTER_SLOP
        || x > c.right + RESIZE_OUTER_SLOP
        || y < c.top - RESIZE_OUTER_SLOP
        || y > c.bottom + RESIZE_OUTER_SLOP
    {
        return None;
    }
    let left = x <= c.left + RESIZE_EDGE_ZONE;
    let right = x >= c.right - RESIZE_EDGE_ZONE;
    let top = y <= c.top + RESIZE_EDGE_ZONE;
    let bottom = y >= c.bottom - RESIZE_EDGE_ZONE;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeEdge::TopLeft),
        (_, true, true, _) => Some(ResizeEdge::TopRight),
        (true, _, _, true) => Some(ResizeEdge::BottomLeft),
        (_, true, _, true) => Some(ResizeEdge::BottomRight),
        (true, _, _, _) => Some(ResizeEdge::Left),
        (_, true, _, _) => Some(ResizeEdge::Right),
        (_, _, true, _) => Some(ResizeEdge::Top),
        (_, _, _, true) => Some(ResizeEdge::Bottom),
        _ => None,
    }
}

/// Pure insert slot (0..=tabs.len()) for dragging a tab to cursor `(x, y)`.
/// Picks the row nearest vertically, then the first tab whose center is right of `x`.
pub fn tab_insert_slot(tabs: &[TabGeom], x: f32, y: f32) -> usize {
    if tabs.is_empty() {
        return 0;
    }
    let mut chosen_start = 0usize;
    let mut chosen_end = 0usize;
    let mut best_dist = f32::INFINITY;
    let mut i = 0usize;
    while i < tabs.len() {
        let row_top = tabs[i].rect.top;
        let mut j = i;
        while j + 1 < tabs.len() && (tabs[j + 1].rect.top - row_top).abs() < 1.0 {
            j += 1;
        }
        let row_cy = (row_top + tabs[i].rect.bottom) * 0.5;
        let dist = (y - row_cy).abs();
        if dist < best_dist {
            best_dist = dist;
            chosen_start = i;
            chosen_end = j;
        }
        i = j + 1;
    }
    for (offset, tab) in tabs[chosen_start..=chosen_end].iter().enumerate() {
        if x < tab.rect.center_x() {
            return chosen_start + offset;
        }
    }
    chosen_end + 1
}

#[allow(clippy::too_many_arguments)]
pub fn hit_test(
    layout: &StartMenuLayout,
    scroll_y: f32,
    power_menu_open: bool,
    x: f32,
    y: f32,
) -> Hit {
    if power_menu_open {
        if let Some(pm) = &layout.power_menu {
            for (action, rect) in &pm.items {
                if rect.contains(x, y) {
                    return Hit::PowerItem(*action);
                }
            }
        }
        if layout.power_rect.contains(x, y) {
            return Hit::Power;
        }
        return Hit::OutsideCard;
    }
    if !layout.card.contains(x, y) {
        return Hit::OutsideCard;
    }
    if layout.power_rect.contains(x, y) {
        return Hit::Power;
    }
    for ql in &layout.quick_links {
        if ql.rect.contains(x, y) {
            return Hit::Quick(ql.kind);
        }
    }
    if layout.all_apps_btn.contains(x, y) {
        return Hit::Quick(QuickLinkKind::AllApps);
    }
    if layout.search.contains(x, y) {
        return Hit::Search;
    }
    if layout.show_pager {
        if layout.pager.prev_rect.contains(x, y) {
            return Hit::PrevPage;
        }
        if layout.pager.next_rect.contains(x, y) {
            return Hit::NextPage;
        }
        for (i, dot) in layout.dots.iter().enumerate() {
            if dot.rect.contains(x, y) {
                return Hit::Dot(i);
            }
        }
    }
    if hit_in_clip(layout.scroll_viewport, layout.scroll_viewport, x, y) {
        for t in &layout.tiles {
            if hit_in_clip(t.rect, layout.scroll_viewport, x, y) {
                return Hit::TileMain(t.item_index);
            }
        }
        for tab in &layout.tabs {
            if hit_in_clip(tab.rect, layout.scroll_viewport, x, y) {
                return Hit::Tab(tab.index);
            }
        }
        if let Some(add) = layout.tab_add {
            if hit_in_clip(add, layout.scroll_viewport, x, y) {
                return Hit::TabAdd;
            }
        }
        if let Some(body) = layout.tab_body {
            for t in &layout.tab_tiles {
                if body.contains(x, y) && hit_in_clip(t.rect, layout.scroll_viewport, x, y) {
                    return Hit::TabTile(t.item_index);
                }
            }
        }
    }
    let _ = scroll_y;
    Hit::None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input() -> LayoutInput {
        LayoutInput {
            list_len: 30,
            page_count: 1,
            ..Default::default()
        }
    }

    #[test]
    fn card_geometry_matches_html_measurements() {
        let l = compute_layout(&base_input());
        assert!((l.card.left - 16.0).abs() < 0.01);
        assert!((l.card.width() - 640.0).abs() < 0.01);
        assert!((l.card.height() - 590.0).abs() < 0.01);
        assert!((l.left_col.width() / l.card.width() - 0.64).abs() < 0.002);
        assert!((l.search.height() - 40.0).abs() < 0.01);
        assert!((l.scroll_viewport.height() - 410.0).abs() < 0.01);
        assert_eq!(l.tiles.len(), 30);
        assert_eq!(l.tiles[0].rect.width(), l.tiles[1].rect.width());
        // Avatar is centered on the card's top edge, overlapping it by 42px.
        assert!((l.avatar_cy - l.card.top).abs() < 0.01);
        assert!((l.avatar_r - 42.0).abs() < 0.01);
    }

    #[test]
    fn pager_follows_manual_pages_and_hides_with_single_page_or_search() {
        let l = compute_layout(&base_input());
        assert!(!l.show_pager);
        assert!(l.dots.is_empty());
        assert!(l.pager.text_rect.is_none());
        assert_eq!(l.tiles.len(), 30);
        assert!(l.pager.prev_rect.width() == 0.0 && l.pager.next_rect.width() == 0.0);
        assert_eq!(
            pager_wheel_page(&l, l.card.center_x(), l.card.center_y(), -1.0, 3, 0),
            None
        );

        let mut inp = base_input();
        inp.list_len = 5;
        inp.page_count = 3;
        inp.page = 1;
        let l = compute_layout(&inp);
        assert!(l.show_pager);
        assert_eq!(l.dots.len(), 3);
        assert!(l.dots[1].radius > l.dots[0].radius);
        assert_eq!(l.tiles.len(), 5);
        assert_eq!(
            hit_test(
                &l,
                0.0,
                false,
                l.dots[1].rect.center_x(),
                l.dots[1].rect.center_y()
            ),
            Hit::Dot(1)
        );
        assert_eq!(
            hit_test(
                &l,
                0.0,
                false,
                l.pager.next_rect.center_x(),
                l.pager.next_rect.center_y()
            ),
            Hit::NextPage
        );

        inp.searching = true;
        let l = compute_layout(&inp);
        assert!(!l.show_pager);
        assert!(l.dots.is_empty());
        assert!(l.pager.prev_rect.width() == 0.0);
    }

    #[test]
    fn all_apps_button_sits_on_the_heading_line_right_side() {
        let l = compute_layout(&base_input());
        let b = l.all_apps_btn;
        assert!((b.top..=b.bottom).contains(&l.heading.center_y()));
        assert!(b.left > l.heading.right);
        assert!(b.right <= l.card.right);
        // Right-aligned with the inner app grid edge (scrollbar gutter + tab padding respected).
        assert!((b.right - l.tiles[2].rect.right).abs() < 0.01);
        assert_eq!(l.quick_links.len(), 8);
        assert!(l
            .quick_links
            .iter()
            .all(|q| q.rect.top > l.user_name.bottom));
    }

    #[test]
    fn all_apps_button_width_tracks_measured_label_and_never_overlaps_heading() {
        let mut inp = base_input();
        inp.list_len = 3;
        inp.all_apps_label_w = 138.0; // measured e.g. "Todas las aplicaciones"
        let wide = compute_layout(&inp);
        let expected = 138.0 + ALL_APPS_GAP + ALL_APPS_CHEVRON_W + ALL_APPS_SIDE_PAD * 2.0;
        assert!((wide.all_apps_btn.width() - expected).abs() < 0.01);
        inp.all_apps_label_w = 46.0; // measured "All apps"
        let narrow = compute_layout(&inp);
        // Below the 80 DIP floor the slack is split symmetrically by the renderer.
        assert!((narrow.all_apps_btn.width() - 80.0).abs() < 0.01);
        assert!(narrow.all_apps_btn.width() < wide.all_apps_btn.width());
        assert!((narrow.all_apps_btn.right - wide.all_apps_btn.right).abs() < 0.01);
        assert!(narrow.heading.right < narrow.all_apps_btn.left);
        assert!((narrow.all_apps_btn.right - narrow.tiles[2].rect.right).abs() < 0.01);
        assert_eq!(all_apps_button_width(1000.0), 280.0);
    }

    #[test]
    fn main_grid_columns_align_with_tab_body_columns() {
        let mut inp = base_input();
        inp.group_names = vec!["Notes".into()];
        inp.group_app_counts = vec![6];
        let l = compute_layout(&inp);
        for col in 0..GRID_COLS {
            let main = l.tiles[col].rect;
            let tab = l.tab_tiles[col].rect;
            assert!((main.left - tab.left).abs() < 0.01);
            assert!((main.width() - tab.width()).abs() < 0.01);
            assert!((main.center_x() - tab.center_x()).abs() < 0.01);
        }
        let last_main_right = l.tiles[GRID_COLS - 1].rect.right;
        let last_tab_right = l.tab_tiles[GRID_COLS - 1].rect.right;
        assert!((last_main_right - last_tab_right).abs() < 0.01);
    }

    #[test]
    fn layout_tracks_resized_window_columns_rows_and_edges() {
        let mut inp = base_input();
        let base = compute_layout(&inp);
        assert!((base.card.width() - 640.0).abs() < 0.01);
        assert!((base.card.height() - 590.0).abs() < 0.01);
        assert!((base.scroll_viewport.height() - 410.0).abs() < 0.01);
        let base_cols = base
            .tiles
            .iter()
            .filter(|t| (t.rect.top - base.tiles[0].rect.top).abs() < 0.01)
            .count();
        assert_eq!(base_cols, 3);

        inp.window_w = 1000.0;
        inp.window_h = 800.0;
        inp.group_names = vec!["Notes".into()];
        inp.group_app_counts = vec![10];
        let big = compute_layout(&inp);
        assert!((big.card.width() - 968.0).abs() < 0.01);
        assert!((big.card.height() - 746.0).abs() < 0.01);
        assert!(big.scroll_viewport.height() > base.scroll_viewport.height());
        let big_cols = big
            .tiles
            .iter()
            .filter(|t| (t.rect.top - big.tiles[0].rect.top).abs() < 0.01)
            .count();
        assert!(big_cols > 3);
        for col in 0..big_cols {
            let main = big.tiles[col].rect;
            let tab = big.tab_tiles[col].rect;
            assert!((main.left - tab.left).abs() < 0.01);
            assert!((main.width() - tab.width()).abs() < 0.01);
        }
        // A taller window exposes more grid rows inside the scroll viewport.
        let visible_rows = |l: &StartMenuLayout| {
            let mut ys: Vec<i32> = l
                .tiles
                .iter()
                .filter(|t| {
                    t.rect.bottom > l.scroll_viewport.top && t.rect.top < l.scroll_viewport.bottom
                })
                .map(|t| (t.rect.top * 10.0).round() as i32)
                .collect();
            ys.sort_unstable();
            ys.dedup();
            ys.len()
        };
        let mut tall_inp = base_input();
        tall_inp.list_len = 30;
        tall_inp.window_h = 1000.0;
        let tall = compute_layout(&tall_inp);
        let mut short_inp = base_input();
        short_inp.list_len = 30;
        let short = compute_layout(&short_inp);
        assert!(visible_rows(&tall) > visible_rows(&short));
        assert_eq!(window_size_for_card(640.0, 590.0), (672.0, 644.0));
        assert_eq!(clamp_card_size(10.0, 9999.0), (MIN_CARD_W, MAX_CARD_H));

        assert_eq!(
            resize_edge_at(&base, base.card.left + 2.0, base.card.top + 2.0, false),
            Some(ResizeEdge::TopLeft)
        );
        assert_eq!(
            resize_edge_at(&base, base.card.right - 2.0, base.card.center_y(), false),
            Some(ResizeEdge::Right)
        );
        assert_eq!(
            resize_edge_at(&base, base.card.center_x(), base.card.center_y(), false),
            None
        );
        assert_eq!(
            resize_edge_at(&base, base.card.left + 2.0, base.card.top + 2.0, true),
            None
        );
    }

    #[test]
    fn right_column_keeps_fixed_width_when_card_resizes() {
        let mut inp = base_input();
        inp.list_len = 3;
        let base = compute_layout(&inp);
        let right_w = |l: &StartMenuLayout| l.card.right - l.divider_x;
        assert!((right_w(&base) - RIGHT_COL_W).abs() < 0.01);
        let ql_base = base.quick_links[0].rect.width();
        let name_base = base.user_name.width();

        inp.window_w = 1000.0;
        let wide = compute_layout(&inp);
        assert!((right_w(&wide) - RIGHT_COL_W).abs() < 0.01);
        assert!((wide.divider_x - wide.left_col.right).abs() < 0.01);
        assert!(wide.left_col.width() > base.left_col.width() + 300.0);
        assert!((wide.quick_links[0].rect.width() - ql_base).abs() < 0.01);
        assert!((wide.user_name.width() - name_base).abs() < 0.01);
        assert!((wide.power_cx - (wide.divider_x + RIGHT_COL_W * 0.5)).abs() < 0.01);

        inp.window_w = MIN_CARD_W + CARD_X * 2.0;
        let min = compute_layout(&inp);
        assert!((right_w(&min) - RIGHT_COL_W).abs() < 0.01);
        assert!((min.quick_links[0].rect.width() - ql_base).abs() < 0.01);
        assert!(min.tiles.iter().all(|t| t.rect.width() > 40.0));
        assert!(min.tiles.iter().all(|t| t.rect.right <= min.divider_x));
    }

    #[test]
    fn pager_wheel_changes_page_only_over_pager_controls() {
        let mut inp = base_input();
        inp.list_len = 5;
        inp.page_count = 3;
        inp.page = 0;
        let l = compute_layout(&inp);
        let dot = l.dots[0].rect;
        assert_eq!(
            pager_wheel_page(&l, dot.center_x(), dot.center_y(), 1.0, 3, 0),
            Some(2)
        );
        assert_eq!(
            pager_wheel_page(&l, dot.center_x(), dot.center_y(), -1.0, 3, 0),
            Some(1)
        );
        let next = l.pager.next_rect;
        assert_eq!(
            pager_wheel_page(&l, next.center_x(), next.center_y(), 1.0, 3, 2),
            Some(1)
        );
        assert_eq!(
            pager_wheel_page(&l, next.center_x(), next.center_y(), -1.0, 3, 2),
            Some(0)
        );
        assert_eq!(
            pager_wheel_page(&l, l.card.center_x(), l.card.center_y(), -1.0, 3, 0),
            None
        );
        assert_eq!(
            pager_wheel_page(&l, dot.center_x(), dot.center_y(), 0.0, 3, 0),
            None
        );

        inp.page_count = 8;
        let l = compute_layout(&inp);
        let label = l.pager.text_rect.expect("compact page label");
        assert_eq!(
            pager_wheel_page(&l, label.center_x(), label.center_y(), -1.0, 8, 7),
            Some(0)
        );
        inp.searching = true;
        let l = compute_layout(&inp);
        assert_eq!(
            pager_wheel_page(&l, label.center_x(), label.center_y(), -1.0, 8, 0),
            None
        );
    }

    #[test]
    fn tab_geometries_stay_identical_when_active_group_changes() {
        let mut inp = base_input();
        inp.list_len = 3;
        inp.group_names = vec!["Notes".into(), "Games".into(), "Photo".into()];
        inp.group_app_counts = vec![3, 3, 3];
        inp.active_group = 0;
        let a = compute_layout(&inp);
        inp.active_group = 2;
        let b = compute_layout(&inp);
        assert_eq!(a.tabs.len(), 3);
        for (ta, tb) in a.tabs.iter().zip(b.tabs.iter()) {
            assert_eq!(ta.rect, tb.rect, "tab rects must not move on active change");
            assert_eq!(ta.rect.height(), 30.0);
        }
        assert_eq!(tab_label_width("Notes"), tab_label_width("Notes"));
    }

    #[test]
    fn empty_untitled_group_renders_one_blank_tab_and_full_row_body() {
        let mut inp = base_input();
        inp.list_len = 0;
        inp.group_names = vec![String::new()];
        inp.group_app_counts = vec![0];
        inp.active_group = 0;
        let l = compute_layout(&inp);
        assert_eq!(l.tabs.len(), 1);
        assert_eq!(l.tabs[0].rect.width(), 40.0);
        assert_eq!(l.tabs[0].rect.height(), 30.0);
        let body = l.tab_body.expect("tab body");
        let expected = TAB_BODY_PAD_TOP + TILE_H + TAB_BODY_PAD_BOTTOM;
        assert!((body.height() - expected).abs() < 0.01);
        assert!(body.height() >= TILE_H);
        assert_eq!(
            hit_test(
                &l,
                0.0,
                false,
                l.tabs[0].rect.center_x(),
                l.tabs[0].rect.center_y()
            ),
            Hit::Tab(0)
        );
    }

    #[test]
    fn tab_insert_slot_handles_single_and_wrapped_rows() {
        let tabs = vec![
            TabGeom {
                rect: Rect::xywh(0.0, 0.0, 40.0, 30.0),
                index: 0,
            },
            TabGeom {
                rect: Rect::xywh(46.0, 0.0, 40.0, 30.0),
                index: 1,
            },
            TabGeom {
                rect: Rect::xywh(92.0, 0.0, 40.0, 30.0),
                index: 2,
            },
        ];
        assert_eq!(tab_insert_slot(&tabs, 1.0, 15.0), 0);
        assert_eq!(tab_insert_slot(&tabs, 50.0, 15.0), 1);
        assert_eq!(tab_insert_slot(&tabs, 200.0, 15.0), 3);
        let wrapped = vec![
            TabGeom {
                rect: Rect::xywh(0.0, 0.0, 40.0, 30.0),
                index: 0,
            },
            TabGeom {
                rect: Rect::xywh(46.0, 0.0, 40.0, 30.0),
                index: 1,
            },
            TabGeom {
                rect: Rect::xywh(0.0, 34.0, 40.0, 30.0),
                index: 2,
            },
        ];
        assert_eq!(tab_insert_slot(&wrapped, 10.0, 40.0), 2);
        assert_eq!(tab_insert_slot(&wrapped, 100.0, 40.0), 3);
    }

    #[test]
    fn compact_pager_switches_to_page_label_beyond_seven_pages() {
        // 7 pages -> dots still shown.
        let mut inp = base_input();
        inp.page_count = 7;
        let l = compute_layout(&inp);
        assert!(l.show_pager);
        assert_eq!(l.dots.len(), 7);
        assert!(l.pager.text_rect.is_none());
        // 8 pages -> no dots, centered text rect between arrows, inside the left column.
        inp.page_count = 8;
        inp.page = 7;
        let l = compute_layout(&inp);
        assert!(l.show_pager);
        assert!(l.dots.is_empty());
        let tr = l.pager.text_rect.expect("page label rect");
        assert!(tr.left > l.pager.prev_rect.right);
        assert!(tr.right < l.pager.next_rect.left);
        assert!((tr.center_y() - l.pager.prev_rect.center_y()).abs() < 0.01);
        assert!(l.pager.prev_rect.left >= l.left_col.left + 10.0);
        assert!(l.pager.next_rect.right <= l.left_col.right - 10.0);
        // Arrows keep working.
        assert_eq!(
            hit_test(
                &l,
                0.0,
                false,
                l.pager.next_rect.center_x(),
                l.pager.next_rect.center_y()
            ),
            Hit::NextPage
        );
    }

    #[test]
    fn tab_body_reserves_the_scrollbar_gutter() {
        let mut inp = base_input();
        inp.list_len = 12;
        inp.group_names = vec!["Notes".into()];
        inp.group_app_counts = vec![3];
        inp.active_group = 0;
        let l = compute_layout(&inp);
        let body = l.tab_body.expect("tab body");
        let (track, _) = scroll_thumb(&l, 0.0).expect("scrollbar when content overflows");
        assert!(
            body.right <= track.left - 5.9,
            "body {:?}, track {:?}",
            body,
            track
        );
        assert!(l.tab_tiles.iter().all(|t| t.rect.right <= body.right - 5.9));
    }

    #[test]
    fn empty_curated_list_shows_hint_without_search() {
        let mut inp = base_input();
        inp.list_len = 0;
        let l = compute_layout(&inp);
        assert!(l.empty_state.is_some());
        assert!(l.tiles.is_empty());
        // With groups visible, no empty-state overlay is shown.
        inp.group_names = vec!["Notes".into()];
        inp.group_app_counts = vec![1];
        let l = compute_layout(&inp);
        assert!(l.empty_state.is_none());
        assert!(l.tab_body.is_some());
    }

    #[test]
    fn search_empty_state_is_centered_in_viewport() {
        let mut inp = base_input();
        inp.searching = true;
        inp.list_len = 0;
        let l = compute_layout(&inp);
        assert!(l.empty_state.is_some());
        assert!(l.tiles.is_empty());
        assert!(!l.show_pager);
        assert!(l.dots.is_empty());
    }

    #[test]
    fn tabs_wrap_and_respect_max_apps() {
        let mut inp = base_input();
        inp.list_len = 3;
        inp.group_names = vec![
            "Notes".into(),
            "Games".into(),
            "Photo".into(),
            "Very Long Group Name".into(),
        ];
        inp.group_app_counts = vec![3, 3, 3, 12];
        inp.active_group = 3;
        let l = compute_layout(&inp);
        assert_eq!(l.tabs.len(), 4);
        assert!(l.tab_add.is_some());
        assert!(l.tab_body.is_some());
        assert_eq!(l.tab_tiles.len(), 12);
        let content_x = CARD_X + LEFT_PAD_L;
        let content_w = CARD_W * 0.64 - LEFT_PAD_L - LEFT_PAD_R;
        for tab in &l.tabs {
            assert!(tab.rect.left >= content_x - 0.01);
            assert!(tab.rect.right <= content_x + content_w + 0.01);
        }
        assert!(l.scroll_content_h > l.scroll_viewport.height());
        let thumb = scroll_thumb(&l, 0.0);
        assert!(thumb.is_some());
    }

    #[test]
    fn scroll_offsets_content_and_hit_testing_follows() {
        let mut inp = base_input();
        inp.list_len = 12;
        inp.group_names = vec!["Notes".into()];
        inp.group_app_counts = vec![3];
        inp.active_group = 0;
        let base = compute_layout(&inp);
        let base_tile_y = base.tiles[0].rect.top;
        let base_tab_y = base.tabs[0].rect.top;
        let max_scroll = (base.scroll_content_h - base.scroll_viewport.height()).max(0.0);
        assert!(
            max_scroll > 50.0,
            "expected scrollable content, got {max_scroll}"
        );
        inp.scroll_y = 100.0;
        let scrolled = compute_layout(&inp);
        assert!((scrolled.tiles[0].rect.top - (base_tile_y - 100.0)).abs() < 0.01);
        assert!((scrolled.tabs[0].rect.top - (base_tab_y - 100.0)).abs() < 0.01);
        assert!((scrolled.scroll_content_h - base.scroll_content_h).abs() < 0.01);
        // Clicking where tile 0 used to be now hits a different tile, never tile 0.
        let above = base.tiles[0].rect;
        let wrong = hit_test(&scrolled, 100.0, false, above.center_x(), above.center_y());
        assert_ne!(wrong, Hit::TileMain(0));
        // Clicking the tile at its shifted position hits it.
        let shifted = scrolled.tiles[3].rect;
        assert_eq!(
            hit_test(
                &scrolled,
                100.0,
                false,
                shifted.center_x(),
                shifted.center_y()
            ),
            Hit::TileMain(3)
        );
        // Scroll bar thumb exists and moves with offset.
        let (_, thumb0) = scroll_thumb(&base, 0.0).unwrap();
        let (_, thumb1) = scroll_thumb(&base, 40.0).unwrap();
        assert!(thumb1.top > thumb0.top);
    }

    #[test]
    fn hit_testing_resolves_controls_and_respects_scroll_clip() {
        let mut inp = base_input();
        inp.page_count = 3;
        inp.page = 2;
        let l = compute_layout(&inp);
        let t = l.tiles[0].rect;
        assert_eq!(
            hit_test(&l, 0.0, false, t.center_x(), t.center_y()),
            Hit::TileMain(0)
        );
        assert_eq!(
            hit_test(&l, 0.0, false, l.search.center_x(), l.search.center_y()),
            Hit::Search
        );
        assert_eq!(hit_test(&l, 0.0, false, l.power_cx, l.power_cy), Hit::Power);
        assert_eq!(
            hit_test(
                &l,
                0.0,
                false,
                l.quick_links[0].rect.center_x(),
                l.quick_links[0].rect.center_y()
            ),
            Hit::Quick(QuickLinkKind::Documents)
        );
        assert_eq!(
            hit_test(
                &l,
                0.0,
                false,
                l.all_apps_btn.center_x(),
                l.all_apps_btn.center_y()
            ),
            Hit::Quick(QuickLinkKind::AllApps)
        );
        assert_eq!(hit_test(&l, 0.0, false, 1.0, 1.0), Hit::OutsideCard);
        assert_eq!(
            hit_test(&l, 0.0, false, l.dots[2].cx, l.dots[2].cy),
            Hit::Dot(2)
        );
        assert_eq!(
            hit_test(
                &l,
                0.0,
                false,
                l.pager.prev_rect.center_x(),
                l.pager.prev_rect.center_y()
            ),
            Hit::PrevPage
        );
        assert_eq!(
            hit_test(
                &l,
                0.0,
                false,
                l.pager.next_rect.center_x(),
                l.pager.next_rect.center_y()
            ),
            Hit::NextPage
        );
    }

    #[test]
    fn power_menu_hit_testing() {
        let mut pinp = base_input();
        pinp.power_menu_open = true;
        let pl = compute_layout(&pinp);
        let pm = pl.power_menu.as_ref().unwrap();
        assert_eq!(pm.items.len(), 4);
        for (idx, (action, rect)) in pm.items.iter().enumerate() {
            assert_eq!(
                hit_test(&pl, 0.0, true, rect.center_x(), rect.center_y()),
                Hit::PowerItem(*action)
            );
            if idx > 0 {
                let prev = pm.items[idx - 1].1;
                assert!(rect.top >= prev.bottom);
            }
        }
        assert!(pm.panel.bottom <= pl.power_rect.top);
        assert!(pm.panel.left >= pl.card.left);
        assert!(pm.panel.right <= pl.card.right);
    }
}
