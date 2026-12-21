//! GlassShell custom Start Menu (backend): window host, state machine, real Windows data,
//! Liquid Glass backdrop, persistence, icon loading and input routing.
//!
//! Visual painting lives in `render.rs` (frontend only) and consumes the immutable
//! [`view::RenderFrame`] built from [`model::StartMenuLayout`] + this state.

mod model;
mod render;
mod view;

use glass_core::{
    sanitize_start_menu_name, BoundedLruCache, MemoryBudget, PerformanceConfig, Spring,
    StartMenuConfig, StartMenuGroupApp, StartMenuPrefs, ThemeConfig, UiLang, MAX_START_MENU_GROUPS,
    MAX_START_MENU_GROUP_NAME_CHARS, MAX_START_MENU_PAGES,
};
use glass_gfx::{
    force_foreground_window, monitor_from_cursor, show_glass_popover_themed_rtl,
    was_recently_dismissed_outside, ActiveModalGuard, DesignTokens, FontWeight, GfxSurface,
    GlassBackdropWindow, IconBitmap, PopoverAnchor, PopoverEntry, TaskbarBlurBackdrop, TextAlign,
};
use glass_win_shell::{
    current_user_account_picture, extract_icon_for_app, get_cached_installed_apps_with_rev,
    is_apps_scan_in_progress, is_installed_apps_cache_fresh, launch_app, launch_app_as_admin,
    open_user_folder, request_apps_scan_notify, set_win_key_hook_target, win_key_hook_target,
    ComApartmentGuard, InstalledApp, WinXAction,
};
use model::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use view::*;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_DOWN,
    VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetWindowRect,
    IsWindow, KillTimer, LoadCursorW, PeekMessageW, PostMessageW, PostQuitMessage,
    RegisterClassExW, SetCursor, SetTimer, SetWindowPos, ShowWindow, TranslateMessage, WaitMessage,
    HMENU, HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE,
    MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOW, WA_INACTIVE,
    WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_ERASEBKGND, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCHITTEST, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER,
    WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_SM_ICON_READY: u32 = WM_APP + 161;
const WM_APP_SM_APPS_READY: u32 = WM_APP + 162;
const WM_APP_SM_TOGGLE: u32 = WM_APP + 163;
const TIMER_TOAST_ID: usize = 9101;
const TIMER_CARET_ID: usize = 9102;
const TIMER_ICONS_ID: usize = 9103;
const ICON_DEBOUNCE_MS: u32 = 80;
const TOAST_TOTAL_MS: f32 = 2200.0;
const DRAG_THRESHOLD_DIP: f32 = 4.0;
const MAX_QUERY_CHARS: usize = 80;
const CTX_APP_RUN: usize = 1;
const CTX_APP_RUN_ADMIN: usize = 2;
const CTX_APP_PIN_TOGGLE: usize = 3;
const CTX_ADD_GROUP: usize = 4;
const CTX_GROUP_RENAME: usize = 5;
const CTX_GROUP_DELETE: usize = 6;
const CTX_GROUP_DELETE_ALL: usize = 7;
const CTX_ADD_PAGE: usize = 8;
const CTX_DELETE_PAGE: usize = 9;

type RawIconData = Option<(u32, u32, Vec<u8>)>;

static SM_OPEN: AtomicBool = AtomicBool::new(false);
static CTX_POPUP_OPEN: AtomicBool = AtomicBool::new(false);
static ACTIVE_MENU_HWND: AtomicIsize = AtomicIsize::new(0);
static SM_BUDGET: Mutex<Option<MemoryBudget>> = Mutex::new(None);
static SM_RAW_ICON_CACHE: OnceLock<Mutex<BoundedLruCache<String, RawIconData>>> = OnceLock::new();

/// Where to anchor the Start Menu window: directly above the Dock pill on its monitor.
///
/// `dock_top_px` is the Dock pill's top edge in screen pixels; the card bottom is placed
/// 8 DIP above it (same gap the Dock popovers use). The window's 8 DIP bottom shadow margin
/// ends exactly at `dock_top_px`, so the window never overlaps the Dock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StartMenuAnchor {
    pub dock_top_px: i32,
    pub center_x_px: i32,
    pub dpi: f32,
    pub work_left_px: i32,
    pub work_top_px: i32,
    pub work_right_px: i32,
    pub work_bottom_px: i32,
}

thread_local! {
    static SM: RefCell<Option<StartMenuState>> = const { RefCell::new(None) };
    static SM_REG: RefCell<bool> = const { RefCell::new(false) };
}

/// Action returned to the main shell after the Start Menu closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartMenuOutcome {
    None,
    OpenLaunchpad,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StartMenuResult {
    pub outcome: StartMenuOutcome,
    /// Final card size (DIPs) when the user resized the unlocked Start Menu.
    pub card_size: Option<(f32, f32)>,
}

fn current_sm_budget() -> MemoryBudget {
    SM_BUDGET
        .lock()
        .ok()
        .and_then(|g| *g)
        .unwrap_or_else(|| PerformanceConfig::default().memory_budget())
}

/// Updates the Start Menu's raw icon LRU cache bounds from the active [`MemoryBudget`].
pub fn set_start_menu_memory_budget(budget: MemoryBudget) {
    if let Ok(mut b) = SM_BUDGET.lock() {
        *b = Some(budget);
    }
    if let Some(cache_mtx) = SM_RAW_ICON_CACHE.get() {
        if let Ok(mut guard) = cache_mtx.lock() {
            guard.set_limits(
                budget.startmenu_raw_icon_max_entries,
                budget.startmenu_raw_icon_max_bytes,
                Some(Duration::from_secs(budget.cache_ttl_secs)),
            );
        }
    }
}

fn raw_icon_cache() -> &'static Mutex<BoundedLruCache<String, RawIconData>> {
    SM_RAW_ICON_CACHE.get_or_init(|| {
        let budget = current_sm_budget();
        Mutex::new(BoundedLruCache::new(
            budget.startmenu_raw_icon_max_entries,
            budget.startmenu_raw_icon_max_bytes,
            Some(Duration::from_secs(budget.cache_ttl_secs)),
        ))
    })
}

/// Destroys cached Start Menu icons/caches on shutdown or memory trim.
pub fn destroy_start_menu() {
    if let Some(cache_mtx) = SM_RAW_ICON_CACHE.get() {
        if let Ok(mut guard) = cache_mtx.lock() {
            guard.clear();
        }
    }
}

pub fn is_start_menu_open() -> bool {
    SM_OPEN.load(Ordering::Relaxed)
}

/// Posts `WM_CLOSE` to the currently open Start Menu (if any). Used by the Dock Start button
/// toggle so clicking it while the menu is open really closes it.
pub fn close_active_start_menu() -> bool {
    let raw = ACTIVE_MENU_HWND.load(Ordering::Acquire);
    if raw == 0 {
        return false;
    }
    unsafe {
        PostMessageW(
            HWND(raw as *mut core::ffi::c_void),
            WM_CLOSE,
            WPARAM(0),
            LPARAM(0),
        )
        .is_ok()
    }
}

struct RenameState {
    group_id: String,
    buffer: String,
}

#[derive(Debug, Clone)]
struct ResizeDrag {
    edge: ResizeEdge,
    start_cursor_px: (i32, i32),
    start_rect_px: (i32, i32, i32, i32),
    last_rect_px: (i32, i32, i32, i32),
    work_px: (i32, i32, i32, i32),
    start_card: (f32, f32),
    dpi: f32,
}

