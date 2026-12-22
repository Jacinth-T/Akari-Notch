use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, CLSID_D2D1Shadow, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Factory1,
    ID2D1Image, ID2D1PathGeometry, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_DASH,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED,
    D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION,
    D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT,
    D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION, D2D1_SHADOW_PROP_COLOR,
    D2D1_STROKE_STYLE_PROPERTIES1, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_HIT_TEST_METRICS, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE,
};
use windows_numerics::{Matrix3x2, Vector2};

#[inline]
fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

use crate::gfx::fonts::{FontManager, TextStyle};
use crate::gfx::icon_data::{IconId, IconWeight};
use crate::gfx::icons::IconCache;
use crate::gfx::images::ImageCache;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
    pub const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    pub const WHITE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };

    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a,
        }
    }

    pub const fn rgb_f(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn with_alpha(mut self, a: f32) -> Self {
        self.a = a;
        self
    }

    pub fn mul_alpha(mut self, k: f32) -> Self {
        self.a *= k;
        self
    }

    pub fn mix(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        Color {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    pub fn to_d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn bottom(&self) -> f32 { self.y + self.h }
    pub fn cx(&self) -> f32 { self.x + self.w * 0.5 }
    pub fn cy(&self) -> f32 { self.y + self.h * 0.5 }
    pub fn inset(&self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, (self.w - dx * 2.0).max(0.0), (self.h - dy * 2.0).max(0.0))
    }
    pub fn intersect(&self, other: Rect) -> Option<Self> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        if x1 > x0 && y1 > y0 {
            Some(Self::new(x0, y0, x1 - x0, y1 - y0))
        } else {
            None
        }
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
    pub fn to_d2d(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

#[derive(Clone, Debug)]
pub struct NotchShadowCache {
    pub key: (i32, i32, i32, i32, i32), // (w*2, h*2, r*2, ear*2, scale*100)
    pub bitmap: ID2D1Bitmap1,
    pub ox: f32,
    pub oy: f32,
    pub lw: f32,
    pub lh: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align { Left, Center, Right }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VAlign { Top, Middle, Bottom }

pub struct Canvas<'a> {
    pub dc: &'a ID2D1DeviceContext,
    pub factory: &'a ID2D1Factory1,
    pub fonts: &'a mut FontManager,
    pub icons: &'a mut IconCache,
    pub images: &'a mut ImageCache,
    pub notch_shadow: &'a mut Option<NotchShadowCache>,
    pub scale: f32,
    pub w: f32,
    pub h: f32,
    transforms: Vec<Matrix3x2>,
    layer_depth: usize,
    opacity_stack: Vec<f32>,
    brush: Option<ID2D1SolidColorBrush>,
}

impl<'a> Canvas<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        dc: &'a ID2D1DeviceContext,
        factory: &'a ID2D1Factory1,
        fonts: &'a mut FontManager,
        icons: &'a mut IconCache,
        images: &'a mut ImageCache,
        notch_shadow: &'a mut Option<NotchShadowCache>,
        scale: f32,
        w: f32,
        h: f32,
    ) -> Self {
        let brush = unsafe { dc.CreateSolidColorBrush(&Color::WHITE.to_d2d(), None).ok() };
        Self {
            dc,
            factory,
            fonts,
            icons,
            images,
            notch_shadow,
            scale,
            w,
            h,
            transforms: Vec::new(),
            layer_depth: 0,
            opacity_stack: vec![1.0],
            brush,
        }
    }

    pub fn current_opacity(&self) -> f32 {
        *self.opacity_stack.last().unwrap_or(&1.0)
    }

    pub fn push_opacity(&mut self, op: f32) {
        self.opacity_stack.push((self.current_opacity() * op).clamp(0.0, 1.0));
    }

    pub fn pop_opacity(&mut self) {
        if self.opacity_stack.len() > 1 {
            self.opacity_stack.pop();
        }
    }

    fn set_brush(&self, color: Color) -> Option<&ID2D1SolidColorBrush> {
        let b = self.brush.as_ref()?;
        let mut c = color;
        c.a *= self.current_opacity();
        unsafe { b.SetColor(&c.to_d2d()); }
        Some(b)
    }

    pub fn push_transform(&mut self, m: Matrix3x2) {
        unsafe {
            let mut cur = Matrix3x2::identity();
            self.dc.GetTransform(&mut cur);
            self.transforms.push(cur);
            let next = mul_mat(m, cur);
            self.dc.SetTransform(&next);
        }
    }

    pub fn push_translate(&mut self, dx: f32, dy: f32) {
        self.push_transform(Matrix3x2::translation(dx, dy));
    }

    pub fn push_scale_around(&mut self, cx: f32, cy: f32, sx: f32, sy: f32) {
        let m = mul_mat(
            mul_mat(Matrix3x2::translation(-cx, -cy), Matrix3x2::scale(sx, sy)),
            Matrix3x2::translation(cx, cy),
        );
        self.push_transform(m);
    }

    pub fn push_rotate_around(&mut self, cx: f32, cy: f32, deg: f32) {
        let rad = deg.to_radians();
        let (s, c) = rad.sin_cos();
        let rot = Matrix3x2 { M11: c, M12: s, M21: -s, M22: c, M31: 0.0, M32: 0.0 };
        let m = mul_mat(
            mul_mat(Matrix3x2::translation(-cx, -cy), rot),
            Matrix3x2::translation(cx, cy),
        );
        self.push_transform(m);
    }

    pub fn pop_transform(&mut self) {
        if let Some(prev) = self.transforms.pop() {
            unsafe { self.dc.SetTransform(&prev); }
        }
    }

    /// Proper matched rounded-rect layer push/pop (safe COM refcount handling).
    pub fn with_clip_rounded<F: FnOnce(&mut Self)>(&mut self, rect: Rect, r_tl: f32, r_tr: f32, r_br: f32, r_bl: f32, f: F) {
        if let Some(geom) = self.make_rrect_geom(rect, r_tl, r_tr, r_br, r_bl) {
            unsafe {
                let layer = self.dc.CreateLayer(None).ok();
                let params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: rect.to_d2d(),
                    geometricMask: std::mem::ManuallyDrop::new(Some(geom.clone().cast().unwrap())),
                    maskAntialiasMode: windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                self.dc.PushLayer(&params, layer.as_ref());
                self.layer_depth += 1;
                f(self);
                self.layer_depth -= 1;
                self.dc.PopLayer();
                let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
                let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
                drop(geom);
            }
        } else {
            self.with_clip(rect, f);
        }
    }

    pub fn with_clip<F: FnOnce(&mut Self)>(&mut self, rect: Rect, f: F) {
        unsafe {
            self.dc.PushAxisAlignedClip(&rect.to_d2d(), windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        self.layer_depth += 1;
        f(self);
        self.layer_depth -= 1;
        unsafe {
            self.dc.PopAxisAlignedClip();
        }
    }

    /// Draws `f` with optional opacity and Gaussian blur (only allocates offscreen layer when safe & blur > 0.15).
    pub fn with_opacity_blur<F: FnOnce(&mut Self)>(&mut self, rect: Rect, opacity: f32, blur_sigma: f32, f: F) {
        if opacity <= 0.002 {
            return;
        }
        if blur_sigma <= 0.15 || self.layer_depth > 0 {
            self.push_opacity(opacity);
            f(self);
            self.pop_opacity();
            return;
        }
        // Fast path: render sub-content into a small offscreen bitmap, blur it with D2D GaussianBlur, composite back.
        let pad = (blur_sigma * 2.5).ceil();
        let lw = (rect.w + pad * 2.0).max(1.0);
        let lh = (rect.h + pad * 2.0).max(1.0);
        let pw = (lw * self.scale).ceil().max(1.0) as u32;
        let ph = (lh * self.scale).ceil().max(1.0) as u32;
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * self.scale,
                dpiY: 96.0 * self.scale,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                ..Default::default()
            };
            let Ok(off) = self.dc.CreateBitmap(
                windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width: pw, height: ph },
                None,
                0,
                &props,
            ) else {
                self.push_opacity(opacity);
                f(self);
                self.pop_opacity();
                return;
            };
            let prev_target = self.dc.GetTarget().ok();
            let mut prev_transform = Matrix3x2::identity();
            self.dc.GetTransform(&mut prev_transform);
            let saved_ops = self.opacity_stack.clone();
            self.opacity_stack = vec![1.0];

            self.dc.SetTarget(&off);
            self.dc.SetTransform(&Matrix3x2::translation(-(rect.x - pad), -(rect.y - pad)));
            self.dc.Clear(Some(&Color::TRANSPARENT.to_d2d()));
            f(self);

            self.dc.SetTarget(prev_target.as_ref());
            self.dc.SetTransform(&prev_transform);
            self.opacity_stack = saved_ops;

            if let Ok(blur) = self.dc.CreateEffect(&CLSID_D2D1GaussianBlur) {
                let off_img: ID2D1Image = off.cast().unwrap();
                blur.SetInput(0, Some(&off_img), true);
                let _ = blur.SetValue(
                    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                    windows::Win32::Graphics::Direct2D::D2D1_PROPERTY_TYPE_FLOAT,
                    &blur_sigma.to_le_bytes(),
                );
                let _ = blur.SetValue(
                    D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION.0 as u32,
                    windows::Win32::Graphics::Direct2D::D2D1_PROPERTY_TYPE_ENUM,
                    &(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32).to_le_bytes(),
                );
                let total_op = (self.current_opacity() * opacity).clamp(0.0, 1.0);
                let _ = total_op;
                if let Ok(out_img) = blur.GetOutput() {
                    if total_op >= 0.995 {
                        self.dc.DrawImage(
                            &out_img,
                            Some(&pt(rect.x - pad, rect.y - pad)),
                            None,
                            D2D1_INTERPOLATION_MODE_LINEAR,
                            Default::default(),
                        );
                    } else {
                        let params = D2D1_LAYER_PARAMETERS1 {
                            contentBounds: Rect::new(rect.x - pad, rect.y - pad, lw, lh).to_d2d(),
                            geometricMask: std::mem::ManuallyDrop::new(None),
                            maskAntialiasMode: windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            maskTransform: Matrix3x2::identity(),
                            opacity: total_op,
                            opacityBrush: std::mem::ManuallyDrop::new(None),
                            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                        };
                        self.dc.PushLayer(&params, None);
                        self.dc.DrawImage(
                            &out_img,
                            Some(&pt(rect.x - pad, rect.y - pad)),
                            None,
                            D2D1_INTERPOLATION_MODE_LINEAR,
                            Default::default(),
                        );
                        self.dc.PopLayer();
                        let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
                        let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
                    }
                }
            }
        }
    }

    pub fn fill_rect(&self, rect: Rect, color: Color) {
        if color.a * self.current_opacity() <= 0.001 || rect.w <= 0.0 || rect.h <= 0.0 { return; }
        let Some(b) = self.set_brush(color) else { return };
        unsafe { self.dc.FillRectangle(&rect.to_d2d(), b); }
    }

    pub fn fill_rrect(&self, rect: Rect, radius: f32, color: Color) {
        if color.a * self.current_opacity() <= 0.001 || rect.w <= 0.0 || rect.h <= 0.0 { return; }
        let r = radius.min(rect.w * 0.5).min(rect.h * 0.5).max(0.0);
        let Some(b) = self.set_brush(color) else { return };
        unsafe {
            self.dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect.to_d2d(), radiusX: r, radiusY: r },
                b,
            );
        }
    }

    pub fn stroke_rrect(&self, rect: Rect, radius: f32, width: f32, color: Color) {
        if color.a * self.current_opacity() <= 0.001 || rect.w <= 0.0 || rect.h <= 0.0 { return; }
        let r = radius.min(rect.w * 0.5).min(rect.h * 0.5).max(0.0);
        let Some(b) = self.set_brush(color) else { return };
        unsafe {
            self.dc.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect.to_d2d(), radiusX: r, radiusY: r },
                b,
                width,
                None,
            );
        }
    }

    pub fn stroke_rrect_dashed(&self, rect: Rect, radius: f32, width: f32, color: Color) {
        if color.a * self.current_opacity() <= 0.001 || rect.w <= 0.0 || rect.h <= 0.0 { return; }
        let r = radius.min(rect.w * 0.5).min(rect.h * 0.5).max(0.0);
        let Some(b) = self.set_brush(color) else { return };
        unsafe {
            let props = D2D1_STROKE_STYLE_PROPERTIES1 {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                dashStyle: D2D1_DASH_STYLE_DASH,
                miterLimit: 4.0,
                ..Default::default()
            };
            let style: Option<ID2D1StrokeStyle> = self
                .factory
                .CreateStrokeStyle(&props, None)
                .ok()
                .and_then(|s| s.cast().ok());
            self.dc.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect.to_d2d(), radiusX: r, radiusY: r },
                b,
                width,
                style.as_ref(),
            );
        }
    }

    pub fn fill_rrect_corners(&self, rect: Rect, tl: f32, tr: f32, br: f32, bl: f32, color: Color) {
        if color.a * self.current_opacity() <= 0.001 || rect.w <= 0.0 || rect.h <= 0.0 { return; }
        let Some(geom) = self.make_rrect_geom(rect, tl, tr, br, bl) else { return };
        let Some(b) = self.set_brush(color) else { return };
        unsafe { self.dc.FillGeometry(&geom, b, None); }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, color: Color) {
        if color.a * self.current_opacity() <= 0.001 || r <= 0.0 { return; }
        let Some(b) = self.set_brush(color) else { return };
        unsafe {
            self.dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: r, radiusY: r }, b);
        }
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, r: f32, width: f32, color: Color) {
        if color.a * self.current_opacity() <= 0.001 || r <= 0.0 { return; }
        let Some(b) = self.set_brush(color) else { return };
        unsafe {
            self.dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: r, radiusY: r }, b, width, None);
        }
    }

    pub fn draw_arc(&self, cx: f32, cy: f32, r: f32, start_deg: f32, sweep_deg: f32, width: f32, color: Color) {
        if sweep_deg.abs() < 0.2 || color.a * self.current_opacity() <= 0.001 { return; }
        if sweep_deg.abs() >= 359.5 {
            self.stroke_circle(cx, cy, r, width, color);
            return;
        }
        let s = start_deg.to_radians();
        let e = (start_deg + sweep_deg).to_radians();
        let p0 = pt(cx + r * s.cos(), cy + r * s.sin());
        let p1 = pt(cx + r * e.cos(), cy + r * e.sin());
        unsafe {
            let Ok(geom) = self.factory.CreatePathGeometry() else { return };
            let Ok(sink) = geom.Open() else { return };
            sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
            let arc_size = if sweep_deg.abs() > 180.0 {
                D2D1_ARC_SIZE_LARGE
            } else {
                D2D1_ARC_SIZE_SMALL
            };
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p1,
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: if sweep_deg >= 0.0 {
                    D2D1_SWEEP_DIRECTION_CLOCKWISE
                } else {
                    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                },
                arcSize: arc_size,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            let Some(b) = self.set_brush(color) else { return };
            let style = self.icons.round_stroke();
            self.dc.DrawGeometry(&geom, b, width, style);
        }
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: Color) {
        if color.a * self.current_opacity() <= 0.001 { return; }
        let Some(b) = self.set_brush(color) else { return };
        unsafe {
            self.dc.DrawLine(pt(x1, y1), pt(x2, y2), b, width, None);
        }
    }

    pub fn stroke_polyline(&self, pts: &[(f32, f32)], width: f32, color: Color) {
        if pts.len() < 2 || color.a * self.current_opacity() <= 0.001 { return; }
        unsafe {
            let Ok(geom) = self.factory.CreatePathGeometry() else { return };
            let Ok(sink) = geom.Open() else { return };
            sink.BeginFigure(pt(pts[0].0, pts[0].1), D2D1_FIGURE_BEGIN_HOLLOW);
            for &(x, y) in &pts[1..] {
                sink.AddLine(pt(x, y));
            }
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            let Some(b) = self.set_brush(color) else { return };
            self.dc.DrawGeometry(&geom, b, width, self.icons.round_stroke());
        }
    }

    pub fn fill_linear_gradient_rect(&self, rect: Rect, vertical: bool, stops: &[(f32, Color)], radius: f32) {
        if stops.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 { return; }
        let op = self.current_opacity();
        unsafe {
            let g_stops: Vec<D2D1_GRADIENT_STOP> = stops
                .iter()
                .map(|(pos, c)| D2D1_GRADIENT_STOP {
                    position: *pos,
                    color: c.mul_alpha(op).to_d2d(),
                })
                .collect();
            let Ok(rt) = self.dc.cast::<ID2D1RenderTarget>() else { return };
            let Ok(col) = rt.CreateGradientStopCollection(
                &g_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: pt(rect.x, rect.y),
                endPoint: if vertical {
                    pt(rect.x, rect.bottom())
                } else {
                    pt(rect.right(), rect.y)
                },
            };
            let Ok(brush) = self.dc.CreateLinearGradientBrush(&props, None, &col) else { return };
            if radius > 0.0 {
                let r = radius.min(rect.w * 0.5).min(rect.h * 0.5);
                self.dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: rect.to_d2d(), radiusX: r, radiusY: r },
                    &brush,
                );
            } else {
                self.dc.FillRectangle(&rect.to_d2d(), &brush);
            }
        }
    }

    pub fn fill_area_gradient(&self, pts: &[(f32, f32)], bottom_y: f32, top_color: Color, bot_color: Color) {
        if pts.len() < 2 { return; }
        let mut min_y = bottom_y;
        for &(_, y) in pts { min_y = min_y.min(y); }
        let op = self.current_opacity();
        unsafe {
            let Ok(geom) = self.factory.CreatePathGeometry() else { return };
            let Ok(sink) = geom.Open() else { return };
            sink.BeginFigure(pt(pts[0].0, bottom_y), D2D1_FIGURE_BEGIN_FILLED);
            for &(x, y) in pts { sink.AddLine(pt(x, y)); }
            sink.AddLine(pt(pts.last().unwrap().0, bottom_y));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: top_color.mul_alpha(op).to_d2d() },
                D2D1_GRADIENT_STOP { position: 1.0, color: bot_color.mul_alpha(op).to_d2d() },
            ];
            let Ok(rt) = self.dc.cast::<ID2D1RenderTarget>() else { return };
            let Ok(col) = rt.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: pt(0.0, min_y),
                endPoint: pt(0.0, bottom_y),
            };
            let Ok(brush) = self.dc.CreateLinearGradientBrush(&props, None, &col) else { return };
            self.dc.FillGeometry(&geom, &brush, None);
        }
    }

    /// Draws the exact black notch silhouette with top concave ears + optional elevated drop shadow (cached per geometry).
    pub fn draw_notch_shape(&mut self, body: Rect, r: f32, ear: f32, shadow_opacity: f32) {
        let Some(geom) = self.make_notch_geom(body, r, ear) else { return };
        if shadow_opacity > 0.01 && self.layer_depth == 0 {
            let key = (
                (body.w * 2.0).round() as i32,
                (body.h * 2.0).round() as i32,
                (r * 2.0).round() as i32,
                (ear * 2.0).round() as i32,
                (self.scale * 100.0).round() as i32,
            );
            let cache_hit = self.notch_shadow.as_ref().is_some_and(|c| c.key == key);
            if !cache_hit {
                let pad = (16.0_f32 * 3.0).ceil() + ear.max(0.0);
                let top_extra = 2.0_f32;
                let bot_extra = 18.0_f32;
                let lw = (body.w + pad * 2.0).max(1.0);
                let lh = (body.h + top_extra + pad + bot_extra).max(1.0);
                let pw = (lw * self.scale).ceil().max(1.0) as u32;
                let ph = (lh * self.scale).ceil().max(1.0) as u32;
                let ox = -pad;
                let oy = -top_extra;
                unsafe {
                    let props = D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: 96.0 * self.scale,
                        dpiY: 96.0 * self.scale,
                        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                        ..Default::default()
                    };
                    if let Ok(cache_bmp) = self.dc.CreateBitmap(
                        windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width: pw, height: ph },
                        None,
                        0,
                        &props,
                    ) {
                        let prev_target = self.dc.GetTarget().ok();
                        let mut prev_xf = Matrix3x2::identity();
                        self.dc.GetTransform(&mut prev_xf);
                        let saved_ops = self.opacity_stack.clone();
                        self.opacity_stack = vec![1.0];

                        self.dc.SetTarget(&cache_bmp);
                        self.dc.SetTransform(&Matrix3x2::translation(-(body.x + ox), -(body.y + oy)));
                        self.dc.Clear(Some(&Color::TRANSPARENT.to_d2d()));
                        // Soft floating shadow matching CSS `0 18px 40px -10px rgb(0 0 0 / 0.7), 0 4px 12px rgb(0 0 0 / 0.35)`.
                        self.draw_geom_shadow(&geom, body, ear, 0.0, 14.0, 16.0, Color::rgba(0, 0, 0, 0.65));
                        self.draw_geom_shadow(&geom, body, ear, 0.0, 4.0, 6.0, Color::rgba(0, 0, 0, 0.35));

                        self.dc.SetTarget(prev_target.as_ref());
                        self.dc.SetTransform(&prev_xf);
                        self.opacity_stack = saved_ops;
                        *self.notch_shadow = Some(NotchShadowCache {
                            key,
                            bitmap: cache_bmp,
                            ox,
                            oy,
                            lw,
                            lh,
                        });
                    }
                }
            }
            if let Some(c) = self.notch_shadow.as_ref() {
                let op = (self.current_opacity() * shadow_opacity).clamp(0.0, 1.0);
                let dest = Rect::new(body.x + c.ox, body.y + c.oy, c.lw, c.lh);
                unsafe {
                    self.dc.DrawBitmap(
                        &c.bitmap,
                        Some(&dest.to_d2d()),
                        op,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                }
            }
        }
        let Some(b) = self.set_brush(Color::BLACK) else { return };
        unsafe { self.dc.FillGeometry(&geom, b, None); }
    }

    /// Draws a rounded-rect drop shadow (for popovers, context menus, dragged tiles).
    pub fn draw_rrect_shadow(&self, rect: Rect, r: f32, offset_y: f32, sigma: f32, color: Color) {
        if color.a * self.current_opacity() <= 0.002 { return; }
        if self.layer_depth > 0 {
            // Safe soft concentric approximation while a clip/layer is active (avoids SetTarget inside PushLayer).
            let steps = 3;
            for i in 0..steps {
                let expand = (sigma * 0.55) * (i as f32 + 1.0) / steps as f32;
                let alpha = color.a * 0.36 * (1.0 - i as f32 / (steps as f32 + 0.5));
                let sr = Rect::new(rect.x - expand, rect.y + offset_y - expand * 0.6, rect.w + expand * 2.0, rect.h + expand * 2.0);
                self.fill_rrect(sr, r + expand, color.with_alpha(alpha));
            }
            return;
        }
        let Some(geom) = self.make_rrect_geom(rect, r, r, r, r) else { return };
        self.draw_geom_shadow(&geom, rect, 0.0, 0.0, offset_y, sigma, color);
    }

    fn draw_geom_shadow(&self, geom: &ID2D1PathGeometry, bounds: Rect, extra_x: f32, ox: f32, oy: f32, sigma: f32, color: Color) {
        if self.layer_depth > 0 { return; }
        let pad = (sigma * 3.0).ceil() + extra_x;
        let lw = (bounds.w + pad * 2.0).max(1.0);
        let lh = (bounds.h + pad * 2.0).max(1.0);
        let pw = (lw * self.scale).ceil().max(1.0) as u32;
        let ph = (lh * self.scale).ceil().max(1.0) as u32;
        let origin_x = bounds.x - pad;
        let origin_y = bounds.y - pad;
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * self.scale,
                dpiY: 96.0 * self.scale,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                ..Default::default()
            };
            let Ok(off) = self.dc.CreateBitmap(
                windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width: pw, height: ph },
                None,
                0,
                &props,
            ) else { return };
            let prev_target = self.dc.GetTarget().ok();
            let mut prev_xf = Matrix3x2::identity();
            self.dc.GetTransform(&mut prev_xf);
            self.dc.SetTarget(&off);
            self.dc.SetTransform(&Matrix3x2::translation(-origin_x, -origin_y));
            self.dc.Clear(Some(&Color::TRANSPARENT.to_d2d()));
            if let Ok(br) = self.dc.CreateSolidColorBrush(&Color::BLACK.to_d2d(), None) {
                self.dc.FillGeometry(geom, &br, None);
            }
            self.dc.SetTarget(prev_target.as_ref());
            self.dc.SetTransform(&prev_xf);

            let Ok(fx) = self.dc.CreateEffect(&CLSID_D2D1Shadow) else { return };
            let off_img: ID2D1Image = off.cast().unwrap();
            fx.SetInput(0, Some(&off_img), true);
            let _ = fx.SetValue(
                D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32,
                windows::Win32::Graphics::Direct2D::D2D1_PROPERTY_TYPE_FLOAT,
                &sigma.to_le_bytes(),
            );
            let c = color.mul_alpha(self.current_opacity());
            let c_bytes: [u8; 16] = std::mem::transmute([c.r, c.g, c.b, c.a]);
            let _ = fx.SetValue(
                D2D1_SHADOW_PROP_COLOR.0 as u32,
                windows::Win32::Graphics::Direct2D::D2D1_PROPERTY_TYPE_VECTOR4,
                &c_bytes,
            );
            if let Ok(out) = fx.GetOutput() {
                self.dc.DrawImage(
                    &out,
                    Some(&pt(origin_x + ox, origin_y + oy)),
                    None,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    Default::default(),
                );
            }
        }
    }

    pub fn draw_glow_circle(&self, cx: f32, cy: f32, r: f32, glow_r: f32, color: Color) {
        if glow_r > 0.2 {
            if self.layer_depth > 0 {
                for i in 0..3 {
                    let gr = r + glow_r * (i as f32 + 1.0) / 3.0;
                    let a = color.a * 0.24 * (1.0 - i as f32 / 3.5);
                    self.fill_circle(cx, cy, gr, color.with_alpha(a));
                }
            } else {
                let bounds = Rect::new(cx - r, cy - r, r * 2.0, r * 2.0);
                if let Some(geom) = self.make_rrect_geom(bounds, r, r, r, r) {
                    self.draw_geom_shadow(&geom, bounds, 0.0, 0.0, 0.0, glow_r * 0.55, color);
                }
            }
        }
        self.fill_circle(cx, cy, r, color);
    }

    pub fn draw_icon(&mut self, id: IconId, weight: IconWeight, cx: f32, cy: f32, size: f32, color: Color) {
        if color.a * self.current_opacity() <= 0.001 || size <= 0.0 { return; }
        let s = size / 256.0;
        let op = self.current_opacity();
        self.push_translate(cx - size * 0.5, cy - size * 0.5);
        self.push_transform(Matrix3x2::scale(s, s));
        let round_stroke = self.icons.round_stroke().cloned();
        let layers = self.icons.get(id, weight);
        unsafe {
            if let Some(brush) = &self.brush {
                for layer in layers {
                    let mut c = color;
                    c.a *= op * layer.opacity;
                    brush.SetColor(&c.to_d2d());
                    if layer.stroke_width > 0.0 {
                        self.dc.DrawGeometry(
                            &layer.geometry,
                            brush,
                            layer.stroke_width,
                            round_stroke.as_ref(),
                        );
                    } else {
                        self.dc.FillGeometry(&layer.geometry, brush, None);
                    }
                }
            }
        }
        self.pop_transform();
        self.pop_transform();
    }

    pub fn draw_data_url_cover(&mut self, url: &str, dest: Rect, radius: f32, opacity: f32) -> bool {
        let Some(entry) = self.images.get_or_load_data_url(url) else { return false };
        let bmp = entry.bitmap.clone();
        let bw = entry.width;
        let bh = entry.height;
        self.draw_bitmap_cover(&bmp, bw, bh, dest, radius, opacity);
        true
    }

    pub fn draw_data_url_contain(&mut self, url: &str, dest: Rect, radius: f32, opacity: f32) -> bool {
        let Some(entry) = self.images.get_or_load_data_url(url) else { return false };
        let bmp = entry.bitmap.clone();
        let bw = entry.width;
        let bh = entry.height;
        self.draw_bitmap_contain(&bmp, bw, bh, dest, radius, opacity);
        true
    }

    pub fn draw_bitmap_cover(&self, bmp: &ID2D1Bitmap1, bw: u32, bh: u32, dest: Rect, radius: f32, opacity: f32) {
        if bw == 0 || bh == 0 || dest.w <= 0.0 || dest.h <= 0.0 { return; }
        let op = (self.current_opacity() * opacity).clamp(0.0, 1.0);
        if op <= 0.001 { return; }
        let src_ar = bw as f32 / bh as f32;
        let dst_ar = dest.w / dest.h;
        let (sx, sy, sw, sh) = if src_ar > dst_ar {
            let sw = bh as f32 * dst_ar;
            ((bw as f32 - sw) * 0.5, 0.0, sw, bh as f32)
        } else {
            let sh = bw as f32 / dst_ar;
            (0.0, (bh as f32 - sh) * 0.5, bw as f32, sh)
        };
        let src_rect = D2D_RECT_F { left: sx, top: sy, right: sx + sw, bottom: sy + sh };
        let draw_inner = |this: &Self| unsafe {
            this.dc.DrawBitmap(
                bmp,
                Some(&dest.to_d2d()),
                op,
                D2D1_INTERPOLATION_MODE_LINEAR,
                Some(&src_rect),
                None,
            );
        };
        if radius > 0.1 {
            // Draw into rounded clip layer cleanly.
            if let Some(geom) = self.make_rrect_geom(dest, radius, radius, radius, radius) {
                unsafe {
                    let params = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: dest.to_d2d(),
                        geometricMask: std::mem::ManuallyDrop::new(Some(geom.cast().unwrap())),
                        maskAntialiasMode: windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    self.dc.PushLayer(&params, None);
                    draw_inner(self);
                    self.dc.PopLayer();
                    let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
                    let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
                }
                return;
            }
        }
        draw_inner(self);
    }

    pub fn draw_bitmap_contain(&self, bmp: &ID2D1Bitmap1, bw: u32, bh: u32, dest: Rect, radius: f32, opacity: f32) {
        if bw == 0 || bh == 0 || dest.w <= 0.0 || dest.h <= 0.0 { return; }
        let s = (dest.w / bw as f32).min(dest.h / bh as f32);
        let dw = bw as f32 * s;
        let dh = bh as f32 * s;
        let inner = Rect::new(dest.x + (dest.w - dw) * 0.5, dest.y + (dest.h - dh) * 0.5, dw, dh);
        self.draw_bitmap_cover(bmp, bw, bh, inner, radius, opacity);
    }

    pub fn draw_text(
        &mut self,
        text: &str,
        rect: Rect,
        style: TextStyle,
        color: Color,
        align: Align,
        valign: VAlign,
    ) {
        if text.is_empty() || color.a * self.current_opacity() <= 0.001 || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let Ok(layout) = self.fonts.create_layout(text, style, rect.w, rect.h, align, valign) else {
            return;
        };
        let Some(b) = self.set_brush(color) else { return };
        let opts = if style.ellipsis || style.wrap {
            D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT
        } else {
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT
        };
        unsafe {
            self.dc.DrawTextLayout(
                pt(rect.x, rect.y),
                &layout,
                b,
                opts,
            );
        }
    }

    pub fn draw_text_strikethrough(
        &mut self,
        text: &str,
        rect: Rect,
        style: TextStyle,
        color: Color,
        align: Align,
        valign: VAlign,
    ) {
        if text.is_empty() || color.a * self.current_opacity() <= 0.001 { return; }
        let Ok(layout) = self.fonts.create_layout(text, style, rect.w, rect.h, align, valign) else { return };
        unsafe {
            let len = text.encode_utf16().count() as u32;
            let _ = layout.SetStrikethrough(true, DWRITE_TEXT_RANGE { startPosition: 0, length: len });
            if let Some(b) = self.set_brush(color) {
                self.dc.DrawTextLayout(
                    pt(rect.x, rect.y),
                    &layout,
                    b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
            }
        }
    }

    pub fn draw_text_underline(
        &mut self,
        text: &str,
        rect: Rect,
        style: TextStyle,
        color: Color,
        align: Align,
        valign: VAlign,
    ) {
        if text.is_empty() || color.a * self.current_opacity() <= 0.001 { return; }
        let Ok(layout) = self.fonts.create_layout(text, style, rect.w, rect.h, align, valign) else { return };
        unsafe {
            let len = text.encode_utf16().count() as u32;
            let _ = layout.SetUnderline(true, DWRITE_TEXT_RANGE { startPosition: 0, length: len });
            if let Some(b) = self.set_brush(color) {
                self.dc.DrawTextLayout(
                    pt(rect.x, rect.y),
                    &layout,
                    b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
            }
        }
    }

    pub fn measure_text(&mut self, text: &str, style: TextStyle, max_w: f32) -> (f32, f32) {
        self.fonts.measure_text(text, style, max_w)
    }

    /// Returns caret (x, y, height) for UTF-16 position `pos` inside text laid out with `style`.
    pub fn caret_pos(&mut self, text: &str, style: TextStyle, max_w: f32, utf16_pos: u32) -> (f32, f32, f32) {
        let Ok(layout) = self.fonts.create_layout(text, style, max_w, 10_000.0, Align::Left, VAlign::Top) else {
            return (0.0, 0.0, style.line_height.max(style.size * 1.2));
        };
        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let mut m = DWRITE_HIT_TEST_METRICS::default();
        unsafe {
            let _ = layout.HitTestTextPosition(utf16_pos, false, &mut x, &mut y, &mut m);
        }
        (x, y, m.height.max(style.size * 1.2))
    }

    /// Hit-tests a local (px, py) coordinate back to a UTF-16 index.
    pub fn hit_test_text(&mut self, text: &str, style: TextStyle, max_w: f32, px: f32, py: f32) -> u32 {
        let Ok(layout) = self.fonts.create_layout(text, style, max_w, 10_000.0, Align::Left, VAlign::Top) else {
            return 0;
        };
        let mut trailing = false.into();
        let mut inside = false.into();
        let mut m = DWRITE_HIT_TEST_METRICS::default();
        unsafe {
            let _ = layout.HitTestPoint(px, py, &mut trailing, &mut inside, &mut m);
        }
        if trailing.as_bool() {
            m.textPosition + m.length
        } else {
            m.textPosition
        }
    }

    pub fn text_height(&mut self, text: &str, style: TextStyle, max_w: f32) -> f32 {
        if text.is_empty() {
            return style.line_height.max(style.size * 1.2);
        }
        let Ok(layout) = self.fonts.create_layout(text, style, max_w, 10_000.0, Align::Left, VAlign::Top) else {
            return style.line_height;
        };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { let _ = layout.GetMetrics(&mut m); }
        m.height
    }

    fn make_rrect_geom(&self, rect: Rect, tl: f32, tr: f32, br: f32, bl: f32) -> Option<ID2D1PathGeometry> {
        let max_r = (rect.w * 0.5).min(rect.h * 0.5).max(0.0);
        let tl = tl.clamp(0.0, max_r);
        let tr = tr.clamp(0.0, max_r);
        let br = br.clamp(0.0, max_r);
        let bl = bl.clamp(0.0, max_r);
        let k = 0.55228475_f32;
        let (x, y, r, b) = (rect.x, rect.y, rect.right(), rect.bottom());
        unsafe {
            let geom = self.factory.CreatePathGeometry().ok()?;
            let sink = geom.Open().ok()?;
            sink.BeginFigure(pt(x + tl, y), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(pt(r - tr, y));
            if tr > 0.0 {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(r - tr + tr * k, y),
                    point2: pt(r, y + tr - tr * k),
                    point3: pt(r, y + tr),
                });
            }
            sink.AddLine(pt(r, b - br));
            if br > 0.0 {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(r, b - br + br * k),
                    point2: pt(r - br + br * k, b),
                    point3: pt(r - br, b),
                });
            }
            sink.AddLine(pt(x + bl, b));
            if bl > 0.0 {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(x + bl - bl * k, b),
                    point2: pt(x, b - bl + bl * k),
                    point3: pt(x, b - bl),
                });
            }
            sink.AddLine(pt(x, y + tl));
            if tl > 0.0 {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(x, y + tl - tl * k),
                    point2: pt(x + tl - tl * k, y),
                    point3: pt(x + tl, y),
                });
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            geom.cast().ok()
        }
    }

    /// Exact notch silhouette: concave top ears + straight sides + rounded bottom corners.
    fn make_notch_geom(&self, body: Rect, r: f32, ear: f32) -> Option<ID2D1PathGeometry> {
        let ear = ear.max(0.0).min(body.h);
        let r = r.max(0.0).min(body.w * 0.5).min(body.h);
        let (x, y, right, bottom) = (body.x, body.y, body.right(), body.bottom());
        let k = 0.55228475_f32;
        unsafe {
            let geom = self.factory.CreatePathGeometry().ok()?;
            let sink = geom.Open().ok()?;
            // Start top-left tip of left ear, curve inward downward to body left edge
            sink.BeginFigure(pt(x - ear, y), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(pt(right + ear, y));
            if ear > 0.0 {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(right + ear - ear * k, y),
                    point2: pt(right, y + ear - ear * k),
                    point3: pt(right, y + ear),
                });
            }
            sink.AddLine(pt(right, bottom - r));
            if r > 0.0 {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(right, bottom - r + r * k),
                    point2: pt(right - r + r * k, bottom),
                    point3: pt(right - r, bottom),
                });
            }
            sink.AddLine(pt(x + r, bottom));
            if r > 0.0 {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(x + r - r * k, bottom),
                    point2: pt(x, bottom - r + r * k),
                    point3: pt(x, bottom - r),
                });
            }
            sink.AddLine(pt(x, y + ear));
            if ear > 0.0 {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(x, y + ear - ear * k),
                    point2: pt(x - ear + ear * k, y),
                    point3: pt(x - ear, y),
                });
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            geom.cast().ok()
        }
    }
}

#[inline]
fn mul_mat(a: Matrix3x2, b: Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21,
        M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21,
        M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31,
        M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}
