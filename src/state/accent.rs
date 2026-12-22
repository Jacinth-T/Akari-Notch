//! Bright accent color extraction from album art (exact port of `src/lib/accent.ts`).

use std::collections::{HashMap, VecDeque};

use crate::gfx::images::decode_data_url;

const MAX_CACHE: usize = 32;
const FALLBACK: [f32; 3] = [1.0, 1.0, 1.0];

pub struct AccentCache {
    map: HashMap<String, [f32; 3]>,
    order: VecDeque<String>,
}

impl Default for AccentCache {
    fn default() -> Self {
        Self { map: HashMap::new(), order: VecDeque::new() }
    }
}

impl AccentCache {
    pub fn from_data_url(&mut self, src: Option<&str>) -> [f32; 3] {
        let Some(src) = src else { return FALLBACK };
        if let Some(&c) = self.map.get(src) {
            return c;
        }
        let color = decode_data_url(src)
            .map(|img| extract_from_rgba(&img))
            .unwrap_or(FALLBACK);
        if self.map.len() >= MAX_CACHE {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            }
        }
        self.order.push_back(src.to_string());
        self.map.insert(src.to_string(), color);
        color
    }
}

pub fn extract_from_rgba(img: &image::RgbaImage) -> [f32; 3] {
    let small = image::imageops::resize(img, 24, 24, image::imageops::FilterType::Triangle);
    let (mut r, mut g, mut b, mut total) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for px in small.pixels() {
        let (_, s, l) = rgb_to_hsl(px[0] as f64, px[1] as f64, px[2] as f64);
        let weight = s * s * (1.0 - (l - 0.5).abs() * 2.0) + 0.001;
        r += px[0] as f64 * weight;
        g += px[1] as f64 * weight;
        b += px[2] as f64 * weight;
        total += weight;
    }
    if total <= 0.0 {
        return FALLBACK;
    }
    let (h, s, l) = rgb_to_hsl(r / total, g / total, b / total);
    if s < 0.12 {
        FALLBACK
    } else {
        hsl_to_rgb(h, (s * 1.15 + 0.1).min(1.0), l.clamp(0.6, 0.72))
    }
}

fn rgb_to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < 1e-9 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if (max - r).abs() < 1e-9 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-9 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> [f32; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h / 60.0).rem_euclid(6.0);
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r1, g1, b1) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [(r1 + m) as f32, (g1 + m) as f32, (b1 + m) as f32]
}