#[derive(Debug, Clone, Copy)]
struct ResizeUpdate {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

#[derive(Debug, Clone)]
struct DragApp {
    /// `None` when dragging from "Mis aplicaciones" (pinned); otherwise source group id.
    source_group: Option<String>,
    app_idx: usize,
    start_x: f32,
    start_y: f32,
    x: f32,
    y: f32,
    active: bool,
    target_tab: Option<usize>,
    target_body: bool,
}

#[derive(Debug, Clone)]
struct DragTab {
    group_id: String,
    label: String,
    start_x: f32,
    start_y: f32,
    x: f32,
    y: f32,
    active: bool,
    insert_slot: usize,
}

#[derive(Debug, Clone)]
enum DragState {
    App(DragApp),
    Tab(DragTab),
}

impl DragState {
    fn is_active(&self) -> bool {
        match self {
            DragState::App(d) => d.active,
            DragState::Tab(d) => d.active,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct CuratedItem {
    app_idx: usize,
}

#[derive(Debug, Clone)]
enum ContextTarget {
    App { app_idx: usize },
    Group { group_id: String },
    GroupBox,
    Grid,
}

struct ContextMenuRequest {
    entries: Vec<PopoverEntry>,
    target: ContextTarget,
}

fn app_admin_allowed(path: &str) -> bool {
    let p = path.trim();
    !p.is_empty() && !p.starts_with("shell:") && !p.contains("://")
}

struct ViewCalc {
    layout: StartMenuLayout,
    searching: bool,
    filtered: Vec<usize>,
    curated: Vec<CuratedItem>,
    pages: usize,
    page: usize,
    active_group: usize,
    matching_groups: Vec<bool>,
    tab_apps: Vec<StartMenuGroupApp>,
    scroll_y: f32,
}

struct StartMenuState {
    hwnd: HWND,
    surface: GfxSurface,
    backdrop: Option<GlassBackdropWindow>,
    taskbar_backdrop: Option<TaskbarBlurBackdrop>,
    tokens: DesignTokens,
    theme: ThemeConfig,
    menu_opacity: f32,
    card_radius: f32,
    window_w: f32,
    window_h: f32,
    size_locked: bool,
    resize_drag: Option<ResizeDrag>,
    resized: bool,
    all_apps_label_w: f32,
    lang: UiLang,
    dpi: f32,
    avatar_photo: Option<IconBitmap>,
    tracking_mouse: bool,
    apps: Vec<InstalledApp>,
    apps_rev: u64,
    icons: HashMap<String, Option<IconBitmap>>,
    queued_icons: Arc<Mutex<HashMap<String, u64>>>,
    icon_gen: Arc<AtomicU64>,
    pending_icon_uploads: Arc<Mutex<Vec<(String, RawIconData)>>>,
    has_pending_icons: Arc<AtomicBool>,
    icon_ready_posted: Arc<AtomicBool>,
    loader_alive: Arc<AtomicBool>,
    prefs: StartMenuPrefs,
    user_name: String,
    query: String,
    search_focused: bool,
    scroll_y: f32,
    hover: Hit,
    pressed: Option<Hit>,
    power_menu_open: bool,
    rename: Option<RenameState>,
    drag: Option<DragState>,
    toast: Option<(String, Instant)>,
    caret_visible: bool,
    open_spring: Spring,
    animating: bool,
    last_frame: Instant,
    activated: bool,
    closed: bool,
    destroyed: bool,
    ctx_popup_inside_click: bool,
    swallow_click: bool,
    outcome: StartMenuOutcome,
    pending_power: Option<PowerAction>,
}

impl StartMenuState {
    fn current_active_group_index(&self) -> usize {
        let page = self.prefs.active_page();
        page.groups
            .iter()
            .position(|g| g.id == page.active_group)
            .unwrap_or(0)
    }

    fn compute_curated(&self) -> Vec<CuratedItem> {
        let mut out: Vec<CuratedItem> = Vec::new();
        let mut seen: HashSet<usize> = HashSet::new();
        let installed = |path: &str| {
            self.apps
                .iter()
                .position(|a| a.launch_path.eq_ignore_ascii_case(path))
        };
        for p in &self.prefs.active_page().pinned {
            if let Some(ai) = installed(&p.launch_path) {
                if seen.insert(ai) {
                    out.push(CuratedItem { app_idx: ai });
                }
            }
        }
        out
    }

    fn build_group_context_menu(&self, group_idx: usize) -> Option<ContextMenuRequest> {
        let group = self.prefs.active_page().groups.get(group_idx)?;
        Some(ContextMenuRequest {
            entries: vec![
                PopoverEntry::Item {
                    id: CTX_GROUP_RENAME,
                    label: self.lang.t("sm.rename_tab").to_string(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: CTX_GROUP_DELETE,
                    label: self.lang.t("sm.delete_tab").to_string(),
                    danger: true,
                },
            ],
            target: ContextTarget::Group {
                group_id: group.id.clone(),
            },
        })
    }

    fn build_group_box_menu(&self) -> ContextMenuRequest {
        let mut entries = vec![
            PopoverEntry::Item {
                id: CTX_ADD_PAGE,
                label: self.lang.t("sm.add_page").to_string(),
                danger: false,
            },
            PopoverEntry::Item {
                id: CTX_ADD_GROUP,
                label: self.lang.t("sm.add_tab_group").to_string(),
                danger: false,
            },
        ];
        if self.prefs.pages.len() > 1 {
            entries.push(PopoverEntry::Separator);
            entries.push(PopoverEntry::Item {
                id: CTX_DELETE_PAGE,
                label: self.lang.t("sm.delete_page").to_string(),
                danger: true,
            });
        }
        entries.push(PopoverEntry::Separator);
        entries.push(PopoverEntry::Item {
            id: CTX_GROUP_DELETE_ALL,
            label: self.lang.t("sm.delete_group").to_string(),
            danger: true,
        });
        ContextMenuRequest {
            entries,
            target: ContextTarget::GroupBox,
        }
    }

    fn build_page_context_menu(&self) -> ContextMenuRequest {
        let mut entries = vec![
            PopoverEntry::Item {
                id: CTX_ADD_PAGE,
                label: self.lang.t("sm.add_page").to_string(),
                danger: false,
            },
            PopoverEntry::Item {
                id: CTX_ADD_GROUP,
                label: self.lang.t("sm.add_tab_group").to_string(),
                danger: false,
            },
        ];
        if self.prefs.pages.len() > 1 {
            entries.push(PopoverEntry::Separator);
            entries.push(PopoverEntry::Item {
                id: CTX_DELETE_PAGE,
                label: self.lang.t("sm.delete_page").to_string(),
                danger: true,
            });
        }
        ContextMenuRequest {
            entries,
            target: ContextTarget::Grid,
        }
    }

    fn build_context_menu(&self, x: f32, y: f32) -> Option<ContextMenuRequest> {
        if self.power_menu_open {
            return None;
        }
        let calc = self.compute_view();
        let hit = hit_test(&calc.layout, calc.scroll_y, false, x, y);
        let app_menu = |ai: usize, add_group: bool| -> Option<ContextMenuRequest> {
            let app = self.apps.get(ai)?;
            let mut entries = Vec::new();
            if !app.launch_path.is_empty() {
                entries.push(PopoverEntry::Item {
                    id: CTX_APP_RUN,
                    label: self.lang.t("common.open_verb").to_string(),
                    danger: false,
                });
            }
            if app_admin_allowed(&app.launch_path) {
                entries.push(PopoverEntry::Item {
                    id: CTX_APP_RUN_ADMIN,
                    label: self.lang.t("lp.run_admin").to_string(),
                    danger: false,
                });
            }
            let pinned = self.prefs.is_pinned(&app.launch_path);
            entries.push(PopoverEntry::Item {
                id: CTX_APP_PIN_TOGGLE,
                label: self
                    .lang
                    .t(if pinned {
                        "sm.unpin_from_start"
                    } else {
                        "sm.pin_to_start"
                    })
                    .to_string(),
                danger: false,
            });
            if add_group {
                entries.push(PopoverEntry::Separator);
                entries.push(PopoverEntry::Item {
                    id: CTX_ADD_GROUP,
                    label: self.lang.t("sm.add_tab_group").to_string(),
                    danger: false,
                });
            }
            Some(ContextMenuRequest {
                entries,
                target: ContextTarget::App { app_idx: ai },
            })
        };

        match hit {
            Hit::TileMain(item_index) => {
                let ai = self.resolve_main_tile_app(item_index, &calc)?;
                return app_menu(ai, !calc.searching);
            }
            Hit::TabTile(item_index) => {
                let app = calc.tab_apps.get(item_index)?;
                let ai = self
                    .apps
                    .iter()
                    .position(|a| a.launch_path.eq_ignore_ascii_case(&app.launch_path))?;
                return app_menu(ai, true);
            }
            Hit::Tab(idx) => return self.build_group_context_menu(idx),
            _ => {}
        }

        let active_groups_len = self.prefs.active_page().groups.len();
        let active_idx = if active_groups_len == 0 {
            None
        } else {
            Some(calc.active_group.min(active_groups_len - 1))
        };
        if active_idx.is_some()
            && (hit == Hit::TabAdd
                || calc.layout.tab_body.is_some_and(|b| {
                    b.contains(x, y) && calc.layout.scroll_viewport.contains(x, y)
                }))
        {
            return Some(self.build_group_box_menu());
        }
        if hit == Hit::None && calc.layout.card.contains(x, y) {
            return Some(self.build_page_context_menu());
        }
        None
    }

    fn apply_context_menu_choice(&mut self, target: ContextTarget, id: usize) {
        match target {
            ContextTarget::App { app_idx } => match id {
                CTX_APP_RUN => {
                    if let Some(app) = self.apps.get(app_idx) {
                        if !app.launch_path.is_empty() {
                            launch_app(&app.launch_path, "");
                            self.closed = true;
                        }
                    }
                }
                CTX_APP_RUN_ADMIN => {
                    if let Some(app) = self.apps.get(app_idx) {
                        if app_admin_allowed(&app.launch_path) {
                            launch_app_as_admin(&app.launch_path);
                            self.closed = true;
                        }
                    }
                }
                CTX_APP_PIN_TOGGLE => self.toggle_pin_for_app(app_idx),
                CTX_ADD_GROUP => self.add_clean_group(),
                _ => {}
            },
            ContextTarget::Group { group_id } => match id {
                CTX_GROUP_RENAME => self.start_rename_group(&group_id),
                CTX_GROUP_DELETE => self.delete_group(&group_id),
                _ => {}
            },
            ContextTarget::GroupBox => match id {
                CTX_ADD_PAGE => self.add_empty_page(),
                CTX_ADD_GROUP => self.add_clean_group(),
                CTX_DELETE_PAGE => self.delete_active_page(),
                CTX_GROUP_DELETE_ALL => self.delete_all_groups(),
                _ => {}
            },
            ContextTarget::Grid => match id {
                CTX_ADD_PAGE => self.add_empty_page(),
                CTX_ADD_GROUP => self.add_clean_group(),
                CTX_DELETE_PAGE => self.delete_active_page(),
                _ => {}
            },
        }
    }

    fn delete_active_page(&mut self) {
        self.commit_rename();
        if !self.prefs.remove_active_page() {
            return;
        }
        let _ = self.prefs.save_atomic();
        self.query.clear();
        self.search_focused = false;
        self.drag = None;
        self.hover = Hit::None;
        self.pressed = None;
        self.clamp_scroll_to_view();
        self.schedule_icons();
    }

    fn add_empty_page(&mut self) {
        self.commit_rename();
        if self.prefs.pages.len() >= MAX_START_MENU_PAGES {
            let msg = self.lang.t("sm.max_pages").to_string();
            self.show_toast(msg);
            return;
        }
        if self.prefs.add_page().is_some() {
            let _ = self.prefs.save_atomic();
            self.query.clear();
            self.search_focused = false;
            self.drag = None;
            self.hover = Hit::None;
            self.pressed = None;
            self.clamp_scroll_to_view();
            self.schedule_icons();
        }
    }

    fn delete_group(&mut self, group_id: &str) {
        if !self.prefs.remove_group(group_id) {
            return;
        }
        let _ = self.prefs.save_atomic();
        if self.rename.as_ref().is_some_and(|r| r.group_id == group_id) {
            self.rename = None;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_CARET_ID);
            }
        }
        self.query.clear();
        self.search_focused = false;
        self.drag = None;
        self.hover = Hit::None;
        self.pressed = None;
        self.clamp_scroll_to_view();
        self.schedule_icons();
    }

    fn delete_all_groups(&mut self) {
        if !self.prefs.clear_groups() {
            return;
        }
        let _ = self.prefs.save_atomic();
        if self.rename.take().is_some() {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_CARET_ID);
            }
        }
        self.query.clear();
        self.search_focused = false;
        self.drag = None;
        self.hover = Hit::None;
        self.pressed = None;
        self.clamp_scroll_to_view();
        self.schedule_icons();
    }

    fn toggle_pin_for_app(&mut self, app_idx: usize) {
        let Some(app) = self.apps.get(app_idx) else {
            return;
        };
        let group_app = StartMenuGroupApp {
            name: app.name.clone(),
            launch_path: app.launch_path.clone(),
        };
        match self.prefs.toggle_pin(&group_app) {
            Ok(true) => {
                let _ = self.prefs.save_atomic();
                let msg = self.lang.t("sm.pinned_toast").to_string();
                self.show_toast(msg);
            }
            Ok(false) => {
                let _ = self.prefs.save_atomic();
                let msg = self.lang.t("sm.unpinned_toast").to_string();
                self.show_toast(msg);
            }
            Err(_) => {}
        }
        let calc = self.compute_view();
        self.scroll_y = self.clamp_scroll_y(&calc.layout, self.scroll_y);
        self.hover = Hit::None;
        self.pressed = None;
        self.schedule_icons();
    }

