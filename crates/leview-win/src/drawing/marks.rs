//! What goes over a picture: lines, shapes and letters.

use std::io;
use std::mem::ManuallyDrop;
use std::ops::Range;

use leview_core::edit::{Affine, Path, Pen, Step};
use leview_core::glyphs::Run;
use leview_core::picture::Size;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_F, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_FILL_MODE_WINDING,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_CAP_STYLE_FLAT,
    D2D1_CAP_STYLE_ROUND, D2D1_COLOR_BITMAP_GLYPH_SNAP_OPTION_DISABLE, D2D1_LINE_JOIN_MITER,
    D2D1_LINE_JOIN_ROUND, D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1DeviceContext,
    ID2D1DeviceContext7, ID2D1Factory, ID2D1PathGeometry1, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_COLOR_F, DWRITE_COLOR_GLYPH_RUN, DWRITE_GLYPH_OFFSET, DWRITE_GLYPH_RUN,
    DWRITE_GRID_FIT_MODE_DISABLED, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PIXEL_GEOMETRY_FLAT,
    DWRITE_RENDERING_MODE1_OUTLINE, IDWriteFactory2, IDWriteFactory3, IDWriteFontFace,
    IDWriteRenderingParams3,
};
use windows::core::{BOOL, Interface};
use windows_numerics::{Matrix3x2, Vector2};

use super::{Painter, Target};
use crate::letters::{Letters, factory};

/// How far the sharp corners of an outline go, in times half its thickness. The one of a thin triangle goes far.
const MITER: f32 = 1e4;

/// Something that is drawn over a picture, with its lines already worked out.
pub struct Mark<'a> {
    /// To what is drawn.
    pub place: Affine,
    /// As `0xRRGGBB`.
    pub colour: u32,
    /// From 0 to 1.
    pub opacity: f32,
    pub form: Form<'a>,
}

pub enum Form<'a> {
    Lines(Lines),
    Letters(&'a Letters),
}

/// Letters of a run, from the first one that is near what is drawn to the last one.
struct Near {
    range: Range<usize>,
    /// Where the first one begins.
    at: Vector2,
}

/// The letters of a run that may be seen in an area of the text. Those with shades take long, and they would be drawn again
/// for each part.
fn near(run: &Run, [left, top, right, bottom]: [f32; 4]) -> Option<Near> {
    // A letter may go out of its place, but not this much.
    let more = run.size * 2.0;
    let ([x, y], is_backwards) = (run.at, run.level % 2 == 1);
    if y + more < top || y - more > bottom {
        return None;
    }
    let mut pen = x;
    let mut near: Option<Near> = None;
    for (place, advance) in run.advances.iter().enumerate() {
        let start = pen;
        pen += if is_backwards { -advance } else { *advance };
        if start.max(pen) + more >= left && start.min(pen) - more <= right {
            let near = near.get_or_insert(Near {
                range: place..place,
                at: Vector2 { X: start, Y: y },
            });
            near.range.end = place + 1;
        }
    }
    near
}

/// The lines of an object. All of them are painted at once, so that they are not darker where they cross.
pub struct Lines {
    geometry: ID2D1PathGeometry1,
    pen: Pen,
}

/// What is the same for everything that is drawn.
pub(super) struct Pens {
    round: ID2D1StrokeStyle,
    sharp: ID2D1StrokeStyle,
    /// Letters are drawn from their outlines, with none of what the user has chosen for the screen: neither the screen nor
    /// their size changes their form.
    letters: IDWriteRenderingParams3,
    writing: IDWriteFactory2,
    /// It draws as the first version of Windows 11, for the tests.
    is_old: bool,
}

fn vector(point: [f64; 2]) -> Vector2 {
    let [x, y] = point.map(|side| side as f32);
    Vector2 { X: x, Y: y }
}

pub(super) fn matrix(place: &Affine) -> Matrix3x2 {
    let [[a, b], [c, d]] = place.turn.map(|row| row.map(|value| value as f32));
    let [e, f] = place.shift.map(|value| value as f32);
    // Direct2D multiplies the point by the left.
    Matrix3x2 {
        M11: a,
        M12: c,
        M21: b,
        M22: d,
        M31: e,
        M32: f,
    }
}

