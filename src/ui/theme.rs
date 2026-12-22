//! Exact design tokens from `src/styles/tokens.css` & `src/styles/global.css`.

use crate::gfx::{Color, FontFamily, TextStyle};
use crate::state::DesignMode;

pub const NOTCH: Color = Color::rgba(0, 0, 0, 1.0);
pub const LABEL: Color = Color::rgba(255, 255, 255, 0.96);
pub const LABEL_2: Color = Color::rgba(255, 255, 255, 0.58);
pub const LABEL_3: Color = Color::rgba(255, 255, 255, 0.34);
pub const LABEL_4: Color = Color::rgba(255, 255, 255, 0.18);

pub const FILL_1: Color = Color::rgba(255, 255, 255, 0.06);
pub const FILL_2: Color = Color::rgba(255, 255, 255, 0.10);
pub const FILL_3: Color = Color::rgba(255, 255, 255, 0.16);
pub const SEPARATOR: Color = Color::rgba(255, 255, 255, 0.08);
pub const ELEVATED: Color = Color::rgba(0x1c, 0x1c, 0x1e, 1.0);

pub const GREEN: Color = Color::rgba(0x30, 0xd1, 0x58, 1.0);
pub const RED: Color = Color::rgba(0xff, 0x45, 0x3a, 1.0);
pub const ORANGE: Color = Color::rgba(0xff, 0x9f, 0x0a, 1.0);
pub const YELLOW: Color = Color::rgba(0xff, 0xd6, 0x0a, 1.0);
pub const LINK: Color = Color::rgba(0x41, 0x9c, 0xff, 1.0);

pub const RADIUS_XS: f32 = 4.0;
pub const RADIUS_SM: f32 = 8.0;
pub const RADIUS_MD: f32 = 12.0;
pub const RADIUS_LG: f32 = 16.0;

pub fn body_font(design: DesignMode) -> FontFamily {
    match design {
        DesignMode::Classic => FontFamily::Inter,
        DesignMode::Techno => FontFamily::Oxanium,
    }
}

pub fn heading_font(design: DesignMode) -> FontFamily {
    match design {
        DesignMode::Classic => FontFamily::Inter,
        DesignMode::Techno => FontFamily::Audiowide,
    }
}

pub fn clock_font(design: DesignMode) -> FontFamily {
    match design {
        DesignMode::Classic => FontFamily::Inter,
        DesignMode::Techno => FontFamily::Audiowide,
    }
}

pub fn heading_weight(design: DesignMode, classic_weight: u16) -> u16 {
    match design {
        DesignMode::Classic => classic_weight,
        DesignMode::Techno => 400, // Audiowide is 400 only — no synthetic bold
    }
}

pub fn caption(design: DesignMode) -> TextStyle {
    TextStyle::caption(body_font(design))
}
pub fn footnote(design: DesignMode) -> TextStyle {
    TextStyle::footnote(body_font(design))
}
pub fn body(design: DesignMode) -> TextStyle {
    TextStyle::body(body_font(design))
}
pub fn title(design: DesignMode) -> TextStyle {
    TextStyle::title(body_font(design))
}
pub fn heading_title(design: DesignMode) -> TextStyle {
    TextStyle::title(heading_font(design)).weight(heading_weight(design, 600))
}
pub fn heading_caption(design: DesignMode) -> TextStyle {
    TextStyle::caption(heading_font(design)).weight(heading_weight(design, 500)).tracking(0.05)
}
pub fn heading_body(design: DesignMode) -> TextStyle {
    TextStyle::body(heading_font(design)).weight(heading_weight(design, 500))
}
pub fn heading_footnote(design: DesignMode) -> TextStyle {
    TextStyle::footnote(heading_font(design)).weight(heading_weight(design, 600))
}
pub fn display(design: DesignMode) -> TextStyle {
    TextStyle::display(body_font(design))
}

pub fn level_color(level: f32) -> Color {
    if level >= 90.0 {
        RED
    } else if level >= 70.0 {
        ORANGE
    } else {
        LABEL
    }
}

pub fn meter_color(pct: f32) -> Color {
    if pct >= 85.0 {
        RED
    } else if pct >= 60.0 {
        ORANGE
    } else {
        GREEN
    }
}

pub fn usage_color(pct: f32) -> Color {
    if pct >= 95.0 {
        RED
    } else if pct >= 80.0 {
        ORANGE
    } else {
        LABEL
    }
}