    fn compute_view(&self) -> ViewCalc {
        let q = self.query.trim().to_lowercase();
        let searching = !q.is_empty();
        let filtered: Vec<usize> = if searching {
            self.apps
                .iter()
                .enumerate()
                .filter(|(_, a)| a.name.to_lowercase().contains(&q))
                .map(|(i, _)| i)
                .collect()
        } else {
            Vec::new()
        };
        let curated = self.compute_curated();
        let list_len = if searching {
            filtered.len()
        } else {
            curated.len()
        };
        let pages = if searching { 1 } else { self.prefs.pages.len() };
        let page = if searching {
            0
        } else {
            self.prefs.active_page_index()
        };
        let active_page = self.prefs.active_page();
        let active_page_groups = &active_page.groups;

        let mut group_names: Vec<String> = Vec::new();
        let mut group_counts: Vec<usize> = Vec::new();
        let mut matching_groups = vec![false; active_page_groups.len()];
        let mut active_group = 0usize;
        let mut tab_apps: Vec<StartMenuGroupApp> = Vec::new();

        let group_label = |g: &glass_core::StartMenuGroup| -> String {
            match &self.rename {
                Some(r) if r.group_id == g.id => r.buffer.clone(),
                _ => g.name.clone(),
            }
        };
        if !active_page_groups.is_empty() {
            let cur = self.current_active_group_index();
            if searching {
                let mut any_match = false;
                for (gi, g) in active_page_groups.iter().enumerate() {
                    let m = g.apps.iter().any(|a| a.name.to_lowercase().contains(&q));
                    matching_groups[gi] = m;
                    any_match |= m;
                }
                if any_match {
                    let eff = if matching_groups[cur] {
                        cur
                    } else {
                        matching_groups.iter().position(|&m| m).unwrap_or(0)
                    };
                    tab_apps = active_page_groups[eff]
                        .apps
                        .iter()
                        .filter(|a| a.name.to_lowercase().contains(&q))
                        .cloned()
                        .collect();
                    if tab_apps.is_empty() {
                        tab_apps = active_page_groups[eff].apps.clone();
                    }
                    active_group = eff;
                    group_names = active_page_groups.iter().map(group_label).collect();
                    group_counts = vec![0; active_page_groups.len()];
                    group_counts[eff] = tab_apps.len();
                }
            } else {
                active_group = cur;
                tab_apps = active_page_groups[cur].apps.clone();
                group_names = active_page_groups.iter().map(group_label).collect();
                group_counts = active_page_groups.iter().map(|g| g.apps.len()).collect();
            }
        }

        let mut inp = LayoutInput {
            list_len,
            searching,
            page,
            page_count: pages,
            group_names,
            group_app_counts: group_counts,
            active_group,
            all_apps_label_w: self.all_apps_label_w,
            power_menu_open: self.power_menu_open,
            toast_text: self.toast.as_ref().map(|(t, _)| t.clone()),
            scroll_y: self.scroll_y.max(0.0),
            window_w: self.window_w,
            window_h: self.window_h,
        };
        let mut layout = compute_layout(&inp);
        let max_scroll = (layout.scroll_content_h - layout.scroll_viewport.height()).max(0.0);
        let eff_scroll = inp.scroll_y.clamp(0.0, max_scroll);
        if (eff_scroll - inp.scroll_y).abs() > 0.01 {
            inp.scroll_y = eff_scroll;
            layout = compute_layout(&inp);
        }
        ViewCalc {
            layout,
            searching,
            filtered,
            curated,
            pages,
            page,
            active_group,
            matching_groups,
            tab_apps,
            scroll_y: eff_scroll,
        }
    }

    fn hit_at(&self, calc: &ViewCalc, x: f32, y: f32) -> Hit {
        hit_test(&calc.layout, calc.scroll_y, self.power_menu_open, x, y)
    }

    fn clamp_scroll_y(&self, layout: &StartMenuLayout, y: f32) -> f32 {
        let max = (layout.scroll_content_h - layout.scroll_viewport.height()).max(0.0);
        y.clamp(0.0, max)
    }

    /// Keep the user's scroll position after an in-place tab/group edit, clamped to new content.
    fn clamp_scroll_to_view(&mut self) {
        let calc = self.compute_view();
        self.scroll_y = calc.scroll_y;
    }

    fn resolve_main_tile_app(&self, item_index: usize, calc: &ViewCalc) -> Option<usize> {
        if calc.searching {
            calc.filtered.get(item_index).copied()
        } else {
            calc.curated.get(item_index).map(|c| c.app_idx)
        }
    }

