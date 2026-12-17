//! Painting a species into wing-beat frames with tiny-skia.
//!
//! The silhouettes, gradients and markings are the garden's own; only the
//! assembly is native. Each frame is painted once at startup and then blitted,
//! so a running overlay does no path parsing at all.

use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LinearGradient, Mask, Paint, PathBuilder, Pixmap,
    PixmapPaint, Point, SpreadMode, Stroke, Transform,
};

use crate::species::{by_id, Species};
use crate::svgpath;

/// The art lives in a 120 x 92 box, hinged at (60, 49) as in the web garden.
pub const VIEW_W: f32 = 120.0;
pub const VIEW_H: f32 = 92.0;
const HINGE_X: f32 = 60.0;
const HINGE_Y: f32 = 49.0;

pub const FRAMES: usize = 6;

pub struct Art {
    frames: Vec<Pixmap>,
    width: f32,
}

impl Art {
    /// The frame for a 0..1 wing phase, ping-ponging so the beat loops smoothly.
    pub fn frame(&self, phase: f32) -> &Pixmap {
        let n = self.frames.len();
        let mut t = phase.rem_euclid(1.0) * 2.0;
        if t > 1.0 {
            t = 2.0 - t;
        }
        let idx = ((t * n as f32) as usize).min(n - 1);
        &self.frames[idx]
    }

    pub fn aspect(&self) -> f32 {
        VIEW_H / VIEW_W
    }

    /// The individual beat frames, for the render self-test.
    pub fn frames(&self) -> &[Pixmap] {
        &self.frames
    }
}

/// (left squash, right squash) per frame of the beat.
fn beat() -> [(f32, f32); FRAMES] {
    [
        (1.00, 0.94),
        (0.90, 0.84),
        (0.60, 0.56),
        (0.28, 0.32),
        (0.48, 0.46),
        (0.82, 0.78),
    ]
}

const VEINS: &str = "M0-5Q-20-17-44-42M-13-12Q-27-29-28-34M-14-12Q-35-11-49-29M-7-10Q-21-1-42-12M-2 1Q-17 0-41 0M-7 3Q-21 8-43 15M-5 7Q-16 19-33 29M-4 11Q-7 22-16 31";

fn rgb(hex: &str) -> (u8, u8, u8) {
    let p = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
    (p(1), p(3), p(5))
}

fn color(c: (u8, u8, u8), a: f32) -> Color {
    Color::from_rgba8(c.0, c.1, c.2, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn shape_of(id: &str) -> &'static str {
    match id {
        "sulphur" => "leaf",
        "common-blue" | "fiery" | "sable" => "round",
        "monarch" | "silver-fritillary" => "monarch",
        "purple-emperor" | "painted-lady" | "peacock" | "red-admiral" | "comma" => "brush",
        "swallowtail" => "tail",
        "moth-moon" | "hummingbird-moth" | "winter-moth" => "moth",
        "turquoise" => "morpho",
        _ => "white",
    }
}

fn palette(id: &str) -> ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8)) {
    match id {
        "sulphur" => (rgb("#e8e88b"), rgb("#b6be53"), rgb("#78803e")),
        "common-blue" => (rgb("#9bbcde"), rgb("#4e75a2"), rgb("#413a36")),
        "monarch" => (rgb("#f8a444"), rgb("#c65721"), rgb("#242423")),
        "purple-emperor" => (rgb("#5a65a1"), rgb("#3c323b"), rgb("#201f24")),
        "painted-lady" => (rgb("#e59a66"), rgb("#b95a3f"), rgb("#332923")),
        "swallowtail" => (rgb("#f4e3a0"), rgb("#cfb866"), rgb("#2b2b28")),
        "moth-moon" => (rgb("#b5a296"), rgb("#715347"), rgb("#594941")),
        "white-cabbage" => (rgb("#f7f3da"), rgb("#c8c4ac"), rgb("#46413e")),
        "fiery" => (rgb("#f69048"), rgb("#ab492d"), rgb("#412f29")),
        "turquoise" => (rgb("#66d6eb"), rgb("#285aa9"), rgb("#202738")),
        "golden" => (rgb("#f7c65f"), rgb("#d18a36"), rgb("#46352a")),
        "sable" => (rgb("#8b7057"), rgb("#483729"), rgb("#342620")),
        "peacock" => (rgb("#c0392b"), rgb("#5c1f16"), rgb("#2c1410")),
        "red-admiral" => (rgb("#8c2f36"), rgb("#2c1e2e"), rgb("#1d1420")),
        "clouded-yellow" => (rgb("#ffd94d"), rgb("#e08a2d"), rgb("#7a4a1e")),
        "comma" => (rgb("#d97e2e"), rgb("#6e3a14"), rgb("#3a2410")),
        "silver-fritillary" => (rgb("#e8823a"), rgb("#8c4a22"), rgb("#3a2412")),
        "hummingbird-moth" => (rgb("#a8703a"), rgb("#4e3018"), rgb("#3a2517")),
        "winter-moth" => (rgb("#b8b0a4"), rgb("#5f574c"), rgb("#454033")),
        _ => (rgb("#ffffff"), rgb("#c3cede"), rgb("#5a6474")),
    }
}

