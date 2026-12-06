use crate::apps::IconBitmap;
use crate::config::{AppConfig, GlassMaterial, GlassPalette, GlassQuality, TaskbarStyle};
use crate::win32::*;
use std::ffi::c_void;

#[derive(Clone, Copy, PartialEq)]
pub struct GlassAppearance {
    pub material: GlassMaterial,
    pub quality: GlassQuality,
    pub see_through: f32,
    pub rim_glow: f32,
}

impl GlassAppearance {
    pub fn from_cfg(cfg: &AppConfig) -> Self {
        Self {
            material: cfg.material,
            quality: cfg.glass_quality,
            see_through: cfg.glass_see_through,
            rim_glow: cfg.glass_rim_glow,
        }
    }
}

pub fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

pub struct GpPathGuard(pub *mut GpPath);
impl Drop for GpPathGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { (gdip().delete_path)(self.0) };
        }
    }
}

pub struct GpBrushGuard(pub *mut GpBrush);
impl Drop for GpBrushGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { (gdip().delete_brush)(self.0) };
        }
    }
}

pub struct GpPenGuard(pub *mut GpPen);
impl Drop for GpPenGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { (gdip().delete_pen)(self.0) };
        }
    }
}

pub struct GpFontGuard {
    pub family: *mut GpFontFamily,
    pub font: *mut GpFont,
    pub fmt: *mut GpStringFormat,
}

impl Drop for GpFontGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.fmt.is_null() {
                (gdip().delete_string_format)(self.fmt);
            }
            if !self.font.is_null() {
                (gdip().delete_font)(self.font);
            }
            if !self.family.is_null() {
                (gdip().delete_font_family)(self.family);
            }
        }
    }
}

impl GpFontGuard {
    pub unsafe fn new(
        family_name: &str,
        size_px: f32,
        bold: bool,
        h_align: i32,
        v_align: i32,
        ellipsis: bool,
    ) -> Self {
        let mut family: *mut GpFontFamily = std::ptr::null_mut();
        let wname = to_wide(family_name);
        if (gdip().create_font_family)(wname.as_ptr(), std::ptr::null_mut(), &mut family) != 0 {
            let fallback = to_wide("Segoe UI");
            (gdip().create_font_family)(fallback.as_ptr(), std::ptr::null_mut(), &mut family);
        }
        let mut font: *mut GpFont = std::ptr::null_mut();
        if !family.is_null() {
            let style = if bold { FONT_STYLE_BOLD } else { FONT_STYLE_REGULAR };
            (gdip().create_font)(family, size_px, style, UNIT_PIXEL, &mut font);
        }
        let mut fmt: *mut GpStringFormat = std::ptr::null_mut();
        (gdip().create_string_format)(STRING_FORMAT_FLAGS_NO_WRAP, 0, &mut fmt);
        if !fmt.is_null() {
            (gdip().set_string_format_align)(fmt, h_align);
            (gdip().set_string_format_line_align)(fmt, v_align);
            if ellipsis {
                (gdip().set_string_format_trimming)(fmt, STRING_TRIMMING_ELLIPSIS_CHARACTER);
            }
        }
        Self { family, font, fmt }
    }
}

pub unsafe fn create_round_rect_path(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
) -> Option<GpPathGuard> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    let r = radius.clamp(0.0, (w.min(h)) * 0.5);
    let mut path: *mut GpPath = std::ptr::null_mut();
    if (gdip().create_path)(FILL_MODE_WINDING, &mut path) != 0 || path.is_null() {
        return None;
    }
    if r <= 0.5 {
        (gdip().add_path_line)(path, x, y, x + w, y);
        (gdip().add_path_line)(path, x + w, y, x + w, y + h);
        (gdip().add_path_line)(path, x + w, y + h, x, y + h);
        (gdip().close_path_figure)(path);
    } else {
        let d = r * 2.0;
        (gdip().add_path_arc)(path, x, y, d, d, 180.0, 90.0);
        (gdip().add_path_arc)(path, x + w - d, y, d, d, 270.0, 90.0);
        (gdip().add_path_arc)(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        (gdip().add_path_arc)(path, x, y + h - d, d, d, 90.0, 90.0);
        (gdip().close_path_figure)(path);
    }
    Some(GpPathGuard(path))
}

pub unsafe fn fill_round_rect(
    gfx: *mut GpGraphics,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    color: u32,
) {
    if let Some(path) = create_round_rect_path(x, y, w, h, r) {
        let mut brush: *mut GpSolidFill = std::ptr::null_mut();
        if (gdip().create_solid_fill)(color, &mut brush) == 0 && !brush.is_null() {
            let _g = GpBrushGuard(brush);
            (gdip().fill_path)(gfx, brush, path.0);
        }
    }
}

pub unsafe fn draw_round_rect(
    gfx: *mut GpGraphics,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    color: u32,
    stroke_w: f32,
) {
    if let Some(path) = create_round_rect_path(x, y, w, h, r) {
        let mut pen: *mut GpPen = std::ptr::null_mut();
        if (gdip().create_pen1)(color, stroke_w, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
            let _p = GpPenGuard(pen);
            (gdip().draw_path)(gfx, pen, path.0);
        }
    }
}

pub unsafe fn draw_text(
    gfx: *mut GpGraphics,
    text: &str,
    font: &GpFontGuard,
    rect: RectF,
    color: u32,
) {
    if font.font.is_null() || font.fmt.is_null() || text.is_empty() {
        return;
    }
    let mut brush: *mut GpSolidFill = std::ptr::null_mut();
    if (gdip().create_solid_fill)(color, &mut brush) == 0 && !brush.is_null() {
        let _b = GpBrushGuard(brush);
        let wtext = to_wide(text);
        (gdip().draw_string)(
            gfx,
            wtext.as_ptr(),
            -1,
            font.font,
            &rect,
            font.fmt,
            brush,
        );
    }
}