    // ------------------------------------------------------------------ icons
    /// Debounced icon load for fast query typing: one timer firing after the user pauses.
    fn queue_icons(&mut self) {
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_ICONS_ID, ICON_DEBOUNCE_MS, None);
        }
    }

    fn schedule_icons(&mut self) {
        let my_gen = self
            .icon_gen
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        let calc = self.compute_view();
        let mut wanted: Vec<(String, Option<String>)> = Vec::new();
        for t in &calc.layout.tiles {
            if let Some(ai) = self.resolve_main_tile_app(t.item_index, &calc) {
                let app = &self.apps[ai];
                if !app.launch_path.is_empty() {
                    wanted.push((app.launch_path.clone(), app.icon_path.clone()));
                }
            }
        }
        for app in &calc.tab_apps {
            if !app.launch_path.is_empty() {
                let icon_path = self
                    .apps
                    .iter()
                    .find(|a| a.launch_path.eq_ignore_ascii_case(&app.launch_path))
                    .and_then(|a| a.icon_path.clone());
                wanted.push((app.launch_path.clone(), icon_path));
            }
        }
        let mut seen = HashSet::new();
        wanted.retain(|(p, _)| seen.insert(p.to_lowercase()));

        let mut missing: Vec<(String, Option<String>)> = Vec::new();
        {
            let mut cache_guard = raw_icon_cache().lock().ok();
            let mut queued_guard = self.queued_icons.lock().ok();
            for (path, icon_path) in wanted {
                if self.icons.contains_key(&path) {
                    continue;
                }
                let cached = cache_guard
                    .as_deref_mut()
                    .and_then(|g| g.get(&path).and_then(|o| o.clone()));
                if let Some((w, h, data)) = cached {
                    if let Ok(bmp) = self.surface.create_icon_bitmap(w, h, &data) {
                        self.icons.insert(path, Some(bmp));
                    }
                } else if let Some(q) = queued_guard.as_deref_mut() {
                    q.insert(path.clone(), my_gen);
                    missing.push((path, icon_path));
                }
            }
        }
        if missing.is_empty() {
            return;
        }
        let hwnd_raw = self.hwnd.0 as isize;
        let alive = Arc::clone(&self.loader_alive);
        let pending = Arc::clone(&self.pending_icon_uploads);
        let has_pending = Arc::clone(&self.has_pending_icons);
        let ready_posted = Arc::clone(&self.icon_ready_posted);
        let gen_shared = Arc::clone(&self.icon_gen);
        let queued = Arc::clone(&self.queued_icons);
        let extract_px = current_sm_budget().icon_extract_px;
        std::thread::spawn(move || {
            let _com_batch = ComApartmentGuard::ensure_sta();
            let mut batch = 0usize;
            let mut pushed_any = false;
            let post_ready = || {
                if !ready_posted.swap(true, Ordering::AcqRel) {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut core::ffi::c_void),
                            WM_APP_SM_ICON_READY,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            };
            for (idx, (path, icon_path)) in missing.iter().enumerate() {
                if !alive.load(Ordering::Relaxed) || gen_shared.load(Ordering::Relaxed) != my_gen {
                    if let Ok(mut q) = queued.lock() {
                        for (p, _) in &missing[idx..] {
                            if q.get(p) == Some(&my_gen) {
                                q.remove(p);
                            }
                        }
                    }
                    if pushed_any && alive.load(Ordering::Relaxed) {
                        post_ready();
                    }
                    return;
                }
                let raw = extract_icon_for_app(path, icon_path.as_deref(), extract_px);
                if let Some((_, _, ref px)) = raw {
                    if let Ok(mut guard) = raw_icon_cache().lock() {
                        guard.insert(path.clone(), raw.clone(), px.len());
                    }
                }
                if let Ok(mut q) = queued.lock() {
                    if q.get(path) == Some(&my_gen) {
                        q.remove(path);
                    }
                }
                if let Ok(mut up) = pending.lock() {
                    up.push((path.clone(), raw));
                    has_pending.store(true, Ordering::Release);
                }
                pushed_any = true;
                batch += 1;
                if batch.is_multiple_of(3) && alive.load(Ordering::Relaxed) {
                    post_ready();
                }
            }
            if pushed_any && alive.load(Ordering::Relaxed) {
                post_ready();
            }
        });
    }

    fn pull_ready_icons(&mut self) -> bool {
        self.has_pending_icons.store(false, Ordering::Release);
        let pending: Vec<(String, RawIconData)> = self
            .pending_icon_uploads
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        let mut uploaded = false;
        for (path, raw) in pending {
            if !matches!(self.icons.get(&path), Some(Some(_))) {
                let bmp =
                    raw.and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
                self.icons.insert(path, bmp);
                uploaded = true;
            }
        }
        uploaded
    }

    fn sync_apps_from_cache(&mut self) -> bool {
        let (rev, cached) = get_cached_installed_apps_with_rev();
        let changed = rev != self.apps_rev || cached.len() != self.apps.len();
        if changed {
            self.apps_rev = rev;
            self.apps = cached;
            return true;
        }
        false
    }

    fn step_frame(&mut self) {
        if self.has_pending_icons.load(Ordering::Acquire) {
            let _ = self.pull_ready_icons();
        }
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.05);
        self.last_frame = now;
        let motion = self.tokens.motion;
        let mut still = false;
        if motion.step_spring(&mut self.open_spring, dt) {
            still = true;
        }
        if motion.enabled && motion.step_spring(&mut self.open_spring, dt) {
            still = true;
        }
        self.render();
        self.animating = still && !self.closed;
    }

    // ---------------------------------------------------------------- toasts
    fn show_toast(&mut self, text: String) {
        self.toast = Some((text, Instant::now()));
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_TOAST_ID, 33, None);
        }
    }

    fn toast_view(&self) -> Option<ToastView> {
        let (text, started) = self.toast.as_ref()?;
        let elapsed = started.elapsed().as_millis() as f32;
        if elapsed > TOAST_TOTAL_MS {
            return None;
        }
        let alpha_in = (elapsed / 180.0).clamp(0.0, 1.0);
        let alpha_out = ((TOAST_TOTAL_MS - elapsed) / 220.0).clamp(0.0, 1.0);
        let alpha = alpha_in.min(alpha_out);
        let offset_y = (1.0 - alpha_in) * 16.0;
        let calc = self.compute_view();
        let rect = calc.layout.toast?;
        Some(ToastView {
            rect,
            text: text.clone(),
            alpha,
            offset_y,
        })
    }

    fn expire_toast_if_needed(&mut self) -> bool {
        if let Some((_, started)) = &self.toast {
            if started.elapsed().as_millis() as f32 > TOAST_TOTAL_MS {
                self.toast = None;
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_TOAST_ID);
                }
                return true;
            }
            return false;
        }
        false
    }

    // ----------------------------------------------------------------- groups
    fn add_clean_group(&mut self) {
        self.commit_rename();
        if self.prefs.active_page().groups.len() >= MAX_START_MENU_GROUPS {
            let msg = self.lang.t("sm.max_tabs").to_string();
            self.show_toast(msg);
            return;
        }
        if self.prefs.add_empty_group().is_some() {
            let _ = self.prefs.save_atomic();
            self.query.clear();
            self.search_focused = false;
            self.hover = Hit::None;
            self.pressed = None;
            self.clamp_scroll_to_view();
            self.schedule_icons();
        }
    }

    fn start_rename_group(&mut self, group_id: &str) {
        self.commit_rename();
        let Some(group) = self
            .prefs
            .active_page()
            .groups
            .iter()
            .find(|g| g.id == group_id)
        else {
            return;
        };
        let id = group.id.clone();
        let name = group.name.clone();
        self.prefs.active_page_mut().active_group = id.clone();
        self.rename = Some(RenameState {
            group_id: id,
            buffer: name,
        });
        self.query.clear();
        self.search_focused = false;
        self.clamp_scroll_to_view();
        self.caret_visible = true;
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_CARET_ID, 530, None);
        }
    }

    fn commit_rename(&mut self) {
        let Some(rename) = self.rename.take() else {
            return;
        };
        if self.prefs.set_group_name(&rename.group_id, &rename.buffer) {
            let _ = self.prefs.save_atomic();
        }
        if !self.search_focused {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_CARET_ID);
            }
        }
    }

    // ---------------------------------------------------------------- actions
    fn goto_page(&mut self, target: isize) {
        self.commit_rename();
        if self.prefs.pages.len() <= 1 {
            return;
        }
        self.query.clear();
        self.search_focused = false;
        let count = self.prefs.pages.len() as isize;
        let idx = target.rem_euclid(count) as usize;
        let Some(id) = self.prefs.pages.get(idx).map(|p| p.id.clone()) else {
            return;
        };
        if self.prefs.set_active_page(&id) {
            let _ = self.prefs.save_atomic();
        }
        self.scroll_y = 0.0;
        self.drag = None;
        self.hover = Hit::None;
        self.pressed = None;
        self.schedule_icons();
    }

    fn activate(&mut self, hit: Hit) {
        match hit {
            Hit::None => {}
            Hit::OutsideCard => {
                if self.power_menu_open {
                    self.power_menu_open = false;
                } else {
                    self.closed = true;
                }
            }
            Hit::Search => {
                self.search_focused = true;
                self.power_menu_open = false;
            }
            Hit::TileMain(item_index) => {
                let calc = self.compute_view();
                if let Some(ai) = self.resolve_main_tile_app(item_index, &calc) {
                    if let Some(app) = self.apps.get(ai) {
                        launch_app(&app.launch_path, "");
                        self.closed = true;
                    }
                }
            }
            Hit::Tab(i) => {
                if let Some(id) = self.prefs.active_page().groups.get(i).map(|g| g.id.clone()) {
                    self.prefs.active_page_mut().active_group = id;
                    let _ = self.prefs.save_atomic();
                    let calc = self.compute_view();
                    self.scroll_y = self.clamp_scroll_y(&calc.layout, self.scroll_y);
                    self.schedule_icons();
                }
            }
            Hit::TabAdd => self.add_clean_group(),
            Hit::TabTile(item_index) => {
                let calc = self.compute_view();
                if let Some(app) = calc.tab_apps.get(item_index) {
                    if !app.launch_path.is_empty() {
                        launch_app(&app.launch_path, "");
                        self.closed = true;
                    }
                }
            }
            Hit::Quick(kind) => {
                self.outcome = StartMenuOutcome::None;
                match kind {
                    QuickLinkKind::Documents => {
                        open_user_folder("Documents");
                        self.closed = true;
                    }
                    QuickLinkKind::Downloads => {
                        open_user_folder("Downloads");
                        self.closed = true;
                    }
                    QuickLinkKind::Music => {
                        open_user_folder("Music");
                        self.closed = true;
                    }
                    QuickLinkKind::Pictures => {
                        open_user_folder("Pictures");
                        self.closed = true;
                    }
                    QuickLinkKind::UserFolder => {
                        open_user_folder("");
                        self.closed = true;
                    }
                    QuickLinkKind::ControlPanel => {
                        WinXAction::ControlPanel.execute();
                        self.closed = true;
                    }
                    QuickLinkKind::Settings => {
                        WinXAction::WindowsSettings.execute();
                        self.closed = true;
                    }
                    QuickLinkKind::Run => {
                        WinXAction::RunDialog.execute();
                        self.closed = true;
                    }
                    QuickLinkKind::AllApps => {
                        self.outcome = StartMenuOutcome::OpenLaunchpad;
                        self.closed = true;
                    }
                }
            }
            Hit::Power => {
                self.power_menu_open = !self.power_menu_open;
            }
            Hit::PowerItem(action) => {
                self.pending_power = Some(action);
                self.power_menu_open = false;
                self.closed = true;
            }
            Hit::PrevPage => {
                let calc = self.compute_view();
                let p = if calc.searching {
                    0isize
                } else {
                    calc.page as isize
                };
                let target = if calc.searching {
                    0
                } else if p == 0 {
                    calc.pages as isize - 1
                } else {
                    p - 1
                };
                self.goto_page(target);
            }
            Hit::NextPage => {
                let calc = self.compute_view();
                let target = if calc.searching {
                    0
                } else {
                    calc.page as isize + 1
                };
                self.goto_page(target);
            }
            Hit::Dot(i) => self.goto_page(i as isize),
        }
    }

    // ----------------------------------------------------------------- input
    fn update_hover(&mut self, x: f32, y: f32) -> bool {
        let calc = self.compute_view();
        let hit = self.hit_at(&calc, x, y);
        if hit != self.hover {
            self.hover = hit;
            true
        } else {
            false
        }
    }

    fn capture_pointer(&self) {
        unsafe {
            let _ = SetCapture(self.hwnd);
        }
    }

    fn release_pointer(&self) {
        unsafe {
            let _ = ReleaseCapture();
        }
    }

    fn card_w(&self) -> f32 {
        (self.window_w - CARD_X * 2.0).max(0.0)
    }

    fn card_h(&self) -> f32 {
        (self.window_h - CARD_Y - CARD_BOTTOM_MARGIN).max(0.0)
    }

    fn sync_backdrops_at(&mut self, x_px: i32, y_px: i32) {
        let card_x_px = x_px + (CARD_X * self.dpi / 96.0).round() as i32;
        let card_y_px = y_px + (CARD_Y * self.dpi / 96.0).round() as i32;
        let card_w_px = (self.card_w() * self.dpi / 96.0).round() as i32;
        let card_h_px = (self.card_h() * self.dpi / 96.0).round() as i32;
        let card_r_px = (self.card_radius * self.dpi / 96.0).round() as i32;
        if let Some(ref bd) = self.backdrop {
            bd.sync_rounded(
                self.hwnd, card_x_px, card_y_px, card_w_px, card_h_px, card_r_px,
            );
        }
        if let Some(ref mut bd) = self.taskbar_backdrop {
            bd.show_rounded(
                self.hwnd, card_x_px, card_y_px, card_w_px, card_h_px, card_r_px,
            );
        }
    }

    fn begin_resize(&mut self, edge: ResizeEdge) -> bool {
        let mut pt = POINT::default();
        let mut rc = RECT::default();
        unsafe {
            if GetCursorPos(&mut pt).is_err() || GetWindowRect(self.hwnd, &mut rc).is_err() {
                return false;
            }
        }
        let mon = monitor_from_cursor();
        let work = mon.work_rect;
        let rect = (rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top);
        self.resize_drag = Some(ResizeDrag {
            edge,
            start_cursor_px: (pt.x, pt.y),
            start_rect_px: rect,
            last_rect_px: rect,
            work_px: (work.left, work.top, work.right, work.bottom),
            start_card: (self.card_w(), self.card_h()),
            dpi: self.dpi,
        });
        self.drag = None;
        self.pressed = None;
        self.hover = Hit::None;
        self.capture_pointer();
        true
    }

    fn handle_resize_move(&mut self) -> Option<ResizeUpdate> {
        let mut drag = self.resize_drag.clone()?;
        let mut pt = POINT::default();
        unsafe {
            GetCursorPos(&mut pt).ok()?;
        }
        let dx = pt.x - drag.start_cursor_px.0;
        let dy = pt.y - drag.start_cursor_px.1;
        let (sx, sy, sw, sh) = drag.start_rect_px;
        let mut left = sx;
        let mut top = sy;
        let mut right = sx + sw;
        let mut bottom = sy + sh;
        if drag.edge.has_left() {
            left = sx + dx;
        }
        if drag.edge.has_right() {
            right = sx + sw + dx;
        }
        if drag.edge.has_top() {
            top = sy + dy;
        }
        if drag.edge.has_bottom() {
            bottom = sy + sh + dy;
        }
        let scale = drag.dpi / 96.0;
        let (wl, wt, wr, wb) = drag.work_px;
        let cap_w = (((MAX_CARD_W + CARD_X * 2.0) * scale).round() as i32)
            .min((wr - wl).max(1))
            .max(1);
        let cap_h = (((MAX_CARD_H + CARD_Y + CARD_BOTTOM_MARGIN) * scale).round() as i32)
            .min((wb - wt).max(1))
            .max(1);
        let min_w = (((MIN_CARD_W + CARD_X * 2.0) * scale).round() as i32).min(cap_w);
        let min_h =
            (((MIN_CARD_H + CARD_Y + CARD_BOTTOM_MARGIN) * scale).round() as i32).min(cap_h);
        if drag.edge.has_left() {
            left = left.clamp(right - cap_w, right - min_w).max(wl);
        } else if drag.edge.has_right() {
            right = right
                .clamp(left + min_w, left + cap_w)
                .min(wr)
                .max(left + min_w);
        }
        if drag.edge.has_top() {
            top = top.clamp(bottom - cap_h, bottom - min_h).max(wt);
        } else if drag.edge.has_bottom() {
            bottom = bottom
                .clamp(top + min_h, top + cap_h)
                .min(wb)
                .max(top + min_h);
        }
        let new_w = (right - left).max(1);
        let new_h = (bottom - top).max(1);
        let rect = (left, top, new_w, new_h);
        if rect == drag.last_rect_px {
            return None;
        }
        drag.last_rect_px = rect;
        self.resize_drag = Some(drag.clone());
        self.window_w = new_w as f32 * 96.0 / drag.dpi;
        self.window_h = new_h as f32 * 96.0 / drag.dpi;
        if (self.card_w() - drag.start_card.0).abs() > 0.05
            || (self.card_h() - drag.start_card.1).abs() > 0.05
        {
            self.resized = true;
        }
        let _ = self
            .surface
            .resize(new_w.max(1) as u32, new_h.max(1) as u32, self.dpi);
        Some(ResizeUpdate {
            x: left,
            y: top,
            w: new_w,
            h: new_h,
        })
    }

    fn finish_resize(&mut self) -> bool {
        if self.resize_drag.take().is_some() {
            self.pressed = None;
            self.hover = Hit::None;
            self.release_pointer();
            true
        } else {
            false
        }
    }

    fn resize_edge_under_cursor(&self) -> Option<ResizeEdge> {
        if let Some(ref drag) = self.resize_drag {
            return Some(drag.edge);
        }
        if self.size_locked {
            return None;
        }
        let (x, y) = unsafe { cursor_dip(self.hwnd, self.dpi)? };
        let calc = self.compute_view();
        resize_edge_at(&calc.layout, x, y, false)
    }

    fn handle_mouse_down(&mut self, x: f32, y: f32) {
        let calc = self.compute_view();
        if let Some(edge) = resize_edge_at(&calc.layout, x, y, self.size_locked) {
            if self.begin_resize(edge) {
                return;
            }
        }
        self.commit_rename();
        self.drag = None;
        let calc = self.compute_view();
        let hit = self.hit_at(&calc, x, y);
        self.hover = hit;
        self.pressed = Some(hit);
        if self.power_menu_open || calc.searching {
            return;
        }
        let drag = match hit {
            Hit::Tab(idx) => self.prefs.active_page().groups.get(idx).map(|g| {
                DragState::Tab(DragTab {
                    group_id: g.id.clone(),
                    label: g.name.clone(),
                    start_x: x,
                    start_y: y,
                    x,
                    y,
                    active: false,
                    insert_slot: idx,
                })
            }),
            Hit::TileMain(item_index) => self
                .resolve_main_tile_app(item_index, &calc)
                .and_then(|ai| self.apps.get(ai))
                .filter(|a| !a.launch_path.is_empty())
                .and_then(|app| {
                    let ai = self
                        .apps
                        .iter()
                        .position(|a| a.launch_path == app.launch_path)?;
                    Some(DragState::App(DragApp {
                        source_group: None,
                        app_idx: ai,
                        start_x: x,
                        start_y: y,
                        x,
                        y,
                        active: false,
                        target_tab: None,
                        target_body: false,
                    }))
                }),
            Hit::TabTile(item_index) => calc.tab_apps.get(item_index).and_then(|group_app| {
                if group_app.launch_path.is_empty() {
                    return None;
                }
                let group_id = self
                    .prefs
                    .active_page()
                    .groups
                    .get(calc.active_group)
                    .map(|g| g.id.clone())?;
                let ai = self
                    .apps
                    .iter()
                    .position(|a| a.launch_path.eq_ignore_ascii_case(&group_app.launch_path))?;
                Some(DragState::App(DragApp {
                    source_group: Some(group_id),
                    app_idx: ai,
                    start_x: x,
                    start_y: y,
                    x,
                    y,
                    active: false,
                    target_tab: None,
                    target_body: false,
                }))
            }),
            _ => None,
        };
        if let Some(d) = drag {
            self.drag = Some(d);
            self.capture_pointer();
        }
    }

    fn handle_pointer_move(&mut self, x: f32, y: f32) -> bool {
        if self.drag.is_none() {
            return self.update_hover(x, y);
        }
        let active = {
            let Some(drag) = self.drag.as_mut() else {
                return false;
            };
            let (sx, sy, was_active) = match drag {
                DragState::App(d) => (d.start_x, d.start_y, d.active),
                DragState::Tab(d) => (d.start_x, d.start_y, d.active),
            };
            let dx = x - sx;
            let dy = y - sy;
            let is_active =
                was_active || dx * dx + dy * dy >= DRAG_THRESHOLD_DIP * DRAG_THRESHOLD_DIP;
            match drag {
                DragState::App(d) => {
                    d.x = x;
                    d.y = y;
                    d.active = is_active;
                }
                DragState::Tab(d) => {
                    d.x = x;
                    d.y = y;
                    d.active = is_active;
                }
            }
            is_active
        };
        if !active {
            return false;
        }
        let calc = self.compute_view();
        if let Some(drag) = self.drag.as_mut() {
            match drag {
                DragState::App(d) => {
                    let hit = hit_test(&calc.layout, calc.scroll_y, false, x, y);
                    d.target_tab = match hit {
                        Hit::Tab(idx) => Some(idx),
                        _ => None,
                    };
                    d.target_body = d.target_tab.is_none()
                        && calc.layout.scroll_viewport.contains(x, y)
                        && calc.layout.tab_body.is_some_and(|body| body.contains(x, y));
                }
                DragState::Tab(d) => {
                    d.insert_slot = tab_insert_slot(&calc.layout.tabs, x, y);
                }
            }
        }
        if self.hover != Hit::None {
            self.hover = Hit::None;
        }
        true
    }

    fn apply_drag_drop(&mut self, drag: DragState) {
        match drag {
            DragState::App(d) => {
                if !d.active {
                    return;
                }
                let calc = self.compute_view();
                let target_idx = if let Some(i) = d.target_tab {
                    Some(i)
                } else if d.target_body {
                    Some(calc.active_group)
                } else {
                    None
                };
                let Some(target_idx) = target_idx else {
                    return;
                };
                let Some(target_id) = self
                    .prefs
                    .active_page()
                    .groups
                    .get(target_idx)
                    .map(|g| g.id.clone())
                else {
                    return;
                };
                let Some(app) = self.apps.get(d.app_idx) else {
                    return;
                };
                let path = app.launch_path.clone();
                if d.source_group.as_deref() == Some(target_id.as_str()) {
                    return;
                }
                let moved = match d.source_group.as_deref() {
                    Some(src) => self.prefs.move_group_app_to_group(src, &path, &target_id),
                    None => self.prefs.move_pinned_to_group(&path, &target_id),
                };
                if moved {
                    let _ = self.prefs.save_atomic();
                    self.prefs.active_page_mut().active_group = target_id;
                    let calc = self.compute_view();
                    self.scroll_y = self.clamp_scroll_y(&calc.layout, self.scroll_y);
                    self.hover = Hit::None;
                    self.pressed = None;
                    self.schedule_icons();
                } else {
                    let msg = self.lang.t("sm.group_full").to_string();
                    self.show_toast(msg);
                }
            }
            DragState::Tab(d) => {
                if !d.active {
                    return;
                }
                let Some(from) = self
                    .prefs
                    .active_page()
                    .groups
                    .iter()
                    .position(|g| g.id == d.group_id)
                else {
                    return;
                };
                let slot = d.insert_slot.min(self.prefs.active_page().groups.len());
                let target = if slot > from { slot - 1 } else { slot };
                if self.prefs.reorder_group(&d.group_id, target) {
                    let _ = self.prefs.save_atomic();
                    let calc = self.compute_view();
                    self.scroll_y = self.clamp_scroll_y(&calc.layout, self.scroll_y);
                    self.hover = Hit::None;
                    self.pressed = None;
                    self.schedule_icons();
                }
            }
        }
    }

    fn handle_mouse_up(&mut self, x: f32, y: f32) {
        if self.finish_resize() {
            return;
        }
        if let Some(drag) = self.drag.take() {
            if drag.is_active() {
                self.release_pointer();
                self.pressed = None;
                self.hover = Hit::None;
                self.apply_drag_drop(drag);
                return;
            }
            let calc = self.compute_view();
            let hit = self.hit_at(&calc, x, y);
            let pressed = self.pressed.take();
            if pressed == Some(hit) {
                self.activate(hit);
            }
            self.hover = hit;
            self.release_pointer();
            return;
        }
        let calc = self.compute_view();
        let hit = self.hit_at(&calc, x, y);
        let pressed = self.pressed.take();
        if pressed == Some(hit) {
            self.activate(hit);
        }
        self.hover = hit;
    }

    fn handle_wheel(&mut self, x: f32, y: f32, delta_rows: f32) {
        let calc = self.compute_view();
        if let Some(target) = pager_wheel_page(
            &calc.layout,
            x,
            y,
            delta_rows,
            self.prefs.pages.len(),
            calc.page,
        ) {
            self.goto_page(target as isize);
            return;
        }
        let l = &calc.layout;
        if l.card.contains(x, y) {
            let target = self.scroll_y - delta_rows * 60.0;
            self.scroll_y = self.clamp_scroll_y(l, target);
        }
    }

    fn handle_char(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        if let Some(r) = self.rename.as_mut() {
            if r.buffer.chars().count() < MAX_START_MENU_GROUP_NAME_CHARS {
                r.buffer.push(ch);
            }
            self.caret_visible = true;
            return true;
        }
        if self.power_menu_open {
            return false;
        }
        if self.query.chars().count() < MAX_QUERY_CHARS {
            self.query.push(ch);
            self.search_focused = true;
            self.scroll_y = 0.0;
            self.queue_icons();
            return true;
        }
        false
    }

    fn handle_backspace(&mut self) -> bool {
        if let Some(r) = self.rename.as_mut() {
            if r.buffer.pop().is_some() {
                self.caret_visible = true;
                return true;
            }
            return false;
        }
        if self.query.pop().is_some() {
            self.scroll_y = 0.0;
            self.queue_icons();
            return true;
        }
        false
    }

    fn handle_key(&mut self, vk: u16) -> bool {
        if vk == VK_BACK.0 {
            return self.handle_backspace();
        }
        if vk == VK_ESCAPE.0 {
            if self.rename.is_some() {
                self.rename = None;
                if !self.search_focused {
                    unsafe {
                        let _ = KillTimer(self.hwnd, TIMER_CARET_ID);
                    }
                }
            } else if self.power_menu_open {
                self.power_menu_open = false;
            } else {
                self.closed = true;
            }
            return true;
        }
        if vk == VK_RETURN.0 {
            if self.rename.is_some() {
                self.commit_rename();
                return true;
            }
            let calc = self.compute_view();
            if calc.searching {
                if let Some(&ai) = calc.filtered.first() {
                    if let Some(app) = self.apps.get(ai) {
                        launch_app(&app.launch_path, "");
                        self.closed = true;
                        return true;
                    }
                }
            }
            return false;
        }
        if self.rename.is_some() {
            return vk == VK_LEFT.0 || vk == VK_RIGHT.0 || vk == VK_UP.0 || vk == VK_DOWN.0;
        }
        if vk == VK_LEFT.0 {
            let calc = self.compute_view();
            if !calc.searching {
                let p = calc.page as isize;
                let target = if p == 0 {
                    calc.pages as isize - 1
                } else {
                    p - 1
                };
                self.goto_page(target);
                return true;
            }
            return false;
        }
        if vk == VK_RIGHT.0 {
            let calc = self.compute_view();
            if !calc.searching {
                self.goto_page(calc.page as isize + 1);
                return true;
            }
            return false;
        }
        if vk == VK_UP.0 || vk == VK_DOWN.0 {
            let calc = self.compute_view();
            let dy = if vk == VK_UP.0 { -56.0 } else { 56.0 };
            self.scroll_y = self.clamp_scroll_y(&calc.layout, self.scroll_y + dy);
            return true;
        }
        false
    }

    // --------------------------------------------------------------- painting
    fn build_tile<'a>(
        &'a self,
        geom: &TileGeom,
        label: String,
        launch_path: &str,
        hit: Hit,
        custom_badge: bool,
    ) -> TileView<'a> {
        let is_custom = custom_badge || launch_path.is_empty();
        let icon = if is_custom {
            None
        } else {
            self.icons.get(launch_path).and_then(|o| o.as_ref())
        };
        let fallback_letter = label
            .chars()
            .find(|c| !c.is_whitespace())
            .map(|c| c.to_uppercase().collect::<String>())
            .unwrap_or_else(|| "?".to_string());
        TileView {
            rect: geom.rect,
            icon_rect: geom.icon_rect,
            label_rect: geom.label_rect,
            label,
            kind: if is_custom {
                TileKind::CustomBadge
            } else {
                TileKind::App
            },
            icon,
            fallback_letter,
            fallback_palette: palette_index(launch_path),
            hovered: self.hover == hit,
            pressed: self.pressed == Some(hit),
        }
    }

    fn build_frame<'a>(&'a self, calc: &'a ViewCalc) -> RenderFrame<'a> {
        let l = &calc.layout;
        let lang = self.lang;

        let tiles: Vec<TileView<'a>> = l
            .tiles
            .iter()
            .filter_map(|g| {
                let ai = self.resolve_main_tile_app(g.item_index, calc)?;
                let app = self.apps.get(ai)?;
                Some(self.build_tile(
                    g,
                    app.name.clone(),
                    &app.launch_path,
                    Hit::TileMain(g.item_index),
                    false,
                ))
            })
            .collect();

        let app_target_tab = match &self.drag {
            Some(DragState::App(d)) if d.active => d.target_tab,
            _ => None,
        };
        let app_target_body =
            matches!(&self.drag, Some(DragState::App(d)) if d.active && d.target_body);
        let tab_insert_rect = match &self.drag {
            Some(DragState::Tab(d)) if d.active => layout_tab_insert_rect(l, d.insert_slot),
            _ => None,
        };

        let tab_group = if !l.tabs.is_empty() || l.tab_body.is_some() {
            let tab_tiles: Vec<TileView<'a>> = l
                .tab_tiles
                .iter()
                .filter_map(|g| {
                    let app = calc.tab_apps.get(g.item_index)?;
                    Some(self.build_tile(
                        g,
                        app.name.clone(),
                        &app.launch_path,
                        Hit::TabTile(g.item_index),
                        app.launch_path.is_empty(),
                    ))
                })
                .collect();
            let tabs: Vec<TabView> = l
                .tabs
                .iter()
                .map(|tg| {
                    let g = &self.prefs.active_page().groups[tg.index];
                    let editing = self.rename.as_ref().is_some_and(|r| r.group_id == g.id);
                    let label = if editing {
                        self.rename
                            .as_ref()
                            .map(|r| r.buffer.clone())
                            .unwrap_or_default()
                    } else {
                        g.name.clone()
                    };
                    TabView {
                        rect: tg.rect,
                        label,
                        active: tg.index == calc.active_group,
                        hovered: self.hover == Hit::Tab(tg.index),
                        has_match: calc.searching
                            && calc.matching_groups.get(tg.index).copied().unwrap_or(false),
                        editing,
                        edit_caret_visible: editing && self.caret_visible,
                        drop_target: app_target_tab == Some(tg.index),
                    }
                })
                .collect();
            Some(TabGroupView {
                tabs,
                add_btn: l.tab_add.unwrap_or_default(),
                add_hovered: self.hover == Hit::TabAdd,
                body_rect: l.tab_body.unwrap_or_default(),
                body_drop_target: app_target_body,
                tab_insert_rect,
                tiles: tab_tiles,
            })
        } else {
            None
        };

        let empty_text = if calc.searching {
            l.empty_state.map(|rect| TextBox {
                rect,
                text: lang.t("sm.no_results").to_string(),
            })
        } else {
            None
        };

        let dots: Vec<DotView> = l
            .dots
            .iter()
            .enumerate()
            .map(|(i, d)| DotView {
                cx: d.cx,
                cy: d.cy,
                radius: d.radius,
                active: i == calc.page,
                hovered: self.hover == Hit::Dot(i),
            })
            .collect();

        let quick_label = |kind: QuickLinkKind| -> String {
            match kind {
                QuickLinkKind::Documents => lang.t("sm.documents").to_string(),
                QuickLinkKind::Downloads => lang.t("sm.downloads").to_string(),
                QuickLinkKind::Music => lang.t("sm.music").to_string(),
                QuickLinkKind::Pictures => lang.t("sm.pictures").to_string(),
                QuickLinkKind::UserFolder => self.user_name.clone(),
                QuickLinkKind::ControlPanel => lang.t("dock.control_panel").to_string(),
                QuickLinkKind::Settings => lang.t("common.settings").to_string(),
                QuickLinkKind::Run => lang.t("dock.run").to_string(),
                QuickLinkKind::AllApps => lang.t("sm.all_apps").to_string(),
            }
        };

        let quick_links: Vec<QuickLinkView> = l
            .quick_links
            .iter()
            .map(|q| QuickLinkView {
                kind: q.kind,
                rect: q.rect,
                label: quick_label(q.kind),
                hovered: self.hover == Hit::Quick(q.kind),
                pressed: self.pressed == Some(Hit::Quick(q.kind)),
            })
            .collect();
        let all_apps_btn = AllAppsButtonView {
            rect: l.all_apps_btn,
            label: lang.t("sm.all_apps").to_string(),
            label_w: self.all_apps_label_w,
            hovered: self.hover == Hit::Quick(QuickLinkKind::AllApps),
            pressed: self.pressed == Some(Hit::Quick(QuickLinkKind::AllApps)),
        };
        let page_label = l.pager.text_rect.map(|rect| PageLabelView {
            rect,
            text: format!("{} {}", lang.t("sm.page_label"), calc.page + 1),
        });

        let power_menu = l.power_menu.as_ref().map(|pm| PowerMenuView {
            panel: pm.panel,
            items: pm
                .items
                .iter()
                .map(|(action, rect)| {
                    let label = match action {
                        PowerAction::SignOut => lang.t("power.sign_out"),
                        PowerAction::Lock => lang.t("power.lock"),
                        PowerAction::SwitchUser => lang.t("power.switch_user"),
                        PowerAction::ShutDown => lang.t("power.shut_down"),
                    };
                    PowerMenuItemView {
                        action: *action,
                        rect: *rect,
                        label: label.to_string(),
                        hovered: self.hover == Hit::PowerItem(*action),
                    }
                })
                .collect(),
        });

        let search_text_rect = Rect::new(
            l.search.left + 16.0 + 16.0 + 12.0,
            l.search.top,
            l.search.right - 16.0,
            l.search.bottom,
        );
        let open_t = self.open_spring.value.clamp(0.0, 1.0);

        let drag_ghost = match &self.drag {
            Some(DragState::App(d)) if d.active => {
                self.apps.get(d.app_idx).map(|app| DragGhostView {
                    x: d.x,
                    y: d.y,
                    label: app.name.clone(),
                    icon: self.icons.get(&app.launch_path).and_then(|o| o.as_ref()),
                    fallback_letter: app
                        .name
                        .chars()
                        .find(|c| !c.is_whitespace())
                        .map(|c| c.to_uppercase().collect::<String>())
                        .unwrap_or_else(|| "?".to_string()),
                    palette: palette_index(&app.launch_path),
                    is_tab: false,
                })
            }
            Some(DragState::Tab(d)) if d.active => Some(DragGhostView {
                x: d.x,
                y: d.y,
                label: d.label.clone(),
                icon: None,
                fallback_letter: String::new(),
                palette: 0,
                is_tab: true,
            }),
            _ => None,
        };

        RenderFrame {
            tokens: &self.tokens,
            lang,
            window_w: self.window_w,
            window_h: self.window_h,
            dpi: self.dpi,
            open_t,
            card: l.card,
            card_radius: self.card_radius,
            glass_opacity: self.menu_opacity,
            effective_blur: self.theme.blur_enabled,
            left_col: l.left_col,
            divider_x: l.divider_x,
            scroll_clip: l.scroll_viewport,
            scroll_y: calc.scroll_y,
            scrollbar: scroll_thumb(l, calc.scroll_y),
            tiles,
            tab_group,
            empty_text,
            pagination: PaginationView {
                show: l.show_pager,
                prev: l.pager.prev_rect,
                next: l.pager.next_rect,
                prev_hovered: self.hover == Hit::PrevPage,
                next_hovered: self.hover == Hit::NextPage,
                dots,
                page_label,
            },
            avatar_cx: l.avatar_cx,
            avatar_cy: l.avatar_cy,
            avatar_r: l.avatar_r,
            avatar_photo: self.avatar_photo.as_ref(),
            user_name: TextBox {
                rect: l.user_name,
                text: self.user_name.clone(),
            },
            search: SearchView {
                rect: l.search,
                icon_center: (l.search.left + 16.0 + 8.0, l.search.center_y()),
                text_rect: search_text_rect,
                query: self.query.clone(),
                placeholder: lang.t("sm.search_placeholder").to_string(),
                focused: self.search_focused,
                hovered: self.hover == Hit::Search,
                caret_visible: self.search_focused && self.caret_visible,
            },
            heading: TextBox {
                rect: l.heading,
                text: lang.t("sm.my_apps").to_string(),
            },
            quick_links,
            all_apps_btn,
            power: PowerButtonView {
                rect: l.power_rect,
                cx: l.power_cx,
                cy: l.power_cy,
                radius: l.power_radius(),
                hovered: self.hover == Hit::Power,
                pressed: self.pressed == Some(Hit::Power),
            },
            power_menu,
            drag_ghost,
            toast: self.toast_view(),
        }
    }

    fn render(&self) {
        let calc = self.compute_view();
        let frame = self.build_frame(&calc);
        render::render_start_menu(&self.surface, &frame);
    }
}

