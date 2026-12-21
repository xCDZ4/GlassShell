//! Start Menu frontend renderer (pure painter).
//!
//! FRONTEND CONTRACT: this module only reads [`RenderFrame`] and paints it. It must not mutate
//! state, query the OS/filesystem, or invent geometry — all rectangles arrive pre-computed in
//! window DIPs. Visual material follows GlassShell's Liquid Glass tokens (same language as the
//! Dock): `draw_taskbar_glass` (same material as the Dock) + `draw_specular_rim` + `tokens` colors for dark/light/accent.
//! Geometry, hierarchy and sizes replicate `referencias/windows_11_start11_menu_replica.html`
//! 1:1; colors stay token-derived so dark/light/accent/high-contrast all work.

mod avatar;
mod icons;

use crate::model::{
    PowerAction, Rect, ALL_APPS_CHEVRON_SIZE, ALL_APPS_CHEVRON_W, ALL_APPS_FONT_SIZE, ALL_APPS_GAP,
};
use crate::view::*;
use glass_gfx::{
    color_with_alpha, draw_glass_surface, draw_specular_rim, draw_taskbar_glass,
    draw_vec_chevron_left, draw_vec_chevron_right, draw_vec_lock, draw_vec_power, draw_vec_refresh,
    draw_vec_search, draw_vec_sign_out, FontWeight, GfxSurface, GlassSurfaceLevel, TextAlign,
};
use windows::core::Result;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1GeometrySink, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT, D2D1_SWEEP_DIRECTION_CLOCKWISE,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;

fn d2d(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn rgb(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

/// Neutral white (dark) / black (light) interaction tint, adapted to the theme.
fn overlay(tokens: &glass_gfx::DesignTokens, white_a: f32, black_a: f32) -> D2D1_COLOR_F {
    if tokens.dark {
        rgb(1.0, 1.0, 1.0, white_a)
    } else {
        rgb(0.0, 0.0, 0.0, black_a)
    }
}

/// Blue-gray tab tint from the HTML `rgba(148,163,214,*`, hue kept, alpha per theme.
fn blue_gray(tokens: &glass_gfx::DesignTokens, a: f32) -> D2D1_COLOR_F {
    if tokens.dark {
        rgb(0.58, 0.64, 0.84, a)
    } else {
        rgb(0.45, 0.52, 0.75, a)
    }
}

unsafe fn fill_rr(surface: &GfxSurface, rect: Rect, radius: f32, color: D2D1_COLOR_F) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 || color.a <= 0.003 {
        return;
    }
    if let Ok(brush) = surface.get_or_create_brush(color) {
        let r = radius
            .clamp(0.0, rect.height() * 0.5)
            .clamp(0.0, rect.width() * 0.5);
        surface.d2d_ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: d2d(rect),
                radiusX: r,
                radiusY: r,
            },
            &brush,
        );
    }
}

unsafe fn stroke_rr(
    surface: &GfxSurface,
    rect: Rect,
    radius: f32,
    color: D2D1_COLOR_F,
    width: f32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 || color.a <= 0.003 {
        return;
    }
    if let Ok(brush) = surface.get_or_create_brush(color) {
        let r = radius
            .clamp(0.0, rect.height() * 0.5)
            .clamp(0.0, rect.width() * 0.5);
        surface.d2d_ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: d2d(rect),
                radiusX: r,
                radiusY: r,
            },
            &brush,
            width,
            None,
        );
    }
}

unsafe fn fill_ellipse(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    color: D2D1_COLOR_F,
) {
    if color.a <= 0.003 || rx <= 0.0 || ry <= 0.0 {
        return;
    }
    if let Ok(b) = surface.get_or_create_brush(color) {
        surface.d2d_ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: rx,
                radiusY: ry,
            },
            &b,
        );
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_text(
    surface: &GfxSurface,
    text: &str,
    rect: Rect,
    size: f32,
    weight: FontWeight,
    color: D2D1_COLOR_F,
    align: TextAlign,
    rtl: bool,
) {
    if text.is_empty() || color.a <= 0.003 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let Ok(font) = surface.create_font_ex(size, weight, align, rtl) else {
        return;
    };
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    let wide: Vec<u16> = text.encode_utf16().collect();
    surface.d2d_ctx.DrawText(
        &wide,
        &font,
        &d2d(rect),
        &brush,
        D2D1_DRAW_TEXT_OPTIONS_CLIP,
        DWRITE_MEASURING_MODE_NATURAL,
    );
}

unsafe fn draw_text_leading(
    surface: &GfxSurface,
    text: &str,
    rect: Rect,
    size: f32,
    weight: FontWeight,
    color: D2D1_COLOR_F,
    rtl: bool,
) {
    unsafe {
        draw_text(
            surface,
            text,
            rect,
            size,
            weight,
            color,
            TextAlign::Leading,
            rtl,
        );
    }
}

unsafe fn draw_text_centered(
    surface: &GfxSurface,
    text: &str,
    rect: Rect,
    size: f32,
    weight: FontWeight,
    color: D2D1_COLOR_F,
    rtl: bool,
) {
    unsafe {
        draw_text(
            surface,
            text,
            rect,
            size,
            weight,
            color,
            TextAlign::Center,
            rtl,
        );
    }
}

