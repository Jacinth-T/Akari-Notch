use std::collections::{HashMap, VecDeque};

use base64::Engine;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap1, ID2D1DeviceContext, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

const MAX_ENTRIES: usize = 96;

pub struct CachedBitmap {
    pub bitmap: ID2D1Bitmap1,
    pub width: u32,
    pub height: u32,
}

pub struct ImageCache {
    dc: ID2D1DeviceContext,
    map: HashMap<String, Option<CachedBitmap>>,
    order: VecDeque<String>,
}

impl ImageCache {
    pub fn new(dc: ID2D1DeviceContext) -> Self {
        Self {
            dc,
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn get_or_load_data_url(&mut self, data_url: &str) -> Option<&CachedBitmap> {
        // Use a compact hash key if the data URL is large.
        let key = short_key(data_url);
        if !self.map.contains_key(&key) {
            let bmp = decode_data_url(data_url).and_then(|img| self.upload_rgba(&img));
            self.insert(key.clone(), bmp);
        }
        self.map.get(&key).and_then(|o| o.as_ref())
    }

    pub fn get_or_load_file(&mut self, path: &str) -> Option<&CachedBitmap> {
        let key = format!("file:{path}");
        if !self.map.contains_key(&key) {
            let bmp = image::open(path)
                .ok()
                .map(|i| i.to_rgba8())
                .and_then(|img| self.upload_rgba(&img));
            self.insert(key.clone(), bmp);
        }
        self.map.get(&key).and_then(|o| o.as_ref())
    }

    pub fn get_or_load_url_bytes(&mut self, key: &str, bytes: &[u8]) -> Option<&CachedBitmap> {
        if !self.map.contains_key(key) {
            let bmp = image::load_from_memory(bytes)
                .ok()
                .map(|i| i.to_rgba8())
                .and_then(|img| self.upload_rgba(&img));
            self.insert(key.to_string(), bmp);
        }
        self.map.get(key).and_then(|o| o.as_ref())
    }

    pub fn has_key(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    pub fn get_by_key(&self, key: &str) -> Option<&CachedBitmap> {
        self.map.get(key).and_then(|o| o.as_ref())
    }

    pub fn insert_bytes(&mut self, key: String, bytes: &[u8]) -> bool {
        let bmp = image::load_from_memory(bytes)
            .ok()
            .map(|i| i.to_rgba8())
            .and_then(|img| self.upload_rgba(&img));
        let ok = bmp.is_some();
        self.insert(key, bmp);
        ok
    }

    pub fn clear_failed(&mut self, key: &str) {
        if matches!(self.map.get(key), Some(None)) {
            self.map.remove(key);
            self.order.retain(|k| k != key);
        }
    }

    fn insert(&mut self, key: String, bmp: Option<CachedBitmap>) {
        if self.map.contains_key(&key) {
            self.order.retain(|k| k != &key);
        } else if self.map.len() >= MAX_ENTRIES {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            }
        }
        self.order.push_back(key.clone());
        self.map.insert(key, bmp);
    }

    fn upload_rgba(&self, img: &image::RgbaImage) -> Option<CachedBitmap> {
        let (w, h) = img.dimensions();
        if w == 0 || h == 0 {
            return None;
        }
        // Convert straight RGBA -> premultiplied BGRA for Direct2D.
        let src = img.as_raw();
        let mut bgra = vec![0u8; src.len()];
        for i in (0..src.len()).step_by(4) {
            let r = src[i] as f32;
            let g = src[i + 1] as f32;
            let b = src[i + 2] as f32;
            let a = src[i + 3] as f32 / 255.0;
            bgra[i] = (b * a).round() as u8;
            bgra[i + 1] = (g * a).round() as u8;
            bgra[i + 2] = (r * a).round() as u8;
            bgra[i + 3] = src[i + 3];
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        let bitmap = unsafe {
            self.dc
                .CreateBitmap(
                    windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                        width: w,
                        height: h,
                    },
                    Some(bgra.as_ptr() as *const _),
                    w * 4,
                    &props,
                )
                .ok()?
        };
        Some(CachedBitmap {
            bitmap,
            width: w,
            height: h,
        })
    }
}

pub fn decode_data_url(url: &str) -> Option<image::RgbaImage> {
    let rest = url.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let bytes = if meta.ends_with(";base64") {
        base64::engine::general_purpose::STANDARD.decode(payload).ok()?
    } else {
        return None;
    };
    image::load_from_memory(&bytes).ok().map(|i| i.to_rgba8())
}

fn short_key(data_url: &str) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    data_url.hash(&mut h);
    format!("du:{:016x}:{}", h.finish(), data_url.len())
}