/// What is seen of the space of a mark: left, top, right and bottom.
fn seen(place: &Affine, size: Size) -> [f32; 4] {
    let back = place.inverse();
    let [width, height] = size.map(f64::from);
    let corners = [[0.0, 0.0], [width, 0.0], [0.0, height], [width, height]];
    let corners = corners.map(|corner| back.apply(corner).map(|side| side as f32));
    let least = |axis: usize| corners.iter().map(|at| at[axis]).fold(f32::MAX, f32::min);
    let most = |axis: usize| corners.iter().map(|at| at[axis]).fold(f32::MIN, f32::max);
    [least(0), least(1), most(0), most(1)]
}

fn paint(colour: u32) -> D2D1_COLOR_F {
    let [_, r, g, b] = colour.to_be_bytes().map(|part| f32::from(part) / 255.0);
    D2D1_COLOR_F { r, g, b, a: 1.0 }
}

impl Pens {
    fn new(drawing: &ID2D1Factory) -> io::Result<Self> {
        let style = |cap, join| D2D1_STROKE_STYLE_PROPERTIES {
            startCap: cap,
            endCap: cap,
            dashCap: cap,
            lineJoin: join,
            miterLimit: MITER,
            ..Default::default()
        };
        let writing = factory()?;
        let writing3: &IDWriteFactory3 = &writing;
        // SAFETY: the properties live until the calls return.
        unsafe {
            Ok(Self {
                round: drawing
                    .CreateStrokeStyle(&style(D2D1_CAP_STYLE_ROUND, D2D1_LINE_JOIN_ROUND), None)?,
                sharp: drawing
                    .CreateStrokeStyle(&style(D2D1_CAP_STYLE_FLAT, D2D1_LINE_JOIN_MITER), None)?,
                letters: writing3.CreateCustomRenderingParams(
                    1.0,
                    0.0,
                    0.0,
                    0.0,
                    DWRITE_PIXEL_GEOMETRY_FLAT,
                    DWRITE_RENDERING_MODE1_OUTLINE,
                    DWRITE_GRID_FIT_MODE_DISABLED,
                )?,
                writing: writing.cast()?,
                is_old: false,
            })
        }
    }
}

impl Painter {
    /// Works the lines of an object out, for all the parts in which it is drawn.
    pub fn lines(&self, paths: &[Path], pen: Pen) -> io::Result<Lines> {
        // SAFETY: the sink is closed after the last figure, and each figure ends before the next one begins.
        let geometry = unsafe {
            let geometry = self.drawing.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            for path in paths {
                sink.BeginFigure(vector(path.start), D2D1_FIGURE_BEGIN_FILLED);
                for step in &path.steps {
                    match *step {
                        Step::Line(to) => sink.AddLine(vector(to)),
                        Step::Curve(towards, to) => {
                            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                                point1: vector(towards),
                                point2: vector(to),
                            });
                        }
                        Step::Half(to, radii) => sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: vector(to),
                            size: D2D_SIZE_F {
                                width: radii[0] as f32,
                                height: radii[1] as f32,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_LARGE,
                        }),
                    }
                }
                sink.EndFigure(if path.is_closed {
                    D2D1_FIGURE_END_CLOSED
                } else {
                    D2D1_FIGURE_END_OPEN
                });
            }
            sink.Close()?;
            geometry
        };
        Ok(Lines { geometry, pen })
    }

    /// Draws one over nothing, moved by `shift`. The colours are left multiplied by the alpha.
    ///
    /// The same mark, `shift` and [`Target::size`] always give the same bytes, whatever the part is.
    pub fn draw_mark(&mut self, mark: &Mark, shift: [f64; 2], target: Target) -> io::Result<()> {
        let part = target.checked()?;
        let pens = match self.pens.take() {
            Some(pens) => pens,
            None => Pens::new(&self.drawing.cast()?)?,
        };
        let paper = self.paper(target.size)?;
        let context = &paper.context;
        // SAFETY: what is drawn lives until `EndDraw`, and the bitmap writes only in the slice, whose length it gets.
        let result = unsafe {
            context.BeginDraw();
            context.Clear(None);
            context.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            context.SetTextRenderingParams(&pens.letters);
            let drawn = pens.draw(context, mark, shift, target.size);
            let ended = context.EndDraw(None, None);
            drawn.and(ended.map_err(io::Error::from)).and_then(|()| {
                let bytes = paper
                    .bitmap
                    .CopyPixels(&part, target.row as u32, target.out);
                Ok(bytes?)
            })
        };
        self.pens = Some(pens);
        result
    }
}