fn wing_outline(shape: &str) -> (&'static str, &'static str) {
    match shape {
        "leaf" => (
            "M-1 3C-16 3-39-4-49-26Q-55-34-52-45Q-42-41-34-40C-21-39-10-26-1-13Z",
            "M-1-1C-16-12-41-14-48 4Q-45 10-45 16Q-44 25-33 27Q-24 38-18 28Q-4 24-1 10Z",
        ),
        "round" => (
            "M-1 2C-16 4-40-5-47-21Q-56-38-44-41C-29-47-12-29-1-13Z",
            "M-1-1C-15-12-39-13-46 3Q-50 13-41 22Q-38 29-28 29Q-20 34-12 26Q-2 23-1 10Z",
        ),
        "monarch" => (
            "M-1 2C-15 5-36-8-45-21Q-60-42-48-44C-35-47-10-26-1-13Z",
            "M-1-1C-20-11-38-14-44-1C-51 12-41 29-28 31Q-8 35-1 10Z",
        ),
        "brush" => (
            "M-1 3C-17 5-38-6-46-13L-47-19Q-52-20-51-27Q-56-32-52-40Q-45-46-39-41Q-25-39-19-29L-1-13Z",
            "M-1-1C-15-12-38-13-44 0Q-49 8-45 13Q-48 20-39 22Q-39 30-29 28Q-26 35-17 29Q-7 32-1 11Z",
        ),
        "tail" => (
            "M-1 3C-20 5-42-7-51-26Q-58-37-55-45Q-43-42-35-40Q-18-31-1-13Z",
            "M-1-1C-16-15-39-14-44 0Q-49 9-42 15Q-43 24-36 23L-41 38Q-41 44-37 40L-28 27Q-22 33-16 28Q-7 31-1 10Z",
        ),
        "moth" => (
            "M-1 2C-18 5-41-4-55-22Q-64-32-51-36C-36-40-14-27-1-10Z",
            "M-1-1C-18-14-40-12-49 3Q-54 18-38 26C-22 36-6 26C-6 26-1 11Z",
        ),
        "white" => (
            "M-1 2C-17 5-38-3-47-20Q-59-39-47-43C-30-48-12-27-1-13Z",
            "M-1-1C-16-13-39-13-45 1C-51 15-39 29-27 30Q-9 33-1 10Z",
        ),
        _ => (
            "M-1 2C-16 4-41-3-52-18Q-65-37-52-44C-38-53-12-25-1-13Z",
            "M-1-1C-15-13-38-12-49-2Q-56 7-50 14Q-52 21-43 24Q-41 31-32 29Q-26 36-18 30Q-8 32-1 11Z",
        ),
    }
}