pub unsafe fn measure_text_width(gfx: *mut GpGraphics, text: &str, font: &GpFontGuard) -> f32 {
    if font.font.is_null() || font.fmt.is_null() || text.is_empty() {
        return 0.0;
    }
    let wtext = to_wide(text);
    let layout = RectF {
        X: 0.0,
        Y: 0.0,
        Width: 2000.0,
        Height: 200.0,
    };
    let mut bounds = RectF::default();
    (gdip().measure_string)(
        gfx,
        wtext.as_ptr(),
        -1,
        font.font,
        &layout,
        font.fmt,
        &mut bounds,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    bounds.Width
}

/// Renders the multi-layer Apple-style Liquid Glass capsule (ambient shadow + translucent glass fill
/// + curved specular top sheen + inner dark groove + Fresnel specular rim).
pub unsafe fn draw_liquid_glass_pill(
    gfx: *mut GpGraphics,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    palette: &GlassPalette,
    scale: f32,
    draw_shadow: bool,
) {
    if w <= 2.0 || h <= 2.0 {
        return;
    }

    // 1. Multi-step soft ambient drop shadow
    if draw_shadow {
        let steps = [
            (10.0 * scale, 5.0 * scale, argb(10, 0, 0, 0)),
            (7.5 * scale, 4.0 * scale, argb(14, 0, 0, 0)),
            (5.0 * scale, 3.0 * scale, argb(18, 0, 0, 0)),
            (3.0 * scale, 2.0 * scale, argb(22, 0, 0, 0)),
            (1.5 * scale, 1.0 * scale, argb(26, 0, 0, 0)),
        ];
        for (spread, dy, col) in steps {
            fill_round_rect(
                gfx,
                x - spread,
                y - spread * 0.45 + dy,
                w + spread * 2.0,
                h + spread * 1.45,
                radius + spread,
                col,
            );
        }
    }

    let Some(pill_path) = create_round_rect_path(x, y, w, h, radius) else {
        return;
    };

    // 2. Translucent vertical liquid glass body gradient
    let body_rect = RectF {
        X: x,
        Y: y,
        Width: w,
        Height: h,
    };
    let mut body_brush: *mut GpLineGradient = std::ptr::null_mut();
    if (gdip().create_line_brush_rect)(
        &body_rect,
        palette.fill_top,
        palette.fill_bottom,
        LINEAR_GRADIENT_VERTICAL,
        WRAP_MODE_TILE_FLIP_XY,
        &mut body_brush,
    ) == 0
        && !body_brush.is_null()
    {
        let _b = GpBrushGuard(body_brush);
        (gdip().fill_path)(gfx, body_brush, pill_path.0);
    }

    // 3. Curved specular top sheen clipped inside the pill
    (gdip().set_clip_path)(gfx, pill_path.0, COMBINE_MODE_REPLACE);
    let sheen_h = (h * 0.48).max(8.0);
    let sheen_rect = RectF {
        X: x,
        Y: y,
        Width: w,
        Height: sheen_h,
    };
    let mut sheen_brush: *mut GpLineGradient = std::ptr::null_mut();
    if (gdip().create_line_brush_rect)(
        &sheen_rect,
        palette.sheen_top,
        argb(0, 255, 255, 255),
        LINEAR_GRADIENT_VERTICAL,
        WRAP_MODE_TILE_FLIP_XY,
        &mut sheen_brush,
    ) == 0
        && !sheen_brush.is_null()
    {
        let _sb = GpBrushGuard(sheen_brush);
        (gdip().fill_rect)(gfx, sheen_brush, x, y, w, sheen_h);
    }

    // Bottom subtle caustic inner bounce glow
    let bounce_h = (h * 0.22).max(5.0);
    let bounce_y = y + h - bounce_h;
    let bounce_rect = RectF {
        X: x,
        Y: bounce_y,
        Width: w,
        Height: bounce_h,
    };
    let mut bounce_brush: *mut GpLineGradient = std::ptr::null_mut();
    if (gdip().create_line_brush_rect)(
        &bounce_rect,
        argb(0, 255, 255, 255),
        argb(26, 220, 240, 255),
        LINEAR_GRADIENT_VERTICAL,
        WRAP_MODE_TILE_FLIP_XY,
        &mut bounce_brush,
    ) == 0
        && !bounce_brush.is_null()
    {
        let _bb = GpBrushGuard(bounce_brush);
        (gdip().fill_rect)(gfx, bounce_brush, x, bounce_y, w, bounce_h);
    }
    (gdip().reset_clip)(gfx);

    // 4. Crisp 1px inner dark groove right beneath the rim for optical depth
    draw_round_rect(
        gfx,
        x + 1.2 * scale,
        y + 1.2 * scale,
        w - 2.4 * scale,
        h - 2.4 * scale,
        (radius - 1.2 * scale).max(1.0),
        palette.inner_dark,
        1.0 * scale,
    );

    // 5. Multi-stop Fresnel specular outer rim highlight
    let mut rim_brush: *mut GpLineGradient = std::ptr::null_mut();
    if (gdip().create_line_brush_rect_angle)(
        &body_rect,
        palette.rim_top,
        palette.rim_bottom,
        90.0,
        FALSE,
        WRAP_MODE_TILE_FLIP_XY,
        &mut rim_brush,
    ) == 0
        && !rim_brush.is_null()
    {
        let _rb = GpBrushGuard(rim_brush);
        let colors = [
            palette.rim_top,
            palette.rim_mid,
            palette.rim_mid,
            palette.rim_bottom,
        ];
        let positions = [0.0f32, 0.28, 0.72, 1.0];
        (gdip().set_line_preset_blend)(rim_brush, colors.as_ptr(), positions.as_ptr(), 4);
        let mut rim_pen: *mut GpPen = std::ptr::null_mut();
        if (gdip().create_pen2)(rim_brush, 1.35 * scale, UNIT_PIXEL, &mut rim_pen) == 0
            && !rim_pen.is_null()
        {
            let _rp = GpPenGuard(rim_pen);
            (gdip().draw_path)(gfx, rim_pen, pill_path.0);
        }
    }
}

#[derive(Clone, PartialEq)]
struct BgCacheKey {
    w: i32,
    h: i32,
    px: i32,
    py: i32,
    pw: i32,
    ph: i32,
    radius_tenths: i32,
    material: GlassMaterial,
    quality: GlassQuality,
    see_through_pct: u8,
    rim_glow_pct: u8,
    style: TaskbarStyle,
    extra_pill: Option<(i32, i32, i32, i32, i32)>,
}

#[inline]
fn hash_noise(x: i32, y: i32) -> f32 {
    let mut n = (x.wrapping_mul(374761393)) ^ (y.wrapping_mul(668265263));
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    let bits = (n ^ (n >> 16)) as u32;
    (bits & 0xFFFF) as f32 * (1.0 / 65535.0)
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn sd_round_rect_grad(fx: f32, fy: f32, r: RectF, rad: f32) -> (f32, f32, f32) {
    let rad = rad.clamp(1.0, r.Width.min(r.Height) * 0.5);
    let cx = r.X + r.Width * 0.5;
    let cy = r.Y + r.Height * 0.5;
    let hx = (r.Width * 0.5 - rad).max(0.0);
    let hy = (r.Height * 0.5 - rad).max(0.0);
    let px = fx - cx;
    let py = fy - cy;
    let qx = px.abs() - hx;
    let qy = py.abs() - hy;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    let out_len = (ox * ox + oy * oy).sqrt();
    let d = out_len + qx.max(qy).min(0.0) - rad;

    let (nx, ny) = if out_len > 1e-4 {
        (ox / out_len * px.signum(), oy / out_len * py.signum())
    } else if qx > qy {
        (px.signum(), 0.0)
    } else {
        (0.0, py.signum())
    };
    (d, nx, ny)
}

#[inline]
fn blend_premul(dst: &mut [u8], sr: f32, sg: f32, sb: f32, sa: f32) {
    let sa = sa.clamp(0.0, 1.0);
    if sa <= 0.001 {
        return;
    }
    let da = dst[3] as f32 / 255.0;
    let inv = 1.0 - sa;
    let out_a = (sa + da * inv).clamp(0.0, 1.0);
    let b = (sb + dst[0] as f32 * inv).min(out_a * 255.0);
    let g = (sg + dst[1] as f32 * inv).min(out_a * 255.0);
    let r = (sr + dst[2] as f32 * inv).min(out_a * 255.0);
    dst[0] = b.clamp(0.0, 255.0) as u8;
    dst[1] = g.clamp(0.0, 255.0) as u8;
    dst[2] = r.clamp(0.0, 255.0) as u8;
    dst[3] = (out_a * 255.0).clamp(0.0, 255.0) as u8;
}

/// High-Quality Optical Liquid Glass SDF Shader (runs once per cache miss -> 0% GPU idle cost).
/// Features: analytical smooth Gaussian drop shadow, refractive lens body gradient, curved meniscus
/// specular cushion, Schlick Fresnel bevel, prismatic RGB rim dispersion, internal groove depth, and sub-LSB dither.
unsafe fn render_hq_liquid_glass_pill(
    bits: *mut u8,
    w: i32,
    h: i32,
    rect: RectF,
    radius: f32,
    appearance: GlassAppearance,
    scale: f32,
) {
    let material = appearance.material;
    let see = appearance.see_through.clamp(0.25, 0.96);
    let fill_mul = (1.14 - see * 0.98).clamp(0.08, 0.92);
    let shine_mul = (0.20 + appearance.rim_glow.clamp(0.0, 1.0) * 0.95).clamp(0.15, 1.25);

    let pixel_bytes = std::slice::from_raw_parts_mut(bits, (w * h * 4) as usize);
    let max_spread = (15.0 * scale).ceil() as i32;
    let x_min = (rect.X.floor() as i32 - max_spread).max(0);
    let y_min = (rect.Y.floor() as i32 - max_spread).max(0);
    let x_max = (rect.X.ceil() as i32 + rect.Width.ceil() as i32 + max_spread).min(w);
    let y_max = (rect.Y.ceil() as i32 + rect.Height.ceil() as i32 + max_spread).min(h);

    let inv_w = 1.0 / rect.Width.max(1.0);
    let inv_h = 1.0 / rect.Height.max(1.0);
    let shadow_sigma1 = (3.4 * scale).max(2.0);
    let shadow_sigma2 = (8.2 * scale).max(4.5);
    let shadow_k1 = -0.5 / (shadow_sigma1 * shadow_sigma1);
    let shadow_k2 = -0.5 / (shadow_sigma2 * shadow_sigma2);

    for y in y_min..y_max {
        let fy = y as f32 + 0.5;
        let v = ((fy - rect.Y) * inv_h).clamp(0.0, 1.0);
        for x in x_min..x_max {
            let fx = x as f32 + 0.5;
            let u = ((fx - rect.X) * inv_w).clamp(0.0, 1.0);
            let idx = ((y * w + x) * 4) as usize;
            let px_slice = &mut pixel_bytes[idx..idx + 4];

            // 1. Soft Gaussian drop shadow beneath pill
            let (d_sh, _, _) = sd_round_rect_grad(fx, fy - 4.0 * scale, rect, radius);
            if d_sh > -1.0 * scale {
                let sd = d_sh.max(0.0);
                let sa = ((sd * sd * shadow_k1).exp() * 0.19 + (sd * sd * shadow_k2).exp() * 0.10)
                    .clamp(0.0, 0.30);
                if sa > 0.003 {
                    blend_premul(px_slice, 0.0, 0.0, 0.0, sa);
                }
            }

            // 2. Pill signed distance + normal
            let (d, nx, ny) = sd_round_rect_grad(fx, fy, rect, radius);
            if d > 1.2 * scale {
                continue;
            }
            let cov = smoothstep(0.95, -0.75, d);
            if cov <= 0.002 {
                continue;
            }

            let dither = hash_noise(x, y) - 0.5;
            let grain = if material == GlassMaterial::Frosted {
                (hash_noise(x + 17, y + 31) - 0.5) * (7.5 * (0.4 + fill_mul))
            } else {
                0.0
            };

            // 3. Base crystal optical see-through fill gradient scaled by see_through setting
            let obs_mul = (fill_mul * 1.38).clamp(0.12, 0.96);
            let (mut br, mut bg, mut bb, mut ba) = match material {
                GlassMaterial::Crystal => (
                    236.0 - v * 28.0 + u * 10.0,
                    246.0 - v * 16.0 + u * 6.0,
                    255.0 - v * 4.0,
                    (0.28 - v * 0.12) * fill_mul,
                ),
                GlassMaterial::Frosted => (
                    242.0 - v * 26.0,
                    247.0 - v * 16.0,
                    255.0 - v * 8.0,
                    (0.38 - v * 0.14) * fill_mul,
                ),
                GlassMaterial::Obsidian => (
                    24.0 + (1.0 - v) * 26.0,
                    30.0 + (1.0 - v) * 24.0,
                    46.0 + (1.0 - v) * 30.0,
                    (0.50 - v * 0.12) * obs_mul,
                ),
                GlassMaterial::Aurora => {
                    let wave = (u * std::f32::consts::PI * 1.4).sin();
                    (
                        205.0 + wave * 34.0 - v * 18.0,
                        230.0 - wave * 12.0 - v * 10.0,
                        255.0,
                        (0.32 - v * 0.12) * fill_mul,
                    )
                }
            };

            // 4. Curved meniscus dome specular highlight + bottom caustic glow (stays luminous even when ultra-clear)
            let edge_fade = smoothstep(0.0, 0.06, u) * smoothstep(1.0, 0.94, u);
            let top_dome = ((1.0 - v / 0.42).clamp(0.0, 1.0)).powf(2.25) * edge_fade;
            let dome_gain = match material {
                GlassMaterial::Obsidian => 0.16,
                GlassMaterial::Frosted => 0.25,
                _ => 0.24,
            } * shine_mul;
            let glint_band = (-((u * 0.55 + v * 0.85) - 0.28).powi(2) * 26.0).exp() * 0.09 * shine_mul;
            let sheen = top_dome * dome_gain + glint_band * edge_fade;
            br += sheen * 255.0 + grain;
            bg += sheen * 255.0 + grain;
            bb += sheen * 255.0 + grain;
            ba += sheen * 0.22 * (0.45 + fill_mul * 0.55);

            // Internal bottom liquid caustic glow
            let depth_in = (-d / scale).max(0.0);
            let bot_caustic = ((v - 0.68) / 0.32).clamp(0.0, 1.0).powi(2)
                * (-((depth_in - 3.0) / 5.5).powi(2)).exp()
                * 0.13
                * shine_mul;
            br += bot_caustic * 195.0;
            bg += bot_caustic * 230.0;
            bb += bot_caustic * 255.0;
            ba += bot_caustic * 0.34;

            // 5. Crisp optical inner groove + Fresnel prismatic specular rim
            let groove = smoothstep(0.9, 1.8, depth_in) * smoothstep(3.8, 2.0, depth_in);
            let groove_dark = match material {
                GlassMaterial::Obsidian => 0.34,
                _ => 0.15,
            };
            br *= 1.0 - groove * groove_dark;
            bg *= 1.0 - groove * groove_dark;
            bb *= 1.0 - groove * groove_dark;
            ba += groove * 0.06 * shine_mul.min(1.0);

            // Chromatic Fresnel edge dispersion (signature crystal liquid prism bevel)
            let rim = smoothstep(2.4, 0.35, depth_in);
            let key_light = (0.58 - 0.34 * ny - 0.18 * nx).clamp(0.18, 1.0);
            let rim_strength = rim * key_light;
            let prism = (-((nx - ny) * 0.7)).clamp(-1.0, 1.0);
            let disp_r = if prism > 0.0 { prism * 34.0 } else { 0.0 };
            let disp_b = if prism < 0.0 { (-prism) * 44.0 } else { 22.0 };
            let rim_lum = match material {
                GlassMaterial::Obsidian => 228.0,
                _ => 255.0,
            };
            let rim_alpha = (rim_strength
                * match material {
                    GlassMaterial::Obsidian => 0.64,
                    _ => 0.78,
                }
                * shine_mul)
                .clamp(0.0, 0.96);
            br += rim_alpha * (rim_lum + disp_r);
            bg += rim_alpha * rim_lum;
            bb += rim_alpha * (rim_lum + disp_b);
            ba += rim_alpha * 0.92;

            let final_a = (ba * cov).clamp(0.0, 1.0);
            // Premultiply and apply sub-LSB dither so huge glass panels never band
            let pr = ((br.clamp(0.0, 255.0) * final_a) + dither * 1.1).clamp(0.0, final_a * 255.0);
            let pg = ((bg.clamp(0.0, 255.0) * final_a) + dither * 1.1).clamp(0.0, final_a * 255.0);
            let pb = ((bb.clamp(0.0, 255.0) * final_a) + dither * 1.1).clamp(0.0, final_a * 255.0);
            blend_premul(px_slice, pr, pg, pb, final_a);
        }
    }
}

/// Premultiplied 32-bit ARGB layered window surface with static glass background caching
/// so idle & hover frames require near-zero CPU and 0% app GPU shader compute.
pub struct LayeredSurface {
    mem_dc: HDC,
    hbmp: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    pub width: i32,
    pub height: i32,
    cached_bg: Vec<u32>,
    bg_key: Option<BgCacheKey>,
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        self.release_dib();
        if !self.mem_dc.is_null() {
            unsafe { DeleteDC(self.mem_dc) };
            self.mem_dc = std::ptr::null_mut();
        }
    }
}

impl LayeredSurface {
    pub fn new() -> Self {
        let mem_dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
        Self {
            mem_dc,
            hbmp: std::ptr::null_mut(),
            old_obj: std::ptr::null_mut(),
            bits: std::ptr::null_mut(),
            width: 0,
            height: 0,
            cached_bg: Vec::new(),
            bg_key: None,
        }
    }

    fn release_dib(&mut self) {
        unsafe {
            if !self.mem_dc.is_null() && !self.old_obj.is_null() {
                SelectObject(self.mem_dc, self.old_obj);
                self.old_obj = std::ptr::null_mut();
            }
            if !self.hbmp.is_null() {
                DeleteObject(self.hbmp);
                self.hbmp = std::ptr::null_mut();
            }
            self.bits = std::ptr::null_mut();
        }
    }

    pub fn ensure_size(&mut self, w: i32, h: i32) -> bool {
        let w = w.max(1);
        let h = h.max(1);
        if self.width == w && self.height == h && !self.bits.is_null() {
            return true;
        }
        self.release_dib();
        self.bg_key = None;
        unsafe {
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = std::ptr::null_mut();
            let hbmp = CreateDIBSection(
                self.mem_dc,
                &bi,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if hbmp.is_null() || bits.is_null() {
                return false;
            }
            self.old_obj = SelectObject(self.mem_dc, hbmp);
            self.hbmp = hbmp;
            self.bits = bits as *mut u8;
            self.width = w;
            self.height = h;
            self.cached_bg.resize((w * h) as usize, 0);
        }
        true
    }

    pub fn render_with_cached_pill_q<F>(
        &mut self,
        w: i32,
        h: i32,
        pill: RectF,
        radius: f32,
        material: GlassMaterial,
        quality: GlassQuality,
        style: TaskbarStyle,
        scale: f32,
        extra_pill: Option<(RectF, f32)>,
        draw_fg: F,
    ) where
        F: FnOnce(*mut GpGraphics),
    {
        self.render_with_glass(
            w,
            h,
            pill,
            radius,
            GlassAppearance {
                material,
                quality,
                see_through: 0.80,
                rim_glow: 0.88,
            },
            style,
            scale,
            extra_pill,
            draw_fg,
        );
    }

    pub fn render_with_glass<F>(
        &mut self,
        w: i32,
        h: i32,
        pill: RectF,
        radius: f32,
        appearance: GlassAppearance,
        style: TaskbarStyle,
        scale: f32,
        extra_pill: Option<(RectF, f32)>,
        draw_fg: F,
    ) where
        F: FnOnce(*mut GpGraphics),
    {
        if !self.ensure_size(w, h) {
            return;
        }
        let see_pct = (appearance.see_through.clamp(0.25, 0.96) * 100.0).round() as u8;
        let rim_pct = (appearance.rim_glow.clamp(0.0, 1.0) * 100.0).round() as u8;
        let key = BgCacheKey {
            w,
            h,
            px: pill.X.round() as i32,
            py: pill.Y.round() as i32,
            pw: pill.Width.round() as i32,
            ph: pill.Height.round() as i32,
            radius_tenths: (radius * 10.0).round() as i32,
            material: appearance.material,
            quality: appearance.quality,
            see_through_pct: see_pct,
            rim_glow_pct: rim_pct,
            style,
            extra_pill: extra_pill.map(|(r, er)| {
                (
                    r.X.round() as i32,
                    r.Y.round() as i32,
                    r.Width.round() as i32,
                    r.Height.round() as i32,
                    (er * 10.0).round() as i32,
                )
            }),
        };

        unsafe {
            let pixel_count = (w * h) as usize;
            let palette = appearance
                .material
                .glass_palette(appearance.see_through, appearance.rim_glow);

            if self.bg_key.as_ref() != Some(&key) {
                std::ptr::write_bytes(self.bits, 0, pixel_count * 4);
                if appearance.quality.is_high() {
                    render_hq_liquid_glass_pill(
                        self.bits,
                        w,
                        h,
                        pill,
                        radius,
                        appearance,
                        scale,
                    );
                    if let Some((erect, erad)) = extra_pill {
                        render_hq_liquid_glass_pill(
                            self.bits,
                            w,
                            h,
                            erect,
                            erad,
                            appearance,
                            scale,
                        );
                    }
                } else if let Some((bmp, gfx)) = self.begin_gdip() {
                    draw_liquid_glass_pill(
                        gfx,
                        pill.X,
                        pill.Y,
                        pill.Width,
                        pill.Height,
                        radius,
                        &palette,
                        scale,
                        true,
                    );
                    if let Some((erect, erad)) = extra_pill {
                        draw_liquid_glass_pill(
                            gfx,
                            erect.X,
                            erect.Y,
                            erect.Width,
                            erect.Height,
                            erad,
                            &palette,
                            scale,
                            true,
                        );
                    }
                    self.end_gdip(bmp, gfx);
                }
                std::ptr::copy_nonoverlapping(
                    self.bits as *const u32,
                    self.cached_bg.as_mut_ptr(),
                    pixel_count,
                );
                self.bg_key = Some(key);
            } else {
                std::ptr::copy_nonoverlapping(
                    self.cached_bg.as_ptr(),
                    self.bits as *mut u32,
                    pixel_count,
                );
            }

            if let Some((bmp, gfx)) = self.begin_gdip() {
                draw_fg(gfx);
                self.end_gdip(bmp, gfx);
            }
        }
    }

    #[allow(dead_code)]
    pub fn render_uncached<F>(&mut self, w: i32, h: i32, draw_all: F)
    where
        F: FnOnce(*mut GpGraphics),
    {
        if !self.ensure_size(w, h) {
            return;
        }
        unsafe {
            std::ptr::write_bytes(self.bits, 0, (w * h * 4) as usize);
            if let Some((bmp, gfx)) = self.begin_gdip() {
                draw_all(gfx);
                self.end_gdip(bmp, gfx);
            }
        }
    }

    unsafe fn begin_gdip(&self) -> Option<(*mut GpBitmap, *mut GpGraphics)> {
        let mut bmp: *mut GpBitmap = std::ptr::null_mut();
        if (gdip().create_bitmap_scan0)(
            self.width,
            self.height,
            self.width * 4,
            PIXEL_FORMAT_32BPP_PARGB,
            self.bits,
            &mut bmp,
        ) != 0
            || bmp.is_null()
        {
            return None;
        }
        let mut gfx: *mut GpGraphics = std::ptr::null_mut();
        if (gdip().get_image_graphics)(bmp, &mut gfx) != 0 || gfx.is_null() {
            (gdip().dispose_image)(bmp);
            return None;
        }
        (gdip().set_smoothing_mode)(gfx, SMOOTHING_MODE_HIGH_QUALITY);
        (gdip().set_interpolation_mode)(gfx, INTERPOLATION_MODE_HIGH_QUALITY_BICUBIC);
        (gdip().set_compositing_quality)(gfx, COMPOSITING_QUALITY_HIGH_QUALITY);
        (gdip().set_pixel_offset_mode)(gfx, PIXEL_OFFSET_MODE_HIGH_QUALITY);
        (gdip().set_text_rendering_hint)(gfx, TEXT_RENDERING_HINT_ANTI_ALIAS_GRID_FIT);
        Some((bmp, gfx))
    }

    unsafe fn end_gdip(&self, bmp: *mut GpBitmap, gfx: *mut GpGraphics) {
        (gdip().delete_graphics)(gfx);
        (gdip().dispose_image)(bmp);
        GdiFlush();
    }

    pub fn present_to_layered_window(&self, hwnd: HWND, x: i32, y: i32) {
        self.present_to_layered_window_alpha(hwnd, x, y, 255);
    }

    pub fn present_to_layered_window_alpha(&self, hwnd: HWND, x: i32, y: i32, alpha: u8) {
        if self.mem_dc.is_null() || self.width <= 0 || self.height <= 0 {
            return;
        }
        unsafe {
            let pt_dst = POINT { x, y };
            let sz = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA,
            };
            UpdateLayeredWindow(
                hwnd,
                std::ptr::null_mut(),
                &pt_dst,
                &sz,
                self.mem_dc,
                &pt_src,
                0,
                &blend,
                ULW_ALPHA,
            );
        }
    }

    pub fn save_preview_bmp(&self, path: &str) {
        if !self.bits.is_null() && self.width > 0 && self.height > 0 {
            unsafe { save_pargb_bmp_over_wallpaper(self.bits, self.width, self.height, path) };
        }
    }
}

pub unsafe fn save_pargb_bmp_over_wallpaper(bits: *const u8, w: i32, h: i32, path: &str) {
    let row_stride = ((w * 3 + 3) / 4) * 4;
    let img_size = row_stride * h;
    let file_size = 54 + img_size;
    let mut out = Vec::with_capacity(file_size as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes()); // bottom-up BMP
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(img_size as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);

    let src = std::slice::from_raw_parts(bits, (w * h * 4) as usize);
    for y_bmp in 0..h {
        let y = h - 1 - y_bmp;
        let fy = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let fx = x as f32 / w.max(1) as f32;
            // Rich Windows 11 Bloom-inspired gradient backdrop for preview
            let glow = (-((fx - 0.52).powi(2) * 5.0 + (fy - 0.45).powi(2) * 4.0)).exp();
            let bg_b = (42.0 + glow * 160.0 + fx * 35.0).min(255.0);
            let bg_g = (22.0 + glow * 85.0 + fy * 28.0).min(255.0);
            let bg_r = (14.0 + glow * 45.0 + (1.0 - fy) * 18.0).min(255.0);

            let idx = ((y * w + x) * 4) as usize;
            let pb = src[idx] as f32;
            let pg = src[idx + 1] as f32;
            let pr = src[idx + 2] as f32;
            let pa = src[idx + 3] as f32 / 255.0;
            let inv = 1.0 - pa;
            out.push((pb + bg_b * inv).clamp(0.0, 255.0) as u8);
            out.push((pg + bg_g * inv).clamp(0.0, 255.0) as u8);
            out.push((pr + bg_r * inv).clamp(0.0, 255.0) as u8);
        }
        for _ in (w * 3)..row_stride {
            out.push(0);
        }
    }
    let _ = std::fs::write(path, out);
}