unsafe fn push_clip(surface: &GfxSurface, rect: Rect) {
    surface
        .d2d_ctx
        .PushAxisAlignedClip(&d2d(rect), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
}

unsafe fn pop_clip(surface: &GfxSurface) {
    surface.d2d_ctx.PopAxisAlignedClip();
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Scales the transform about a rect's center (`0.96` press feedback).
unsafe fn with_scale_about(surface: &GfxSurface, cx: f32, cy: f32, s: f32, draw: impl FnOnce()) {
    let ctx = &surface.d2d_ctx;
    let mut prev = Matrix3x2::identity();
    unsafe {
        ctx.GetTransform(&mut prev);
        let m = Matrix3x2 {
            M11: s,
            M12: 0.0,
            M21: 0.0,
            M22: s,
            M31: cx * (1.0 - s),
            M32: cy * (1.0 - s),
        };
        ctx.SetTransform(&(m * prev));
        draw();
        ctx.SetTransform(&prev);
    }
}

// ---------------------------------------------------------------------------
// Custom per-corner path geometry (active tab + group body share one continuous
// glass fill so there is no seam, no double-alpha patch and no junction line).
// ---------------------------------------------------------------------------

// Stable path-geometry cache keys (namespace 0x534D_12xx = tab group widget).
const KEY_TAB_FILL: u64 = 0x534D_1201;
const KEY_TAB_STROKE: u64 = 0x534D_1202;
const KEY_BODY_FILL: u64 = 0x534D_1203;
const KEY_BODY_STROKE: u64 = 0x534D_1204;

/// Quantizes a coordinate into 16 bits (0.5 DIP resolution) for cache keys.
fn q16(v: f32) -> u64 {
    ((v * 2.0).round() as i64).clamp(-32768, 32767) as u16 as u64
}

/// Position-quantized geometry key (path cache is a bounded LRU, safe to vary).
fn pk(base: u64, r: Rect, variant: u64) -> u64 {
    base ^ variant
        ^ q16(r.left)
        ^ (q16(r.top) << 16)
        ^ (q16(r.width()) << 32)
        ^ (q16(r.height()) << 48)
}

fn arc_seg(to: (f32, f32), radius: f32) -> D2D1_ARC_SEGMENT {
    D2D1_ARC_SEGMENT {
        point: D2D_POINT_2F { x: to.0, y: to.1 },
        size: D2D_SIZE_F {
            width: radius,
            height: radius,
        },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    }
}

/// Fills and/or strokes a cached path geometry (world coordinates).
unsafe fn fill_or_stroke_path(
    surface: &GfxSurface,
    key: u64,
    fill: Option<&ID2D1Brush>,
    stroke: Option<(&ID2D1Brush, f32)>,
    build: impl FnOnce(&ID2D1GeometrySink) -> Result<()>,
) {
    if let Ok(geom) = surface.get_or_create_path_geometry(key, build) {
        let ctx = &surface.d2d_ctx;
        unsafe {
            if let Some(b) = fill {
                ctx.FillGeometry(&geom, b, None);
            }
            if let Some((b, w)) = stroke {
                ctx.DrawGeometry(&geom, b, w, Some(round_stroke(surface)));
            }
        }
    }
}

fn round_stroke(surface: &GfxSurface) -> &ID2D1StrokeStyle {
    surface.round_stroke_style()
}

unsafe fn draw_tile(
    surface: &GfxSurface,
    tokens: &glass_gfx::DesignTokens,
    tile: &TileView<'_>,
    alpha: f32,
    rtl: bool,
) {
    let text_c = color_with_alpha(tokens.text, 0.92 * alpha);
    let cx = tile.rect.center_x();
    let cy = tile.rect.center_y();
    unsafe {
        with_scale_about(
            surface,
            cx,
            cy,
            if tile.pressed { 0.96 } else { 1.0 },
            || {
                // Hover translate(-1px) + bg, mirroring `.app-tile:hover/:active`.
                let dy = if tile.hovered && !tile.pressed {
                    -1.0
                } else {
                    0.0
                };
                let bg_rect = Rect::new(
                    tile.rect.left,
                    tile.rect.top + dy,
                    tile.rect.right,
                    tile.rect.bottom + dy,
                );
                if tile.hovered {
                    fill_rr(
                        surface,
                        bg_rect,
                        8.0,
                        if tile.pressed {
                            overlay(tokens, 0.12, 0.09)
                        } else {
                            overlay(tokens, 0.085, 0.05)
                        },
                    );
                    stroke_rr(surface, bg_rect, 8.0, overlay(tokens, 0.08, 0.08), 1.0);
                }
                let label_r = Rect::new(
                    tile.label_rect.left,
                    tile.label_rect.top + dy,
                    tile.label_rect.right,
                    tile.label_rect.bottom + dy,
                );
                let icon_r = Rect::new(
                    tile.icon_rect.left,
                    tile.icon_rect.top + dy,
                    tile.icon_rect.right,
                    tile.icon_rect.bottom + dy,
                );
                if tile.kind == TileKind::App {
                    if let Some(bmp) = tile.icon {
                        let src = D2D_RECT_F {
                            left: 0.0,
                            top: 0.0,
                            right: bmp.width as f32,
                            bottom: bmp.height as f32,
                        };
                        surface.d2d_ctx.DrawBitmap(
                            &bmp.bitmap,
                            Some(&d2d(icon_r)),
                            alpha,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            Some(&src),
                            None,
                        );
                    } else {
                        icons::draw_fallback_badge(
                            surface,
                            icon_r,
                            tile.kind,
                            &tile.fallback_letter,
                            tile.fallback_palette,
                            alpha,
                        );
                    }
                    draw_text_centered(
                        surface,
                        &tile.label,
                        label_r,
                        12.0,
                        FontWeight::Regular,
                        text_c,
                        rtl,
                    );
                } else {
                    icons::draw_fallback_badge(
                        surface,
                        icon_r,
                        tile.kind,
                        &tile.fallback_letter,
                        tile.fallback_palette,
                        alpha,
                    );
                    draw_text_centered(
                        surface,
                        &tile.label,
                        label_r,
                        12.0,
                        FontWeight::Regular,
                        text_c,
                        rtl,
                    );
                }
            },
        );
    }
}

unsafe fn draw_tab_group(
    surface: &GfxSurface,
    tokens: &glass_gfx::DesignTokens,
    tg: &TabGroupView<'_>,
    alpha: f32,
    rtl: bool,
) {
    let text_c = color_with_alpha(tokens.text, 0.95 * alpha);
    unsafe {
        let active = tg.tabs.iter().find(|t| t.active);
        let body = tg.body_rect;
        // Junction: where the active tab meets the body top edge (they are one piece).
        let (mut txs, mut txe) = (f32::INFINITY, f32::NEG_INFINITY);
        if let Some(at) = active {
            if (at.rect.bottom - body.top).abs() < 1.5
                && at.rect.right > body.left
                && at.rect.left < body.right
            {
                txs = at.rect.left.max(body.left);
                txe = at.rect.right.min(body.right);
            }
        }
        let junction = txs < txe;
        let flush_left = junction && txs <= body.left + 0.5;

        // ONE shared glass gradient spanning tab-top → body-bottom keeps the fill continuous
        // across the seam (same brush object, same gradient mapping).
        let span_top = active.map(|a| a.rect.top).unwrap_or(body.top).min(body.top);
        let grad = surface
            .get_or_create_vertical_gradient(
                color_with_alpha(tokens.seg_pill_top, alpha),
                color_with_alpha(tokens.pill_glass_bg, alpha),
                span_top,
                body.bottom,
            )
            .ok();
        let grad_brush: Option<ID2D1Brush> = grad.map(Into::into);
        let tint_c = blue_gray(tokens, 0.18 * alpha);
        let tint_brush = surface.get_or_create_brush(tint_c).ok();

        // ---- Body: per-corner path (top-left squared when the active tab is flush).
        let rb = 10.0_f32.min(body.height() * 0.5).min(body.width() * 0.5);
        let r_tl = if flush_left { 0.0 } else { rb };
        let (bx, by, bw, bh) = (body.left, body.top, body.width(), body.height());
        fill_or_stroke_path(
            surface,
            pk(KEY_BODY_FILL, body, r_tl as u64),
            grad_brush.as_ref(),
            None,
            |sink| {
                body_fill_path(sink, bx, by, bw, bh, r_tl, rb);
                Ok(())
            },
        );
        if let Some(tb) = &tint_brush {
            fill_or_stroke_path(
                surface,
                pk(KEY_BODY_FILL, body, r_tl as u64),
                Some(tb),
                None,
                |sink| {
                    body_fill_path(sink, bx, by, bw, bh, r_tl, rb);
                    Ok(())
                },
            );
        }
        // Body outline, open path: skips the top-edge span covered by the active tab so no
        // line ever appears in the junction.
        let stroke_c = overlay(tokens, 0.08, 0.08);
        let stroke_brush = surface
            .get_or_create_brush(color_with_alpha(stroke_c, alpha))
            .ok();
        if let Some(sb) = &stroke_brush {
            if !junction {
                fill_or_stroke_path(
                    surface,
                    pk(KEY_BODY_FILL, body, r_tl as u64),
                    None,
                    Some((sb, 1.0)),
                    |sink| {
                        body_fill_path(sink, bx, by, bw, bh, r_tl, rb);
                        Ok(())
                    },
                );
            } else {
                fill_or_stroke_path(
                    surface,
                    pk(
                        KEY_BODY_STROKE,
                        body,
                        ((flush_left as u64) << 1) | ((txe >= bx + bw - rb) as u64),
                    ),
                    None,
                    Some((sb, 1.0)),
                    |sink| {
                        body_junction_stroke_path(sink, bx, by, bw, bh, r_tl, rb, txs, txe);
                        Ok(())
                    },
                );
            }
        }

        // Dragged-app drop destination over the body: soft accent tint inside the body path
        // + 1.5px inner accent ring (junction-aware, so the fused edge stays seam-free).
        if tg.body_drop_target {
            if let Ok(ab) =
                surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.08 * alpha))
            {
                fill_or_stroke_path(
                    surface,
                    pk(KEY_BODY_FILL, body, r_tl as u64),
                    Some(&ab),
                    None,
                    |sink| {
                        body_fill_path(sink, bx, by, bw, bh, r_tl, rb);
                        Ok(())
                    },
                );
            }
            if let Ok(ab) =
                surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.85 * alpha))
            {
                let ib = body.inset(1.5, 1.5);
                let (ix, iy, iw, ih) = (ib.left, ib.top, ib.width(), ib.height());
                let irb = (rb - 1.5).max(2.0);
                let irtl = if r_tl > 0.5 {
                    (r_tl - 1.5).max(2.0)
                } else {
                    0.0
                };
                let key = pk(KEY_BODY_STROKE, ib, 0x10);
                if junction {
                    fill_or_stroke_path(surface, key, None, Some(((&ab).into(), 1.5)), |sink| {
                        body_junction_stroke_path(
                            sink,
                            ix,
                            iy,
                            iw,
                            ih,
                            irtl,
                            irb,
                            txs.max(ix),
                            txe.min(ix + iw),
                        );
                        Ok(())
                    });
                } else {
                    fill_or_stroke_path(surface, key, None, Some(((&ab).into(), 1.5)), |sink| {
                        body_fill_path(sink, ix, iy, iw, ih, irtl, irb);
                        Ok(())
                    });
                }
            }
        }

        // ---- Inactive tabs: pill radius 8 inset ~3px from the bottom of the shared rect
        // (hit geometry stays the full 30px rect; only the paint shrinks).
        for tab in &tg.tabs {
            if tab.active {
                continue;
            }
            let vp = Rect::new(
                tab.rect.left,
                tab.rect.top,
                tab.rect.right,
                tab.rect.bottom - 3.0,
            );
            let (bg, txt_c) = if tab.hovered {
                (
                    blue_gray(tokens, 0.32 * alpha),
                    color_with_alpha(tokens.text, 0.98 * alpha),
                )
            } else {
                (
                    blue_gray(tokens, 0.20 * alpha),
                    color_with_alpha(tokens.text, 0.82 * alpha),
                )
            };
            fill_rr(surface, vp, 8.0, bg);
            stroke_rr(surface, vp, 8.0, color_with_alpha(stroke_c, alpha), 1.0);
            if tab.has_match {
                stroke_rr(
                    surface,
                    vp,
                    8.0,
                    color_with_alpha(tokens.accent, 0.9 * alpha),
                    1.0,
                );
            }
            // Dragged-app drop destination: soft accent tint + 1.5px accent ring.
            if tab.drop_target {
                fill_rr(
                    surface,
                    vp,
                    8.0,
                    color_with_alpha(tokens.accent, 0.16 * alpha),
                );
                stroke_rr(
                    surface,
                    vp,
                    8.0,
                    color_with_alpha(tokens.accent, 0.9 * alpha),
                    1.5,
                );
            }
            let tr = Rect::new(vp.left + 4.0, vp.top, vp.right - 4.0, vp.bottom);
            if tab.editing {
                // Inline rename: left-aligned buffer inside a ~10px padding, live caret.
                let er = Rect::new(vp.left + 10.0, vp.top, vp.right - 10.0, vp.bottom);
                draw_tab_inline_edit(
                    surface,
                    er,
                    &tab.label,
                    FontWeight::Medium,
                    tab.edit_caret_visible,
                    alpha,
                    rtl,
                    txt_c,
                );
            } else if !tab.label.is_empty() {
                draw_text_centered(
                    surface,
                    &tab.label,
                    tr,
                    12.0,
                    FontWeight::Medium,
                    txt_c,
                    rtl,
                );
            }
        }

        // ---- Active tab: single-paint top-rounded path (radius 9 top, 0 bottom), same
        // composite fill as the body → tab + body read as one continuous piece.
        if let Some(tab) = active {
            let tab_r = tab.rect;
            let tw = tab_r.width();
            let th = tab_r.height();
            let r9 = 9.0_f32.min(th * 0.5).min(tw * 0.5);
            let (tx, ty) = (tab_r.left, tab_r.top);
            let tab_fill_key = pk(KEY_TAB_FILL, tab_r, 0);
            if let Some(gb) = &grad_brush {
                fill_or_stroke_path(surface, tab_fill_key, Some(gb), None, |sink| {
                    tab_fill_path(sink, tx, ty, tw, th, r9);
                    Ok(())
                });
            }
            if let Some(tb) = &tint_brush {
                fill_or_stroke_path(surface, tab_fill_key, Some(tb), None, |sink| {
                    tab_fill_path(sink, tx, ty, tw, th, r9);
                    Ok(())
                });
            }
            // Sheen at the union top (tab zone) — Liquid Glass catchlight.
            let sheen_a = if tokens.dark { 0.05 } else { 0.10 } * alpha;
            if sheen_a > 0.004 && !tokens.effects.high_contrast {
                if let Ok(sheen) = surface.get_or_create_vertical_gradient(
                    rgb(1.0, 1.0, 1.0, sheen_a),
                    rgb(1.0, 1.0, 1.0, 0.0),
                    ty + 0.8,
                    ty + (th * 0.9).min(18.0),
                ) {
                    let sb: ID2D1Brush = sheen.into();
                    fill_or_stroke_path(surface, tab_fill_key, Some(&sb), None, |sink| {
                        tab_fill_path(sink, tx, ty, tw, th, r9);
                        Ok(())
                    });
                }
            }
            if let Some(sb) = &stroke_brush {
                fill_or_stroke_path(
                    surface,
                    pk(KEY_TAB_STROKE, tab_r, 0),
                    None,
                    Some((sb, 1.0)),
                    |sink| {
                        tab_stroke_path(sink, tx, ty, tw, th, r9);
                        Ok(())
                    },
                );
            }
            if tab.has_match {
                if let Ok(ab) =
                    surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.9 * alpha))
                {
                    fill_or_stroke_path(
                        surface,
                        tab_fill_key,
                        None,
                        Some(((&ab).into(), 1.0)),
                        |sink| {
                            tab_fill_path(sink, tx, ty, tw, th, r9);
                            Ok(())
                        },
                    );
                }
            }
            // Dragged-app drop destination: soft accent tint + 1.5px accent ring on the tab path.
            if tab.drop_target {
                if let Ok(ab) =
                    surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.16 * alpha))
                {
                    fill_or_stroke_path(surface, tab_fill_key, Some(&ab), None, |sink| {
                        tab_fill_path(sink, tx, ty, tw, th, r9);
                        Ok(())
                    });
                }
                if let Ok(ab) =
                    surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.9 * alpha))
                {
                    fill_or_stroke_path(
                        surface,
                        pk(KEY_TAB_STROKE, tab_r, 1),
                        None,
                        Some(((&ab).into(), 1.5)),
                        |sink| {
                            tab_fill_path(sink, tx, ty, tw, th, r9);
                            Ok(())
                        },
                    );
                }
            }
            let tr = Rect::new(tx + 4.0, ty, tx + tw - 4.0, ty + th);
            if tab.editing {
                // Inline rename: keep the fused active-tab style, edit hint stays subtle.
                let er = Rect::new(tx + 10.0, ty, tx + tw - 10.0, ty + th);
                draw_tab_inline_edit(
                    surface,
                    er,
                    &tab.label,
                    FontWeight::SemiBold,
                    tab.edit_caret_visible,
                    alpha,
                    rtl,
                    text_c,
                );
            } else if !tab.label.is_empty() {
                draw_text_centered(
                    surface,
                    &tab.label,
                    tr,
                    12.0,
                    FontWeight::SemiBold,
                    text_c,
                    rtl,
                );
            }
        }

        // Tab-drag insertion line: 2.5px accent vertical bar with a soft glow halo.
        if let Some(ir) = tg.tab_insert_rect {
            let c = if tokens.accent.a > 0.003 {
                tokens.accent
            } else {
                tokens.text
            };
            fill_rr(
                surface,
                Rect::xywh(ir.center_x() - 4.0, ir.top - 2.0, 8.0, ir.height() + 4.0),
                4.0,
                color_with_alpha(c, 0.16 * alpha),
            );
            fill_rr(
                surface,
                Rect::xywh(ir.center_x() - 1.25, ir.top, 2.5, ir.height()),
                1.25,
                color_with_alpha(c, 0.9 * alpha),
            );
        }

        // "+" add button (24×24, radius 7).
        let add_a = if tg.add_hovered { 0.20 } else { 0.08 };
        fill_rr(
            surface,
            tg.add_btn,
            7.0,
            overlay(tokens, add_a, add_a * 0.8),
        );
        if tg.add_hovered {
            stroke_rr(surface, tg.add_btn, 7.0, overlay(tokens, 0.10, 0.10), 1.0);
        }
        draw_text_centered(
            surface,
            "+",
            tg.add_btn,
            15.0,
            FontWeight::Regular,
            color_with_alpha(tokens.text, 0.8 * alpha),
            rtl,
        );

        for tile in &tg.tiles {
            draw_tile(surface, tokens, tile, alpha, rtl);
        }
    }
}

