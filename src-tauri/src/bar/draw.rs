//! Draws one picture of the bar into a small bitmap, with Direct2D and DirectWrite in software: no graphics
//! card, no page. What it looks like is `strip::look`'s.

use windows::core::{w, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::{RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1PathGeometry, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout, DWRITE_FACTORY_TYPE_ISOLATED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_LINE_SPACING_METHOD_UNIFORM,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows_numerics::{Matrix3x2, Vector2};

use super::card::{self, size, Button, Part};
use super::strip::look::{self, Colors};
use super::strip::{Battery, Body, Cell, Font, Frame, Sign};

/// What a picture needs that's the same for all of them.
pub struct Pen {
    d2d: ID2D1Factory,
    text: IDWriteFactory,
    fonts: [IDWriteTextFormat; 5],
    round: ID2D1StrokeStyle,
    fan: [ID2D1PathGeometry; 2],
    moon: ID2D1PathGeometry,
    bolt: ID2D1PathGeometry,
    bubble: ID2D1PathGeometry,
    handset: ID2D1PathGeometry,
}

/// A step of a drawn shape: a line there, a curve by two points on the way, or an arc of this radius.
enum Step {
    Line(f32, f32),
    Curve([(f32, f32); 3]),
    Arc {
        to: (f32, f32),
        radius: f32,
        large: bool,
        clockwise: bool,
    },
}
use Step::{Arc, Curve, Line};

fn at(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn area(x: f32, y: f32, width: f32, height: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}

impl Pen {
    pub fn new() -> Result<Pen> {
        // SAFETY: plain COM calls with values that outlive them.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let text: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)?;
            let family = family(&text);
            let font = |weight: i32, size: f32, wraps: Option<f32>| -> Result<IDWriteTextFormat> {
                let f = text.CreateTextFormat(
                    family,
                    None,
                    DWRITE_FONT_WEIGHT(weight),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!(""),
                )?;
                if let Some(line) = wraps {
                    f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line, (line * 0.8).round())?;
                    return Ok(f);
                }
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                let dots = text.CreateEllipsisTrimmingSign(&f)?;
                let cut = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                };
                f.SetTrimming(&cut, &dots)?;
                Ok(f)
            };
            let arc = |to, radius| Arc {
                to,
                radius,
                large: false,
                clockwise: true,
            };
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            let moon = [
                Arc {
                    to: (10.8, 5.8),
                    radius: 3.6,
                    large: false,
                    clockwise: false,
                },
                Arc {
                    to: (6.2, 1.2),
                    radius: 4.9,
                    large: true,
                    clockwise: true,
                },
            ];
            let bubble = [
                Line(9.5, 1.0),
                arc((12.0, 3.5), 2.5),
                Line(12.0, 7.0),
                arc((9.5, 9.5), 2.5),
                Line(5.6, 9.5),
                Line(2.6, 11.8),
                Line(2.6, 9.5),
                Line(2.5, 9.5),
                arc((0.0, 7.0), 2.5),
                Line(0.0, 3.5),
                arc((2.5, 1.0), 2.5),
            ];
            let handset = [
                Curve([(1.1, 1.4), (1.8, 0.8), (2.7, 0.8)]),
                Line(4.1, 0.8),
                Curve([(4.6, 0.8), (5.0, 1.1), (5.1, 1.6)]),
                Line(5.6, 3.5),
                Curve([(5.7, 3.9), (5.6, 4.3), (5.3, 4.6)]),
                Line(4.4, 5.4),
                Curve([(5.0, 6.4), (5.7, 7.1), (6.7, 7.7)]),
                Line(7.5, 6.8),
                Curve([(7.8, 6.5), (8.2, 6.4), (8.6, 6.5)]),
                Line(10.5, 7.0),
                Curve([(11.0, 7.1), (11.3, 7.5), (11.3, 8.0)]),
                Line(11.3, 9.4),
                Curve([(11.3, 10.3), (10.6, 11.0), (9.7, 11.0)]),
                Curve([(5.0, 11.0), (1.1, 7.1), (1.1, 2.3)]),
            ];
            let bolt = [
                Line(0.4, 5.6),
                Line(2.7, 5.6),
                Line(1.9, 10.0),
                Line(5.6, 4.0),
                Line(3.2, 4.0),
            ];
            Ok(Pen {
                fonts: [
                    font(400, look::FONT, None)?,
                    font(600, look::FONT, None)?,
                    font(400, look::ROW_FONT, None)?,
                    font(600, look::ROW_FONT, Some(size::LINE))?,
                    font(400, look::FONT, Some(size::NOTE_LINE))?,
                ],
                round,
                fan: [
                    shape(&d2d, (4.1, 6.6), &[arc((11.9, 6.6), 5.5)], false)?,
                    shape(&d2d, (1.3, 3.8), &[arc((14.7, 3.8), 9.5)], false)?,
                ],
                moon: shape(&d2d, (6.2, 1.2), &moon, true)?,
                bolt: shape(&d2d, (3.8, 0.0), &bolt, true)?,
                bubble: shape(&d2d, (2.5, 1.0), &bubble, true)?,
                handset: shape(&d2d, (1.1, 2.3), &handset, true)?,
                d2d,
                text,
            })
        }
    }

    fn lines(&self, text: &str, font: Font, room: f32) -> Result<IDWriteTextLayout> {
        // Never an empty one: see `voice::overlay`.
        let mut wide: Vec<u16> = match font {
            // Not on two lines.
            Font::Note => text.replace("Wi-Fi", "Wi\u{2011}Fi").encode_utf16().collect(),
            _ => text.encode_utf16().collect(),
        };
        if wide.is_empty() {
            wide.push(u16::from(b' '));
        }
        let format = &self.fonts[font as usize];
        // SAFETY: the text outlives the call, which copies it.
        let height = match font {
            Font::Name | Font::Strong => look::HEIGHT,
            Font::Row => size::LINE,
            Font::Whole | Font::Note => f32::from(u16::MAX),
        };
        unsafe { self.text.CreateTextLayout(&wide, format, room, height) }
    }

    pub fn wide(&self, text: &str, font: Font) -> f32 {
        self.big(text, font, f32::from(u16::MAX)).0
    }

    /// How wide and how high it is in this much room.
    pub fn big(&self, text: &str, font: Font, room: f32) -> (f32, f32) {
        let mut m = DWRITE_TEXT_METRICS::default();
        let lines = self.lines(text, font, room);
        // SAFETY: it only writes to `m`.
        match lines.and_then(|l| unsafe { l.GetMetrics(&mut m) }) {
            Ok(()) => (m.width, m.height),
            Err(_) => (0.0, 0.0),
        }
    }

    pub fn canvas(&self, width: i32, height: i32) -> Result<Canvas> {
        Canvas::new(self, SIZE { cx: width, cy: height })
    }

    /// `left`: where in the bitmap the bar begins, in pixels.
    /// `hot`: the button the mouse is on.
    pub fn draw(
        &self,
        on: &Canvas,
        frame: &Frame,
        colors: &Colors,
        (left, scale): (f32, f32),
        hot: Option<Button>,
    ) -> Result<()> {
        let t = &on.target;
        // SAFETY: the bitmap is as big as what's bound, and both live as long as `on`.
        unsafe {
            t.SetDpi(96.0 * scale, 96.0 * scale);
            t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            t.BeginDraw();
            t.SetTransform(&Matrix3x2::identity());
            t.Clear(None);
            let brush = t.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let mut d = Drawing {
                pen: self,
                colors,
                t,
                brush,
                scale,
                shown: 1.0,
            };
            d.ground(left / scale, frame.width, frame.height);
            // A sign that's coming or going doesn't stick out while the bar grows.
            let edge = look::EDGE;
            let inside = area(left / scale + edge, 0.0, frame.width - 2.0 * edge, look::HEIGHT);
            t.PushAxisAlignedClip(&inside, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            // With the card under it the bar's own line stays where it is, to the pixel.
            let still = |x: f32| match frame.body {
                Some(_) => ((left + x * scale + 0.01).floor() - left) / scale,
                None => x,
            };
            let drawn = frame
                .cells
                .iter()
                .try_for_each(|cell| d.cell(left / scale, still(cell.x), cell));
            t.SetTransform(&Matrix3x2::identity());
            t.PopAxisAlignedClip();
            drawn?;
            if let Some(body) = &frame.body {
                let under = area(
                    inside.left,
                    size::HEAD,
                    frame.width - 2.0 * edge,
                    frame.height - size::HEAD - edge,
                );
                t.PushAxisAlignedClip(&under, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                let drawn = d.body(left / scale + body.x, body, hot);
                t.SetTransform(&Matrix3x2::identity());
                t.PopAxisAlignedClip();
                drawn?;
            }
            t.EndDraw(None, None)
        }
    }
}

/// Windows 11's own, as in the taskbar, or the one before it.
unsafe fn family(text: &IDWriteFactory) -> PCWSTR {
    let (mut fonts, mut nr, mut there) = (None, 0, BOOL(0));
    let new = w!("Segoe UI Variable Text");
    if text.GetSystemFontCollection(&mut fonts, false).is_ok() {
        if let Some(fonts) = fonts {
            let _ = fonts.FindFamilyName(new, &mut nr, &mut there);
        }
    }
    if there.as_bool() {
        new
    } else {
        w!("Segoe UI")
    }
}

unsafe fn shape(d2d: &ID2D1Factory, from: (f32, f32), steps: &[Step], filled: bool) -> Result<ID2D1PathGeometry> {
    let shape = d2d.CreatePathGeometry()?;
    let sink = shape.Open()?;
    sink.BeginFigure(at(from.0, from.1), D2D1_FIGURE_BEGIN_FILLED);
    for step in steps {
        match *step {
            Line(x, y) => sink.AddLine(at(x, y)),
            Curve([one, two, to]) => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: at(one.0, one.1),
                point2: at(two.0, two.1),
                point3: at(to.0, to.1),
            }),
            Arc {
                to,
                radius,
                large,
                clockwise,
            } => sink.AddArc(&D2D1_ARC_SEGMENT {
                point: at(to.0, to.1),
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: if clockwise {
                    D2D1_SWEEP_DIRECTION_CLOCKWISE
                } else {
                    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                },
                arcSize: if large {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            }),
        }
    }
    sink.EndFigure(if filled {
        D2D1_FIGURE_END_CLOSED
    } else {
        D2D1_FIGURE_END_OPEN
    });
    sink.Close()?;
    Ok(shape)
}

struct Drawing<'a> {
    pen: &'a Pen,
    colors: &'a Colors,
    t: &'a ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    scale: f32,
    /// How much of the sign that's being drawn is there.
    shown: f32,
}