impl Pens {
    /// Between `BeginDraw` and `EndDraw`.
    unsafe fn draw(
        &self,
        context: &ID2D1DeviceContext,
        mark: &Mark,
        shift: [f64; 2],
        size: Size,
    ) -> io::Result<()> {
        let place = mark.place.then(&Affine::shift(shift));
        // SAFETY: that of whoever calls. The matrix and the colours live until each call returns.
        unsafe {
            let brush = context.CreateSolidColorBrush(&paint(mark.colour), None)?;
            brush.SetOpacity(mark.opacity);
            context.SetTransform(&matrix(&place));
            match &mark.form {
                Form::Lines(Lines { geometry, pen }) => match pen {
                    Pen::Fill => context.FillGeometry(geometry, &brush, None),
                    Pen::Round(thickness) => {
                        context.DrawGeometry(geometry, &brush, *thickness as f32, &self.round);
                    }
                    Pen::Sharp(thickness) => {
                        context.DrawGeometry(geometry, &brush, *thickness as f32, &self.sharp);
                    }
                },
                Form::Letters(letters) => {
                    // Windows 11 has it since its second version, whose emoji have shades.
                    let shaded = context.cast::<ID2D1DeviceContext7>().ok();
                    let shaded = shaded.filter(|_| !self.is_old);
                    let area = seen(&place, size);
                    for run in &letters.runs {
                        if let Some(near) = near(run, area) {
                            let face = &letters.faces[run.face];
                            let context = (context, shaded.as_ref());
                            self.write(context, run, near, face, (&brush, mark.colour))?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Between `BeginDraw` and `EndDraw`, with a run that is whole.
    unsafe fn write(
        &self,
        (context, shaded): (&ID2D1DeviceContext, Option<&ID2D1DeviceContext7>),
        run: &Run,
        Near { range, at }: Near,
        face: &IDWriteFontFace,
        (brush, colour): (&ID2D1SolidColorBrush, u32),
    ) -> io::Result<()> {
        let ids = &run.ids[range.clone()];
        let advances = &run.advances[range.clone()];
        let offsets: Vec<_> = run.offsets[range]
            .iter()
            .map(|[along, up]| DWRITE_GLYPH_OFFSET {
                advanceOffset: *along,
                ascenderOffset: *up,
            })
            .collect();
        let mut letters = DWRITE_GLYPH_RUN {
            fontFace: ManuallyDrop::new(Some(face.clone())),
            fontEmSize: run.size,
            glyphCount: ids.len() as u32,
            glyphIndices: ids.as_ptr(),
            glyphAdvances: advances.as_ptr(),
            glyphOffsets: offsets.as_ptr(),
            isSideways: BOOL::from(run.is_sideways),
            bidiLevel: run.level,
        };
        // SAFETY: that of whoever calls. The three lists have as many letters as the run says, and live until the end.
        unsafe {
            let result = match shaded {
                Some(context) => {
                    context.DrawGlyphRunWithColorSupport(
                        at,
                        &letters,
                        None,
                        brush,
                        None,
                        0,
                        DWRITE_MEASURING_MODE_NATURAL,
                        D2D1_COLOR_BITMAP_GLYPH_SNAP_OPTION_DISABLE,
                    );
                    Ok(())
                }
                None => self.write_layers(context, &letters, at, colour),
            };
            ManuallyDrop::drop(&mut letters.fontFace);
            result
        }
    }

    /// Letters with colours are several ones without them, one over the other.
    unsafe fn write_layers(
        &self,
        context: &ID2D1DeviceContext,
        letters: &DWRITE_GLYPH_RUN,
        at: Vector2,
        colour: u32,
    ) -> io::Result<()> {
        // SAFETY: that of whoever calls. Each layer lives until the next one is asked for.
        unsafe {
            let layers = self.writing.TranslateColorGlyphRun(
                at.X,
                at.Y,
                letters,
                None,
                DWRITE_MEASURING_MODE_NATURAL,
                None,
                0,
            );
            let draw = |letters: *const DWRITE_GLYPH_RUN, at, colour: &D2D1_COLOR_F| {
                let brush = context.CreateSolidColorBrush(colour, None)?;
                context.DrawGlyphRun(at, letters, None, &brush, DWRITE_MEASURING_MODE_NATURAL);
                io::Result::Ok(())
            };
            // It is an error if none of them has colours.
            let Ok(layers) = layers else {
                return draw(letters, at, &paint(colour));
            };
            while layers.MoveNext()?.as_bool() {
                let layer: &DWRITE_COLOR_GLYPH_RUN = &*layers.GetCurrentRun()?;
                let at = Vector2 {
                    X: layer.baselineOriginX,
                    Y: layer.baselineOriginY,
                };
                // This one means the colour of the text.
                const OF_THE_TEXT: u16 = 0xFFFF;
                let colour = if layer.paletteIndex == OF_THE_TEXT {
                    paint(colour)
                } else {
                    let DWRITE_COLOR_F { r, g, b, a } = layer.runColor;
                    D2D1_COLOR_F { r, g, b, a }
                };
                draw(&layer.glyphRun, at, &colour)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use leview_core::edit::Text;

    use super::*;
    use crate::fonts::Fonts;

    fn drawn(painter: &mut Painter, content: &str) -> Vec<[u8; 4]> {
        let letters = Fonts::new().unwrap().letters(&Text {
            content: content.to_owned(),
            font: "Segoe UI".to_owned(),
            size: 60,
            is_bold: false,
            is_italic: false,
            colour: 0,
            width: None,
            extent: [0.0; 2],
        });
        let mark = Mark {
            place: Affine::shift([0.0; 2]),
            colour: 0x1E6FD9,
            opacity: 1.0,
            form: Form::Letters(&letters.unwrap()),
        };
        let mut out = vec![0; 300 * 100 * 4];
        let target = Target {
            size: [300, 100],
            part: [0, 0, 300, 100],
            out: &mut out,
            row: 1200,
        };
        painter.draw_mark(&mark, [0.0; 2], target).unwrap();
        out.as_chunks().0.to_vec()
    }

    /// The first version of Windows 11 cannot draw the shades of the newest emoji, and it draws their flat colours.
    #[test]
    fn an_old_windows_draws_letters_and_flat_emoji() {
        let mut new = Painter::new().unwrap();
        let mut old = Painter::new().unwrap();
        let mut pens = Pens::new(&old.drawing.cast().unwrap()).unwrap();
        pens.is_old = true;
        old.pens = Some(pens);
        assert!(drawn(&mut new, "Ñandú") == drawn(&mut old, "Ñandú"));
        for painter in [&mut new, &mut old] {
            let pixels = drawn(painter, "🙂");
            let yellow = pixels
                .iter()
                .filter(|pixel| pixel[2] > 200 && pixel[0] < 120);
            assert!(yellow.count() > 500);
        }
    }

    #[test]
    fn letters_that_are_far_away_are_left_out() {
        let run = |level: u32, x: f32| Run {
            face: 0,
            size: 10.0,
            at: [x, 50.0],
            level,
            is_sideways: false,
            ids: vec![1; 100],
            advances: vec![10.0; 100],
            offsets: vec![[0.0; 2]; 100],
        };
        let there = near(&run(0, 0.0), [500.0, 0.0, 520.0, 100.0]).unwrap();
        assert_eq!((there.range, there.at.X), (47..55, 470.0));
        // From right to left.
        let there = near(&run(1, 1000.0), [500.0, 0.0, 520.0, 100.0]).unwrap();
        assert_eq!((there.range, there.at.X), (45..53, 550.0));
        assert!(near(&run(0, 0.0), [500.0, 90.0, 520.0, 100.0]).is_none());
        assert!(near(&run(0, 0.0), [2000.0, 0.0, 2100.0, 100.0]).is_none());
    }
}
