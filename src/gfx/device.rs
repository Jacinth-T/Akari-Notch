use std::path::Path;

use windows::core::Interface;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEBUG_LEVEL_NONE, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_FACTORY_OPTIONS, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_MAP_OPTIONS_READ,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};

use crate::gfx::canvas::{Canvas, RenderCache};
use crate::gfx::fonts::FontManager;
use crate::gfx::icons::IconCache;
use crate::gfx::images::ImageCache;

pub const LOGICAL_W: f32 = 760.0;
pub const LOGICAL_H: f32 = 560.0;
pub const MAX_FPS: u32 = 60;

pub struct GfxDevice {
    pub d3d: ID3D11Device,
    pub d2d_factory: ID2D1Factory1,
    pub d2d_device: ID2D1Device,
    pub dc: ID2D1DeviceContext,
    pub fonts: FontManager,
    pub icons: IconCache,
    pub images: ImageCache,
    // Present only in windowed mode (None for headless PNG rendering).
    dcomp_device: Option<IDCompositionDevice>,
    _dcomp_target: Option<IDCompositionTarget>,
    _dcomp_visual: Option<IDCompositionVisual>,
    swap_chain: Option<IDXGISwapChain1>,
    target_bmp: Option<ID2D1Bitmap1>,
    render_cache: RenderCache,
    pub scale: f32,
    pub pixel_w: u32,
    pub pixel_h: u32,
}

impl GfxDevice {
    pub fn new_for_window(hwnd: HWND, scale: f32) -> windows::core::Result<Self> {
        let mut dev = Self::create_core(scale)?;
        unsafe {
            let dxgi_device: IDXGIDevice = dev.d3d.cast()?;
            let dxgi_adapter = dxgi_device.GetAdapter()?;
            let dxgi_factory: IDXGIFactory2 = dxgi_adapter.GetParent()?;

            let (pw, ph) =
                crate::backend::display::scaled_size(LOGICAL_W as f64, LOGICAL_H as f64, scale as f64);
            let pixel_w = pw.max(1) as u32;
            let pixel_h = ph.max(1) as u32;

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: pixel_w,
                Height: pixel_h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            let swap_chain = dxgi_factory.CreateSwapChainForComposition(&dxgi_device, &desc, None)?;
            if crate::perf::enabled() {
                if let Ok(a1) = dxgi_adapter.cast::<windows::Win32::Graphics::Dxgi::IDXGIAdapter1>() {
                    if let Ok(ad) = a1.GetDesc1() {
                        let end = ad.Description.iter().position(|&c| c == 0).unwrap_or(ad.Description.len());
                        let name = String::from_utf16_lossy(&ad.Description[..end]);
                        crate::perf::log(&format!(
                            "INIT adapter={name:?} vendor=0x{:04x} device=0x{:04x} software={} buffers={} swap_effect={:?} present_interval=1 max_fps={MAX_FPS} scale={scale:.2} px={pixel_w}x{pixel_h}",
                            ad.VendorId,
                            ad.DeviceId,
                            (ad.Flags & 2) != 0,
                            desc.BufferCount,
                            desc.SwapEffect.0
                        ));
                    }
                }
            }

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let target = dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let visual = dcomp_device.CreateVisual()?;
            visual.SetContent(&swap_chain)?;
            target.SetRoot(&visual)?;
            dcomp_device.Commit()?;

            let target_bmp = Self::make_target_bitmap(&dev.dc, &swap_chain, scale)?;

            dev.dcomp_device = Some(dcomp_device);
            dev._dcomp_target = Some(target);
            dev._dcomp_visual = Some(visual);
            dev.swap_chain = Some(swap_chain);
            dev.target_bmp = Some(target_bmp);
            dev.pixel_w = pixel_w;
            dev.pixel_h = pixel_h;
        }
        Ok(dev)
    }

    pub fn new_headless(scale: f32) -> windows::core::Result<Self> {
        Self::create_core(scale)
    }