/// Markings, in wing space, ready to be clipped to the wing silhouette.
struct Marks {
    fills: Vec<(String, (u8, u8, u8))>,
    strokes: Vec<(String, (u8, u8, u8), f32, f32)>,
    dots: Vec<(f32, f32, f32, (u8, u8, u8))>,
    spots: Vec<(f32, f32, f32)>,
}

impl Marks {
    fn empty() -> Self {
        Self { fills: Vec::new(), strokes: Vec::new(), dots: Vec::new(), spots: Vec::new() }
    }
    fn fill(&mut self, d: &str, c: (u8, u8, u8)) {
        self.fills.push((d.to_string(), c));
    }
    fn stroke(&mut self, d: &str, c: (u8, u8, u8), w: f32, o: f32) {
        self.strokes.push((d.to_string(), c, w, o));
    }
    fn dots(&mut self, pts: &[(f32, f32, f32)], c: (u8, u8, u8)) {
        for &(x, y, r) in pts {
            self.dots.push((x, y, r, c));
        }
    }
    fn ring(&mut self, x: f32, y: f32, r: f32) {
        self.spots.push((x, y, r));
    }
}

fn marks_of(id: &str) -> Marks {
    let mut m = Marks::empty();
    match id {
        "sulphur" => {
            m.stroke("M-49-36Q-24-20-5-8M-45 7Q-24 14-5 7", rgb("#fbf4ae"), 1.25, 0.52);
            m.dots(&[(-26.0, -19.0, 1.6), (-28.0, 9.0, 2.1)], rgb("#bb9244"));
        }
        "common-blue" => m.stroke(
            "M-54-44Q-60-20-40-10M-46-1Q-58 16-39 26Q-19 40-7 20",
            rgb("#f3eedf"),
            4.0,
            0.9,
        ),
        "monarch" => {
            m.stroke(VEINS, rgb("#28231f"), 1.8, 1.0);
            m.dots(
                &[
                    (-49.0, -40.0, 1.25), (-47.0, -34.0, 1.15), (-43.0, -28.0, 1.2),
                    (-39.0, -22.0, 1.15), (-34.0, -16.0, 1.1), (-42.0, 5.0, 1.2),
                    (-41.0, 11.0, 1.15), (-38.0, 17.0, 1.25), (-33.0, 22.0, 1.15),
                    (-27.0, 25.0, 1.1), (-18.0, 26.0, 1.05),
                ],
                rgb("#fff6df"),
            );
        }
        "purple-emperor" => {
            m.fill(
                "M-35-40Q-27-28-23-21L-28-19Q-36-27-40-39ZM-36-12L-31-17-26-14-30-9Z\
                 M-38 0Q-24 9-12 5L-13 10Q-25 15-41 7Z",
                rgb("#e4ded0"),
            );
            m.ring(-25.0, 22.0, 4.2);
        }
        "painted-lady" => {
            m.fill(
                "M-53-42L-37-43-27-32-25-23-33-24-40-15-50-23ZM-30-17L-22-19-15-11-23-9Z\
                 M-21-3L-17-6-11-2-14 1Z",
                rgb("#332923"),
            );
            m.fill(
                "M-49-34L-44-37-39-34-43-30ZM-40-29L-37-34-32-32-34-27ZM-46-22L-43-26-39-24-41-20Z",
                rgb("#f5e8cf"),
            );
            m.dots(
                &[(-39.0, 9.0, 2.4), (-34.0, 15.0, 2.5), (-26.0, 19.0, 2.65), (-17.0, 20.0, 2.25)],
                rgb("#423027"),
            );
        }
        "swallowtail" => {
            m.fill(
                "M-58-43Q-47-33-46-25T-34-13L-43-8-54-15ZM-37-34L-32-30-31-22-35-24Z\
                 M-22-23L-15-20-14-12-22-15ZM-46 10Q-36 24-14 18L-8 24Q-25 36-42 26Z",
                rgb("#2b2b28"),
            );
            m.stroke(VEINS, rgb("#3f3c2c"), 1.45, 0.86);
            m.stroke("M-39 18Q-28 25-16 22", rgb("#749bad"), 2.9, 1.0);
            m.dots(&[(-12.0, 24.0, 3.6)], rgb("#c76648"));
        }
        "moth-moon" => {
            m.stroke("M-58-32Q-33-24-20-9M-50 11Q-34 22-12 13", rgb("#e2cabe"), 5.0, 0.8);
            m.stroke("M-58-29Q-33-19-21-7M-49 14Q-34 26-13 16", rgb("#67483d"), 1.8, 0.9);
            m.ring(-34.0, -19.0, 7.0);
            m.ring(-29.0, 13.0, 8.3);
        }
        "white-cabbage" => {
            m.fill("M-57-45Q-48-45-39-41Q-38-36-29-28Q-42-29-49-22Z", rgb("#46413e"));
            m.dots(&[(-32.0, -18.0, 2.7), (-26.0, -9.0, 2.4), (-38.0, 1.0, 1.7)], rgb("#514b45"));
        }
        "fiery" => {
            m.fill("M-46 3Q-26 9-3-2L-5 17Q-26 30-40 19Z", rgb("#52392f"));
            m.stroke("M-44 12Q-37 23-24 25Q-16 26-10 20", rgb("#ee854a"), 3.8, 1.0);
            m.dots(
                &[
                    (-42.0, -31.0, 2.3), (-35.0, -25.0, 2.3), (-29.0, -30.0, 2.0),
                    (-30.0, -16.0, 2.5), (-22.0, -20.0, 2.1), (-18.0, -11.0, 1.9),
                ],
                rgb("#482b25"),
            );
        }
        "turquoise" => {
            m.stroke(
                "M-55-45Q-64-37-52-18Q-46-9-33-6M-50-1Q-60 10-49 17Q-46 27-32 30Q-23 35-11 26",
                rgb("#202738"),
                5.4,
                1.0,
            );
            m.dots(
                &[(-53.0, -39.0, 1.4), (-55.0, -32.0, 1.2), (-52.0, -26.0, 1.15)],
                rgb("#e0e5d7"),
            );
        }
        "golden" => {
            m.stroke(
                "M-50-45Q-58-34-48-18Q-43-9-33-6M-45-1Q-55 13-42 22Q-29 36-13 23",
                rgb("#46352a"),
                5.2,
                1.0,
            );
            m.dots(&[(-29.0, -18.0, 2.9), (-24.0, 12.0, 2.5)], rgb("#a45430"));
        }
        "sable" => {
            m.stroke("M-49-35Q-41-21-22-14M-43 5Q-34 19-14 19", rgb("#a76b42"), 8.0, 0.83);
            m.dots(
                &[
                    (-42.0, -27.0, 2.55), (-36.0, -22.0, 2.7), (-29.0, -17.0, 2.55),
                    (-36.0, 12.0, 2.0), (-28.0, 16.0, 2.0), (-19.0, 17.0, 1.8),
                ],
                rgb("#30241c"),
            );
            m.dots(
                &[(-42.0, -27.0, 0.7), (-36.0, -22.0, 0.7), (-29.0, -17.0, 0.7)],
                rgb("#e5d3b1"),
            );
        }
        "peacock" => {
            m.stroke("M-52-40Q-40-20-12-10M-48-4Q-30 14-8 16", rgb("#2c1410"), 7.0, 1.0);
            m.ring(-30.0, -22.0, 6.5);
            m.ring(-26.0, 10.0, 5.5);
            m.dots(&[(-44.0, -34.0, 1.4), (-46.0, -28.0, 1.3), (-40.0, 14.0, 1.3)], rgb("#f5e8cf"));
        }
        "red-admiral" => {
            m.fill("M-46-30L-30-38-14-24-28-14Z", rgb("#a8232e"));
            m.fill("M-40 6Q-26 14-10 12L-12 20Q-28 24-42 14Z", rgb("#a8232e"));
            m.dots(&[(-48.0, -40.0, 1.6), (-44.0, -36.0, 1.5), (-40.0, -32.0, 1.4)], rgb("#f2ede2"));
        }
        "clouded-yellow" => {
            m.stroke(
                "M-52-42Q-58-20-40-8M-46-2Q-52 14-38 24Q-20 32-6 18",
                rgb("#e0a53c"),
                4.5,
                1.0,
            );
            m.dots(&[(-28.0, -14.0, 2.4), (-26.0, 8.0, 2.0)], rgb("#8c5a1e"));
        }
        "comma" => {
            m.fill("M-30 4q4-3 3-8-4 0-5 4 3 1 2 4Z", rgb("#f2ede2"));
            m.stroke(VEINS, rgb("#4a2c12"), 1.2, 0.7);
            m.dots(&[(-38.0, -24.0, 2.0), (-30.0, -18.0, 1.8), (-36.0, 10.0, 1.8)], rgb("#4a2c12"));
        }
        "silver-fritillary" => {
            m.stroke(
                "M-50-32Q-30-22-10-14M-46-8Q-28 2-8 6M-42 8Q-26 18-10 18",
                rgb("#e8e2d4"),
                2.6,
                1.0,
            );
            m.stroke(VEINS, rgb("#3a2412"), 1.4, 0.8);
        }
        "hummingbird-moth" => {
            m.stroke("M-56-30Q-34-22-14-12M-52-6Q-32 4-12 8", rgb("#d9c39a"), 4.6, 1.0);
            m.stroke("M-54-27Q-34-19-15-10M-50-3Q-31 7-13 10", rgb("#4e3018"), 1.6, 1.0);
        }
        "winter-moth" => {
            m.stroke(
                "M-52-30Q-30-20-8-10M-50-10Q-30 0-8 4M-48 10Q-30 18-10 18",
                rgb("#ded6c4"),
                2.2,
                1.0,
            );
            m.dots(&[(-30.0, -12.0, 1.6), (-28.0, 6.0, 1.5)], rgb("#454033"));
        }
        _ => {
            // mountain-white
            m.fill("M-57-45Q-48-45-39-41Q-38-36-29-28Q-42-29-49-22Z", rgb("#3a4450"));
            m.dots(&[(-32.0, -18.0, 2.7), (-26.0, -9.0, 2.4)], rgb("#3a4450"));
        }
    }
    m
}

