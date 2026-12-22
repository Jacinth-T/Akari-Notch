use std::collections::HashMap;

use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_FILL_MODE_WINDING,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Factory1, ID2D1PathGeometry, ID2D1StrokeStyle, D2D1_CAP_STYLE_ROUND,
    D2D1_LINE_JOIN_ROUND, D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_STROKE_STYLE_PROPERTIES1,
};
use windows_numerics::Vector2;

#[inline]
fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

use crate::gfx::icon_data::{icon_layers, IconId, IconWeight, PathCmd};

pub struct CompiledLayer {
    pub opacity: f32,
    pub stroke_width: f32,
    pub geometry: ID2D1PathGeometry,
}

pub struct IconCache {
    factory: ID2D1Factory1,
    round_stroke: Option<ID2D1StrokeStyle>,
    cache: HashMap<(IconId, IconWeight), Vec<CompiledLayer>>,
}

impl IconCache {
    pub fn new(factory: ID2D1Factory1) -> Self {
        let round_stroke = unsafe {
            let props = D2D1_STROKE_STYLE_PROPERTIES1 {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 4.0,
                ..Default::default()
            };
            factory.CreateStrokeStyle(&props, None).ok().and_then(|s| s.cast().ok())
        };
        Self {
            factory,
            round_stroke,
            cache: HashMap::new(),
        }
    }

    pub fn round_stroke(&self) -> Option<&ID2D1StrokeStyle> {
        self.round_stroke.as_ref()
    }

    pub fn get(&mut self, id: IconId, weight: IconWeight) -> &[CompiledLayer] {
        let key = (id, weight);
        if !self.cache.contains_key(&key) {
            let layers = icon_layers(id, weight);
            let mut compiled = Vec::with_capacity(layers.len());
            for layer in layers {
                if let Some(geom) = build_geometry(&self.factory, layer.cmds, layer.stroke_width > 0.0) {
                    compiled.push(CompiledLayer {
                        opacity: layer.opacity,
                        stroke_width: layer.stroke_width,
                        geometry: geom,
                    });
                }
            }
            self.cache.insert(key, compiled);
        }
        self.cache.get(&key).map(Vec::as_slice).unwrap_or(&[])
    }
}

fn build_geometry(
    factory: &ID2D1Factory1,
    cmds: &[PathCmd],
    is_stroked: bool,
) -> Option<ID2D1PathGeometry> {
    unsafe {
        let geom = factory.CreatePathGeometry().ok()?;
        let sink = geom.Open().ok()?;
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        let begin = if is_stroked {
            D2D1_FIGURE_BEGIN_HOLLOW
        } else {
            D2D1_FIGURE_BEGIN_FILLED
        };
        let mut open = false;
        for cmd in cmds {
            match *cmd {
                PathCmd::M(x, y) => {
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    sink.BeginFigure(pt(x, y), begin);
                    open = true;
                }
                PathCmd::L(x, y) => {
                    if open {
                        sink.AddLine(pt(x, y));
                    }
                }
                PathCmd::Q(cx, cy, x, y) => {
                    if open {
                        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                            point1: pt(cx, cy),
                            point2: pt(x, y),
                        });
                    }
                }
                PathCmd::C(x1, y1, x2, y2, x, y) => {
                    if open {
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: pt(x1, y1),
                            point2: pt(x2, y2),
                            point3: pt(x, y),
                        });
                    }
                }
                PathCmd::Z => {
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        open = false;
                    }
                }
            }
        }
        if open {
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        let _ = sink.Close();
        geom.cast().ok()
    }
}
