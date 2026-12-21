//! Start Menu iconography: generated fallback tile badges and the quick-link vector icons
//! traced 1:1 from the reference HTML's inline SVGs (24-unit viewBox, stroke 1.4, round caps).

use crate::model::QuickLinkKind;
use crate::view::TileKind;
use windows::core::Result;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1GeometrySink, ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_SMALL, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;

use glass_gfx::{draw_vec_gear, FontWeight, GfxSurface, TextAlign};

// Stable path-geometry cache keys (namespace 0x534D_11xx = quick-link icons).
const QL_KEY_DOC: u64 = 0x534D_1101;
const QL_KEY_FOLD: u64 = 0x534D_1102;
const QL_KEY_DOWN: u64 = 0x534D_1103;
const QL_KEY_RIDGE: u64 = 0x534D_1104;
const QL_KEY_FOLDER: u64 = 0x534D_1105;
const QL_KEY_USERFOLDER: u64 = 0x534D_1106;
const QL_KEY_SHIELD: u64 = 0x534D_1107;
const PIN_KEY_BODY: u64 = 0x534D_1108;
const QL_KEY_MUSIC: u64 = 0x534D_1109;

fn rgb(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn stroke_round(surface: &GfxSurface) -> &ID2D1StrokeStyle {
    surface.round_stroke_style()
}

/// Gradient palettes for generated app initials (deterministic per app name).
pub const FALLBACK_PALETTES: [([f32; 3], [f32; 3]); 6] = [
    ([0.22, 0.58, 0.98], [0.10, 0.36, 0.84]),
    ([0.58, 0.38, 0.96], [0.36, 0.20, 0.78]),
    ([0.16, 0.76, 0.68], [0.08, 0.50, 0.56]),
    ([0.96, 0.44, 0.36], [0.78, 0.22, 0.28]),
    ([0.26, 0.78, 0.46], [0.12, 0.54, 0.30]),
    ([0.38, 0.48, 0.94], [0.22, 0.28, 0.72]),
];

pub(crate) fn d2d_rect(r: crate::model::Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

/// Draws the fallback app icon: soft shadow + gradient squircle + glass sheen + initial letter.
pub unsafe fn draw_fallback_badge(
    surface: &GfxSurface,
    rect: crate::model::Rect,
    kind: TileKind,
    letter: &str,
    palette: u8,
    alpha: f32,
) {
    let ctx = &surface.d2d_ctx;
    let badge = if kind == TileKind::CustomBadge {
        rect.inset(4.0, 4.0)
    } else {
        rect.inset(2.0, 2.0)
    };
    let radius = if kind == TileKind::CustomBadge {
        6.0
    } else {
        9.0
    };
    let w = badge.width().min(badge.height());

    // Soft under-shadow.
    if let Ok(b) = surface.get_or_create_brush(rgb(0.0, 0.0, 0.0, 0.28 * alpha)) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: badge.left + 0.3,
                    top: badge.top + 1.4,
                    right: badge.right - 0.3,
                    bottom: badge.bottom + 1.8,
                },
                radiusX: radius,
                radiusY: radius,
            },
            &b,
        );
    }

    let (top, bot) = if kind == TileKind::CustomBadge {
        ([0.31, 0.275, 0.898], [0.24, 0.20, 0.78]) // indigo #4f46e5 family
    } else {
        FALLBACK_PALETTES[(palette as usize) % FALLBACK_PALETTES.len()]
    };
    if let Ok(grad) = surface.get_or_create_vertical_gradient(
        rgb(top[0], top[1], top[2], alpha),
        rgb(bot[0], bot[1], bot[2], alpha),
        badge.top,
        badge.bottom,
    ) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: d2d_rect(badge),
                radiusX: radius,
                radiusY: radius,
            },
            &grad,
        );
    }
    // Top glass sheen (same language as the Dock squircles).
    if let Ok(sheen) = surface.get_or_create_vertical_gradient(
        rgb(1.0, 1.0, 1.0, 0.12 * alpha),
        rgb(1.0, 1.0, 1.0, 0.0),
        badge.top,
        badge.top + w * 0.46,
    ) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: badge.left + 1.0,
                    top: badge.top + 0.8,
                    right: badge.right - 1.0,
                    bottom: badge.top + w * 0.46,
                },
                radiusX: (radius - 0.8).max(2.0),
                radiusY: (radius - 0.8).max(2.0),
            },
            &sheen,
        );
    }
    // Custom badge keeps its faint white outline like `ICONS.customBadge`.
    if kind == TileKind::CustomBadge {
        if let Ok(b) = surface.get_or_create_brush(rgb(1.0, 1.0, 1.0, 0.28 * alpha)) {
            ctx.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: d2d_rect(badge),
                    radiusX: radius,
                    radiusY: radius,
                },
                &b,
                1.0,
                None,
            );
        }
    }

    if !letter.is_empty() {
        if let Ok(font) =
            surface.create_font_ex(16.0, FontWeight::SemiBold, TextAlign::Center, false)
        {
            if let Ok(b) = surface.get_or_create_brush(rgb(1.0, 1.0, 1.0, alpha)) {
                let wide: Vec<u16> = letter.encode_utf16().collect();
                ctx.DrawText(
                    &wide,
                    &font,
                    &d2d_rect(badge),
                    &b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }
}

/// Draws a cached path geometry in a unit square mapped to `(cx, cy, size)`,
/// where `size` is the FULL box width (unit ±1 = half box, like the 24-unit viewBox
/// mapped to a `size` DIP slot). Geometry is built once and reused at any position.
unsafe fn draw_unit_geometry(
    surface: &GfxSurface,
    key: u64,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    stroke_w: f32,
    fill: bool,
    build: impl FnOnce(&ID2D1GeometrySink) -> Result<()>,
) -> Result<()> {
    let geom = surface.get_or_create_path_geometry(key, build)?;
    let brush = surface.get_or_create_brush(color)?;
    let ctx = &surface.d2d_ctx;
    let mut prev = Matrix3x2::identity();
    unsafe {
        ctx.GetTransform(&mut prev);
        let s = (size * 0.5).max(0.001);
        let local = Matrix3x2 {
            M11: s,
            M12: 0.0,
            M21: 0.0,
            M22: s,
            M31: cx,
            M32: cy,
        };
        ctx.SetTransform(&(local * prev));
        if fill {
            ctx.FillGeometry(&geom, &brush, None);
        }
        if stroke_w > 0.0 {
            // Stroke width is transformed too: divide so the world stroke stays `stroke_w`.
            ctx.DrawGeometry(&geom, &brush, stroke_w / s, Some(stroke_round(surface)));
        }
        ctx.SetTransform(&prev);
    }
    Ok(())
}

unsafe fn unit_line(
    surface: &GfxSurface,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    size: f32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    stroke_w: f32,
) {
    let u = size * 0.5;
    unsafe {
        surface.d2d_ctx.DrawLine(
            D2D_POINT_2F {
                x: cx + x0 * u,
                y: cy + y0 * u,
            },
            D2D_POINT_2F {
                x: cx + x1 * u,
                y: cy + y1 * u,
            },
            brush,
            stroke_w,
            Some(stroke_round(surface)),
        );
    }
}

unsafe fn ellipse_stroke(
    surface: &GfxSurface,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    size: f32,
    ux: f32,
    uy: f32,
    ur: f32,
    stroke_w: f32,
) {
    let u = size * 0.5;
    unsafe {
        surface.d2d_ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx + ux * u,
                    y: cy + uy * u,
                },
                radiusX: ur * u,
                radiusY: ur * u,
            },
            brush,
            stroke_w,
            Some(stroke_round(surface)),
        );
    }
}