impl StartMenuLayout {
    fn power_radius(&self) -> f32 {
        self.power_rect.width() * 0.5
    }
}

fn palette_index(seed: &str) -> u8 {
    let sum: u32 = seed
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    (sum % 6) as u8
}

fn current_user_display_name() -> String {
    std::env::var("USERNAME")
        .ok()
        .map(|s| sanitize_start_menu_name(&s, 32))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "User".to_string())
}

/// Measured width (DIPs) of the localized "All apps" label at the button font.
fn measure_all_apps_label_w(surface: &GfxSurface, lang: UiLang) -> f32 {
    let text = lang.t("sm.all_apps");
    let fallback = text.chars().count() as f32 * 7.2;
    let width = surface
        .create_font_ex(
            ALL_APPS_FONT_SIZE,
            FontWeight::Medium,
            TextAlign::Leading,
            lang.is_rtl(),
        )
        .map(|font| surface.measure_text_width(text, &font))
        .unwrap_or(fallback);
    if width.is_finite() && width > 0.0 {
        width
    } else {
        fallback
    }
}

fn edge_cursor(edge: ResizeEdge) -> PCWSTR {
    match edge {
        ResizeEdge::Left | ResizeEdge::Right => IDC_SIZEWE,
        ResizeEdge::Top | ResizeEdge::Bottom => IDC_SIZENS,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => IDC_SIZENWSE,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => IDC_SIZENESW,
    }
}

