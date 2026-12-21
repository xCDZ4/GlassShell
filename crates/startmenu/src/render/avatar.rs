//! Avatar painter for the Start Menu: the user's account photo cover-clipped in a circle
//! when available, otherwise the generic Windows 11 account icon (neutral token-gray disc
//! with a light head-and-shoulders silhouette). Chrome (shadow, ring) is token-based.

use windows::core::Result;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1EllipseGeometry, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
};

use glass_gfx::{color_with_alpha, DesignTokens, GfxSurface, IconBitmap};

fn rgb(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

/// Paints the generic Windows 11 account icon centered at `(cx, cy)` with radius `r`:
/// neutral token-gray disc, light head + shoulders silhouette clipped to the circle,
/// soft shadow and the same 2px chrome ring as the photo avatar.
pub fn draw_avatar(
    surface: &GfxSurface,
    tokens: &DesignTokens,
    cx: f32,
    cy: f32,
    r: f32,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.003 || r <= 1.0 {
        return;
    }
    let ctx = &surface.d2d_ctx;
    unsafe {
        // Soft drop shadow (matches `box-shadow: 0 10px 24px rgba(0,0,0,.45)`).
        for (dr, sh_a) in [(5.0, 0.16), (3.0, 0.16)] {
            if let Ok(b) = surface.get_or_create_brush(rgb(0.0, 0.0, 0.0, sh_a * a)) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy + 3.0 },
                        radiusX: r + dr,
                        radiusY: r + dr * 0.85,
                    },
                    &b,
                );
            }
        }

        // Circular clip layer.
        let ellipse = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        let Ok(mask): Result<ID2D1EllipseGeometry> =
            surface.d2d_factory.CreateEllipseGeometry(&ellipse)
        else {
            return;
        };
        let bounds = D2D_RECT_F {
            left: cx - r - 1.0,
            top: cy - r - 1.0,
            right: cx + r + 1.0,
            bottom: cy + r + 1.0,
        };
        let mut lp = D2D1_LAYER_PARAMETERS1 {
            contentBounds: bounds,
            geometricMask: std::mem::ManuallyDrop::new(Some(mask.into())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        ctx.PushLayer(&lp, None);

        // Neutral gray disc (token `muted` at half strength over the glass).
        if let Ok(b) = surface.get_or_create_brush(color_with_alpha(tokens.muted, 0.55 * a)) {
            ctx.FillRectangle(&bounds, &b);
        }
        // Light silhouette: head circle + shoulders dome (Windows 11 default picture).
        let sil = if tokens.dark {
            color_with_alpha(tokens.text, 0.92 * a)
        } else {
            rgb(1.0, 1.0, 1.0, 0.95 * a)
        };
        if let Ok(b) = surface.get_or_create_brush(sil) {
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: cx,
                        y: cy - r * 0.20,
                    },
                    radiusX: r * 0.30,
                    radiusY: r * 0.30,
                },
                &b,
            );
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: cx,
                        y: cy + r * 0.80,
                    },
                    radiusX: r * 0.52,
                    radiusY: r * 0.48,
                },
                &b,
            );
        }

        ctx.PopLayer();
        std::mem::ManuallyDrop::drop(&mut lp.geometricMask);

        // Chrome ring (2px, rgba(255,255,255,.22) in the HTML).
        if let Ok(b) = surface.get_or_create_brush(rgb(1.0, 1.0, 1.0, 0.22 * a)) {
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: r - 1.0,
                    radiusY: r - 1.0,
                },
                &b,
                2.0,
                None,
            );
        }
    }
}

/// Paints the user's account picture cover-clipped inside the circular avatar
/// (soft shadow + 2px chrome ring, same chrome as the vector fallback).
pub fn draw_avatar_photo(
    surface: &GfxSurface,
    photo: &IconBitmap,
    cx: f32,
    cy: f32,
    r: f32,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.003 || r <= 1.0 || photo.width == 0 || photo.height == 0 {
        return;
    }
    let ctx = &surface.d2d_ctx;
    unsafe {
        // Soft drop shadow (matches `box-shadow: 0 10px 24px rgba(0,0,0,.45)`).
        for (dr, sh_a) in [(5.0, 0.16), (3.0, 0.16)] {
            if let Ok(b) = surface.get_or_create_brush(rgb(0.0, 0.0, 0.0, sh_a * a)) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy + 3.0 },
                        radiusX: r + dr,
                        radiusY: r + dr * 0.85,
                    },
                    &b,
                );
            }
        }

        // Circular clip layer.
        let ellipse = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        let Ok(mask): Result<ID2D1EllipseGeometry> =
            surface.d2d_factory.CreateEllipseGeometry(&ellipse)
        else {
            return;
        };
        let bounds = D2D_RECT_F {
            left: cx - r - 1.0,
            top: cy - r - 1.0,
            right: cx + r + 1.0,
            bottom: cy + r + 1.0,
        };
        let mut lp = D2D1_LAYER_PARAMETERS1 {
            contentBounds: bounds,
            geometricMask: std::mem::ManuallyDrop::new(Some(mask.into())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        ctx.PushLayer(&lp, None);

        // Cover fit: scale = max(diam / w, diam / h), centered inside the circle.
        let scale = ((r * 2.0) / photo.width as f32).max((r * 2.0) / photo.height as f32);
        let dest_w = photo.width as f32 * scale;
        let dest_h = photo.height as f32 * scale;
        let dest = D2D_RECT_F {
            left: cx - dest_w * 0.5,
            top: cy - dest_h * 0.5,
            right: cx + dest_w * 0.5,
            bottom: cy + dest_h * 0.5,
        };
        let src = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: photo.width as f32,
            bottom: photo.height as f32,
        };
        ctx.DrawBitmap(
            &photo.bitmap,
            Some(&dest),
            a,
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            Some(&src),
            None,
        );

        ctx.PopLayer();
        std::mem::ManuallyDrop::drop(&mut lp.geometricMask);

        // Chrome ring (2px, rgba(255,255,255,.22) in the HTML).
        if let Ok(b) = surface.get_or_create_brush(rgb(1.0, 1.0, 1.0, 0.22 * a)) {
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: r - 1.0,
                    radiusY: r - 1.0,
                },
                &b,
                2.0,
                None,
            );
        }
    }
}