pub unsafe fn draw_app_icon(
    gfx: *mut GpGraphics,
    icon: Option<&IconBitmap>,
    fallback_name: &str,
    x: f32,
    y: f32,
    size: f32,
    squircle_bg: Option<u32>,
) {
    if let Some(bg) = squircle_bg {
        fill_round_rect(
            gfx,
            x - size * 0.08,
            y - size * 0.08,
            size * 1.16,
            size * 1.16,
            size * 0.28,
            bg,
        );
    }
    if let Some(bmp) = icon {
        if !bmp.gp_bitmap.is_null() {
            (gdip().draw_image_rect)(gfx, bmp.gp_bitmap, x, y, size, size);
            return;
        }
    }
    // Crisp glass fallback badge with initial
    let r = size * 0.28;
    fill_round_rect(gfx, x, y, size, size, r, argb(200, 72, 132, 230));
    draw_round_rect(gfx, x, y, size, size, r, argb(160, 255, 255, 255), 1.2);
    let ch = fallback_name
        .chars()
        .next()
        .unwrap_or('A')
        .to_uppercase()
        .to_string();
    let font = GpFontGuard::new(
        "Segoe UI Variable Display",
        size * 0.46,
        true,
        STRING_ALIGNMENT_CENTER,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    draw_text(
        gfx,
        &ch,
        &font,
        RectF {
            X: x,
            Y: y,
            Width: size,
            Height: size,
        },
        argb(255, 255, 255, 255),
    );
}

// Built-in Vector Icons for Mac / Android / Windows Glass Styles
pub unsafe fn draw_mac_launchpad_icon(gfx: *mut GpGraphics, x: f32, y: f32, s: f32) {
    let r = s * 0.24;
    let rect = RectF {
        X: x,
        Y: y,
        Width: s,
        Height: s,
    };
    if let Some(path) = create_round_rect_path(x, y, s, s, r) {
        let mut br: *mut GpLineGradient = std::ptr::null_mut();
        if (gdip().create_line_brush_rect_angle)(
            &rect,
            argb(235, 240, 246, 255),
            argb(200, 195, 214, 245),
            135.0,
            FALSE,
            WRAP_MODE_TILE_FLIP_XY,
            &mut br,
        ) == 0
            && !br.is_null()
        {
            let _g = GpBrushGuard(br);
            (gdip().fill_path)(gfx, br, path.0);
        }
        draw_round_rect(gfx, x, y, s, s, r, argb(180, 255, 255, 255), 1.2);
    }

    let tile_colors = [
        argb(255, 255, 95, 86),
        argb(255, 255, 189, 46),
        argb(255, 39, 201, 63),
        argb(255, 56, 189, 248),
        argb(255, 99, 102, 241),
        argb(255, 168, 85, 247),
        argb(255, 236, 72, 153),
        argb(255, 20, 184, 166),
        argb(255, 59, 130, 246),
    ];
    let pad = s * 0.2;
    let gap = s * 0.08;
    let cell = (s - pad * 2.0 - gap * 2.0) / 3.0;
    for row in 0..3 {
        for col in 0..3 {
            let cx = x + pad + col as f32 * (cell + gap);
            let cy = y + pad + row as f32 * (cell + gap);
            fill_round_rect(
                gfx,
                cx,
                cy,
                cell,
                cell,
                cell * 0.3,
                tile_colors[row * 3 + col],
            );
        }
    }
}

pub unsafe fn draw_mac_trash_icon(gfx: *mut GpGraphics, x: f32, y: f32, s: f32) {
    let r = s * 0.24;
    fill_round_rect(gfx, x, y, s, s, r, argb(120, 220, 234, 255));
    draw_round_rect(gfx, x, y, s, s, r, argb(170, 255, 255, 255), 1.2);

    let bx = x + s * 0.27;
    let bw = s * 0.46;
    let by = y + s * 0.33;
    let bh = s * 0.45;
    fill_round_rect(gfx, bx, by, bw, bh, s * 0.08, argb(215, 240, 248, 255));
    // Lid
    fill_round_rect(
        gfx,
        x + s * 0.22,
        y + s * 0.23,
        s * 0.56,
        s * 0.08,
        s * 0.04,
        argb(245, 255, 255, 255),
    );
    fill_round_rect(
        gfx,
        x + s * 0.40,
        y + s * 0.17,
        s * 0.20,
        s * 0.06,
        s * 0.03,
        argb(245, 255, 255, 255),
    );
    // Ribs
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(argb(170, 120, 145, 180), (s * 0.045).max(1.2), UNIT_PIXEL, &mut pen)
        == 0
        && !pen.is_null()
    {
        let _p = GpPenGuard(pen);
        for frac in [0.35, 0.50, 0.65] {
            let lx = x + s * frac;
            (gdip().draw_line)(gfx, pen, lx, by + s * 0.09, lx, by + bh - s * 0.08);
        }
    }
}

pub unsafe fn draw_android_drawer_icon(gfx: *mut GpGraphics, x: f32, y: f32, s: f32) {
    fill_round_rect(gfx, x, y, s, s, s * 0.34, argb(95, 255, 255, 255));
    draw_round_rect(gfx, x, y, s, s, s * 0.34, argb(150, 255, 255, 255), 1.1);
    let mut brush: *mut GpSolidFill = std::ptr::null_mut();
    if (gdip().create_solid_fill)(argb(245, 255, 255, 255), &mut brush) == 0 && !brush.is_null() {
        let _b = GpBrushGuard(brush);
        let pad = s * 0.26;
        let span = s - pad * 2.0;
        let dot = (s * 0.13).max(3.0);
        for r in 0..3 {
            for c in 0..3 {
                let cx = x + pad + (c as f32 / 2.0) * span - dot * 0.5;
                let cy = y + pad + (r as f32 / 2.0) * span - dot * 0.5;
                (gdip().fill_ellipse)(gfx, brush, cx, cy, dot, dot);
            }
        }
    }
}

pub unsafe fn draw_android_nav_icon(gfx: *mut GpGraphics, kind: u8, x: f32, y: f32, s: f32) {
    let cx = x + s * 0.5;
    let cy = y + s * 0.5;
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(argb(235, 255, 255, 255), (s * 0.09).max(1.6), UNIT_PIXEL, &mut pen)
        == 0
        && !pen.is_null()
    {
        let _p = GpPenGuard(pen);
        match kind {
            0 => {
                // Back triangle/chevron
                let r = s * 0.22;
                (gdip().draw_line)(gfx, pen, cx + r * 0.5, cy - r, cx - r * 0.7, cy);
                (gdip().draw_line)(gfx, pen, cx - r * 0.7, cy, cx + r * 0.5, cy + r);
            }
            1 => {
                // Home circle
                let r = s * 0.22;
                (gdip().draw_ellipse)(gfx, pen, cx - r, cy - r, r * 2.0, r * 2.0);
            }
            _ => {
                // Overview / Recents rounded square
                let r = s * 0.21;
                draw_round_rect(
                    gfx,
                    cx - r,
                    cy - r,
                    r * 2.0,
                    r * 2.0,
                    r * 0.35,
                    argb(235, 255, 255, 255),
                    (s * 0.09).max(1.6),
                );
            }
        }
    }
}

pub unsafe fn draw_windows_logo_icon(gfx: *mut GpGraphics, x: f32, y: f32, s: f32) {
    let pad = s * 0.16;
    let gap = (s * 0.07).max(1.5);
    let cell = (s - pad * 2.0 - gap) * 0.5;
    let panes = [
        (0, 0, argb(255, 96, 205, 255)),
        (1, 0, argb(255, 70, 178, 255)),
        (0, 1, argb(255, 46, 152, 245)),
        (1, 1, argb(255, 24, 124, 232)),
    ];
    for (c, r, col) in panes {
        fill_round_rect(
            gfx,
            x + pad + c as f32 * (cell + gap),
            y + pad + r as f32 * (cell + gap),
            cell,
            cell,
            cell * 0.16,
            col,
        );
    }
}

pub unsafe fn draw_search_icon(gfx: *mut GpGraphics, x: f32, y: f32, s: f32) {
    let stroke = (s * 0.09).max(1.6);
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(argb(235, 255, 255, 255), stroke, UNIT_PIXEL, &mut pen) == 0
        && !pen.is_null()
    {
        let _p = GpPenGuard(pen);
        let d = s * 0.44;
        let ox = x + s * 0.22;
        let oy = y + s * 0.22;
        (gdip().draw_ellipse)(gfx, pen, ox, oy, d, d);
        (gdip().draw_line)(
            gfx,
            pen,
            ox + d * 0.84,
            oy + d * 0.84,
            x + s * 0.80,
            y + s * 0.80,
        );
    }
}

pub unsafe fn draw_win_taskview_icon(gfx: *mut GpGraphics, x: f32, y: f32, s: f32) {
    let cw = s * 0.44;
    let ch = s * 0.46;
    // Back offset card
    fill_round_rect(
        gfx,
        x + s * 0.36,
        y + s * 0.20,
        cw,
        ch,
        s * 0.10,
        argb(175, 160, 210, 255),
    );
    draw_round_rect(
        gfx,
        x + s * 0.36,
        y + s * 0.20,
        cw,
        ch,
        s * 0.10,
        argb(220, 255, 255, 255),
        1.1,
    );
    // Front card
    fill_round_rect(
        gfx,
        x + s * 0.18,
        y + s * 0.32,
        cw,
        ch,
        s * 0.10,
        argb(235, 240, 248, 255),
    );
    draw_round_rect(
        gfx,
        x + s * 0.18,
        y + s * 0.32,
        cw,
        ch,
        s * 0.10,
        argb(255, 255, 255, 255),
        1.2,
    );
}

pub unsafe fn draw_studio_gear_icon(gfx: *mut GpGraphics, x: f32, y: f32, s: f32) {
    let r = s * 0.26;
    let rect = RectF {
        X: x,
        Y: y,
        Width: s,
        Height: s,
    };
    if let Some(path) = create_round_rect_path(x, y, s, s, r) {
        let mut br: *mut GpLineGradient = std::ptr::null_mut();
        if (gdip().create_line_brush_rect_angle)(
            &rect,
            argb(245, 76, 175, 255),
            argb(245, 139, 92, 246),
            135.0,
            FALSE,
            WRAP_MODE_TILE_FLIP_XY,
            &mut br,
        ) == 0
            && !br.is_null()
        {
            let _g = GpBrushGuard(br);
            (gdip().fill_path)(gfx, br, path.0);
        }
        draw_round_rect(gfx, x, y, s, s, r, argb(190, 255, 255, 255), 1.2);
    }

    // Sliders inside Studio icon
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(argb(245, 255, 255, 255), (s * 0.075).max(1.5), UNIT_PIXEL, &mut pen)
        == 0
        && !pen.is_null()
    {
        let _p = GpPenGuard(pen);
        let left = x + s * 0.24;
        let right = x + s * 0.76;
        for (idx, frac) in [0.33, 0.5, 0.67].iter().enumerate() {
            let cy = y + s * *frac;
            (gdip().draw_line)(gfx, pen, left, cy, right, cy);
            let knob_x = match idx {
                0 => x + s * 0.42,
                1 => x + s * 0.62,
                _ => x + s * 0.36,
            };
            let kr = s * 0.075;
            fill_round_rect(
                gfx,
                knob_x - kr,
                cy - kr,
                kr * 2.0,
                kr * 2.0,
                kr,
                argb(255, 255, 255, 255),
            );
        }
    }
}

pub unsafe fn draw_status_cluster_icons(
    gfx: *mut GpGraphics,
    x: f32,
    y: f32,
    h: f32,
    scale: f32,
    online: bool,
    volume_pct: u32,
    muted: bool,
    battery_pct: Option<u8>,
    charging: bool,
) -> f32 {
    let mut cx = x;
    let cy = y + h * 0.5;
    let stroke = (1.5 * scale).max(1.2);

    // Wi-Fi arc bars
    let wifi_col = if online {
        argb(245, 255, 255, 255)
    } else {
        argb(130, 255, 130, 130)
    };
    let mut wpen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(wifi_col, stroke, UNIT_PIXEL, &mut wpen) == 0 && !wpen.is_null() {
        let _p = GpPenGuard(wpen);
        let wx = cx + 7.5 * scale;
        let wy = cy + 4.5 * scale;
        for rad in [11.0 * scale, 7.5 * scale, 4.0 * scale] {
            if let Some(arc) = create_arc_path(wx - rad, wy - rad, rad * 2.0, rad * 2.0, 225.0, 90.0) {
                (gdip().draw_path)(gfx, wpen, arc.0);
            }
        }
        fill_round_rect(
            gfx,
            wx - 1.4 * scale,
            wy - 1.4 * scale,
            2.8 * scale,
            2.8 * scale,
            1.4 * scale,
            wifi_col,
        );
    }
    cx += 21.0 * scale;

    // Speaker + volume level
    let spk_col = if muted || volume_pct == 0 {
        argb(150, 255, 180, 180)
    } else {
        argb(245, 255, 255, 255)
    };
    fill_round_rect(
        gfx,
        cx,
        cy - 2.6 * scale,
        3.8 * scale,
        5.2 * scale,
        1.0 * scale,
        spk_col,
    );
    fill_round_rect(
        gfx,
        cx + 3.0 * scale,
        cy - 4.8 * scale,
        3.2 * scale,
        9.6 * scale,
        1.2 * scale,
        spk_col,
    );
    if !muted && volume_pct > 0 {
        let mut vpen: *mut GpPen = std::ptr::null_mut();
        if (gdip().create_pen1)(spk_col, stroke, UNIT_PIXEL, &mut vpen) == 0 && !vpen.is_null() {
            let _vp = GpPenGuard(vpen);
            let r1 = 4.2 * scale;
            if let Some(a1) = create_arc_path(cx + 4.5 * scale - r1, cy - r1, r1 * 2.0, r1 * 2.0, -45.0, 90.0) {
                (gdip().draw_path)(gfx, vpen, a1.0);
            }
            if volume_pct > 45 {
                let r2 = 7.2 * scale;
                if let Some(a2) = create_arc_path(cx + 4.5 * scale - r2, cy - r2, r2 * 2.0, r2 * 2.0, -45.0, 90.0) {
                    (gdip().draw_path)(gfx, vpen, a2.0);
                }
            }
        }
    }
    cx += 18.0 * scale;

    // Battery if present
    if let Some(pct) = battery_pct {
        let bw = 18.0 * scale;
        let bh = 10.0 * scale;
        let bx = cx;
        let by = cy - bh * 0.5;
        draw_round_rect(gfx, bx, by, bw, bh, 2.8 * scale, argb(220, 255, 255, 255), stroke);
        fill_round_rect(
            gfx,
            bx + bw + 0.5 * scale,
            cy - 2.2 * scale,
            2.0 * scale,
            4.4 * scale,
            1.0 * scale,
            argb(200, 255, 255, 255),
        );
        let fill_w = ((bw - 3.6 * scale) * (pct as f32 / 100.0)).max(2.0 * scale);
        let fill_col = if charging {
            argb(255, 74, 222, 128)
        } else if pct <= 20 {
            argb(255, 248, 113, 113)
        } else {
            argb(245, 255, 255, 255)
        };
        fill_round_rect(
            gfx,
            bx + 1.8 * scale,
            by + 1.8 * scale,
            fill_w,
            bh - 3.6 * scale,
            1.4 * scale,
            fill_col,
        );
        cx += 26.0 * scale;
    }

    cx - x
}

unsafe fn create_arc_path(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    start: f32,
    sweep: f32,
) -> Option<GpPathGuard> {
    let mut path: *mut GpPath = std::ptr::null_mut();
    if (gdip().create_path)(FILL_MODE_WINDING, &mut path) != 0 || path.is_null() {
        return None;
    }
    (gdip().add_path_arc)(path, x, y, w, h, start, sweep);
    Some(GpPathGuard(path))
}

pub unsafe fn draw_glyph_wifi(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.65 * s).max(1.2), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        let wy = cy + 4.5 * s;
        for rad in [10.5 * s, 7.0 * s, 3.6 * s] {
            if let Some(arc) = create_arc_path(cx - rad, wy - rad, rad * 2.0, rad * 2.0, 225.0, 90.0) {
                (gdip().draw_path)(gfx, pen, arc.0);
            }
        }
    }
    fill_round_rect(gfx, cx - 1.5 * s, cy + 3.0 * s, 3.0 * s, 3.0 * s, 1.5 * s, col);
}

