//! Graphics state: everything q/Q saves and restores.

use std::rc::Rc;

use lopdf::{Dictionary, Document, Object};

use crate::color::ColorSpace;
use crate::geom::Matrix;
use crate::obj::{num, opt_num};
use crate::svg::{hex, num as fnum};
use crate::text::Font;

#[derive(Clone)]
pub struct GState {
    pub ctm: Matrix,
    pub line_width: f64,
    pub line_cap: i64,
    pub line_join: i64,
    pub miter_limit: f64,
    pub dash: Vec<f64>,
    pub dash_phase: f64,
    pub fill_cs: ColorSpace,
    pub stroke_cs: ColorSpace,
    pub fill: [f64; 3],
    pub stroke: [f64; 3],
    /// gradient id when filling/stroking with a shading pattern
    pub fill_paint: Option<String>,
    pub stroke_paint: Option<String>,
    pub fill_alpha: f64,
    pub stroke_alpha: f64,
    pub clip: Option<String>,
    // text state
    pub font: Option<Rc<Font>>,
    pub font_size: f64,
    pub leading: f64,
    pub char_spacing: f64,
    pub word_spacing: f64,
    /// Tz / 100
    pub h_scale: f64,
    pub rise: f64,
    pub render_mode: i64,
}

impl GState {
    pub fn new(ctm: Matrix) -> GState {
        GState {
            ctm,
            line_width: 1.0,
            line_cap: 0,
            line_join: 0,
            miter_limit: 10.0,
            dash: vec![],
            dash_phase: 0.0,
            fill_cs: ColorSpace::Gray,
            stroke_cs: ColorSpace::Gray,
            fill: [0.0; 3],
            stroke: [0.0; 3],
            fill_paint: None,
            stroke_paint: None,
            fill_alpha: 1.0,
            stroke_alpha: 1.0,
            clip: None,
            font: None,
            font_size: 1.0,
            leading: 0.0,
            char_spacing: 0.0,
            word_spacing: 0.0,
            h_scale: 1.0,
            rise: 0.0,
            render_mode: 0,
        }
    }

    /// `scale`: user space -> output, 1.0 when the element carries the ctm as a transform
    pub fn stroke_attrs(&self, attrs: &mut Vec<(&'static str, String)>, scale: f64) {
        attrs.push(("stroke", self.stroke_paint()));
        attrs.push(("stroke-width", fnum(self.line_width * scale)));
        if self.stroke_alpha < 1.0 {
            attrs.push(("stroke-opacity", fnum(self.stroke_alpha)));
        }
        match self.line_cap {
            1 => attrs.push(("stroke-linecap", "round".into())),
            2 => attrs.push(("stroke-linecap", "square".into())),
            _ => {}
        }
        match self.line_join {
            1 => attrs.push(("stroke-linejoin", "round".into())),
            2 => attrs.push(("stroke-linejoin", "bevel".into())),
            // svg default is 4, pdf default is 10
            _ => {
                if self.miter_limit != 4.0 {
                    attrs.push(("stroke-miterlimit", fnum(self.miter_limit)))
                }
            }
        }
        if !self.dash.is_empty() {
            let d: Vec<String> = self.dash.iter().map(|v| fnum(v * scale)).collect();
            attrs.push(("stroke-dasharray", d.join(" ")));
            if self.dash_phase != 0.0 {
                attrs.push(("stroke-dashoffset", fnum(self.dash_phase * scale)));
            }
        }
    }

    pub fn fill_paint(&self) -> String {
        match &self.fill_paint {
            Some(id) => format!("url(#{})", id),
            None => hex(self.fill),
        }
    }

    pub fn stroke_paint(&self) -> String {
        match &self.stroke_paint {
            Some(id) => format!("url(#{})", id),
            None => hex(self.stroke),
        }
    }

    /// apply an ExtGState dictionary (`/GS0 gs`)
    pub fn apply_ext(&mut self, doc: &Document, ext: &Dictionary) {
        let n = |k: &[u8]| ext.get(k).ok().and_then(opt_num);
        if let Some(v) = n(b"LW") {
            self.line_width = v;
        }
        if let Some(v) = n(b"LC") {
            self.line_cap = v as i64;
        }
        if let Some(v) = n(b"LJ") {
            self.line_join = v as i64;
        }
        if let Some(v) = n(b"ML") {
            self.miter_limit = v;
        }
        if let Some(v) = n(b"CA") {
            self.stroke_alpha = v.clamp(0.0, 1.0);
        }
        if let Some(v) = n(b"ca") {
            self.fill_alpha = v.clamp(0.0, 1.0);
        }
        // /D [[dash] phase]
        if let Some(d) = ext.get_deref(b"D", doc).ok().and_then(|o| o.as_array().ok())
            && let Some(Ok(arr)) = d.first().map(Object::as_array)
        {
            self.dash = arr.iter().map(num).collect();
            self.dash_phase = d.get(1).map(num).unwrap_or(0.0);
        }
    }
}
