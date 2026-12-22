use std::collections::HashMap;

use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFactory2, IDWriteFactory5, IDWriteFactory6,
    IDWriteFontCollection, IDWriteFontCollection1, IDWriteFontFallback, IDWriteFontFile,
    IDWriteInMemoryFontFileLoader, IDWriteTextFormat, IDWriteTextFormat1,
    IDWriteTextFormat3, IDWriteTextLayout, IDWriteTextLayout1, IDWriteTypography,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_AXIS_TAG, DWRITE_FONT_AXIS_VALUE,
    DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_FAR,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_READING_DIRECTION_LEFT_TO_RIGHT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};

const INTER_TTF: &[u8] = include_bytes!("../../assets/fonts/InterVariable.ttf");
const OXANIUM_TTF: &[u8] = include_bytes!("../../assets/fonts/OxaniumVariable.ttf");
const AUDIOWIDE_TTF: &[u8] = include_bytes!("../../assets/fonts/Audiowide-Regular.ttf");

const TAG_WGHT: DWRITE_FONT_AXIS_TAG = DWRITE_FONT_AXIS_TAG(u32::from_le_bytes(*b"wght"));
const TAG_OPSZ: DWRITE_FONT_AXIS_TAG = DWRITE_FONT_AXIS_TAG(u32::from_le_bytes(*b"opsz"));
const FEAT_SS03: DWRITE_FONT_FEATURE_TAG = DWRITE_FONT_FEATURE_TAG(u32::from_le_bytes(*b"ss03"));
const FEAT_CV05: DWRITE_FONT_FEATURE_TAG = DWRITE_FONT_FEATURE_TAG(u32::from_le_bytes(*b"cv05"));
const FEAT_TNUM: DWRITE_FONT_FEATURE_TAG = DWRITE_FONT_FEATURE_TAG(u32::from_le_bytes(*b"tnum"));

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontFamily {
    Inter,
    Oxanium,
    Audiowide,
    Mono,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub family: FontFamily,
    pub size: f32,
    pub line_height: f32, // 0.0 = natural
    pub weight: u16,      // 200..900
    pub tracking_em: f32, // CSS letter-spacing in em
    pub tabular: bool,
    pub italic: bool,
    pub ellipsis: bool,
    pub wrap: bool,
}