pub unsafe fn draw_glyph_bluetooth(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.55 * s).max(1.2), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        let h = 6.5 * s;
        let w = 4.0 * s;
        (gdip().draw_line)(gfx, pen, cx, cy - h, cx, cy + h);
        (gdip().draw_line)(gfx, pen, cx, cy - h, cx + w, cy - h * 0.45);
        (gdip().draw_line)(gfx, pen, cx + w, cy - h * 0.45, cx - w * 0.85, cy + h * 0.45);
        (gdip().draw_line)(gfx, pen, cx, cy + h, cx + w, cy + h * 0.45);
        (gdip().draw_line)(gfx, pen, cx + w, cy + h * 0.45, cx - w * 0.85, cy - h * 0.45);
    }
}

pub unsafe fn draw_glyph_snip(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let r = 6.0 * s;
    draw_round_rect(gfx, cx - r, cy - r, r * 2.0, r * 2.0, 2.8 * s, col, (1.5 * s).max(1.2));
    fill_round_rect(gfx, cx - 2.2 * s, cy - 2.2 * s, 4.4 * s, 4.4 * s, 2.2 * s, col);
}

pub unsafe fn draw_glyph_lock(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let bw = 11.0 * s;
    let bh = 8.5 * s;
    fill_round_rect(gfx, cx - bw * 0.5, cy - 1.0 * s, bw, bh, 2.5 * s, col);
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.6 * s).max(1.2), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        let sr = 3.6 * s;
        if let Some(arc) = create_arc_path(cx - sr, cy - 5.2 * s, sr * 2.0, sr * 2.0, 180.0, 180.0) {
            (gdip().draw_path)(gfx, pen, arc.0);
        }
    }
}