    fn create_core(scale: f32) -> windows::core::Result<Self> {
        unsafe {
            let levels = [
                D3D_FEATURE_LEVEL_11_1,
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
                D3D_FEATURE_LEVEL_10_0,
            ];
            let mut d3d: Option<ID3D11Device> = None;
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
            let res = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                windows::Win32::Foundation::HMODULE::default(),
                flags,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            );
            if res.is_err() || d3d.is_none() {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    windows::Win32::Foundation::HMODULE::default(),
                    flags,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut d3d),
                    None,
                    None,
                )?;
            }
            let d3d = d3d.expect("D3D11 device");
            let dxgi_device: IDXGIDevice = d3d.cast()?;

            let opts = D2D1_FACTORY_OPTIONS {
                debugLevel: D2D1_DEBUG_LEVEL_NONE,
            };
            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&opts))?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
            let dc = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            // Grayscale AA is required for crisp text over transparent/alpha surfaces.
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.SetDpi(96.0 * scale, 96.0 * scale);

            let fonts = FontManager::new()?;
            let icons = IconCache::new(d2d_factory.clone());
            let images = ImageCache::new(dc.clone());
            let render_cache = RenderCache::new(&dc);

            let (pw, ph) =
                crate::backend::display::scaled_size(LOGICAL_W as f64, LOGICAL_H as f64, scale as f64);
            Ok(Self {
                d3d,
                d2d_factory,
                d2d_device,
                dc,
                fonts,
                icons,
                images,
                dcomp_device: None,
                _dcomp_target: None,
                _dcomp_visual: None,
                swap_chain: None,
                target_bmp: None,
                render_cache,
                scale,
                pixel_w: pw.max(1) as u32,
                pixel_h: ph.max(1) as u32,
            })
        }
    }

    unsafe fn make_target_bitmap(
        dc: &ID2D1DeviceContext,
        swap_chain: &IDXGISwapChain1,
        scale: f32,
    ) -> windows::core::Result<ID2D1Bitmap1> {
        let surface: IDXGISurface = swap_chain.GetBuffer(0)?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0 * scale,
            dpiY: 96.0 * scale,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        dc.CreateBitmapFromDxgiSurface(&surface, Some(&props))
    }

    pub fn set_scale(&mut self, scale: f32) -> windows::core::Result<()> {
        if !scale.is_finite() || scale <= 0.0 {
            return Ok(());
        }
        let scale = scale.max(0.5);
        if (self.scale - scale).abs() < 0.001 && self.target_bmp.is_some() {
            return Ok(());
        }
        let (pw, ph) =
            crate::backend::display::scaled_size(LOGICAL_W as f64, LOGICAL_H as f64, scale as f64);
        let pixel_w = pw.max(1) as u32;
        let pixel_h = ph.max(1) as u32;
        unsafe {
            self.dc.SetTarget(None);
            let old_bmp = self.target_bmp.take();
            if let Some(sc) = &self.swap_chain {
                if let Err(e) = sc.ResizeBuffers(2, pixel_w, pixel_h, DXGI_FORMAT_B8G8R8A8_UNORM, Default::default()) {
                    self.target_bmp = old_bmp;
                    return Err(e);
                }
                match Self::make_target_bitmap(&self.dc, sc, scale) {
                    Ok(bmp) => self.target_bmp = Some(bmp),
                    Err(e) => {
                        let _ = sc.ResizeBuffers(2, self.pixel_w, self.pixel_h, DXGI_FORMAT_B8G8R8A8_UNORM, Default::default());
                        self.target_bmp = Self::make_target_bitmap(&self.dc, sc, self.scale).ok();
                        return Err(e);
                    }
                }
            }
            self.dc.SetDpi(96.0 * scale, 96.0 * scale);
        }
        self.scale = scale;
        self.pixel_w = pixel_w;
        self.pixel_h = pixel_h;
        self.render_cache.clear_size_dependent();
        Ok(())
    }

    pub fn is_device_lost_error(err: &windows::core::Error) -> bool {
        let code = err.code().0 as u32;
        matches!(code, 0x887A0005 | 0x887A0007 | 0x8899000C)
    }

    pub fn render<F>(&mut self, dt_secs: f32, draw: F) -> windows::core::Result<()>
    where
        F: FnOnce(&mut Canvas<'_>),
    {
        let Some(target) = self.target_bmp.clone() else {
            return Ok(());
        };
        let perf_on = crate::perf::enabled();
        let draw_t0 = if perf_on {
            crate::perf::reset_counts();
            Some(std::time::Instant::now())
        } else {
            None
        };
        unsafe {
            self.dc.SetTarget(&target);
            self.dc.SetDpi(96.0 * self.scale, 96.0 * self.scale);
            self.dc.BeginDraw();
            self.dc.Clear(Some(&windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
            self.dc.SetTransform(&windows_numerics::Matrix3x2::identity());

            {
                let mut canvas = Canvas::new(
                    &self.dc,
                    &self.d2d_factory,
                    &mut self.fonts,
                    &mut self.icons,
                    &mut self.images,
                    &self.render_cache,
                    self.scale,
                    LOGICAL_W,
                    LOGICAL_H,
                );
                draw(&mut canvas);
            }

            self.dc.EndDraw(None, None)?;
            self.dc.SetTarget(None);
            let draw_cpu_ms = draw_t0.map(|t| t.elapsed().as_secs_f64() * 1000.0).unwrap_or(0.0);
            let pres_t0 = perf_on.then(std::time::Instant::now);
            if let Some(sc) = &self.swap_chain {
                let hr = sc.Present(1, Default::default());
                if hr.is_err() {
                    return Err(windows::core::Error::from_hresult(hr));
                }
            }
            if let Some(dcomp) = &self.dcomp_device {
                dcomp.Commit()?;
            }
            if perf_on {
                let pres_ms = pres_t0.map(|t| t.elapsed().as_secs_f64() * 1000.0).unwrap_or(0.0);
                crate::perf::record_frame(dt_secs, draw_cpu_ms, pres_ms);
            }
        }
        Ok(())
    }

    /// Renders a frame to an offscreen premultiplied target, composites over optional backdrop color, and writes PNG.
    pub fn render_to_png<F>(
        &mut self,
        w_dip: f32,
        h_dip: f32,
        backdrop: Option<[u8; 3]>,
        out_path: &Path,
        draw: F,
    ) -> Result<(), String>
    where
        F: FnOnce(&mut Canvas<'_>),
    {
        let pw = (w_dip * self.scale).round().max(1.0) as u32;
        let ph = (h_dip * self.scale).round().max(1.0) as u32;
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
            let target = self
                .dc
                .CreateBitmap(
                    windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                        width: pw,
                        height: ph,
                    },
                    None,
                    0,
                    &props,
                )
                .map_err(|e| e.to_string())?;

            self.dc.SetTarget(&target);
            self.dc.SetDpi(96.0 * self.scale, 96.0 * self.scale);
            self.dc.BeginDraw();
            let clear = if let Some([r, g, b]) = backdrop {
                windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                    a: 1.0,
                }
            } else {
                windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }
            };
            self.dc.Clear(Some(&clear));
            self.dc.SetTransform(&windows_numerics::Matrix3x2::identity());

            {
                let mut canvas = Canvas::new(
                    &self.dc,
                    &self.d2d_factory,
                    &mut self.fonts,
                    &mut self.icons,
                    &mut self.images,
                    &self.render_cache,
                    self.scale,
                    w_dip,
                    h_dip,
                );
                draw(&mut canvas);
            }

            self.dc.EndDraw(None, None).map_err(|e| e.to_string())?;
            self.dc.SetTarget(None);

            let cpu_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * self.scale,
                dpiY: 96.0 * self.scale,
                bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let cpu = self
                .dc
                .CreateBitmap(
                    windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                        width: pw,
                        height: ph,
                    },
                    None,
                    0,
                    &cpu_props,
                )
                .map_err(|e| e.to_string())?;
            cpu.CopyFromBitmap(None, &target, None)
                .map_err(|e| e.to_string())?;
            let mapped = cpu.Map(D2D1_MAP_OPTIONS_READ).map_err(|e| e.to_string())?;
            let mut rgba = vec![0u8; (pw * ph * 4) as usize];
            for y in 0..ph as usize {
                let src = std::slice::from_raw_parts(
                    mapped.bits.add(y * mapped.pitch as usize),
                    pw as usize * 4,
                );
                for x in 0..pw as usize {
                    let b = src[x * 4] as f32;
                    let g = src[x * 4 + 1] as f32;
                    let r = src[x * 4 + 2] as f32;
                    let a = src[x * 4 + 3] as f32;
                    let dst = &mut rgba[(y * pw as usize + x) * 4..(y * pw as usize + x + 1) * 4];
                    if a > 0.0 {
                        let inv = 255.0 / a;
                        dst[0] = (r * inv).clamp(0.0, 255.0) as u8;
                        dst[1] = (g * inv).clamp(0.0, 255.0) as u8;
                        dst[2] = (b * inv).clamp(0.0, 255.0) as u8;
                        dst[3] = a as u8;
                    }
                }
            }
            let _ = cpu.Unmap();
            if let Some(p) = out_path.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            image::RgbaImage::from_raw(pw, ph, rgba)
                .ok_or_else(|| "rgba buffer".to_string())?
                .save(out_path)
                .map_err(|e| e.to_string())
        }
    }
}