impl TextStyle {
    pub const fn caption(family: FontFamily) -> Self {
        Self { family, size: 11.0, line_height: 14.0, weight: 400, tracking_em: 0.01, tabular: false, italic: false, ellipsis: true, wrap: false }
    }
    pub const fn footnote(family: FontFamily) -> Self {
        Self { family, size: 12.0, line_height: 16.0, weight: 400, tracking_em: 0.0, tabular: false, italic: false, ellipsis: true, wrap: false }
    }
    pub const fn body(family: FontFamily) -> Self {
        Self { family, size: 13.0, line_height: 18.0, weight: 400, tracking_em: -0.006, tabular: false, italic: false, ellipsis: true, wrap: false }
    }
    pub const fn title(family: FontFamily) -> Self {
        Self { family, size: 15.0, line_height: 20.0, weight: 600, tracking_em: -0.012, tabular: false, italic: false, ellipsis: true, wrap: false }
    }
    pub const fn display(family: FontFamily) -> Self {
        Self { family, size: 22.0, line_height: 26.0, weight: 600, tracking_em: -0.022, tabular: false, italic: false, ellipsis: true, wrap: false }
    }
    pub const fn weight(mut self, w: u16) -> Self { self.weight = w; self }
    pub const fn size(mut self, s: f32) -> Self { self.size = s; self }
    pub const fn lh(mut self, l: f32) -> Self { self.line_height = l; self }
    pub const fn tracking(mut self, t: f32) -> Self { self.tracking_em = t; self }
    pub const fn tabular(mut self) -> Self { self.tabular = true; self }
    pub const fn italic(mut self) -> Self { self.italic = true; self }
    pub const fn wrap(mut self) -> Self { self.wrap = true; self.ellipsis = false; self }
    pub const fn no_ellipsis(mut self) -> Self { self.ellipsis = false; self }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FormatKey {
    family: FontFamily,
    size_tenth: u32,
    lh_tenth: u32,
    weight: u16,
    italic: bool,
    wrap: bool,
    ellipsis: bool,
}

struct LoaderGuard {
    factory: IDWriteFactory,
    loader: IDWriteInMemoryFontFileLoader,
}

impl Drop for LoaderGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = self.factory.UnregisterFontFileLoader(&self.loader);
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct LayoutKey {
    text: String,
    family: FontFamily,
    size_tenth: u32,
    lh_tenth: u32,
    weight: u16,
    tracking_ten_k: i32,
    flags: u8,
    max_w_tenth: i32,
    max_h_tenth: i32,
    align: u8,
    valign: u8,
}

pub struct FontManager {
    pub factory: IDWriteFactory,
    factory6: Option<IDWriteFactory6>,
    collection: Option<IDWriteFontCollection>,
    fallback: Option<IDWriteFontFallback>,
    typo_default: IDWriteTypography,
    typo_tabular: IDWriteTypography,
    formats: HashMap<FormatKey, IDWriteTextFormat>,
    layouts: HashMap<LayoutKey, IDWriteTextLayout>,
    layout_order: std::collections::VecDeque<LayoutKey>,
    // Declared last so formats/collection drop before unregistering the in-memory font loader.
    _loader_guard: Option<LoaderGuard>,
}

impl FontManager {
    pub fn new() -> windows::core::Result<Self> {
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let factory5: Option<IDWriteFactory5> = factory.cast().ok();
            let factory6: Option<IDWriteFactory6> = factory.cast().ok();
            let factory2: Option<IDWriteFactory2> = factory.cast().ok();

            let mut _loader_guard: Option<LoaderGuard> = None;
            let mut collection: Option<IDWriteFontCollection> = None;

            if let Some(ref f5) = factory5 {
                if let Ok(l) = f5.CreateInMemoryFontFileLoader() {
                    if f5.RegisterFontFileLoader(&l).is_ok() {
                        let guard = LoaderGuard { factory: factory.clone(), loader: l.clone() };
                        if let Ok(builder) = f5.CreateFontSetBuilder() {
                            let base_f: IDWriteFactory = f5.cast()?;
                            for bytes in [INTER_TTF, OXANIUM_TTF, AUDIOWIDE_TTF] {
                                let file: IDWriteFontFile = l.CreateInMemoryFontFileReference(
                                    &base_f,
                                    bytes.as_ptr() as *const _,
                                    bytes.len() as u32,
                                    None,
                                )?;
                                let _ = builder.AddFontFile(&file);
                            }
                            if let Ok(font_set) = builder.CreateFontSet() {
                                if let Ok(col1) = f5.CreateFontCollectionFromFontSet(&font_set) {
                                    let col: IDWriteFontCollection1 = col1;
                                    collection = col.cast().ok();
                                }
                            }
                        }
                        _loader_guard = Some(guard);
                    }
                }
            }

            let fallback = factory2
                .as_ref()
                .and_then(|f2| f2.GetSystemFontFallback().ok());

            // Default Inter OpenType features: ss03 (curly quotes) + cv05 (l with tail).
            let typo_default = factory.CreateTypography()?;
            let _ = typo_default.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: FEAT_SS03,
                parameter: 1,
            });
            let _ = typo_default.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: FEAT_CV05,
                parameter: 1,
            });

            let typo_tabular = factory.CreateTypography()?;
            let _ = typo_tabular.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: FEAT_SS03,
                parameter: 1,
            });
            let _ = typo_tabular.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: FEAT_CV05,
                parameter: 1,
            });
            let _ = typo_tabular.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: FEAT_TNUM,
                parameter: 1,
            });

            Ok(Self {
                factory,
                factory6,
                collection,
                fallback,
                typo_default,
                typo_tabular,
                formats: HashMap::new(),
                layouts: HashMap::new(),
                layout_order: std::collections::VecDeque::new(),
                _loader_guard,
            })
        }
    }

    fn get_format(&mut self, style: TextStyle) -> windows::core::Result<IDWriteTextFormat> {
        let key = FormatKey {
            family: style.family,
            size_tenth: (style.size * 10.0).round() as u32,
            lh_tenth: (style.line_height * 10.0).round() as u32,
            weight: style.weight,
            italic: style.italic,
            wrap: style.wrap,
            ellipsis: style.ellipsis,
        };
        if let Some(f) = self.formats.get(&key) {
            return Ok(f.clone());
        }

        let family_name: PCWSTR = match style.family {
            FontFamily::Inter => w!("Inter"),
            FontFamily::Oxanium => w!("Oxanium"),
            FontFamily::Audiowide => w!("Audiowide"),
            FontFamily::Mono => w!("Consolas"),
        };
        let use_custom = style.family != FontFamily::Mono;
        let col = if use_custom { self.collection.as_ref() } else { None };

        let fmt: IDWriteTextFormat = unsafe {
            if use_custom {
                if let Some(ref f6) = self.factory6 {
                    let axes: Vec<DWRITE_FONT_AXIS_VALUE> = match style.family {
                        FontFamily::Inter => vec![
                            DWRITE_FONT_AXIS_VALUE {
                                axisTag: TAG_WGHT,
                                value: style.weight as f32,
                            },
                            DWRITE_FONT_AXIS_VALUE {
                                axisTag: TAG_OPSZ,
                                value: style.size.clamp(14.0, 32.0),
                            },
                        ],
                        FontFamily::Oxanium => vec![DWRITE_FONT_AXIS_VALUE {
                            axisTag: TAG_WGHT,
                            value: style.weight.clamp(200, 800) as f32,
                        }],
                        FontFamily::Audiowide => vec![DWRITE_FONT_AXIS_VALUE {
                            axisTag: TAG_WGHT,
                            value: 400.0,
                        }],
                        FontFamily::Mono => Vec::new(),
                    };
                    if let Ok(fmt3) = f6.CreateTextFormat(family_name, col, &axes, style.size, w!("en-GB")) {
                        let base: IDWriteTextFormat3 = fmt3;
                        base.cast()?
                    } else {
                        self.factory.CreateTextFormat(
                            family_name,
                            col,
                            DWRITE_FONT_WEIGHT(style.weight as i32),
                            if style.italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL },
                            DWRITE_FONT_STRETCH_NORMAL,
                            style.size,
                            w!("en-GB"),
                        )?
                    }
                } else {
                    self.factory.CreateTextFormat(
                        family_name,
                        col,
                        DWRITE_FONT_WEIGHT(style.weight as i32),
                        if style.italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL },
                        DWRITE_FONT_STRETCH_NORMAL,
                        style.size,
                        w!("en-GB"),
                    )?
                }
            } else {
                self.factory.CreateTextFormat(
                    family_name,
                    None,
                    DWRITE_FONT_WEIGHT(style.weight as i32),
                    if style.italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL },
                    DWRITE_FONT_STRETCH_NORMAL,
                    style.size,
                    w!("en-GB"),
                )?
            }
        };

        unsafe {
            let _ = fmt.SetReadingDirection(DWRITE_READING_DIRECTION_LEFT_TO_RIGHT);
            let _ = fmt.SetWordWrapping(if style.wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            if style.line_height > 0.0 {
                // Match CSS metric overrides for Oxanium (ascent 0.94, descent 0.25 -> baseline ~0.79 * lh)
                let baseline = if style.family == FontFamily::Oxanium {
                    style.line_height * 0.78
                } else {
                    style.line_height * 0.78
                };
                let _ = fmt.SetLineSpacing(
                    DWRITE_LINE_SPACING_METHOD_UNIFORM,
                    style.line_height,
                    baseline,
                );
            }
            if style.ellipsis {
                if let Ok(sign) = self.factory.CreateEllipsisTrimmingSign(&fmt) {
                    let trim = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    };
                    let _ = fmt.SetTrimming(&trim, Some(&sign));
                }
            }
            if let Some(ref fb) = self.fallback {
                if let Ok(f1) = fmt.cast::<IDWriteTextFormat1>() {
                    let _ = f1.SetFontFallback(fb);
                }
            }
        }

        self.formats.insert(key, fmt.clone());
        Ok(fmt)
    }

    pub fn create_layout(
        &mut self,
        text: &str,
        style: TextStyle,
        max_w: f32,
        max_h: f32,
        align: crate::gfx::canvas::Align,
        valign: crate::gfx::canvas::VAlign,
    ) -> windows::core::Result<IDWriteTextLayout> {
        let can_cache = text.len() <= 160;
        let cache_key = can_cache.then(|| {
            let flags = (style.tabular as u8)
                | ((style.italic as u8) << 1)
                | ((style.ellipsis as u8) << 2)
                | ((style.wrap as u8) << 3);
            LayoutKey {
                text: text.to_string(),
                family: style.family,
                size_tenth: (style.size * 10.0).round() as u32,
                lh_tenth: (style.line_height * 10.0).round() as u32,
                weight: style.weight,
                tracking_ten_k: (style.tracking_em * 10_000.0).round() as i32,
                flags,
                max_w_tenth: (max_w.max(0.0).min(100_000.0) * 10.0).round() as i32,
                max_h_tenth: (max_h.max(0.0).min(100_000.0) * 10.0).round() as i32,
                align: align as u8,
                valign: valign as u8,
            }
        });
        if let Some(ref k) = cache_key {
            if let Some(cached) = self.layouts.get(k) {
                return Ok(cached.clone());
            }
        }
        let fmt = self.get_format(style)?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        let utf16_len = wide.len();
        unsafe {
            let layout = self.factory.CreateTextLayout(
                &wide,
                &fmt,
                max_w.max(0.0),
                max_h.max(0.0),
            )?;
            crate::perf::inc_text_layout();
            let _ = layout.SetTextAlignment(match align {
                crate::gfx::canvas::Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                crate::gfx::canvas::Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                crate::gfx::canvas::Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = layout.SetParagraphAlignment(match valign {
                crate::gfx::canvas::VAlign::Top => DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                crate::gfx::canvas::VAlign::Middle => DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                crate::gfx::canvas::VAlign::Bottom => DWRITE_PARAGRAPH_ALIGNMENT_FAR,
            });

            if utf16_len > 0 {
                let range = DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: utf16_len as u32,
                };
                if style.family == FontFamily::Inter {
                    let typo = if style.tabular { &self.typo_tabular } else { &self.typo_default };
                    let _ = layout.SetTypography(typo, range);
                }
                if style.italic && style.family != FontFamily::Mono {
                    let _ = layout.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range);
                }
                if style.tracking_em.abs() > 0.0001 {
                    if let Ok(l1) = layout.cast::<IDWriteTextLayout1>() {
                        let px = style.tracking_em * style.size;
                        let _ = l1.SetCharacterSpacing(0.0, px, 0.0, range);
                    }
                }
            }
            let _ = DWRITE_MEASURING_MODE_NATURAL;
            if let Some(k) = cache_key {
                const MAX_LAYOUTS: usize = 256;
                if self.layouts.len() >= MAX_LAYOUTS {
                    if let Some(old) = self.layout_order.pop_front() {
                        self.layouts.remove(&old);
                    }
                }
                self.layout_order.push_back(k.clone());
                self.layouts.insert(k, layout.clone());
            }
            Ok(layout)
        }
    }

    pub fn measure_text(&mut self, text: &str, style: TextStyle, max_w: f32) -> (f32, f32) {
        if text.is_empty() {
            return (0.0, style.line_height.max(style.size * 1.2));
        }
        let Ok(layout) = self.create_layout(
            text,
            style,
            max_w,
            10_000.0,
            crate::gfx::canvas::Align::Left,
            crate::gfx::canvas::VAlign::Top,
        ) else {
            return (0.0, style.line_height);
        };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = layout.GetMetrics(&mut m);
        }
        (m.widthIncludingTrailingWhitespace, m.height)
    }
}