pub unsafe fn draw_glyph_speaker(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, muted: bool, col: u32) {
    fill_round_rect(gfx, cx - 6.0 * s, cy - 2.5 * s, 3.6 * s, 5.0 * s, 1.0 * s, col);
    fill_round_rect(gfx, cx - 3.2 * s, cy - 4.8 * s, 3.4 * s, 9.6 * s, 1.2 * s, col);
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.55 * s).max(1.2), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        if muted {
            (gdip().draw_line)(gfx, pen, cx + 2.0 * s, cy - 3.5 * s, cx + 6.8 * s, cy + 3.5 * s);
            (gdip().draw_line)(gfx, pen, cx + 6.8 * s, cy - 3.5 * s, cx + 2.0 * s, cy + 3.5 * s);
        } else {
            for r in [4.0 * s, 7.0 * s] {
                if let Some(a) = create_arc_path(cx - r, cy - r, r * 2.0, r * 2.0, -45.0, 90.0) {
                    (gdip().draw_path)(gfx, pen, a.0);
                }
            }
        }
    }
}

pub unsafe fn draw_glyph_sparkles(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.6 * s).max(1.2), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        let r = 6.2 * s;
        (gdip().draw_line)(gfx, pen, cx, cy - r, cx, cy + r);
        (gdip().draw_line)(gfx, pen, cx - r, cy, cx + r, cy);
        (gdip().draw_line)(gfx, pen, cx - r * 0.65, cy - r * 0.65, cx + r * 0.65, cy + r * 0.65);
        (gdip().draw_line)(gfx, pen, cx + r * 0.65, cy - r * 0.65, cx - r * 0.65, cy + r * 0.65);
    }
}