unsafe fn cursor_dip(hwnd: HWND, dpi: f32) -> Option<(f32, f32)> {
    let mut pt = POINT::default();
    GetCursorPos(&mut pt).ok()?;
    let _ = ScreenToClient(hwnd, &mut pt);
    Some((pt.x as f32 * 96.0 / dpi, pt.y as f32 * 96.0 / dpi))
}

unsafe fn cursor_in_window(hwnd: HWND) -> bool {
    let mut pt = POINT::default();
    if GetCursorPos(&mut pt).is_err() {
        return false;
    }
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return false;
    }
    pt.x >= rect.left && pt.x < rect.right && pt.y >= rect.top && pt.y < rect.bottom
}

/// Thin accent insertion line for the dragged tab slot in `layout.tabs`.
fn layout_tab_insert_rect(layout: &StartMenuLayout, slot: usize) -> Option<Rect> {
    let tabs = &layout.tabs;
    if tabs.is_empty() {
        return None;
    }
    let rect = if slot < tabs.len() {
        tabs[slot].rect
    } else {
        tabs[tabs.len() - 1].rect
    };
    let x = if slot < tabs.len() {
        rect.left - 3.5
    } else {
        rect.right + 2.0
    };
    Some(Rect::xywh(x, rect.top + 2.0, 2.5, rect.height() - 4.0))
}