/// SAFETY, for all of it: between BeginDraw and EndDraw, with values that outlive the calls.
impl Drawing<'_> {
    fn color(&self, rgb: u32) -> &ID2D1SolidColorBrush {
        let part = |shift: u32| ((rgb >> shift) & 0xff) as f32 / 255.0;
        let color = D2D1_COLOR_F {
            r: part(16),
            g: part(8),
            b: part(0),
            a: self.shown,
        };
        // SAFETY: see above.
        unsafe { self.brush.SetColor(&color) };
        &self.brush
    }

    fn lit(&self, on: bool) -> &ID2D1SolidColorBrush {
        self.color(if on { self.colors.text } else { self.colors.off })
    }

    fn rounded(&self, rect: D2D_RECT_F, corner: f32, color: &ID2D1SolidColorBrush) {
        let rect = D2D1_ROUNDED_RECT {
            rect,
            radiusX: corner,
            radiusY: corner,
        };
        // SAFETY: see above.
        unsafe { self.t.FillRoundedRectangle(&rect, color) };
    }

    /// The bar itself. Its upper corners are above the bitmap, so only the lower ones are round.
    fn ground(&self, left: f32, width: f32, height: f32) {
        let (up, edge) = (2.0 * look::CORNER, look::EDGE);
        let outer = area(left, -up, width, up + height);
        self.rounded(outer, look::CORNER, self.color(self.colors.edge));
        let inner = area(left + edge, -up, width - 2.0 * edge, up + height - edge);
        self.rounded(inner, look::CORNER - edge, self.color(self.colors.ground));
    }

    unsafe fn cell(&mut self, left: f32, x: f32, cell: &Cell) -> Result<()> {
        self.shown = cell.shown;
        let t = self.t;
        let height = match &cell.sign {
            Sign::Name { .. } | Sign::Word(_) => look::HEIGHT,
            Sign::Bars { second: Some(_), .. } => look::BARS[3] + look::DOTS_BELOW + look::DOT,
            Sign::Bars { second: None, .. } => look::BARS_ALONE[3],
            Sign::Fan(_) => look::FAN.1,
            Sign::Moon | Sign::NoPhone | Sign::Texts(_) | Sign::Missed(_) => look::SMALL,
            Sign::Battery(_) => look::PILL.1,
        };
        // On whole pixels, so nothing is blurred.
        let y = ((look::HEIGHT - height) / 2.0 * self.scale).round() / self.scale;
        t.SetTransform(&Matrix3x2::translation(left + x, y));
        let colors = self.colors;
        match &cell.sign {
            Sign::Name { text, off } => {
                let color = if *off { colors.dim } else { colors.text };
                self.text(text, Font::Name, (0.0, cell.width), look::HEIGHT, color)?;
            }
            Sign::Word(text) => self.text(text, Font::Strong, (0.0, cell.width), look::HEIGHT, colors.text)?,
            Sign::Bars { first, second } => {
                let heights = if second.is_some() { look::BARS } else { look::BARS_ALONE };
                self.bars(*first, heights);
                if let Some(second) = second {
                    self.dots(*second, heights[3] + look::DOTS_BELOW + look::DOT / 2.0);
                }
            }
            Sign::Fan(bars) => {
                self.dot(at(8.0, 10.0), 1.7, *bars > 0);
                for (k, arc) in self.pen.fan.iter().enumerate() {
                    let color = self.lit(usize::from(*bars) > k + 1);
                    t.DrawGeometry(arc, color, 2.0, &self.pen.round);
                }
            }
            Sign::Moon => t.FillGeometry(&self.pen.moon, self.color(colors.text), None),
            Sign::NoPhone => {
                let phone = D2D1_ROUNDED_RECT {
                    rect: area(3.3, 1.0, 5.4, 10.0),
                    radiusX: 1.4,
                    radiusY: 1.4,
                };
                t.DrawRoundedRectangle(&phone, self.color(colors.dim), 1.3, None);
                let (from, to) = (at(1.6, 1.4), at(10.4, 10.6));
                t.DrawLine(from, to, self.color(colors.ground), 3.2, None);
                t.DrawLine(from, to, self.color(colors.dim), 1.3, &self.pen.round);
            }
            Sign::Battery(b) => self.battery(left + x, y, *b)?,
            Sign::Texts(count) => self.count(&self.pen.bubble, count, cell.width)?,
            Sign::Missed(count) => self.count(&self.pen.handset, count, cell.width)?,
        }
        Ok(())
    }

    fn bars(&self, lit: u8, heights: [f32; 4]) {
        for (k, height) in heights.into_iter().enumerate() {
            let bar = area(k as f32 * look::BAR_STEP, heights[3] - height, look::BAR, height);
            self.rounded(bar, look::BAR_CORNER, self.lit(k < usize::from(lit)));
        }
    }

    fn dots(&self, lit: u8, y: f32) {
        for k in 0..4 {
            let r = look::DOT / 2.0;
            self.dot(at(k as f32 * look::BAR_STEP + r, y), r, k < usize::from(lit));
        }
    }

    /// What's in the card. `left`: where the whole of it begins.
    unsafe fn body(&mut self, left: f32, body: &Body, hot: Option<Button>) -> Result<()> {
        let (t, colors, card) = (self.t, self.colors, &body.card);
        self.shown = body.shown;
        let whole = |v: f32| (v * self.scale).round() / self.scale;
        t.SetTransform(&Matrix3x2::translation(whole(left), 0.0));
        for part in &card.parts {
            match part {
                Part::Hairline(y) => {
                    let line = area(0.0, whole(*y), card.width, look::EDGE.max(1.0 / self.scale));
                    t.FillRectangle(&line, self.color(colors.line));
                }
                Part::Text {
                    text,
                    font,
                    muted,
                    at: a,
                } => {
                    let color = if *muted { colors.muted } else { colors.text };
                    // A little more room where it's one line, so that rounding doesn't cut it.
                    let room = if *font == Font::Row { a.width + 0.5 } else { a.width };
                    let lines = self.pen.lines(text, *font, room)?;
                    let from = at(a.x, whole(a.y));
                    t.DrawTextLayout(from, &lines, self.color(color), D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
                Part::Bars(lit, y) | Part::Dots(lit, y) => {
                    let x = whole(left) + look::EDGE + size::SIDE;
                    t.SetTransform(&Matrix3x2::translation(whole(x), whole(*y)));
                    match part {
                        Part::Bars(..) => self.bars(*lit, look::BARS),
                        _ => self.dots(*lit, size::SIGN.1 / 2.0),
                    }
                    t.SetTransform(&Matrix3x2::translation(whole(left), 0.0));
                }
            }
        }
        for (button, a) in &card.buttons {
            let on = hot == Some(*button);
            let (x, y) = (whole(a.x), whole(a.y));
            let all = area(x, y, whole(a.width), whole(a.height));
            match button {
                Button::Settings => {
                    if on {
                        self.rounded(all, size::BUTTON_CORNER, self.color(colors.icon_on));
                    }
                    let (side, small) = ((a.width - size::ICON) / 2.0, size::ICON / 24.0);
                    let mut to = Matrix3x2::translation(whole(left) + x + side, y + side);
                    (to.M11, to.M22) = (small, small);
                    t.SetTransform(&to);
                    let color = self.color(if on { colors.text } else { colors.muted });
                    for (from, to, y) in [
                        (4.0, 13.0, 7.0),
                        (19.0, 20.0, 7.0),
                        (4.0, 5.0, 17.0),
                        (11.0, 20.0, 17.0),
                    ] {
                        t.DrawLine(at(from, y), at(to, y), color, 2.0, &self.pen.round);
                    }
                    for middle in [at(16.0, 7.0), at(8.0, 17.0)] {
                        let ring = D2D1_ELLIPSE {
                            point: middle,
                            radiusX: 3.0,
                            radiusY: 3.0,
                        };
                        t.DrawEllipse(&ring, color, 2.0, None);
                    }
                    t.SetTransform(&Matrix3x2::translation(whole(left), 0.0));
                }
                Button::Open => {
                    let edge = look::EDGE;
                    self.rounded(all, size::BUTTON_CORNER, self.color(colors.button_edge));
                    let inner = area(
                        all.left + edge,
                        all.top + edge,
                        a.width - 2.0 * edge,
                        a.height - 2.0 * edge,
                    );
                    let color = if on { colors.button_on } else { colors.button };
                    self.rounded(inner, size::BUTTON_CORNER - edge, self.color(color));
                    let lines = self.pen.lines(card::OPEN, Font::Row, a.width)?;
                    let from = at(x + size::BELOW, y + (a.height - size::LINE) / 2.0);
                    t.DrawTextLayout(from, &lines, self.color(colors.text), D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
            }
        }
        Ok(())
    }

    fn dot(&self, middle: Vector2, radius: f32, on: bool) {
        let dot = D2D1_ELLIPSE {
            point: middle,
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: see above.
        unsafe { self.t.FillEllipse(&dot, self.lit(on)) };
    }

    unsafe fn count(&self, sign: &ID2D1PathGeometry, count: &str, width: f32) -> Result<()> {
        let from = look::SMALL + look::CLOSE;
        self.t.FillGeometry(sign, self.color(self.colors.accent), None);
        self.text(
            count,
            Font::Strong,
            (from, width - from),
            look::SMALL,
            self.colors.accent,
        )
    }

    /// In the middle of something this high.
    unsafe fn text(&self, text: &str, font: Font, (x, room): (f32, f32), height: f32, color: u32) -> Result<()> {
        // A little more room, so that rounding doesn't cut it.
        let lines = self.pen.lines(text, font, room + 0.5)?;
        let from = at(x, (height - look::HEIGHT) / 2.0);
        self.t
            .DrawTextLayout(from, &lines, self.color(color), D2D1_DRAW_TEXT_OPTIONS_NONE);
        Ok(())
    }

    unsafe fn battery(&self, x: f32, y: f32, b: Battery) -> Result<()> {
        let (t, colors) = (self.t, self.colors);
        let (wide, high) = look::PILL;
        let charging = b.charging == Some(true);
        // A low one is red all over, so it's seen.
        let (color, rest) = if charging {
            (colors.charging, colors.rest)
        } else if b.percent <= look::LOW {
            (colors.low, colors.low)
        } else {
            (colors.text, colors.rest)
        };
        let pill = area(0.0, 0.0, wide, high);
        let full = (wide * f32::from(b.percent.min(100)) / 100.0 * self.scale).round() / self.scale;
        // Side by side, so the one doesn't shine through the other.
        for (part, color) in [
            (area(0.0, 0.0, full, high), color),
            (area(full, 0.0, wide - full, high), rest),
        ] {
            t.PushAxisAlignedClip(&part, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            self.rounded(pill, look::PILL_CORNER, self.color(color));
            t.PopAxisAlignedClip();
        }
        let nub = area(wide + 1.0, (high - look::NUB.1) / 2.0, look::NUB.0, look::NUB.1);
        self.rounded(nub, 1.0, self.color(rest));
        let text = b.percent.to_string();
        let number = self.pen.wide(&text, Font::Strong);
        let bolt = if charging { look::BOLT.0 + 1.0 } else { 0.0 };
        let from = (wide - number - bolt) / 2.0;
        self.text(&text, Font::Strong, (from, number), high, colors.ground)?;
        if charging {
            let up = (high - look::BOLT.1) / 2.0;
            t.SetTransform(&Matrix3x2::translation(x + from + number + 1.0, y + up));
            t.FillGeometry(&self.pen.bolt, self.color(colors.ground), None);
        }
        Ok(())
    }
}

/// A bitmap to draw on. It's let go when there's nothing left to draw.
pub struct Canvas {
    pub dc: HDC,
    pub size: SIZE,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    /// Its pixels: blue, green, red and how solid.
    #[cfg(test)]
    bits: *mut u8,
    target: ID2D1DCRenderTarget,
}

impl Canvas {
    fn new(pen: &Pen, size: SIZE) -> Result<Canvas> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                // From the top down.
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            ..Default::default()
        };
        // SAFETY: what's made here is let go in `drop`, or right here when the next step fails.
        unsafe {
            let target = pen.d2d.CreateDCRenderTarget(&properties)?;
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let before = SelectObject(dc, HGDIOBJ(bitmap.0));
            let canvas = Canvas {
                dc,
                size,
                bitmap,
                before,
                #[cfg(test)]
                bits: bits.cast(),
                target,
            };
            let all = RECT {
                left: 0,
                top: 0,
                right: size.cx,
                bottom: size.cy,
            };
            canvas.target.BindDC(dc, &all)?;
            Ok(canvas)
        }
    }

    #[cfg(test)]
    pub fn pixels(&self) -> &[u8] {
        // SAFETY: that's how big the bitmap was made, and it lives as long as `self`.
        unsafe { std::slice::from_raw_parts(self.bits, (self.size.cx * self.size.cy * 4) as usize) }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: ours, and used by nobody after this.
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
        }
    }
}