pub unsafe fn draw_glyph_brightness(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.55 * s).max(1.2), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        let r_in = 5.4 * s;
        let r_out = 7.8 * s;
        for i in 0..8 {
            let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
            let (si, co) = ang.sin_cos();
            (gdip().draw_line)(
                gfx,
                pen,
                cx + co * r_in,
                cy + si * r_in,
                cx + co * r_out,
                cy + si * r_out,
            );
        }
    }
    let cr = 3.6 * s;
    fill_round_rect(gfx, cx - cr, cy - cr, cr * 2.0, cr * 2.0, cr, col);
}

pub unsafe fn draw_glyph_back(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.8 * s).max(1.3), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        (gdip().draw_line)(gfx, pen, cx + 2.4 * s, cy - 4.8 * s, cx - 2.6 * s, cy);
        (gdip().draw_line)(gfx, pen, cx - 2.6 * s, cy, cx + 2.4 * s, cy + 4.8 * s);
    }
}

pub unsafe fn draw_glyph_chevron(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.55 * s).max(1.2), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        (gdip().draw_line)(gfx, pen, cx - 2.0 * s, cy - 3.8 * s, cx + 2.2 * s, cy);
        (gdip().draw_line)(gfx, pen, cx + 2.2 * s, cy, cx - 2.0 * s, cy + 3.8 * s);
    }
}