/// Wing space -> art space, written out rather than chained, so the order is
/// readable: scale the art, squash the beat, mirror the side, sit on the hinge.
fn wing_matrix(scale: f32, flip: f32, sx: f32) -> Transform {
    Transform {
        sx: flip * sx * scale,
        ky: 0.0,
        kx: 0.0,
        sy: scale,
        tx: HINGE_X * scale,
        ty: HINGE_Y * scale,
    }
}

/// Origin space (body, antennae) -> art space.
fn body_matrix(scale: f32) -> Transform {
    Transform {
        sx: scale,
        ky: 0.0,
        kx: 0.0,
        sy: scale,
        tx: HINGE_X * scale,
        ty: HINGE_Y * scale,
    }
}

fn solid(c: (u8, u8, u8), a: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(c, a));
    p.anti_alias = true;
    p
}

fn fill_parsed(
    target: &mut Pixmap,
    pb: &mut PathBuilder,
    d: &str,
    ts: Transform,
    mask: Option<&Mask>,
    paint: &Paint,
) {
    pb.clear();
    if let Some(p) = svgpath::parse(d) {
        pb.push_path(&p);
    }
    if let Some(path) = pb.clone().finish() {
        target.fill_path(&path, paint, FillRule::Winding, ts, mask);
    }
}

