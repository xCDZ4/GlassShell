//! Renderer contract for the Start Menu frontend.
//!
//! The backend (`lib.rs` + `model.rs`) owns all state, layout math, hit-testing, data loading,
//! persistence and animations. It produces a [`RenderFrame`] snapshot each frame with every
//! rectangle already positioned in window DIPs. The renderer (`render.rs`) is a pure painter:
//! it must never mutate state, query the filesystem, or invent geometry — it only draws the
//! provided elements using GlassShell's Liquid Glass `DesignTokens` (same material language as
//! the Dock).

use crate::model::{PowerAction, QuickLinkKind, Rect};
use glass_core::UiLang;
use glass_gfx::{DesignTokens, IconBitmap};

#[derive(Debug, Clone)]
pub struct TextBox {
    pub rect: Rect,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct SearchView {
    pub rect: Rect,
    pub icon_center: (f32, f32),
    pub text_rect: Rect,
    pub query: String,
    pub placeholder: String,
    pub focused: bool,
    pub hovered: bool,
    pub caret_visible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileKind {
    /// Installed app tile (real icon bitmap or generated initial badge fallback).
    App,
    /// User-typed custom badge (no launch path): render the indigo #4f46e5 rounded square
    /// with the first letter, like `ICONS.customBadge` in the HTML reference.
    CustomBadge,
}

#[derive(Clone)]
pub struct TileView<'a> {
    pub rect: Rect,
    pub icon_rect: Rect,
    pub label_rect: Rect,
    pub label: String,
    pub kind: TileKind,
    /// Real extracted icon bitmap (when available).
    pub icon: Option<&'a IconBitmap>,
    /// Uppercase first character used when `icon` is `None` or `kind == CustomBadge`.
    pub fallback_letter: String,
    /// 0..=5 palette index for the generated fallback gradient (deterministic per app name).
    pub fallback_palette: u8,
    pub hovered: bool,
    pub pressed: bool,
}

impl<'a> std::fmt::Debug for TileView<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TileView")
            .field("rect", &self.rect)
            .field("label", &self.label)
            .field("kind", &self.kind)
            .field("hovered", &self.hovered)
            .field("pressed", &self.pressed)
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct TabView {
    pub rect: Rect,
    /// Group name, or the live edit buffer while `editing` is true (empty when untitled).
    pub label: String,
    pub active: bool,
    pub hovered: bool,
    pub has_match: bool,
    /// Inline rename editor is active on this tab.
    pub editing: bool,
    /// Caret blink phase for the inline editor (only meaningful when `editing`).
    pub edit_caret_visible: bool,
    /// A dragged app is hovering this tab as its drop destination.
    pub drop_target: bool,
}

pub struct TabGroupView<'a> {
    pub tabs: Vec<TabView>,
    pub add_btn: Rect,
    pub add_hovered: bool,
    pub body_rect: Rect,
    /// A dragged app is hovering the active group body as its drop destination.
    pub body_drop_target: bool,
    /// Thin insertion line for reordering a dragged tab (`None` unless tab-dragging).
    pub tab_insert_rect: Option<Rect>,
    pub tiles: Vec<TileView<'a>>,
}

impl<'a> std::fmt::Debug for TabGroupView<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TabGroupView")
            .field("tabs", &self.tabs)
            .field("body_rect", &self.body_rect)
            .field("tiles_len", &self.tiles.len())
            .finish()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DotView {
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub active: bool,
    pub hovered: bool,
}

#[derive(Debug, Clone)]
pub struct PageLabelView {
    pub rect: Rect,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct PaginationView {
    /// `false` with a single page or while searching: hide arrows, dots and label.
    pub show: bool,
    pub prev: Rect,
    pub next: Rect,
    pub prev_hovered: bool,
    pub next_hovered: bool,
    pub dots: Vec<DotView>,
    /// When there are more than 7 pages, dots are replaced by a centered "Page N" label.
    pub page_label: Option<PageLabelView>,
}

/// "All apps" button sitting right-aligned on the "My Apps" heading line.
#[derive(Debug, Clone)]
pub struct AllAppsButtonView {
    pub rect: Rect,
    pub label: String,
    /// Measured label width in DIPs at `ALL_APPS_FONT_SIZE` Medium.
    pub label_w: f32,
    pub hovered: bool,
    pub pressed: bool,
}

#[derive(Debug, Clone)]
pub struct QuickLinkView {
    pub kind: QuickLinkKind,
    pub rect: Rect,
    pub label: String,
    pub hovered: bool,
    pub pressed: bool,
}

#[derive(Debug, Clone)]
pub struct PowerButtonView {
    pub rect: Rect,
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub hovered: bool,
    pub pressed: bool,
}

#[derive(Debug, Clone)]
pub struct PowerMenuItemView {
    pub action: PowerAction,
    pub rect: Rect,
    pub label: String,
    pub hovered: bool,
}

#[derive(Debug, Clone)]
pub struct PowerMenuView {
    pub panel: Rect,
    pub items: Vec<PowerMenuItemView>,
}

pub struct DragGhostView<'a> {
    /// Cursor position in window DIPs.
    pub x: f32,
    pub y: f32,
    pub label: String,
    pub icon: Option<&'a IconBitmap>,
    pub fallback_letter: String,
    pub palette: u8,
    /// `true` when dragging a tab, `false` when dragging an app tile.
    pub is_tab: bool,
}

#[derive(Debug, Clone)]
pub struct ToastView {
    pub rect: Rect,
    pub text: String,
    pub alpha: f32,
    pub offset_y: f32,
}

/// Complete immutable frame handed to `render::render_start_menu` every paint.
pub struct RenderFrame<'a> {
    pub tokens: &'a DesignTokens,
    pub lang: UiLang,
    pub window_w: f32,
    pub window_h: f32,
    pub dpi: f32,
    /// 0..1 entrance spring progress (card scale/opacity).
    pub open_t: f32,
    pub card: Rect,
    pub card_radius: f32,
    pub glass_opacity: f32,
    pub effective_blur: bool,
    pub left_col: Rect,
    pub divider_x: f32,
    pub scroll_clip: Rect,
    pub scroll_y: f32,
    pub scrollbar: Option<(Rect, Rect)>,
    pub tiles: Vec<TileView<'a>>,
    pub tab_group: Option<TabGroupView<'a>>,
    pub empty_text: Option<TextBox>,
    pub pagination: PaginationView,
    pub avatar_cx: f32,
    pub avatar_cy: f32,
    pub avatar_r: f32,
    /// Signed-in Windows account picture (premultiplied BGRA bitmap); when `Some` the renderer
    /// paints it cover-clipped inside the circular avatar, otherwise the vector fallback avatar.
    pub avatar_photo: Option<&'a IconBitmap>,
    pub user_name: TextBox,
    pub search: SearchView,
    pub heading: TextBox,
    pub quick_links: Vec<QuickLinkView>,
    /// Small "All apps" button on the heading line (right-aligned inside `rect`).
    pub all_apps_btn: AllAppsButtonView,
    pub power: PowerButtonView,
    pub power_menu: Option<PowerMenuView>,
    pub drag_ghost: Option<DragGhostView<'a>>,
    pub toast: Option<ToastView>,
}