unsafe fn update_hover_from_cursor(st: &mut StartMenuState) -> bool {
    if let Some((x, y)) = cursor_dip(st.hwnd, st.dpi) {
        let changed = st.handle_pointer_move(x, y);
        if changed {
            st.render();
        }
        return changed;
    }
    false
}

unsafe extern "system" fn sm_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Option<LRESULT> {
        match msg {
            WM_MOUSEMOVE => {
                let resize_update = SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.resize_drag.is_some() {
                                return st.handle_resize_move();
                            }
                        }
                    }
                    None
                });
                if let Some(u) = resize_update {
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            u.x,
                            u.y,
                            u.w,
                            u.h,
                            SWP_NOACTIVATE | SWP_NOZORDER,
                        );
                    }
                    SM.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                st.sync_backdrops_at(u.x, u.y);
                                st.render();
                            }
                        }
                    });
                    return Some(LRESULT(0));
                }
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if !st.tracking_mouse {
                                let mut tme = TRACKMOUSEEVENT {
                                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: st.hwnd,
                                    dwHoverTime: 0,
                                };
                                let _ = TrackMouseEvent(&mut tme);
                                st.tracking_mouse = true;
                            }
                            if !CTX_POPUP_OPEN.load(Ordering::Acquire) {
                                update_hover_from_cursor(st);
                            }
                        }
                    }
                });
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.tracking_mouse = false;
                            if st.hover != Hit::None {
                                st.hover = Hit::None;
                                st.render();
                            }
                        }
                    }
                });
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let popup_open = CTX_POPUP_OPEN.load(Ordering::Acquire);
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if popup_open {
                                st.ctx_popup_inside_click = true;
                                st.swallow_click = true;
                            } else if !st.swallow_click {
                                if let Some((x, y)) = cursor_dip(st.hwnd, st.dpi) {
                                    st.handle_mouse_down(x, y);
                                    st.render();
                                }
                            }
                        }
                    }
                });
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let popup_open = CTX_POPUP_OPEN.load(Ordering::Acquire);
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if popup_open {
                                st.ctx_popup_inside_click = true;
                                st.swallow_click = false;
                            } else if st.swallow_click {
                                st.swallow_click = false;
                            } else if let Some((x, y)) = cursor_dip(st.hwnd, st.dpi) {
                                st.handle_mouse_up(x, y);
                                st.render();
                            }
                        }
                    }
                });
                Some(LRESULT(0))
            }
            WM_CAPTURECHANGED => {
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.pressed = None;
                            st.drag = None;
                            st.resize_drag = None;
                            st.render();
                        }
                    }
                });
                Some(LRESULT(0))
            }
            WM_RBUTTONDOWN => {
                let popup_open = CTX_POPUP_OPEN.load(Ordering::Acquire);
                let swallowed = SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if popup_open {
                                st.ctx_popup_inside_click = true;
                                st.swallow_click = true;
                                return true;
                            }
                            if st.swallow_click {
                                return true;
                            }
                        }
                    }
                    false
                });
                if swallowed {
                    Some(LRESULT(0))
                } else {
                    None
                }
            }
            WM_RBUTTONUP => {
                let popup_open = CTX_POPUP_OPEN.load(Ordering::Acquire);
                let swallowed = SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if popup_open {
                                st.ctx_popup_inside_click = true;
                                st.swallow_click = false;
                                return true;
                            }
                            if st.swallow_click {
                                st.swallow_click = false;
                                return true;
                            }
                            st.commit_rename();
                            st.ctx_popup_inside_click = false;
                        }
                    }
                    false
                });
                if swallowed {
                    return Some(LRESULT(0));
                }
                let request = SM.with(|c| {
                    if let Ok(g) = c.try_borrow() {
                        g.as_ref().and_then(|st| {
                            let (x, y) = cursor_dip(st.hwnd, st.dpi)?;
                            st.build_context_menu(x, y)
                                .map(|req| (req, st.theme.clone(), st.lang.is_rtl()))
                        })
                    } else {
                        None
                    }
                });
                if let Some((req, theme, rtl)) = request {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    struct CtxPopupGuard;
                    impl Drop for CtxPopupGuard {
                        fn drop(&mut self) {
                            CTX_POPUP_OPEN.store(false, Ordering::Release);
                        }
                    }
                    CTX_POPUP_OPEN.store(true, Ordering::Release);
                    let _popup_guard = CtxPopupGuard;
                    let choice = show_glass_popover_themed_rtl(
                        pt.x,
                        pt.y,
                        PopoverAnchor::BelowTopBar,
                        &theme,
                        rtl,
                        req.entries,
                    );
                    drop(_popup_guard);
                    SM.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                match choice {
                                    Some(id) => {
                                        st.ctx_popup_inside_click = false;
                                        force_foreground_window(st.hwnd);
                                        st.apply_context_menu_choice(req.target, id);
                                        st.render();
                                    }
                                    None => {
                                        let clicked_inside = st.ctx_popup_inside_click;
                                        st.ctx_popup_inside_click = false;
                                        let recent_outside = was_recently_dismissed_outside(400);
                                        let over_window = cursor_in_window(st.hwnd);
                                        if clicked_inside || (recent_outside && over_window) {
                                            if !clicked_inside {
                                                st.swallow_click = true;
                                            }
                                            st.pressed = None;
                                            st.hover = Hit::None;
                                            force_foreground_window(st.hwnd);
                                            st.render();
                                        } else if recent_outside {
                                            st.closed = true;
                                        } else {
                                            force_foreground_window(st.hwnd);
                                            st.render();
                                        }
                                    }
                                }
                            }
                        }
                    });
                }
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32 / 120.0;
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if let Some((x, y)) = cursor_dip(st.hwnd, st.dpi) {
                                st.handle_wheel(x, y, delta);
                                st.render();
                            }
                        }
                    }
                });
                Some(LRESULT(0))
            }
            WM_CHAR => {
                let changed = if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    SM.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                let ch = st.handle_char(ch);
                                if ch {
                                    st.render();
                                }
                                return ch;
                            }
                        }
                        false
                    })
                } else {
                    false
                };
                let _ = changed;
                Some(LRESULT(0))
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let handled = st.handle_key(vk);
                            if handled {
                                st.render();
                            }
                        }
                    }
                });
                Some(LRESULT(0))
            }
            WM_TIMER => {
                let id = wparam.0;
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if id == TIMER_TOAST_ID {
                                let _ = st.expire_toast_if_needed();
                                st.render();
                            } else if id == TIMER_ICONS_ID {
                                let _ = KillTimer(st.hwnd, TIMER_ICONS_ID);
                                st.schedule_icons();
                                st.render();
                            } else if id == TIMER_CARET_ID {
                                if st.rename.is_some() || st.search_focused {
                                    st.caret_visible = !st.caret_visible;
                                    st.render();
                                } else {
                                    let _ = KillTimer(st.hwnd, TIMER_CARET_ID);
                                }
                            }
                        }
                    }
                });
                Some(LRESULT(0))
            }
            WM_APP_SM_ICON_READY => {
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.icon_ready_posted.store(false, Ordering::Release);
                            if st.pull_ready_icons() {
                                st.render();
                            }
                            if st.has_pending_icons.load(Ordering::Acquire)
                                && !st.icon_ready_posted.swap(true, Ordering::AcqRel)
                            {
                                unsafe {
                                    let _ = PostMessageW(
                                        st.hwnd,
                                        WM_APP_SM_ICON_READY,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        }
                    }
                });
                Some(LRESULT(0))
            }
            WM_APP_SM_APPS_READY => {
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.sync_apps_from_cache() {
                                st.schedule_icons();
                                st.render();
                            }
                        }
                    }
                });
                Some(LRESULT(0))
            }
            WM_APP_SM_TOGGLE => {
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.commit_rename();
                            st.power_menu_open = false;
                            st.closed = true;
                            st.render();
                        }
                    }
                });
                Some(LRESULT(0))
            }
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                    SM.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                if !st.activated && !CTX_POPUP_OPEN.load(Ordering::Acquire) {
                                    st.closed = true;
                                }
                            }
                        }
                    });
                } else {
                    SM.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                st.activated = true;
                            }
                        }
                    });
                }
                DefWindowProcW(hwnd, msg, wparam, lparam);
                Some(LRESULT(0))
            }
            WM_KILLFOCUS => {
                if !CTX_POPUP_OPEN.load(Ordering::Acquire) {
                    SM.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                st.commit_rename();
                                if st.drag.take().is_some() {
                                    st.release_pointer();
                                }
                                st.closed = true;
                            }
                        }
                    });
                }
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.closed = true;
                        }
                    }
                });
                Some(LRESULT(0))
            }
            WM_SETCURSOR => {
                let edge = SM.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().and_then(|st| st.resize_edge_under_cursor()))
                });
                if let Some(edge) = edge {
                    unsafe {
                        if let Ok(cursor) = LoadCursorW(None, edge_cursor(edge)) {
                            SetCursor(cursor);
                        }
                    }
                    Some(LRESULT(1))
                } else {
                    None
                }
            }
            WM_NCHITTEST => Some(LRESULT(HTCLIENT as isize)),
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_CLOSE | WM_DESTROY => {
                SM.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.commit_rename();
                            st.closed = true;
                            st.destroyed = true;
                        }
                    }
                });
                Some(LRESULT(0))
            }
            _ => None,
        }
    }))
    .unwrap_or(None);

    match handled {
        Some(res) => res,
        None => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Shows the Liquid Glass Start Menu anchored above the Dock (8 DIP gap, centered on the Dock,
/// on the Dock's monitor). Falls back to centering on the cursor monitor when no anchor is given.
/// Blocks in its own modal message loop until closed/launched, then returns the shell outcome.
pub fn show_start_menu_themed(
    theme: &ThemeConfig,
    start_menu: &StartMenuConfig,
    lang: UiLang,
    anchor: Option<StartMenuAnchor>,
    below_hwnd: Option<HWND>,
) -> StartMenuResult {
    let empty = StartMenuResult {
        outcome: StartMenuOutcome::None,
        card_size: None,
    };
    if SM_OPEN.swap(true, Ordering::SeqCst) {
        return empty;
    }
    struct OpenGuard;
    impl Drop for OpenGuard {
        fn drop(&mut self) {
            SM_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _open_guard = OpenGuard;

    let tokens = DesignTokens::from_theme(theme);
    let dark_mode = tokens.dark;
    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return empty;
        };
        SM_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(sm_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellStartMenu"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let mon = monitor_from_cursor();
        let fallback_dpi = mon.dpi;
        let dpi;
        let w_px;
        let h_px;
        let x_px;
        let y_px;
        let window_w: f32;
        let window_h: f32;
        let configured_card_w = if start_menu.width.is_finite() {
            start_menu.width
        } else {
            CARD_W
        };
        let configured_card_h = if start_menu.height.is_finite() {
            start_menu.height
        } else {
            CARD_H
        };
        let (configured_card_w, configured_card_h) =
            clamp_card_size(configured_card_w, configured_card_h);
        if let Some(a) = anchor {
            dpi = if a.dpi.is_finite() && a.dpi >= 48.0 {
                a.dpi
            } else {
                fallback_dpi
            };
            let gap_px = (8.0 * dpi / 96.0).round() as i32;
            let work_w_dip = (a.work_right_px - a.work_left_px).max(1) as f32 * 96.0 / dpi;
            let avail_h_dip = (a.dock_top_px - gap_px - a.work_top_px).max(1) as f32 * 96.0 / dpi;
            let max_card_w = (work_w_dip - CARD_X * 2.0).max(1.0);
            let max_card_h = (avail_h_dip - CARD_Y).max(1.0);
            let card_w = configured_card_w
                .min(max_card_w)
                .max(MIN_CARD_W.min(max_card_w));
            let card_h = configured_card_h
                .min(max_card_h)
                .max(MIN_CARD_H.min(max_card_h));
            let (win_w, win_h) = window_size_for_card(card_w, card_h);
            w_px = (win_w * dpi / 96.0).round() as i32;
            h_px = (win_h * dpi / 96.0).round() as i32;
            window_w = win_w;
            window_h = win_h;
            let card_y_off_px = (CARD_Y * dpi / 96.0).round() as i32;
            let card_h_px = (card_h * dpi / 96.0).round() as i32;
            // Same gap as Dock popovers (PopoverAnchor::AboveDock = 8 DIP). The window's 8 DIP
            // bottom shadow margin ends exactly at the Dock's pill top, so it never overlaps it.
            let max_x = (a.work_right_px - w_px).max(a.work_left_px);
            x_px = (a.center_x_px - w_px / 2).clamp(a.work_left_px, max_x);
            let max_y = (a.work_bottom_px - h_px).max(a.work_top_px);
            y_px = (a.dock_top_px - gap_px - card_y_off_px - card_h_px).clamp(a.work_top_px, max_y);
        } else {
            dpi = fallback_dpi;
            let work = mon.work_rect;
            let work_w_dip = (work.right - work.left).max(1) as f32 * 96.0 / dpi;
            let work_h_dip = (work.bottom - work.top).max(1) as f32 * 96.0 / dpi;
            let max_card_w = (work_w_dip - CARD_X * 2.0).max(1.0);
            let max_card_h = (work_h_dip - CARD_Y - CARD_BOTTOM_MARGIN).max(1.0);
            let card_w = configured_card_w
                .min(max_card_w)
                .max(MIN_CARD_W.min(max_card_w));
            let card_h = configured_card_h
                .min(max_card_h)
                .max(MIN_CARD_H.min(max_card_h));
            let (win_w, win_h) = window_size_for_card(card_w, card_h);
            w_px = (win_w * dpi / 96.0).round() as i32;
            h_px = (win_h * dpi / 96.0).round() as i32;
            window_w = win_w;
            window_h = win_h;
            let work_w = (work.right - work.left).max(1);
            let work_h = (work.bottom - work.top).max(1);
            x_px = work.left + (work_w - w_px) / 2;
            y_px = work.top + (work_h - h_px) / 2;
        }
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellStartMenu"),
            w!("GlassShell Start Menu"),
            WS_POPUP,
            x_px,
            y_px,
            w_px,
            h_px,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) else {
            return empty;
        };

        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi) else {
            let _ = DestroyWindow(hwnd);
            return empty;
        };

        let avatar_photo = current_user_account_picture()
            .and_then(|(w, h, bgra)| surface.create_icon_bitmap(w, h, &bgra).ok());

        // Companion blur window: same Composition backdrop as the Dock pill on Win11,
        // falling back to the DWM acrylic blur window when Composition is unavailable.
        let taskbar_backdrop = if tokens.effects.blur_enabled {
            TaskbarBlurBackdrop::new()
        } else {
            None
        };
        let backdrop = if taskbar_backdrop.is_some() {
            None
        } else {
            GlassBackdropWindow::new_with_blur(dark_mode, tokens.effects.blur_enabled)
        };

        let (apps_rev, initial_apps) = get_cached_installed_apps_with_rev();
        let needs_scan = !is_installed_apps_cache_fresh()
            || initial_apps.is_empty()
            || is_apps_scan_in_progress();
        let loader_alive = Arc::new(AtomicBool::new(true));
        let prefs = StartMenuPrefs::load_or_create();
        let prev_hook_target = win_key_hook_target();

        let anim_on = tokens.motion.enabled;
        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        if anim_on {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }

        let all_apps_label_w = measure_all_apps_label_w(&surface, lang);
        let st = StartMenuState {
            hwnd,
            surface,
            backdrop,
            taskbar_backdrop,
            tokens,
            theme: theme.clone(),
            menu_opacity: start_menu.opacity.clamp(0.10, 0.98),
            card_radius: start_menu.corner_radius.clamp(0.0, 36.0),
            window_w,
            window_h,
            size_locked: start_menu.size_locked,
            resize_drag: None,
            resized: false,
            all_apps_label_w,
            lang,
            dpi,
            avatar_photo,
            tracking_mouse: false,
            apps: initial_apps,
            apps_rev,
            icons: HashMap::new(),
            queued_icons: Arc::new(Mutex::new(HashMap::new())),
            icon_gen: Arc::new(AtomicU64::new(0)),
            pending_icon_uploads: Arc::new(Mutex::new(Vec::new())),
            has_pending_icons: Arc::new(AtomicBool::new(false)),
            icon_ready_posted: Arc::new(AtomicBool::new(false)),
            loader_alive: Arc::clone(&loader_alive),
            prefs,
            user_name: current_user_display_name(),
            query: String::new(),
            search_focused: false,
            scroll_y: 0.0,
            hover: Hit::None,
            pressed: None,
            power_menu_open: false,
            rename: None,
            drag: None,
            toast: None,
            caret_visible: true,
            open_spring,
            animating: anim_on,
            last_frame: Instant::now(),
            activated: false,
            closed: false,
            destroyed: false,
            ctx_popup_inside_click: false,
            swallow_click: false,
            outcome: StartMenuOutcome::None,
            pending_power: None,
        };
        SM.with(|c| *c.borrow_mut() = Some(st));
        SM.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.schedule_icons();
                    st.sync_backdrops_at(x_px, y_px);
                    st.render();
                }
            }
        });
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);
        ACTIVE_MENU_HWND.store(hwnd.0 as isize, Ordering::Release);
        set_win_key_hook_target(hwnd.0 as isize, WM_APP_SM_TOGGLE);

        if needs_scan {
            request_apps_scan_notify(
                hwnd.0 as isize,
                WM_APP_SM_APPS_READY,
                Arc::clone(&loader_alive),
            );
        }

        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);
        let _ = SetWindowPos(
            hwnd,
            below_hwnd.unwrap_or(HWND_TOPMOST),
            x_px,
            y_px,
            w_px,
            h_px,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        SM.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(st) = g.as_mut() {
                    // Re-insert backdrops below the now z-ordered Start Menu window.
                    st.sync_backdrops_at(x_px, y_px);
                    st.last_frame = Instant::now();
                }
            }
        });

        let mut msg = MSG::default();
        loop {
            let closed = SM.with(|c| c.borrow().as_ref().map(|s| s.closed).unwrap_or(true));
            if closed {
                break;
            }
            let mut quit_received = false;
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    PostQuitMessage(msg.wParam.0 as i32);
                    quit_received = true;
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if quit_received {
                break;
            }
            let (closed_after, anim_after) = SM.with(|c| {
                c.borrow()
                    .as_ref()
                    .map(|s| (s.closed, s.animating))
                    .unwrap_or((true, false))
            });
            if closed_after {
                break;
            }
            if anim_after {
                let still_anim = SM.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return st.animating && !st.closed;
                        }
                    }
                    false
                });
                if still_anim {
                    glass_gfx::wait_for_vblank_or_fallback();
                }
            } else {
                let _ = WaitMessage();
            }
        }

        loader_alive.store(false, Ordering::Relaxed);
        ACTIVE_MENU_HWND.store(0, Ordering::Release);
        let (result, pending_power) = SM.with(|c| {
            if let Some(s) = c.borrow_mut().take() {
                let card_size = if s.resized {
                    Some((s.card_w().round(), s.card_h().round()))
                } else {
                    None
                };
                (
                    StartMenuResult {
                        outcome: s.outcome,
                        card_size,
                    },
                    s.pending_power,
                )
            } else {
                (empty, None)
            }
        });
        drop(_modal_guard);
        set_win_key_hook_target(prev_hook_target.0, prev_hook_target.1);
        if IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
        if let Ok(mut guard) = raw_icon_cache().lock() {
            guard.prune_expired();
        }
        glass_gfx::trim_gpu_memory();
        // Power actions run only after the menu surface/backdrop are fully torn down.
        if let Some(power) = pending_power {
            match power {
                PowerAction::SignOut => WinXAction::SignOut.execute(),
                PowerAction::Lock => WinXAction::LockScreen.execute(),
                PowerAction::SwitchUser => WinXAction::SwitchUser.execute(),
                PowerAction::ShutDown => WinXAction::Shutdown.execute(),
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_action_is_offered_only_for_real_launch_paths() {
        assert!(app_admin_allowed("C:\\Windows\\notepad.exe"));
        assert!(app_admin_allowed(
            "C:\\ProgramData\\Start Menu\\Notepad.lnk"
        ));
        assert!(!app_admin_allowed(""));
        assert!(!app_admin_allowed("   "));
        assert!(!app_admin_allowed(
            "shell:AppsFolder\\Microsoft.WindowsCalculator"
        ));
        assert!(!app_admin_allowed("https://example.com/app.exe"));
        assert!(!app_admin_allowed("steam://rungameid/123"));
    }
}