fn stroke_parsed(
    target: &mut Pixmap,
    pb: &mut PathBuilder,
    d: &str,
    ts: Transform,
    mask: Option<&Mask>,
    paint: &Paint,
    width: f32,
) {
    pb.clear();
    if let Some(p) = svgpath::parse(d) {
        pb.push_path(&p);
    }
    if let Some(path) = pb.clone().finish() {
        let stroke = Stroke { width, ..Default::default() };
        target.stroke_path(&path, paint, &stroke, ts, mask);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_wing(
    target: &mut Pixmap,
    pb: &mut PathBuilder,
    scale: f32,
    flip: f32,
    sx: f32,
    id: &str,
    shape: &str,
    light: (u8, u8, u8),
    shade: (u8, u8, u8),
    edge: (u8, u8, u8),
    marks: &Marks,
    mask: &Mask,
) {
    let (front_d, back_d) = wing_outline(shape);
    let moth = shape == "moth";
    let wing_w = if moth { 1.1 } else { 1.6 };
    let front_w = if id == "monarch" { 3.7 } else { 1.6 };
    let ts = wing_matrix(scale, flip, sx);

    let grad = |front: bool| {
        let (p0, p1) = if front {
            (Point::from_xy(0.0, 0.0), Point::from_xy(110.4, 92.0))
        } else {
            (Point::from_xy(0.0, 92.0), Point::from_xy(110.4, 0.0))
        };
        LinearGradient::new(
            p0,
            p1,
            vec![
                GradientStop::new(0.0, color(light, 1.0)),
                GradientStop::new(0.32, color(light, 1.0)),
                GradientStop::new(1.0, color(shade, 1.0)),
            ],
            SpreadMode::Pad,
            ts,
        )
    };

    let mut paint = Paint::default();
    if let Some(g) = grad(false) {
        paint.shader = g;
    }
    fill_parsed(target, pb, back_d, ts, Some(mask), &paint);
    stroke_parsed(target, pb, back_d, ts, Some(mask), &solid(edge, 1.0), wing_w);

    for (d, c) in &marks.fills {
        fill_parsed(target, pb, d, ts, Some(mask), &solid(*c, 1.0));
    }
    for (x, y, r, c) in &marks.dots {
        pb.clear();
        pb.push_circle(*x, *y, *r);
        if let Some(p) = pb.clone().finish() {
            target.fill_path(&p, &solid(*c, 1.0), FillRule::Winding, ts, Some(mask));
        }
    }
    for (x, y, r) in &marks.spots {
        pb.clear();
        pb.push_circle(*x, *y, *r);
        if let Some(p) = pb.clone().finish() {
            target.fill_path(&p, &solid((187, 120, 78), 1.0), FillRule::Winding, ts, Some(mask));
            target.stroke_path(
                &p,
                &solid((222, 209, 184), 1.0),
                &Stroke { width: 1.2, ..Default::default() },
                ts,
                Some(mask),
            );
            pb.clear();
            pb.push_circle(*x, *y, r * 0.73);
            if let Some(ip) = pb.clone().finish() {
                target.fill_path(&ip, &solid((48, 36, 35), 1.0), FillRule::Winding, ts, Some(mask));
            }
        }
    }
    for (d, c, w, o) in &marks.strokes {
        stroke_parsed(target, pb, d, ts, Some(mask), &solid(*c, *o), *w);
    }

    stroke_parsed(target, pb, VEINS, ts, Some(mask), &solid(edge, 0.36), 0.75);
    stroke_parsed(
        target,
        pb,
        "M-45-37Q-29-33-13-18M-39-1Q-23-4-10 1",
        ts,
        Some(mask),
        &solid((255, 247, 225), 0.26),
        1.0,
    );

    let mut paint = Paint::default();
    if let Some(g) = grad(true) {
        paint.shader = g;
    }
    fill_parsed(target, pb, front_d, ts, Some(mask), &paint);
    stroke_parsed(target, pb, front_d, ts, Some(mask), &solid(edge, 1.0), front_w);
}

pub fn render_art(id: &str, scale: f32) -> Option<Art> {
    let sp: &Species = by_id(id)?;
    let width = (VIEW_W * scale).round().max(1.0) as u32;
    let height = (VIEW_H * scale).round().max(1.0) as u32;

    let shape = shape_of(sp.id);
    let (light, shade, edge) = palette(sp.id);
    let marks = marks_of(sp.id);
    let moth = shape == "moth";

    let mut frames = Vec::with_capacity(FRAMES);
    for (sx_left, sx_right) in beat() {
        let mut pixmap = Pixmap::new(width, height)?;
        let mut pb = PathBuilder::new();

        for (flip, sx) in [(1.0f32, sx_left), (-1.0f32, sx_right)] {
            let (front_d, back_d) = wing_outline(shape);
            let ts = wing_matrix(scale, flip, sx);
            let mut clip = PathBuilder::new();
            if let Some(p) = svgpath::parse(front_d) {
                clip.push_path(&p);
            }
            if let Some(p) = svgpath::parse(back_d) {
                clip.push_path(&p);
            }
            let clip_path = clip.finish();
            let mut mask = Mask::new(width, height)?;
            if let Some(cp) = clip_path.as_ref() {
                mask.fill_path(cp, FillRule::Winding, true, ts);
            }
            paint_wing(
                &mut pixmap, &mut pb, scale, flip, sx, sp.id, shape, light, shade, edge, &marks, &mask,
            );
        }

        let body_ts = body_matrix(scale);
        let body_fill = if moth { rgb("#7b6253") } else { rgb("#302b25") };
        let body_d = if moth {
            "M0-8C8 -8 7 6 0 22C-7 6 -8 -8 0-8Z"
        } else {
            "M0-8C4 -8 4 6 0 22C-4 6 -4 -8 0-8Z"
        };
        fill_parsed(&mut pixmap, &mut pb, body_d, body_ts, None, &solid(body_fill, 1.0));

        pb.clear();
        pb.push_circle(0.0, -7.0, if moth { 3.7 } else { 2.6 });
        if let Some(p) = pb.clone().finish() {
            pixmap.fill_path(&p, &solid(edge, 1.0), FillRule::Winding, body_ts, None);
        }

        stroke_parsed(
            &mut pixmap,
            &mut pb,
            "M-2-6Q-5-17-14-21M2-6Q5-17 14-21",
            body_ts,
            None,
            &solid(edge, 1.0),
            if moth { 1.45 } else { 1.05 },
        );

        if moth {
            stroke_parsed(
                &mut pixmap,
                &mut pb,
                "M-5-12l-4 0m2-3-5 0m3-2-5-1m19 6 4 0m-2-3 5 0m-3-2 5-1",
                body_ts,
                None,
                &solid(edge, 1.0),
                1.05,
            );
        } else {
            for x in [-14.0f32, 14.0] {
                pb.clear();
                pb.push_circle(x, -21.0, 1.15);
                if let Some(p) = pb.clone().finish() {
                    pixmap.fill_path(&p, &solid(edge, 1.0), FillRule::Winding, body_ts, None);
                }
            }
        }

        stroke_parsed(
            &mut pixmap,
            &mut pb,
            "M0-4v13",
            body_ts,
            None,
            &solid(rgb("#ebdec2"), 0.46),
            0.8,
        );

        frames.push(pixmap);
    }

    Some(Art { frames, width: width as f32 })
}

/// Blit one butterfly onto the overlay surface at (x, y), centred, rotated.
pub fn draw_butterfly(
    target: &mut Pixmap,
    art: &Art,
    phase: f32,
    x: f32,
    y: f32,
    width: f32,
    rotation_deg: f32,
) {
    let frame = art.frame(phase);
    let scale = width / art.width;
    let h = art.aspect() * width;
    let (sin, cos) = rotation_deg.to_radians().sin_cos();

    // Rotate the frame about its own centre, then place that centre on (x, y).
    // R * T(-w/2, -h/2) has this translation.
    let tx = x - (width / 2.0) * cos + (h / 2.0) * sin;
    let ty = y - (width / 2.0) * sin - (h / 2.0) * cos;

    let ts = Transform {
        sx: scale * cos,
        ky: scale * sin,
        kx: -scale * sin,
        sy: scale * cos,
        tx,
        ty,
    };

    let paint = PixmapPaint {
        opacity: 1.0,
        blend_mode: tiny_skia::BlendMode::SourceOver,
        quality: FilterQuality::Bicubic,
    };
    target.draw_pixmap(0, 0, frame.as_ref(), &paint, ts, None);
}