/// Inline tab rename editor: left-aligned buffer with ~10px padding and a thin blinking
/// caret just past the measured text width. Empty buffer puts the caret at the start of the
/// text area. Never breaks the tab's glass fusion: paint only.
#[allow(clippy::too_many_arguments)]
unsafe fn draw_tab_inline_edit(
    surface: &GfxSurface,
    tr: Rect,
    label: &str,
    weight: FontWeight,
    caret_visible: bool,
    alpha: f32,
    rtl: bool,
    txt_c: D2D1_COLOR_F,
) {
    unsafe {
        if !label.is_empty() {
            draw_text_leading(surface, label, tr, 12.0, weight, txt_c, rtl);
        }
        if let Ok(font) = surface.create_font_ex(12.0, weight, TextAlign::Leading, rtl) {
            let w = surface
                .measure_text_width(label, &font)
                .min(tr.width().max(0.0));
            if caret_visible {
                let x = (tr.left + w + 0.5).min((tr.right - 1.5).max(tr.left));
                fill_rr(
                    surface,
                    Rect::xywh(x, tr.center_y() - 7.5, 1.5, 15.0),
                    0.75,
                    color_with_alpha(txt_c, 0.95 * alpha),
                );
            }
        }
    }
}

/// Closed body outline: radius `r_tl` top-left (0 when flush with the active tab),
/// `rb` elsewhere.
fn body_fill_path(sink: &ID2D1GeometrySink, x: f32, y: f32, w: f32, h: f32, r_tl: f32, rb: f32) {
    unsafe {
        sink.BeginFigure(D2D_POINT_2F { x: x + r_tl, y }, D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(D2D_POINT_2F { x: x + w - rb, y });
        sink.AddArc(&arc_seg((x + w, y + rb), rb));
        sink.AddLine(D2D_POINT_2F {
            x: x + w,
            y: y + h - rb,
        });
        sink.AddArc(&arc_seg((x + w - rb, y + h), rb));
        sink.AddLine(D2D_POINT_2F {
            x: x + rb,
            y: y + h,
        });
        sink.AddArc(&arc_seg((x, y + h - rb), rb));
        sink.AddLine(D2D_POINT_2F { x, y: y + r_tl });
        if r_tl > 0.5 {
            sink.AddArc(&arc_seg((x + r_tl, y), r_tl));
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    }
}

/// Open body outline that skips the top-edge span `[txs, txe]` covered by the active tab.
#[allow(clippy::too_many_arguments)]
fn body_junction_stroke_path(
    sink: &ID2D1GeometrySink,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r_tl: f32,
    rb: f32,
    txs: f32,
    txe: f32,
) {
    let arc_start = x + w - rb;
    let sx = txe.min(arc_start);
    unsafe {
        sink.BeginFigure(D2D_POINT_2F { x: sx, y }, D2D1_FIGURE_BEGIN_HOLLOW);
        if (sx - arc_start).abs() > 0.25 {
            sink.AddLine(D2D_POINT_2F { x: arc_start, y });
        }
        sink.AddArc(&arc_seg((x + w, y + rb), rb));
        sink.AddLine(D2D_POINT_2F {
            x: x + w,
            y: y + h - rb,
        });
        sink.AddArc(&arc_seg((x + w - rb, y + h), rb));
        sink.AddLine(D2D_POINT_2F {
            x: x + rb,
            y: y + h,
        });
        sink.AddArc(&arc_seg((x, y + h - rb), rb));
        sink.AddLine(D2D_POINT_2F { x, y: y + r_tl });
        if r_tl > 0.5 {
            sink.AddArc(&arc_seg((x + r_tl, y), r_tl));
        }
        if txs > x + r_tl + 0.25 {
            sink.AddLine(D2D_POINT_2F { x: txs, y });
        }
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
    }
}

/// Closed active-tab shape: top corners radius `r9`, bottom corners square (it fuses with the
/// body along its bottom edge).
fn tab_fill_path(sink: &ID2D1GeometrySink, x: f32, y: f32, w: f32, h: f32, r9: f32) {
    unsafe {
        sink.BeginFigure(D2D_POINT_2F { x: x + r9, y }, D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(D2D_POINT_2F { x: x + w - r9, y });
        sink.AddArc(&arc_seg((x + w, y + r9), r9));
        sink.AddLine(D2D_POINT_2F { x: x + w, y: y + h });
        sink.AddLine(D2D_POINT_2F { x, y: y + h });
        sink.AddLine(D2D_POINT_2F { x, y: y + r9 });
        sink.AddArc(&arc_seg((x + r9, y), r9));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    }
}

/// Open active-tab outline: sides + top only (no line at the body junction).
fn tab_stroke_path(sink: &ID2D1GeometrySink, x: f32, y: f32, w: f32, h: f32, r9: f32) {
    unsafe {
        sink.BeginFigure(D2D_POINT_2F { x, y: y + h }, D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLine(D2D_POINT_2F { x, y: y + r9 });
        sink.AddArc(&arc_seg((x + r9, y), r9));
        sink.AddLine(D2D_POINT_2F { x: x + w - r9, y });
        sink.AddArc(&arc_seg((x + w, y + r9), r9));
        sink.AddLine(D2D_POINT_2F { x: x + w, y: y + h });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
    }
}

unsafe fn draw_all_apps_btn(
    surface: &GfxSurface,
    tokens: &glass_gfx::DesignTokens,
    btn: &AllAppsButtonView,
    alpha: f32,
    rtl: bool,
) {
    unsafe {
        if btn.hovered {
            fill_rr(
                surface,
                btn.rect,
                8.0,
                if btn.pressed {
                    overlay(tokens, 0.12, 0.09)
                } else {
                    overlay(tokens, 0.08, 0.05)
                },
            );
        }
        let a = if btn.pressed {
            0.7
        } else if btn.hovered {
            0.96
        } else {
            0.82
        };
        let txt_c = color_with_alpha(tokens.text, a * alpha);
        // Center the measured label+chevron group inside the (possibly clamped)
        // rect so the hover pill stays symmetric around the content.
        let content_w = btn.label_w.max(0.0) + ALL_APPS_GAP + ALL_APPS_CHEVRON_W;
        let group_left = btn.rect.center_x() - content_w * 0.5;
        let (label_left, label_right) = if rtl {
            (
                group_left + ALL_APPS_CHEVRON_W + ALL_APPS_GAP,
                group_left + ALL_APPS_CHEVRON_W + ALL_APPS_GAP + btn.label_w,
            )
        } else {
            (group_left, group_left + btn.label_w)
        };
        let chevron_cx = if rtl {
            group_left + ALL_APPS_CHEVRON_W * 0.5
        } else {
            group_left + btn.label_w + ALL_APPS_GAP + ALL_APPS_CHEVRON_W * 0.5
        };
        let _ = if rtl {
            draw_vec_chevron_left(
                surface,
                chevron_cx,
                btn.rect.center_y(),
                ALL_APPS_CHEVRON_SIZE,
                color_with_alpha(tokens.text, a * alpha),
            )
        } else {
            draw_vec_chevron_right(
                surface,
                chevron_cx,
                btn.rect.center_y(),
                ALL_APPS_CHEVRON_SIZE,
                color_with_alpha(tokens.text, a * alpha),
            )
        };
        let tr = Rect::new(label_left, btn.rect.top, label_right, btn.rect.bottom);
        draw_text(
            surface,
            &btn.label,
            tr,
            ALL_APPS_FONT_SIZE,
            FontWeight::Medium,
            txt_c,
            TextAlign::Center,
            rtl,
        );
    }
}

unsafe fn draw_quick_link(
    surface: &GfxSurface,
    tokens: &glass_gfx::DesignTokens,
    ql: &QuickLinkView,
    alpha: f32,
    rtl: bool,
) {
    unsafe {
        if ql.hovered {
            fill_rr(
                surface,
                ql.rect,
                8.0,
                if ql.pressed {
                    overlay(tokens, 0.14, 0.10)
                } else {
                    overlay(tokens, 0.09, 0.055)
                },
            );
            stroke_rr(surface, ql.rect, 8.0, overlay(tokens, 0.06, 0.06), 1.0);
        }
        let icon_c = color_with_alpha(tokens.text, 0.9 * alpha);
        icons::draw_quick_icon(
            surface,
            ql.kind,
            ql.rect.left + 20.0,
            ql.rect.center_y(),
            15.0,
            icon_c,
            {
                // Knock-out fill matching the surrounding glass (like fill="#201822").
                let pb = tokens.popover_bg;
                rgb(pb.r, pb.g, pb.b, 1.0)
            },
        );
        let lr = Rect::new(
            ql.rect.left + 40.0,
            ql.rect.top,
            ql.rect.right - 8.0,
            ql.rect.bottom,
        );
        draw_text_leading(
            surface,
            &ql.label,
            lr,
            13.0,
            FontWeight::Regular,
            color_with_alpha(tokens.text, 0.9 * alpha),
            rtl,
        );
    }
}

unsafe fn draw_power_menu(
    surface: &GfxSurface,
    tokens: &glass_gfx::DesignTokens,
    pm: &PowerMenuView,
    alpha: f32,
    rtl: bool,
) {
    unsafe {
        draw_glass_surface(
            surface,
            d2d(pm.panel),
            12.0,
            GlassSurfaceLevel::Floating,
            tokens,
            alpha,
        );
        draw_specular_rim(surface, d2d(pm.panel), 12.0, tokens, alpha);
        for item in &pm.items {
            if item.hovered {
                fill_rr(surface, item.rect, 8.0, overlay(tokens, 0.14, 0.08));
            }
            let icon_c = if item.hovered {
                color_with_alpha(tokens.text, alpha)
            } else {
                color_with_alpha(tokens.text, 0.85 * alpha)
            };
            let icon = match item.action {
                PowerAction::SignOut => draw_vec_sign_out(
                    surface,
                    item.rect.left + 18.0,
                    item.rect.center_y(),
                    13.0,
                    icon_c,
                ),
                PowerAction::Lock => draw_vec_lock(
                    surface,
                    item.rect.left + 18.0,
                    item.rect.center_y(),
                    13.0,
                    icon_c,
                ),
                PowerAction::SwitchUser => draw_vec_refresh(
                    surface,
                    item.rect.left + 18.0,
                    item.rect.center_y(),
                    13.0,
                    icon_c,
                    0.0,
                ),
                PowerAction::ShutDown => draw_vec_power(
                    surface,
                    item.rect.left + 18.0,
                    item.rect.center_y(),
                    13.0,
                    icon_c,
                ),
            };
            let _ = icon;
            let lr = Rect::new(
                item.rect.left + 32.0,
                item.rect.top,
                item.rect.right - 8.0,
                item.rect.bottom,
            );
            draw_text_leading(
                surface,
                &item.label,
                lr,
                13.0,
                FontWeight::Regular,
                color_with_alpha(tokens.text, 0.92 * alpha),
                rtl,
            );
        }
    }
}

/// Floating drag ghost, centered on the cursor with a slight upward offset so it never
/// covers the pointer. App drags paint only icon + label (no box); tab drags paint a pill.
/// Paint only.
unsafe fn draw_drag_ghost(
    surface: &GfxSurface,
    tokens: &glass_gfx::DesignTokens,
    g: &DragGhostView<'_>,
    window_w: f32,
    window_h: f32,
    rtl: bool,
) {
    let a = 0.92;
    let (bg, border_c, txt_c) = if tokens.dark {
        (
            rgb(0.10, 0.09, 0.12, 0.90 * a),
            rgb(1.0, 1.0, 1.0, 0.18 * a),
            rgb(1.0, 1.0, 1.0, 0.95 * a),
        )
    } else {
        (
            rgb(1.0, 1.0, 1.0, 0.82 * a),
            rgb(0.0, 0.0, 0.0, 0.12 * a),
            color_with_alpha(tokens.text, 0.95 * a),
        )
    };
    unsafe {
        let (w, h, radius) = if g.is_tab {
            let mut tw = 40.0;
            if !g.label.is_empty() {
                if let Ok(font) =
                    surface.create_font_ex(12.0, FontWeight::Medium, TextAlign::Leading, rtl)
                {
                    tw = (surface.measure_text_width(&g.label, &font) + 20.0).max(40.0);
                }
            }
            (tw, 26.0, 8.0)
        } else {
            (76.0, 88.0, 12.0)
        };
        // Slight up-center offset so the cursor stays visible below the ghost.
        let left = (g.x - w * 0.5).clamp(4.0, (window_w - w - 4.0).max(4.0));
        let top = (g.y - h * 0.5 - 14.0).clamp(4.0, (window_h - h - 4.0).max(4.0));
        let rect = Rect::xywh(left, top, w, h);
        if g.is_tab {
            // Soft drop shadow.
            fill_rr(
                surface,
                Rect::xywh(rect.left + 1.0, rect.top + 3.0, w, h),
                radius,
                rgb(0.0, 0.0, 0.0, 0.22 * a),
            );
            fill_rr(surface, rect, radius, bg);
            stroke_rr(surface, rect, radius, border_c, 1.0);
        }
        if g.is_tab {
            if !g.label.is_empty() {
                draw_text_centered(
                    surface,
                    &g.label,
                    rect,
                    12.0,
                    FontWeight::Medium,
                    txt_c,
                    rtl,
                );
            }
        } else {
            let icon_r = Rect::xywh(rect.center_x() - 19.0, rect.top + 10.0, 38.0, 38.0);
            if let Some(bmp) = g.icon {
                let src = D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: bmp.width as f32,
                    bottom: bmp.height as f32,
                };
                surface.d2d_ctx.DrawBitmap(
                    &bmp.bitmap,
                    Some(&d2d(icon_r)),
                    a,
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    Some(&src),
                    None,
                );
            } else {
                icons::draw_fallback_badge(
                    surface,
                    icon_r,
                    TileKind::App,
                    &g.fallback_letter,
                    g.palette,
                    a,
                );
            }
            let lr = Rect::new(
                rect.left + 4.0,
                rect.top + 52.0,
                rect.right - 4.0,
                rect.bottom - 4.0,
            );
            draw_text_centered(surface, &g.label, lr, 11.5, FontWeight::Regular, txt_c, rtl);
        }
    }
}

/// Paints the complete Start Menu frame. Called on the UI thread inside a frame guard.
pub fn render_start_menu(surface: &GfxSurface, f: &RenderFrame<'_>) {
    debug_assert!(
        f.scroll_y >= -0.5,
        "scroll_y must be clamped by the backend"
    );
    let frame = surface.begin_frame_guard();
    unsafe {
        let alpha = f.open_t.clamp(0.0, 1.0);
        if alpha <= 0.003 {
            let _ = frame.finish_immediate(surface);
            return;
        }
        let ctx = &surface.d2d_ctx;
        // Entrance: fade + scale 0.97→1 about the window center.
        let s = 0.97 + 0.03 * ease_out_cubic(alpha);
        let mut prev = Matrix3x2::identity();
        ctx.GetTransform(&mut prev);
        if (s - 1.0).abs() > 0.0005 {
            let ccx = f.window_w * 0.5;
            let ccy = f.window_h * 0.5;
            let m = Matrix3x2 {
                M11: s,
                M12: 0.0,
                M21: 0.0,
                M22: s,
                M31: ccx * (1.0 - s),
                M32: ccy * (1.0 - s),
            };
            ctx.SetTransform(&(m * prev));
        }
        draw_all(surface, f, alpha);
        ctx.SetTransform(&prev);
    }
    let _ = frame.finish_immediate(surface);
}

unsafe fn draw_all(surface: &GfxSurface, f: &RenderFrame<'_>, alpha: f32) {
    let tokens = f.tokens;
    let rtl = f.lang.is_rtl();
    let text_c = color_with_alpha(tokens.text, 0.95 * alpha);
    let muted_c = color_with_alpha(tokens.muted, 0.85 * alpha);

    unsafe {
        // ---- Card (same taskbar glass material as the Dock)
        let _ = draw_taskbar_glass(
            surface,
            d2d(f.card),
            f.card_radius,
            tokens,
            f.glass_opacity,
            f.effective_blur,
            tokens.dark,
            alpha,
        );
        // Right column divider only (tint removed; card glass covers the wash).
        let div_w = (96.0 / f.dpi.max(48.0)).clamp(0.7, 1.5);
        let div = Rect::xywh(
            f.divider_x - div_w * 0.5,
            f.left_col.top + 1.0,
            div_w,
            f.left_col.height() - 2.0,
        );
        fill_rr(
            surface,
            div,
            0.0,
            color_with_alpha(tokens.divider, 0.7 * alpha),
        );

        // ---- Search pill (40px, radius 20)
        fill_rr(
            surface,
            f.search.rect,
            20.0,
            if tokens.dark {
                rgb(0.024, 0.024, 0.024, 0.94 * alpha)
            } else {
                color_with_alpha(tokens.surface_elevated, 0.92 * alpha)
            },
        );
        stroke_rr(
            surface,
            f.search.rect,
            20.0,
            if f.search.focused {
                color_with_alpha(tokens.focus_ring, alpha)
            } else if f.search.hovered {
                color_with_alpha(tokens.border, 1.2 * alpha)
            } else {
                color_with_alpha(tokens.border, 0.6 * alpha)
            },
            1.0,
        );
        if f.search.focused {
            // Outer glow ring: `box-shadow: 0 0 0 2px rgba(96,165,250,.22)`.
            stroke_rr(
                surface,
                f.search.rect.inset(-2.0, -2.0),
                22.0,
                color_with_alpha(tokens.focus_ring, 0.25 * alpha),
                2.0,
            );
        }
        let _ = draw_vec_search(
            surface,
            f.search.icon_center.0,
            f.search.icon_center.1,
            16.0,
            color_with_alpha(tokens.muted, 0.9 * alpha),
        );
        let (search_txt, search_col) = if f.search.query.is_empty() {
            (f.search.placeholder.as_str(), muted_c)
        } else {
            (f.search.query.as_str(), text_c)
        };
        let sr = Rect::new(
            f.search.text_rect.left,
            f.search.rect.top + 2.0,
            f.search.text_rect.right,
            f.search.rect.bottom - 2.0,
        );
        draw_text_leading(
            surface,
            search_txt,
            sr,
            13.5,
            FontWeight::Regular,
            search_col,
            rtl,
        );
        if f.search.focused && f.search.caret_visible {
            if let Ok(font) =
                surface.create_font_ex(13.5, FontWeight::Regular, TextAlign::Leading, rtl)
            {
                let x = if f.search.query.is_empty() {
                    sr.left + 1.0
                } else {
                    (sr.left + surface.measure_text_width(&f.search.query, &font) + 1.0)
                        .min(sr.right)
                };
                fill_rr(
                    surface,
                    Rect::xywh(x, sr.top + 10.0, 1.2, sr.height() - 20.0),
                    0.6,
                    text_c,
                );
            }
        }

        // ---- Heading + right-aligned "All apps" button on the same line
        draw_text_leading(
            surface,
            &f.heading.text,
            f.heading.rect,
            15.0,
            FontWeight::SemiBold,
            text_c,
            rtl,
        );
        draw_all_apps_btn(surface, tokens, &f.all_apps_btn, alpha, rtl);

        // ---- Scrollable content (main grid + tab groups), clean clip only
        push_clip(surface, f.scroll_clip);
        for tile in &f.tiles {
            draw_tile(surface, tokens, tile, alpha, rtl);
        }
        if let Some(tg) = &f.tab_group {
            draw_tab_group(surface, tokens, tg, alpha, rtl);
        }
        if let Some(et) = &f.empty_text {
            // Centered, wrapped hint (limit layout width to ~300 DIP when the rect is wider).
            let w = et.rect.width().min(300.0);
            let er = Rect::xywh(
                et.rect.center_x() - w * 0.5,
                et.rect.top,
                w,
                et.rect.height(),
            );
            draw_text_centered(
                surface,
                &et.text,
                er,
                13.0,
                FontWeight::Regular,
                color_with_alpha(tokens.muted, 0.85 * alpha),
                rtl,
            );
        }
        pop_clip(surface);

        // ---- Scrollbar (overlay, stays in its reserved gutter)
        if let Some((track, thumb)) = f.scrollbar {
            fill_rr(surface, track, 3.0, overlay(tokens, 0.03, 0.04));
            fill_rr(surface, thumb, 3.0, overlay(tokens, 0.24, 0.30));
        }

        // ---- Pagination
        if f.pagination.show {
            for (rect, hovered) in [
                (f.pagination.prev, f.pagination.prev_hovered),
                (f.pagination.next, f.pagination.next_hovered),
            ] {
                if hovered {
                    fill_rr(surface, rect, 6.0, overlay(tokens, 0.08, 0.06));
                }
            }
            let pager_col = color_with_alpha(tokens.text, 0.55 * alpha);
            let _ = draw_vec_chevron_left(
                surface,
                f.pagination.prev.center_x(),
                f.pagination.prev.center_y(),
                14.0,
                if f.pagination.prev_hovered {
                    text_c
                } else {
                    pager_col
                },
            );
            let _ = draw_vec_chevron_right(
                surface,
                f.pagination.next.center_x(),
                f.pagination.next.center_y(),
                14.0,
                if f.pagination.next_hovered {
                    text_c
                } else {
                    pager_col
                },
            );
            if let Some(lbl) = &f.pagination.page_label {
                // Compact pager: centered "Page N" instead of dots.
                draw_text_centered(
                    surface,
                    &lbl.text,
                    lbl.rect,
                    12.5,
                    FontWeight::Medium,
                    color_with_alpha(tokens.text, 0.88 * alpha),
                    rtl,
                );
            } else {
                for dot in &f.pagination.dots {
                    let core = if dot.active {
                        color_with_alpha(tokens.text, alpha)
                    } else if dot.hovered {
                        color_with_alpha(tokens.text, 0.7 * alpha)
                    } else {
                        color_with_alpha(tokens.text, 0.36 * alpha)
                    };
                    if dot.active {
                        // Soft glow: `box-shadow: 0 0 8px rgba(255,255,255,.45)`.
                        fill_ellipse(
                            surface,
                            dot.cx,
                            dot.cy,
                            dot.radius * 2.6,
                            dot.radius * 2.6,
                            color_with_alpha(tokens.text, 0.14 * alpha),
                        );
                    }
                    fill_ellipse(surface, dot.cx, dot.cy, dot.radius, dot.radius, core);
                }
            }
        }

        // ---- Avatar (real photo when available, vector replica otherwise) + user name
        if let Some(bmp) = f.avatar_photo {
            avatar::draw_avatar_photo(surface, bmp, f.avatar_cx, f.avatar_cy, f.avatar_r, alpha);
        } else {
            avatar::draw_avatar(surface, tokens, f.avatar_cx, f.avatar_cy, f.avatar_r, alpha);
        }
        draw_text_centered(
            surface,
            &f.user_name.text,
            f.user_name.rect,
            23.0,
            FontWeight::Regular,
            color_with_alpha(tokens.text, 0.96 * alpha),
            rtl,
        );

        // ---- Quick links (8 rows, 15px icons)
        for ql in &f.quick_links {
            draw_quick_link(surface, tokens, ql, alpha, rtl);
        }

        // ---- Power button
        if f.power.hovered {
            fill_ellipse(
                surface,
                f.power.rect.center_x(),
                f.power.rect.center_y(),
                f.power.radius,
                f.power.radius,
                color_with_alpha(
                    tokens.danger,
                    if f.power.pressed { 0.30 } else { 0.22 } * alpha,
                ),
            );
            if let Ok(b) = surface.get_or_create_brush(color_with_alpha(tokens.danger, 0.5 * alpha))
            {
                surface.d2d_ctx.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: f.power.rect.center_x(),
                            y: f.power.rect.center_y(),
                        },
                        radiusX: f.power.radius,
                        radiusY: f.power.radius,
                    },
                    &b,
                    1.0,
                    None,
                );
            }
        }
        let power_icon_c = if f.power.hovered {
            rgb(0.996, 0.79, 0.79, alpha)
        } else {
            color_with_alpha(tokens.text, 0.88 * alpha)
        };
        let _ = draw_vec_power(surface, f.power.cx, f.power.cy, 21.0, power_icon_c);

        // ---- Power menu popover
        if let Some(pm) = &f.power_menu {
            draw_power_menu(surface, tokens, pm, alpha, rtl);
        }

        // ---- Drag ghost (topmost, outside the scroll clip)
        if let Some(g) = &f.drag_ghost {
            draw_drag_ghost(surface, tokens, g, f.window_w, f.window_h, rtl);
        }

        // ---- Toast (glass pill)
        if let Some(t) = &f.toast {
            let rect = Rect::new(
                t.rect.left,
                t.rect.top + t.offset_y,
                t.rect.right,
                t.rect.bottom + t.offset_y,
            );
            draw_glass_surface(
                surface,
                d2d(rect),
                rect.height() * 0.5,
                GlassSurfaceLevel::Floating,
                tokens,
                t.alpha,
            );
            draw_text_centered(
                surface,
                &t.text,
                rect,
                13.0,
                FontWeight::Regular,
                color_with_alpha(tokens.text, t.alpha),
                rtl,
            );
        }
    }
}