unsafe fn rr_stroke(
    surface: &GfxSurface,
    brush: &ID2D1SolidColorBrush,
    rect: D2D_RECT_F,
    radius: f32,
    stroke_w: f32,
) {
    unsafe {
        surface.d2d_ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            },
            brush,
            stroke_w,
            Some(stroke_round(surface)),
        );
    }
}

// Unit-space corner arc: 24-viewBox r=2 → 0.167 units.
fn arc(to: (f32, f32), cw: bool) -> D2D1_ARC_SEGMENT {
    D2D1_ARC_SEGMENT {
        point: D2D_POINT_2F { x: to.0, y: to.1 },
        size: D2D_SIZE_F {
            width: 0.167,
            height: 0.167,
        },
        rotationAngle: 0.0,
        sweepDirection: if cw {
            D2D1_SWEEP_DIRECTION_CLOCKWISE
        } else {
            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
        },
        arcSize: D2D1_ARC_SIZE_SMALL,
    }
}

/// Draws the quick-link glyph for `kind`, centered at `(cx, cy)` inside a `size` DIP box
/// (the 24-unit viewBox maps to the full box, so `size = 15` yields a 15 DIP glyph).
/// Trace of the reference HTML's inline SVGs (24-unit viewBox mapped to ±1 unit space,
/// scaled by `size * 0.5`; stroke stays 1.4 DIP real).
/// `shield_fill` knocks out the window outline behind the Run dialog's shield, exactly
/// like the HTML's `fill="#201822"`.
pub unsafe fn draw_quick_icon(
    surface: &GfxSurface,
    kind: QuickLinkKind,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    shield_fill: D2D1_COLOR_F,
) {
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    let stroke = 1.4_f32;
    unsafe {
        match kind {
            QuickLinkKind::Documents => {
                // Page with folded corner: M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z
                let _ = draw_unit_geometry(
                    surface,
                    QL_KEY_DOC,
                    cx,
                    cy,
                    size,
                    color,
                    stroke,
                    false,
                    |sink| {
                        sink.BeginFigure(
                            D2D_POINT_2F {
                                x: 0.167,
                                y: -0.833,
                            },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddLine(D2D_POINT_2F { x: -0.5, y: -0.833 });
                        sink.AddArc(&arc((-0.667, -0.667), false));
                        sink.AddLine(D2D_POINT_2F {
                            x: -0.667,
                            y: 0.667,
                        });
                        sink.AddArc(&arc((-0.5, 0.833), false));
                        sink.AddLine(D2D_POINT_2F { x: 0.5, y: 0.833 });
                        sink.AddArc(&arc((0.667, 0.667), false));
                        sink.AddLine(D2D_POINT_2F {
                            x: 0.667,
                            y: -0.333,
                        });
                        // `z` closes straight back to the fold start (14,2).
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        Ok(())
                    },
                );
                // Fold: polyline 14 2 14 8 20 8.
                let _ = draw_unit_geometry(
                    surface,
                    QL_KEY_FOLD,
                    cx,
                    cy,
                    size,
                    color,
                    stroke,
                    false,
                    |sink| {
                        sink.BeginFigure(
                            D2D_POINT_2F {
                                x: 0.167,
                                y: -0.833,
                            },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddLines(&[
                            D2D_POINT_2F {
                                x: 0.167,
                                y: -0.333,
                            },
                            D2D_POINT_2F {
                                x: 0.667,
                                y: -0.333,
                            },
                        ]);
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        Ok(())
                    },
                );
            }
            QuickLinkKind::Downloads => {
                let _ = draw_unit_geometry(
                    surface,
                    QL_KEY_DOWN,
                    cx,
                    cy,
                    size,
                    color,
                    stroke,
                    false,
                    |sink| {
                        // Arrow stem, chevron and tray line.
                        sink.BeginFigure(
                            D2D_POINT_2F { x: 0.0, y: -0.75 },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddLine(D2D_POINT_2F { x: 0.0, y: 0.25 });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        sink.BeginFigure(
                            D2D_POINT_2F {
                                x: -0.417,
                                y: -0.167,
                            },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddLines(&[
                            D2D_POINT_2F { x: 0.0, y: 0.25 },
                            D2D_POINT_2F {
                                x: 0.417,
                                y: -0.167,
                            },
                        ]);
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        sink.BeginFigure(
                            D2D_POINT_2F {
                                x: -0.583,
                                y: 0.583,
                            },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddLine(D2D_POINT_2F { x: 0.583, y: 0.583 });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        Ok(())
                    },
                );
            }
            QuickLinkKind::Music => {
                // Beamed note traced 1:1: M9 18V5l12-2v13 + circles (6,18) r3 / (18,16) r3.
                let _ = draw_unit_geometry(
                    surface,
                    QL_KEY_MUSIC,
                    cx,
                    cy,
                    size,
                    color,
                    stroke,
                    false,
                    |sink| {
                        sink.BeginFigure(
                            D2D_POINT_2F { x: -0.25, y: 0.5 },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddLines(&[
                            D2D_POINT_2F {
                                x: -0.25,
                                y: -0.583,
                            },
                            D2D_POINT_2F { x: 0.75, y: -0.75 },
                            D2D_POINT_2F { x: 0.75, y: 0.333 },
                        ]);
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        Ok(())
                    },
                );
                ellipse_stroke(surface, &brush, cx, cy, size, -0.5, 0.5, 0.25, stroke);
                ellipse_stroke(surface, &brush, cx, cy, size, 0.5, 0.333, 0.25, stroke);
            }
            QuickLinkKind::Pictures => {
                // Frame: rect x=3..21, y=4..20, rx 2.5 → unit rect.
                let u = size * 0.5;
                rr_stroke(
                    surface,
                    &brush,
                    D2D_RECT_F {
                        left: cx - 0.75 * u,
                        top: cy - 0.667 * u,
                        right: cx + 0.75 * u,
                        bottom: cy + 0.667 * u,
                    },
                    0.208 * u,
                    stroke,
                );
                // Sun dot: circle (8.5, 9) r 1.5.
                ellipse_stroke(surface, &brush, cx, cy, size, -0.292, -0.25, 0.125, stroke);
                // Mountain ridge: M21 15l-5-5L5 20.
                let _ = draw_unit_geometry(
                    surface,
                    QL_KEY_RIDGE,
                    cx,
                    cy,
                    size,
                    color,
                    stroke,
                    false,
                    |sink| {
                        sink.BeginFigure(
                            D2D_POINT_2F { x: 0.75, y: 0.25 },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddLines(&[
                            D2D_POINT_2F {
                                x: 0.333,
                                y: -0.167,
                            },
                            D2D_POINT_2F {
                                x: -0.583,
                                y: 0.667,
                            },
                        ]);
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        Ok(())
                    },
                );
            }
            QuickLinkKind::UserFolder => {
                let _ = draw_unit_geometry(
                    surface,
                    QL_KEY_USERFOLDER,
                    cx,
                    cy,
                    size,
                    color,
                    stroke,
                    false,
                    |sink| {
                        folder_outline(sink)?;
                        // Person shoulders: M11 17.5a3.5 3.5 0 0 1 7 0
                        sink.BeginFigure(
                            D2D_POINT_2F {
                                x: -0.083,
                                y: 0.458,
                            },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: D2D_POINT_2F { x: 0.583, y: 0.458 },
                            size: D2D_SIZE_F {
                                width: 0.292,
                                height: 0.292,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        Ok(())
                    },
                );
                // Person head: circle (14.5, 12) r 2.
                ellipse_stroke(surface, &brush, cx, cy, size, 0.208, 0.0, 0.167, stroke);
            }
            QuickLinkKind::ControlPanel => {
                // Two sliders with knobs: lines y=8/16 x=4..20, knobs (9,8) & (15,16) r 2.2.
                unit_line(
                    surface, &brush, cx, cy, size, -0.667, -0.333, -0.35, -0.333, stroke,
                );
                unit_line(
                    surface, &brush, cx, cy, size, -0.15, -0.333, 0.667, -0.333, stroke,
                );
                unit_line(
                    surface, &brush, cx, cy, size, -0.667, 0.333, 0.15, 0.333, stroke,
                );
                unit_line(
                    surface, &brush, cx, cy, size, 0.35, 0.333, 0.667, 0.333, stroke,
                );
                ellipse_stroke(surface, &brush, cx, cy, size, -0.25, -0.333, 0.183, stroke);
                ellipse_stroke(surface, &brush, cx, cy, size, 0.25, 0.333, 0.183, stroke);
            }
            QuickLinkKind::Settings => {
                let _ = draw_vec_gear(surface, cx, cy, size, color);
            }
            QuickLinkKind::Run => {
                // Terminal window: rect 3..19 × 4..17, rx 2, title line y=8.5.
                let u = size * 0.5;
                rr_stroke(
                    surface,
                    &brush,
                    D2D_RECT_F {
                        left: cx - 0.75 * u,
                        top: cy - 0.667 * u,
                        right: cx + 0.25 * u,
                        bottom: cy + 0.417 * u,
                    },
                    0.167 * u,
                    stroke,
                );
                unit_line(
                    surface, &brush, cx, cy, size, -0.75, -0.292, 0.25, -0.292, stroke,
                );
                // Shield (filled + outlined): M16 11.5l4.5 1.8v3.2c0 2.7-2 4.4-4.5 5.2c-2.5-.8-4.5-2.5-4.5-5.2v-3.2z
                if let Ok(fill_brush) = surface.get_or_create_brush(shield_fill) {
                    draw_shield(surface, cx, cy, size, Some(&fill_brush), None, stroke);
                }
                draw_shield(surface, cx, cy, size, None, Some(&brush), stroke);
            }
            QuickLinkKind::AllApps => {
                // Plain folder: same outline as UserFolder without the person.
                let _ = draw_unit_geometry(
                    surface,
                    QL_KEY_FOLDER,
                    cx,
                    cy,
                    size,
                    color,
                    stroke,
                    false,
                    |sink| {
                        folder_outline(sink)?;
                        Ok(())
                    },
                );
            }
        }
    }
}

unsafe fn draw_shield(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    fill: Option<&ID2D1SolidColorBrush>,
    stroke_brush: Option<&ID2D1SolidColorBrush>,
    stroke_w: f32,
) {
    unsafe {
        let geom = surface.get_or_create_path_geometry(QL_KEY_SHIELD, |sink| {
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: 0.333,
                    y: -0.042,
                },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            sink.AddLines(&[
                D2D_POINT_2F { x: 0.708, y: 0.108 },
                D2D_POINT_2F { x: 0.708, y: 0.375 },
            ]);
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { x: 0.708, y: 0.6 },
                point2: D2D_POINT_2F { x: 0.542, y: 0.742 },
                point3: D2D_POINT_2F { x: 0.333, y: 0.808 },
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { x: 0.125, y: 0.742 },
                point2: D2D_POINT_2F { x: -0.042, y: 0.6 },
                point3: D2D_POINT_2F {
                    x: -0.042,
                    y: 0.375,
                },
            });
            sink.AddLines(&[
                D2D_POINT_2F {
                    x: -0.042,
                    y: 0.108,
                },
                D2D_POINT_2F {
                    x: 0.333,
                    y: -0.042,
                },
            ]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            Ok(())
        });
        if let Ok(geom) = geom {
            let ctx = &surface.d2d_ctx;
            let mut prev = Matrix3x2::identity();
            ctx.GetTransform(&mut prev);
            let s = (size * 0.5).max(0.001);
            let local = Matrix3x2 {
                M11: s,
                M12: 0.0,
                M21: 0.0,
                M22: s,
                M31: cx,
                M32: cy,
            };
            ctx.SetTransform(&(local * prev));
            if let Some(f) = fill {
                ctx.FillGeometry(&geom, f, None);
            }
            if let Some(sb) = stroke_brush {
                ctx.DrawGeometry(&geom, sb, stroke_w / s, Some(stroke_round(surface)));
            }
            ctx.SetTransform(&prev);
        }
    }
}

/// Folder outline shared by UserFolder and AllApps:
/// `M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z`
fn folder_outline(sink: &ID2D1GeometrySink) -> Result<()> {
    unsafe {
        sink.BeginFigure(
            D2D_POINT_2F { x: 0.833, y: 0.583 },
            D2D1_FIGURE_BEGIN_HOLLOW,
        );
        sink.AddArc(&arc((0.667, 0.75), true));
        sink.AddLines(&[
            D2D_POINT_2F { x: -0.667, y: 0.75 },
            D2D_POINT_2F {
                x: -0.833,
                y: 0.583,
            },
            D2D_POINT_2F {
                x: -0.833,
                y: -0.583,
            },
            D2D_POINT_2F {
                x: -0.667,
                y: -0.75,
            },
            D2D_POINT_2F { x: -0.25, y: -0.75 },
            D2D_POINT_2F { x: 0.083, y: -0.5 },
            D2D_POINT_2F { x: 0.75, y: -0.5 },
            D2D_POINT_2F {
                x: 0.833,
                y: -0.333,
            },
        ]);
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    }
    Ok(())
}

/// Discrete pushpin marker for pinned tiles: filled head dot + tapered kite body.
/// Body drawn in unit space under a translate/scale transform (stable geometry cache key).
pub unsafe fn draw_vec_pin(surface: &GfxSurface, cx: f32, cy: f32, size: f32, color: D2D1_COLOR_F) {
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    unsafe {
        let ctx = &surface.d2d_ctx;
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx,
                    y: cy - size * 0.10,
                },
                radiusX: size * 0.17,
                radiusY: size * 0.17,
            },
            &brush,
        );
        if let Ok(geom) = surface.get_or_create_path_geometry(PIN_KEY_BODY, |sink| {
            sink.BeginFigure(D2D_POINT_2F { x: 0.0, y: -0.28 }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&[
                D2D_POINT_2F { x: 0.15, y: -0.05 },
                D2D_POINT_2F { x: 0.03, y: 0.20 },
                D2D_POINT_2F { x: 0.0, y: 0.42 },
                D2D_POINT_2F { x: -0.03, y: 0.20 },
                D2D_POINT_2F { x: -0.15, y: -0.05 },
            ]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            Ok(())
        }) {
            let mut prev = Matrix3x2::identity();
            ctx.GetTransform(&mut prev);
            let local = Matrix3x2 {
                M11: size,
                M12: 0.0,
                M21: 0.0,
                M22: size,
                M31: cx,
                M32: cy,
            };
            ctx.SetTransform(&(local * prev));
            ctx.FillGeometry(&geom, &brush, None);
            ctx.SetTransform(&prev);
        }
    }
}