pub unsafe fn draw_glyph_audio_device(
    gfx: *mut GpGraphics,
    cx: f32,
    cy: f32,
    s: f32,
    is_audio: bool,
    col: u32,
) {
    if is_audio {
        let mut pen: *mut GpPen = std::ptr::null_mut();
        if (gdip().create_pen1)(col, (1.6 * s).max(1.2), UNIT_PIXEL, &mut pen) == 0
            && !pen.is_null()
        {
            let _p = GpPenGuard(pen);
            let r = 5.5 * s;
            if let Some(arc) = create_arc_path(cx - r, cy - r, r * 2.0, r * 2.0, 180.0, 180.0) {
                (gdip().draw_path)(gfx, pen, arc.0);
            }
        }
        fill_round_rect(gfx, cx - 6.6 * s, cy - 0.5 * s, 2.8 * s, 6.2 * s, 1.3 * s, col);
        fill_round_rect(gfx, cx + 3.8 * s, cy - 0.5 * s, 2.8 * s, 6.2 * s, 1.3 * s, col);
    } else {
        let w = 8.4 * s;
        let h = 12.6 * s;
        draw_round_rect(
            gfx,
            cx - w * 0.5,
            cy - h * 0.5,
            w,
            h,
            2.2 * s,
            col,
            (1.45 * s).max(1.1),
        );
        fill_round_rect(gfx, cx - 2.0 * s, cy + h * 0.25, 4.0 * s, 1.4 * s, 0.7 * s, col);
    }
}

pub unsafe fn draw_glyph_palette(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let r = 6.2 * s;
    draw_round_rect(gfx, cx - r, cy - r, r * 2.0, r * 2.0, r * 0.85, col, (1.5 * s).max(1.2));
    for (dx, dy) in [(-2.4, -2.0), (2.2, -2.0), (-2.2, 2.2)] {
        fill_round_rect(
            gfx,
            cx + dx * s - 1.3 * s,
            cy + dy * s - 1.3 * s,
            2.6 * s,
            2.6 * s,
            1.3 * s,
            col,
        );
    }
}

pub unsafe fn draw_glyph_dock_bar(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    draw_round_rect(
        gfx,
        cx - 7.0 * s,
        cy - 5.5 * s,
        14.0 * s,
        11.0 * s,
        3.0 * s,
        col,
        (1.45 * s).max(1.2),
    );
    fill_round_rect(gfx, cx - 5.0 * s, cy + 1.4 * s, 10.0 * s, 2.4 * s, 1.2 * s, col);
}

pub unsafe fn draw_glyph_fullscreen(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.55 * s).max(1.2), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        let d = 5.8 * s;
        let arm = 3.2 * s;
        // Top-left corner
        (gdip().draw_line)(gfx, pen, cx - d, cy - d, cx - d + arm, cy - d);
        (gdip().draw_line)(gfx, pen, cx - d, cy - d, cx - d, cy - d + arm);
        // Top-right corner
        (gdip().draw_line)(gfx, pen, cx + d, cy - d, cx + d - arm, cy - d);
        (gdip().draw_line)(gfx, pen, cx + d, cy - d, cx + d, cy - d + arm);
        // Bottom-left corner
        (gdip().draw_line)(gfx, pen, cx - d, cy + d, cx - d + arm, cy + d);
        (gdip().draw_line)(gfx, pen, cx - d, cy + d, cx - d, cy + d - arm);
        // Bottom-right corner
        (gdip().draw_line)(gfx, pen, cx + d, cy + d, cx + d - arm, cy + d);
        (gdip().draw_line)(gfx, pen, cx + d, cy + d, cx + d, cy + d - arm);
    }
}

pub unsafe fn draw_glyph_media(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, kind: u8, col: u32) {
    // kind: 0 = Prev, 1 = Play/Pause, 2 = Next (solid crisp geometric shapes)
    let mut brush: *mut GpSolidFill = std::ptr::null_mut();
    if (gdip().create_solid_fill)(col, &mut brush) != 0 || brush.is_null() {
        return;
    }
    let _b = GpBrushGuard(brush);
    match kind {
        0 => {
            fill_round_rect(gfx, cx - 6.0 * s, cy - 4.6 * s, 2.2 * s, 9.2 * s, 1.0 * s, col);
            let pts = [
                PointF { X: cx - 3.0 * s, Y: cy },
                PointF { X: cx + 4.8 * s, Y: cy - 4.6 * s },
                PointF { X: cx + 4.8 * s, Y: cy + 4.6 * s },
            ];
            (gdip().fill_polygon)(gfx, brush, pts.as_ptr(), 3, FILL_MODE_WINDING);
        }
        2 => {
            fill_round_rect(gfx, cx + 3.8 * s, cy - 4.6 * s, 2.2 * s, 9.2 * s, 1.0 * s, col);
            let pts = [
                PointF { X: cx + 3.0 * s, Y: cy },
                PointF { X: cx - 4.8 * s, Y: cy - 4.6 * s },
                PointF { X: cx - 4.8 * s, Y: cy + 4.6 * s },
            ];
            (gdip().fill_polygon)(gfx, brush, pts.as_ptr(), 3, FILL_MODE_WINDING);
        }
        _ => {
            let pts = [
                PointF { X: cx - 6.4 * s, Y: cy - 4.6 * s },
                PointF { X: cx + 0.6 * s, Y: cy },
                PointF { X: cx - 6.4 * s, Y: cy + 4.6 * s },
            ];
            (gdip().fill_polygon)(gfx, brush, pts.as_ptr(), 3, FILL_MODE_WINDING);
            fill_round_rect(gfx, cx + 2.2 * s, cy - 4.4 * s, 2.2 * s, 8.8 * s, 1.0 * s, col);
            fill_round_rect(gfx, cx + 5.6 * s, cy - 4.4 * s, 2.2 * s, 8.8 * s, 1.0 * s, col);
        }
    }
}

pub unsafe fn draw_glyph_prism(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.55 * s).max(1.2), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        let rx = 6.2 * s;
        let ry = 6.2 * s;
        (gdip().draw_line)(gfx, pen, cx, cy - ry, cx + rx, cy);
        (gdip().draw_line)(gfx, pen, cx + rx, cy, cx, cy + ry);
        (gdip().draw_line)(gfx, pen, cx, cy + ry, cx - rx, cy);
        (gdip().draw_line)(gfx, pen, cx - rx, cy, cx, cy - ry);
    }
    fill_round_rect(gfx, cx - 2.0 * s, cy - 2.0 * s, 4.0 * s, 4.0 * s, 2.0 * s, col);
}

pub unsafe fn draw_glyph_bell(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.45 * s).max(1.15), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        // Bell dome + clapper base
        (gdip().draw_line)(gfx, pen, cx - 4.8 * s, cy + 2.8 * s, cx + 4.8 * s, cy + 2.8 * s);
        (gdip().draw_line)(gfx, pen, cx - 3.6 * s, cy - 1.4 * s, cx - 4.4 * s, cy + 2.8 * s);
        (gdip().draw_line)(gfx, pen, cx + 3.6 * s, cy - 1.4 * s, cx + 4.4 * s, cy + 2.8 * s);
        (gdip().draw_line)(gfx, pen, cx - 3.6 * s, cy - 1.4 * s, cx - 1.8 * s, cy - 4.4 * s);
        (gdip().draw_line)(gfx, pen, cx + 3.6 * s, cy - 1.4 * s, cx + 1.8 * s, cy - 4.4 * s);
        (gdip().draw_line)(gfx, pen, cx - 1.8 * s, cy - 4.4 * s, cx + 1.8 * s, cy - 4.4 * s);
        (gdip().draw_line)(gfx, pen, cx, cy - 5.8 * s, cx, cy - 4.5 * s);
    }
    fill_round_rect(gfx, cx - 1.5 * s, cy + 3.6 * s, 3.0 * s, 2.2 * s, 1.1 * s, col);
}

pub unsafe fn draw_glyph_close_x(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.4 * s).max(1.1), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        let r = 3.6 * s;
        (gdip().draw_line)(gfx, pen, cx - r, cy - r, cx + r, cy + r);
        (gdip().draw_line)(gfx, pen, cx + r, cy - r, cx - r, cy + r);
    }
}

pub unsafe fn draw_glyph_battery_mini(gfx: *mut GpGraphics, cx: f32, cy: f32, s: f32, col: u32) {
    draw_round_rect(gfx, cx - 6.0 * s, cy - 3.6 * s, 10.5 * s, 7.2 * s, 2.0 * s, col, (1.25 * s).max(1.0));
    fill_round_rect(gfx, cx + 4.6 * s, cy - 1.6 * s, 1.6 * s, 3.2 * s, 0.7 * s, col);
    fill_round_rect(gfx, cx - 4.4 * s, cy - 2.0 * s, 7.0 * s, 4.0 * s, 1.0 * s, col);
}

pub unsafe fn draw_glyph_chevron_up(
    gfx: *mut GpGraphics,
    cx: f32,
    cy: f32,
    s: f32,
    col: u32,
    flip_down: bool,
) {
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if (gdip().create_pen1)(col, (1.6 * s).max(1.2), UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _p = GpPenGuard(pen);
        let dx = 3.8 * s;
        let dy = 2.4 * s;
        if flip_down {
            (gdip().draw_line)(gfx, pen, cx - dx, cy - dy * 0.7, cx, cy + dy);
            (gdip().draw_line)(gfx, pen, cx, cy + dy, cx + dx, cy - dy * 0.7);
        } else {
            (gdip().draw_line)(gfx, pen, cx - dx, cy + dy * 0.8, cx, cy - dy);
            (gdip().draw_line)(gfx, pen, cx, cy - dy, cx + dx, cy + dy * 0.8);
        }
    }
}
