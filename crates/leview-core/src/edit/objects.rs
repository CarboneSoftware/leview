//! What the user puts over an image: strokes, texts, shapes and areas that hide what is below them (FR-13 to FR-15 and
//! FR-17). Each one stays apart until the image is saved, so it can be selected and changed.
//!
//! An object is described in a space of its own, whose unit is a pixel of the original, and its placement takes it to the
//! original. A new one is placed the other way round of how the image is turned, so that it is upright for the user. From
//! then on it moves with the picture.

use std::f64::consts::TAU;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{Affine, Handle};

/// The most that a line is wide, in pixels of the image.
pub const MOST_THICKNESS: u32 = 50;
/// The sizes of the letters, in pixels of the image.
pub const TEXT_SIZES: [u32; 2] = [4, 2000];
/// The least that something can be seen, in percent.
pub const LEAST_OPACITY: u8 = 10;

/// Each side of the head of an arrow, in times its thickness, and its angle with the line.
const HEAD: f64 = 5.6;
const HEAD_ANGLE: f64 = 0.567;
/// The free room at the sides of a text and over it, in times the size of its letters.
pub const TEXT_ROOM: [f64; 2] = [0.18, 0.14];
/// No object is made smaller than this with a handle.
const LEAST_SIDE: f64 = 1.0;
/// The least that a block of a hidden area measures, in pixels of the image.
pub const LEAST_BLOCK: f64 = 8.0;
/// How large the blocks of an area are: from the finest to the coarsest ones. With all of them it hides the same.
pub const STRENGTHS: [u8; 2] = [1, 20];
/// How many there are along the shorter side.
const BLOCKS: [f64; 2] = [16.0, 2.0];
/// Straight pieces with which it is worked out whether the pointer is on an ellipse.
const PIECES: u32 = 72;

type Point = [f64; 2];
/// Left, top, right and bottom.
pub type Area = [f64; 4];

/// The points of a stroke. A stroke that has not changed is compared at once.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(from = "Vec<[f32; 2]>", into = "Vec<[f32; 2]>")]
pub struct Points(Arc<Vec<[f32; 2]>>);

impl PartialEq for Points {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl From<Vec<[f32; 2]>> for Points {
    fn from(points: Vec<[f32; 2]>) -> Self {
        Self(Arc::new(points))
    }
}

impl From<Points> for Vec<[f32; 2]> {
    fn from(points: Points) -> Self {
        Arc::unwrap_or_clone(points.0)
    }
}

impl Points {
    fn iter(&self) -> impl ExactSizeIterator<Item = Point> {
        self.0.iter().map(|point| point.map(f64::from))
    }

    /// The pointer has gone to another place. Points that are nearer than `least` to the one before say nothing new.
    pub fn follow(&mut self, to: Point, least: f64) {
        let points = Arc::make_mut(&mut self.0);
        let to = to.map(|side| side as f32);
        if let [.., before, last] = points.as_mut_slice()
            && distance(before.map(f64::from), last.map(f64::from)) < least
        {
            *last = to;
        } else if points.last() != Some(&to) {
            points.push(to);
        }
    }
}

/// A line that the user has drawn by hand.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub points: Points,
    /// As `0xRRGGBB`.
    pub colour: u32,
    /// In percent.
    pub opacity: u8,
    pub thickness: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Text {
    pub content: String,
    /// The name of its family.
    pub font: String,
    pub size: u32,
    pub is_bold: bool,
    pub is_italic: bool,
    pub colour: u32,
    /// Where its lines are cut, if the user has said it. Otherwise only where the user cuts them.
    pub width: Option<f64>,
    /// All that it takes, with the room around it. It follows from the rest, but only who has the fonts can work it out, so
    /// it arrives a little later. Two texts with only this different are the same one.
    pub extent: Point,
}

impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool {
        // All of it, so that nothing new is forgotten here.
        let Self {
            content,
            font,
            size,
            is_bold,
            is_italic,
            colour,
            width,
            extent: _,
        } = self;
        *content == other.content
            && *font == other.font
            && *size == other.size
            && *is_bold == other.is_bold
            && *is_italic == other.is_italic
            && *colour == other.colour
            && *width == other.width
    }
}

impl Text {
    /// From its corner to that of its letters.
    pub fn room(&self) -> Point {
        TEXT_ROOM.map(|room| room * f64::from(self.size))
    }

    /// More or less what one without letters takes, until somebody works it out.
    pub fn empty_extent(&self) -> Point {
        let [across, down] = self.room();
        [3.0 * across, 2.0 * down + 1.35 * f64::from(self.size)]
    }

    /// Gives its letters another size. Its lines go on being cut in the same places.
    pub fn resize(&mut self, size: u32) {
        let part = f64::from(size) / f64::from(self.size);
        self.size = size;
        self.width = self.width.map(|width| width * part);
        self.extent = self.extent.map(|side| side * part);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Figure {
    Rectangle,
    Ellipse,
    Triangle,
    Line,
    Arrow,
}

impl Figure {
    pub const ALL: [Self; 5] = [
        Self::Rectangle,
        Self::Ellipse,
        Self::Triangle,
        Self::Line,
        Self::Arrow,
    ];

    /// Whether it has something inside. The other ones go from one point to another.
    pub fn has_inside(self) -> bool {
        !matches!(self, Self::Line | Self::Arrow)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub figure: Figure,
    /// Where the user began to draw it, and where it ended.
    pub ends: [Point; 2],
    /// Only for those with something inside.
    pub is_solid: bool,
    pub colour: u32,
    pub opacity: u8,
    pub thickness: u32,
}

/// An area that looks like a mosaic of what is below it, also of other objects, but whose blocks are invented (FR-17).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pixelate {
    /// Where the user began to draw it, and where it ended.
    pub ends: [Point; 2],
    /// One of [`STRENGTHS`].
    pub strength: u8,
    /// Where the colours of its blocks come from. It is by chance, and has nothing to do with the picture.
    pub seed: u32,
}

/// The blocks of a hidden area, in its own space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blocks {
    pub area: Area,
    /// Across and down.
    pub count: [u32; 2],
    /// The side of all of them but the last ones, which have what is left.
    side: f64,
}

impl Blocks {
    /// The number of the block at a point, counted by rows. A point out of the area is in the nearest one.
    ///
    /// They are counted from the same corner, so that those that are there stay while the area grows or shrinks.
    pub fn at(&self, point: Point) -> usize {
        let [column, row] = [0, 1].map(|axis| {
            let place = ((point[axis] - self.area[axis]) / self.side).floor();
            place.clamp(0.0, f64::from(self.count[axis] - 1)) as usize
        });
        row * self.count[0] as usize + column
    }

    /// How many there are.
    pub fn total(&self) -> usize {
        self.count[0] as usize * self.count[1] as usize
    }
}

impl Pixelate {
    /// The rectangle that it hides, which always has room for a block.
    fn area(&self) -> Area {
        let [from, to] = self.ends;
        let sides = [0, 1].map(|axis| {
            let (first, last) = (from[axis].min(to[axis]), from[axis].max(to[axis]));
            let more = (LEAST_BLOCK - (last - first)).max(0.0) / 2.0;
            [first - more, last + more]
        });
        [sides[0][0], sides[1][0], sides[0][1], sides[1][1]]
    }

    pub fn blocks(&self) -> Blocks {
        let area = self.area();
        let sides = [area[2] - area[0], area[3] - area[1]];
        let [weakest, strongest] = STRENGTHS;
        let strength = self.strength.clamp(weakest, strongest) - weakest;
        let part = f64::from(strength) / f64::from(strongest - weakest);
        // The finest and the coarsest ones. Also in a small area there is something between them, if it has room.
        let shorter = sides[0].min(sides[1]);
        let [finest, coarsest] = BLOCKS.map(|along| shorter / along);
        let finest = finest.max(LEAST_BLOCK);
        let coarsest = coarsest.max(shorter.min(2.0 * LEAST_BLOCK));
        // Each step is as many times larger than the one before.
        let side = finest * (coarsest / finest).powf(part);
        let count = sides.map(|length| {
            // What the arithmetic loses must not take a block away.
            let whole = (length / side + 1e-9).floor();
            // What is left is another one if it is not much smaller, or else it is of the last one.
            let is_another = length - whole * side >= LEAST_BLOCK.max(side / 2.0);
            (whole as u32 + u32::from(is_another)).max(1)
        });
        Blocks { area, count, side }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Stroke(Stroke),
    Text(Text),
    Shape(Shape),
    Pixelate(Pixelate),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    /// No other one of the same image has had it.
    pub id: u32,
    /// From its own space to the original.
    pub placement: Affine,
    pub kind: Kind,
}

/// A line made of pieces.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub start: Point,
    pub steps: Vec<Step>,
    pub is_closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Line(Point),
    /// A curve that goes towards the first point and ends in the second one.
    Curve(Point, Point),
    /// Half an ellipse with these radii, to the right as it goes.
    Half(Point, Point),
}

/// How the lines of an object are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pen {
    /// What is inside of them.
    Fill,
    /// With this thickness and round ends.
    Round(f64),
    /// With this thickness and sharp corners.
    Sharp(f64),
}

impl Path {
    fn open(points: impl IntoIterator<Item = Point>) -> Self {
        let mut points = points.into_iter();
        Self {
            start: points.next().unwrap_or_default(),
            steps: points.map(Step::Line).collect(),
            is_closed: false,
        }
    }

    fn closed(points: impl IntoIterator<Item = Point>) -> Self {
        Self {
            is_closed: true,
            ..Self::open(points)
        }
    }

    fn ellipse([left, top, right, bottom]: Area) -> Self {
        let middle = f64::midpoint(top, bottom);
        let radii = [(right - left) / 2.0, (bottom - top) / 2.0];
        Self {
            start: [left, middle],
            steps: vec![
                Step::Half([right, middle], radii),
                Step::Half([left, middle], radii),
            ],
            is_closed: true,
        }
    }
}

fn distance(one: Point, other: Point) -> f64 {
    (one[0] - other[0]).hypot(one[1] - other[1])
}

/// From a point to the nearest one of a straight piece.
fn distance_to_piece(at: Point, [from, to]: [Point; 2]) -> f64 {
    let along = [to[0] - from[0], to[1] - from[1]];
    let length = along[0] * along[0] + along[1] * along[1];
    let part = if length > 0.0 {
        let done = (at[0] - from[0]) * along[0] + (at[1] - from[1]) * along[1];
        (done / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    distance(at, [from[0] + along[0] * part, from[1] + along[1] * part])
}

/// Whether a point is inside of a line that ends where it begins.
fn is_inside([x, y]: Point, points: &[Point]) -> bool {
    let last = points.last().copied().unwrap_or_default();
    let mut before = last;
    let mut is_inside = false;
    for &point in points {
        let crosses = (point[1] > y) != (before[1] > y);
        if crosses
            && x < (before[0] - point[0]) * (y - point[1]) / (before[1] - point[1]) + point[0]
        {
            is_inside = !is_inside;
        }
        before = point;
    }
    is_inside
}

/// The place that makes a square with `from`, or a line with an angle of 45° or none (FR-15/AC-4). It is where the user sees
/// it, so both points are in what is on screen.
pub fn regular(figure: Figure, from: Point, to: Point) -> Point {
    let by = [to[0] - from[0], to[1] - from[1]];
    if figure.has_inside() {
        let side = by[0].abs().max(by[1].abs());
        return [0, 1].map(|axis| from[axis] + side.copysign(by[axis]));
    }
    const STEP: f64 = TAU / 8.0;
    let angle = (by[1].atan2(by[0]) / STEP).round() * STEP;
    let (sin, cos) = angle.sin_cos();
    // The nearest point of that line.
    let length = by[0] * cos + by[1] * sin;
    [from[0] + length * cos, from[1] + length * sin]
}

/// What the areas of `now` hide and those of `before` do not: the corners of each part, in the original. `more` is how far it
/// goes over the edges.
pub fn uncovered(now: &[Object], before: &[Object], more: f64) -> Vec<[Point; 4]> {
    let mut parts = Vec::new();
    let areas = now.iter().enumerate();
    for (place, object) in areas.filter(|(_, object)| matches!(object.kind, Kind::Pixelate(_))) {
        let [left, top, right, bottom] = object.kind.area();
        let old = before.iter().position(|old| old.id == object.id);
        // What it had above then is seen, although it hides it now.
        let old = old.filter(|old| {
            let is_above = |other: &Object| before[*old..].iter().any(|above| above.id == other.id);
            !now[..place].iter().any(is_above)
        });
        let old = old.map(|old| &before[old]);
        if old.is_some_and(|old| {
            old.placement == object.placement && old.kind.area() == object.kind.area()
        }) {
            continue;
        }
        let old = old.filter(|old| old.placement.turn == object.placement.turn);
        // What is hidden already, in the space of the new one.
        let hole = old.map_or([left; 4], |old| {
            let between = old.placement.then(&object.placement.inverse());
            let area = old.kind.area();
            let [first, last] =
                [[area[0], area[1]], [area[2], area[3]]].map(|corner| between.apply(corner));
            [
                first[0] + more,
                first[1] + more,
                last[0] - more,
                last[1] - more,
            ]
        });
        let hole = [
            hole[0].clamp(left, right),
            hole[1].clamp(top, bottom),
            hole[2].clamp(left, right),
            hole[3].clamp(top, bottom),
        ];
        let is_hole = hole[0] < hole[2] && hole[1] < hole[3];
        let around = if is_hole {
            vec![
                [left, top, right, hole[1]],
                [left, hole[3], right, bottom],
                [left, hole[1], hole[0], hole[3]],
                [hole[2], hole[1], right, hole[3]],
            ]
        } else {
            vec![[left, top, right, bottom]]
        };
        let around = around
            .into_iter()
            .filter(|[left, top, right, bottom]| left < right && top < bottom);
        parts.extend(around.map(|[left, top, right, bottom]| {
            let (left, top, right, bottom) = (left - more, top - more, right + more, bottom + more);
            [[left, top], [right, top], [right, bottom], [left, bottom]]
                .map(|corner| object.placement.apply(corner))
        }));
    }
    parts
}

impl Stroke {
    fn paths(&self) -> (Vec<Path>, Pen) {
        let points: Vec<Point> = self.points.iter().collect();
        let thickness = f64::from(self.thickness);
        match points.as_slice() {
            [] => (Vec::new(), Pen::Fill),
            [[x, y]] => {
                let half = thickness / 2.0;
                let dot = Path::ellipse([x - half, y - half, x + half, y + half]);
                (vec![dot], Pen::Fill)
            }
            [first, inside @ .., last] => {
                // Through the middle of each piece, towards the points, so that it has no corners.
                let mut steps = Vec::with_capacity(points.len());
                for pair in points[1..].windows(2) {
                    let middle = [0, 1].map(|axis| f64::midpoint(pair[0][axis], pair[1][axis]));
                    steps.push(Step::Curve(pair[0], middle));
                }
                if inside.is_empty() {
                    steps.push(Step::Line(*last));
                } else if let Some(Step::Curve(_, end)) = steps.last_mut() {
                    *end = *last;
                }
                let path = Path {
                    start: *first,
                    steps,
                    is_closed: false,
                };
                (vec![path], Pen::Round(thickness))
            }
        }
    }
}

impl Shape {
    /// The rectangle that it is drawn in.
    fn area(&self) -> Area {
        let [from, to] = self.ends;
        [
            from[0].min(to[0]),
            from[1].min(to[1]),
            from[0].max(to[0]),
            from[1].max(to[1]),
        ]
    }

    fn corners(&self) -> Vec<Point> {
        let [left, top, right, bottom] = self.area();
        match self.figure {
            Figure::Triangle => vec![
                [f64::midpoint(left, right), top],
                [right, bottom],
                [left, bottom],
            ],
            _ => vec![[left, top], [right, top], [right, bottom], [left, bottom]],
        }
    }

    /// The outline is inside of the rectangle, so that it takes what the user has drawn. It is filled if the outline has no
    /// room to leave something in the middle.
    fn paths(&self) -> (Vec<Path>, Pen) {
        let thickness = f64::from(self.thickness);
        let half = thickness / 2.0;
        let [left, top, right, bottom] = self.area();
        let least = (right - left).min(bottom - top);
        match self.figure {
            Figure::Line => (vec![Path::open(self.ends)], Pen::Round(thickness)),
            Figure::Arrow => {
                let [from, to] = self.ends;
                let length = distance(from, to);
                let back = (from[1] - to[1]).atan2(from[0] - to[0]);
                let side = (HEAD * thickness).min(length);
                let [one, other] = [-HEAD_ANGLE, HEAD_ANGLE].map(|by| {
                    let (sin, cos) = (back + by).sin_cos();
                    [to[0] + side * cos, to[1] + side * sin]
                });
                let paths = vec![Path::open([from, to]), Path::open([one, to, other])];
                (paths, Pen::Round(thickness))
            }
            Figure::Ellipse if self.is_solid || least <= thickness => {
                (vec![Path::ellipse(self.area())], Pen::Fill)
            }
            Figure::Ellipse => {
                let inside = [left + half, top + half, right - half, bottom - half];
                (vec![Path::ellipse(inside)], Pen::Sharp(thickness))
            }
            Figure::Rectangle if !self.is_solid && least > thickness => {
                let [left, top, right, bottom] =
                    [left + half, top + half, right - half, bottom - half];
                let corners = [[left, top], [right, top], [right, bottom], [left, bottom]];
                (vec![Path::closed(corners)], Pen::Sharp(thickness))
            }
            Figure::Triangle if !self.is_solid => {
                let corners = self.corners();
                // Towards the point that is as far from the three sides.
                let sides = [
                    distance(corners[1], corners[2]),
                    distance(corners[2], corners[0]),
                    distance(corners[0], corners[1]),
                ];
                let around: f64 = sides.iter().sum();
                let centre = [0, 1].map(|axis| {
                    let parts = corners.iter().zip(sides);
                    parts.map(|(corner, side)| corner[axis] * side).sum::<f64>() / around
                });
                let far = (right - left) * (bottom - top) / around;
                if around <= 0.0 || far <= half {
                    return (vec![Path::closed(corners)], Pen::Fill);
                }
                let part = 1.0 - half / far;
                let corners = corners.into_iter().map(|corner| {
                    [0, 1].map(|axis| centre[axis] + (corner[axis] - centre[axis]) * part)
                });
                (vec![Path::closed(corners)], Pen::Sharp(thickness))
            }
            Figure::Rectangle | Figure::Triangle => (vec![Path::closed(self.corners())], Pen::Fill),
        }
    }
}

impl Kind {
    /// The lines that it is made of. A text and a hidden area have none.
    pub fn paths(&self) -> (Vec<Path>, Pen) {
        match self {
            Self::Stroke(stroke) => stroke.paths(),
            Self::Shape(shape) => shape.paths(),
            Self::Text(_) | Self::Pixelate(_) => (Vec::new(), Pen::Fill),
        }
    }

    /// The one that the user has chosen. A hidden area has those of what is below it.
    pub fn colour(&self) -> Option<u32> {
        match self {
            Self::Stroke(Stroke { colour, .. })
            | Self::Text(Text { colour, .. })
            | Self::Shape(Shape { colour, .. }) => Some(*colour),
            Self::Pixelate(_) => None,
        }
    }

    /// In percent.
    pub fn opacity(&self) -> u8 {
        match self {
            Self::Stroke(Stroke { opacity, .. }) | Self::Shape(Shape { opacity, .. }) => *opacity,
            Self::Text(_) | Self::Pixelate(_) => 100,
        }
    }

    /// The rectangle around it, in its own space.
    pub fn area(&self) -> Area {
        match self {
            Self::Text(text) => [0.0, 0.0, text.extent[0], text.extent[1]],
            Self::Stroke(stroke) => {
                let half = f64::from(stroke.thickness) / 2.0;
                let mut area = [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ];
                for [x, y] in stroke.points.iter() {
                    area = [
                        area[0].min(x - half),
                        area[1].min(y - half),
                        area[2].max(x + half),
                        area[3].max(y + half),
                    ];
                }
                area
            }
            Self::Shape(shape) => shape.area(),
            Self::Pixelate(pixelate) => pixelate.area(),
        }
    }

    /// All that it may paint, which can be more than [`Self::area`]: the slope of the last letter, the head of an arrow.
    pub fn reach(&self) -> Area {
        let more = match self {
            Self::Stroke(_) => 0.0,
            // The pixels that are only partly of it.
            Self::Pixelate(_) => 2.0,
            Self::Text(text) => f64::from(text.size),
            Self::Shape(shape) if shape.figure.has_inside() => 0.0,
            Self::Shape(shape) => f64::from(shape.thickness) * (HEAD + 1.0),
        } + 1.0;
        let [left, top, right, bottom] = self.area();
        [left - more, top - more, right + more, bottom + more]
    }

    /// The same in several rectangles, which leave out what a stroke goes around.
    pub fn reaches(&self) -> Vec<Area> {
        /// Points of a stroke for each rectangle.
        const POINTS: usize = 16;
        let Self::Stroke(stroke) = self else {
            return vec![self.reach()];
        };
        let points = stroke.points.0.as_slice();
        // A curve never goes out of its three points, so each rectangle has the last two of the one before.
        let starts = (0..points.len().max(2) - 1).step_by(POINTS - 2);
        let parts = starts.map(|start| &points[start..(start + POINTS).min(points.len())]);
        let part = |points: &[[f32; 2]]| {
            let part = Stroke {
                points: points.to_vec().into(),
                ..stroke.clone()
            };
            Self::Stroke(part).reach()
        };
        parts.map(part).collect()
    }

    /// Whether it is taken by its two ends and not by a frame.
    pub fn has_ends(&self) -> bool {
        matches!(self, Self::Shape(shape) if !shape.figure.has_inside())
    }

    /// Whether the user can turn it. A hidden area only turns with the picture.
    pub fn can_turn(&self) -> bool {
        !self.has_ends() && !matches!(self, Self::Pixelate(_))
    }

    fn is_at(&self, at: Point, near: f64) -> bool {
        let [left, top, right, bottom] = self.area();
        let is_in_area = |more: f64| {
            (left - more..=right + more).contains(&at[0])
                && (top - more..=bottom + more).contains(&at[1])
        };
        match self {
            Self::Text(_) | Self::Pixelate(_) => is_in_area(near),
            Self::Stroke(stroke) => {
                if !is_in_area(near) {
                    return false;
                }
                let near = near + f64::from(stroke.thickness) / 2.0;
                let points: Vec<_> = stroke.points.iter().collect();
                let mut pieces = points.windows(2).map(|piece| [piece[0], piece[1]]);
                points
                    .first()
                    .is_some_and(|first| distance(at, *first) <= near)
                    || pieces.any(|piece| distance_to_piece(at, piece) <= near)
            }
            Self::Shape(shape) => {
                let (paths, pen) = shape.paths();
                let near = near
                    + match pen {
                        Pen::Fill => 0.0,
                        Pen::Round(thickness) | Pen::Sharp(thickness) => thickness / 2.0,
                    };
                paths.iter().any(|path| {
                    let points = path.flat();
                    let close = path
                        .is_closed
                        .then(|| [points[points.len() - 1], points[0]]);
                    let mut pieces = points.windows(2).map(|piece| [piece[0], piece[1]]);
                    pieces.any(|piece| distance_to_piece(at, piece) <= near)
                        || close.is_some_and(|piece| distance_to_piece(at, piece) <= near)
                        || (pen == Pen::Fill && is_inside(at, &points))
                })
            }
        }
    }
}

impl Path {
    /// The points that it goes through, with straight pieces in the place of its curves.
    fn flat(&self) -> Vec<Point> {
        let mut points = vec![self.start];
        for step in &self.steps {
            let from = points[points.len() - 1];
            match *step {
                Step::Line(to) | Step::Curve(_, to) => points.push(to),
                Step::Half(to, [across, down]) => {
                    let centre = [0, 1].map(|axis| f64::midpoint(from[axis], to[axis]));
                    // Both begin at one side.
                    let start = if from[0] < to[0] { TAU / 2.0 } else { 0.0 };
                    points.extend((1..=PIECES / 2).map(|piece| {
                        let angle = start + f64::from(piece) / f64::from(PIECES) * TAU;
                        let (sin, cos) = angle.sin_cos();
                        [centre[0] + across * cos, centre[1] + down * sin]
                    }));
                }
            }
        }
        points
    }
}

impl Object {
    /// The middle of its rectangle, in its own space.
    fn centre(&self) -> Point {
        let [left, top, right, bottom] = self.kind.area();
        [f64::midpoint(left, right), f64::midpoint(top, bottom)]
    }

    /// Whether it is at a point of the original, or as near as this.
    pub fn is_at(&self, at: Point, near: f64) -> bool {
        self.kind.is_at(self.placement.inverse().apply(at), near)
    }

    /// Takes it elsewhere, in pixels of the original.
    pub fn move_by(&mut self, by: Point) {
        for (side, by) in self.placement.shift.iter_mut().zip(by) {
            *side += by;
        }
    }

    /// Turns it around its middle, to the right in its own space, in radians.
    pub fn turn(&mut self, angle: f64) {
        let centre = self.centre();
        let (sin, cos) = angle.sin_cos();
        let turn = Affine {
            turn: [[cos, -sin], [sin, cos]],
            shift: [0.0; 2],
        };
        self.placement = Affine::shift(centre.map(|side| -side))
            .then(&turn)
            .then(&Affine::shift(centre))
            .then(&self.placement);
    }

    /// Pulls from a handle of its frame. `by` is in its own space. With `is_regular`, a corner keeps the proportion.
    ///
    /// The lines keep their thickness. A text gets other letters, or its lines are cut elsewhere if it is pulled from one
    /// side, and then somebody has to work its extent out.
    pub fn pull(&mut self, handle: Handle, by: Point, is_regular: bool) {
        let before = self.kind.area();
        let sides = [before[2] - before[0], before[3] - before[1]];
        let towards = [f64::from(handle.across), f64::from(handle.down)];
        // How much it grows.
        let mut grown = [0, 1].map(|axis| by[axis] * towards[axis]);
        let is_corner = handle.across != 0 && handle.down != 0;
        let least = match &self.kind {
            Kind::Stroke(stroke) => f64::from(stroke.thickness),
            Kind::Pixelate(_) => LEAST_BLOCK,
            Kind::Text(_) | Kind::Shape(_) => LEAST_SIDE,
        };
        if is_corner && is_regular && sides.iter().all(|side| *side > 0.0) {
            let part = (grown[0] / sides[0]).max(grown[1] / sides[1]);
            // Neither side may stop before the other one.
            let part = part.max(least / sides[0].min(sides[1]) - 1.0);
            grown = sides.map(|side| side * part);
        }
        let sides = [0, 1].map(|axis| (sides[axis] + grown[axis]).max(least));
        let after = |axis: usize| {
            if towards[axis] < 0.0 {
                [before[axis + 2] - sides[axis], before[axis + 2]]
            } else if towards[axis] > 0.0 {
                [before[axis], before[axis] + sides[axis]]
            } else {
                [before[axis], before[axis + 2]]
            }
        };
        let after = [after(0), after(1)];
        match &mut self.kind {
            Kind::Shape(shape) => {
                let put = |axis: usize, value: f64| {
                    let [start, end] = [before[axis], before[axis + 2]];
                    let [first, last] = after[axis];
                    // A side that has nothing between its ends grows from the first one.
                    if end > start {
                        first + (value - start) / (end - start) * (last - first)
                    } else {
                        first
                    }
                };
                let is_flat = [0, 1].map(|axis| before[axis] >= before[axis + 2]);
                shape.ends = shape.ends.map(|end| [put(0, end[0]), put(1, end[1])]);
                for axis in (0..2).filter(|axis| is_flat[*axis]) {
                    shape.ends[1][axis] = after[axis][1];
                }
            }
            Kind::Pixelate(pixelate) => {
                pixelate.ends = [0, 1].map(|end| [after[0][end], after[1][end]]);
            }
            Kind::Stroke(stroke) => {
                let half = f64::from(stroke.thickness) / 2.0;
                let put = |axis: usize, value: f64| {
                    let [start, end] = [before[axis] + half, before[axis + 2] - half];
                    let [first, last] = [after[axis][0] + half, after[axis][1] - half];
                    if end > start {
                        first + (value - start) / (end - start) * (last - first)
                    } else {
                        value
                    }
                };
                let points = stroke.points.iter();
                let points = points.map(|[x, y]| [put(0, x) as f32, put(1, y) as f32]);
                stroke.points = points.collect::<Vec<_>>().into();
            }
            Kind::Text(text) => {
                if handle.down == 0 {
                    // With room for a letter.
                    let least = f64::from(text.size) * (2.0 * TEXT_ROOM[0] + 1.0);
                    let width = sides[0].max(least);
                    if handle.across < 0 {
                        self.placement =
                            Affine::shift([before[2] - width, 0.0]).then(&self.placement);
                    }
                    text.width = Some(width);
                    text.extent[0] = width;
                    return;
                }
                let part = [0, 1].map(|axis| (sides[axis]) / (before[axis + 2] - before[axis]));
                let part = if handle.across == 0 {
                    part[1]
                } else if (part[0] - 1.0).abs() > (part[1] - 1.0).abs() {
                    part[0]
                } else {
                    part[1]
                };
                let [first, last] = TEXT_SIZES;
                let size = (f64::from(text.size) * part).round();
                self.resize_text((size as u32).clamp(first, last), handle);
            }
        }
    }

    /// Gives its letters another size. The side or the corner in front of `handle` stays where it is.
    fn resize_text(&mut self, size: u32, handle: Handle) {
        let Kind::Text(text) = &mut self.kind else {
            return;
        };
        let before = text.extent;
        text.resize(size);
        let stays = [handle.across, handle.down].map(|towards| match towards {
            -1 => 1.0,
            0 => 0.5,
            _ => 0.0,
        });
        let by = [0, 1].map(|axis| (before[axis] - text.extent[axis]) * stays[axis]);
        self.placement = Affine::shift(by).then(&self.placement);
    }

    /// Where its two ends are in the original, if it is taken by them.
    pub fn ends(&self) -> Option<[Point; 2]> {
        match &self.kind {
            Kind::Shape(shape) if self.kind.has_ends() => {
                Some(shape.ends.map(|end| self.placement.apply(end)))
            }
            _ => None,
        }
    }

    /// Takes the first or the second one of its ends to a point of the original.
    pub fn move_end(&mut self, end: usize, to: Point) {
        let to = self.placement.inverse().apply(to);
        if let Kind::Shape(shape) = &mut self.kind
            && let Some(end) = shape.ends.get_mut(end)
        {
            *end = to;
        }
    }

    /// The four corners of its frame in the original, clockwise from the top left one in its own space.
    pub fn frame(&self) -> [Point; 4] {
        let [left, top, right, bottom] = self.kind.area();
        [[left, top], [right, top], [right, bottom], [left, bottom]]
            .map(|corner| self.placement.apply(corner))
    }
}

#[cfg(test)]
mod tests {
    use std::slice;

    use super::*;
    use crate::edit::Geometry;

    fn near(one: Point, other: Point) -> bool {
        (0..2).all(|axis| (one[axis] - other[axis]).abs() < 1e-3)
    }

    fn object(kind: Kind) -> Object {
        let (sin, cos) = 0.4_f64.sin_cos();
        Object {
            id: 1,
            // Turned and seen in a mirror.
            placement: Affine {
                turn: [[-cos, -sin], [-sin, cos]],
                shift: [300.0, 200.0],
            },
            kind,
        }
    }

    fn shape(figure: Figure, is_solid: bool) -> Shape {
        Shape {
            figure,
            ends: [[10.0, 90.0], [110.0, 20.0]],
            is_solid,
            colour: 0xE5383B,
            opacity: 100,
            thickness: 8,
        }
    }

    fn stroke(points: &[[f32; 2]]) -> Stroke {
        Stroke {
            points: points.to_vec().into(),
            colour: 0xFFD60A,
            opacity: 90,
            thickness: 10,
        }
    }

    fn text() -> Text {
        Text {
            content: "Ñandú 🙂".into(),
            font: "Georgia".into(),
            size: 40,
            is_bold: false,
            is_italic: true,
            colour: 0xFFFFFF,
            width: None,
            extent: [200.0, 60.0],
        }
    }

    #[test]
    fn with_shift_it_is_a_square_or_goes_in_steps_of_45_degrees() {
        for (to, square) in [
            ([30.0, 12.0], [30.0, 30.0]),
            ([-30.0, 12.0], [-30.0, 30.0]),
            ([5.0, -40.0], [40.0, -40.0]),
        ] {
            assert_eq!(regular(Figure::Rectangle, [0.0; 2], to), square);
            assert_eq!(regular(Figure::Ellipse, [0.0; 2], to), square);
        }
        for figure in [Figure::Line, Figure::Arrow] {
            for (to, straight) in [
                ([50.0, 4.0], [50.0, 0.0]),
                ([3.0, -70.0], [0.0, -70.0]),
                ([40.0, 44.0], [42.0, 42.0]),
                ([-40.0, 44.0], [-42.0, 42.0]),
            ] {
                let end = regular(figure, [100.0, 100.0], [100.0 + to[0], 100.0 + to[1]]);
                assert!(
                    near(end, [100.0 + straight[0], 100.0 + straight[1]]),
                    "{end:?}"
                );
            }
        }
    }

    #[test]
    fn it_is_taken_by_what_is_seen_of_it() {
        let at = |object: &Object, at| object.is_at(object.placement.apply(at), 2.0);
        for figure in [Figure::Rectangle, Figure::Ellipse, Figure::Triangle] {
            let outline = object(Kind::Shape(shape(figure, false)));
            let solid = object(Kind::Shape(shape(figure, true)));
            // The middle, and the middle of the lowest side.
            assert!(!at(&outline, [60.0, 60.0]) && at(&solid, [60.0, 60.0]));
            assert!(at(&outline, [60.0, 88.0]) && at(&solid, [60.0, 88.0]));
            assert!(!at(&outline, [60.0, 95.0]) && !at(&solid, [60.0, 95.0]));
        }
        let triangle = object(Kind::Shape(shape(Figure::Triangle, true)));
        assert!(!at(&triangle, [14.0, 25.0]) && at(&triangle, [60.0, 25.0]));
        let arrow = object(Kind::Shape(shape(Figure::Arrow, false)));
        assert!(at(&arrow, [60.0, 55.0]) && at(&arrow, [12.0, 90.0]));
        assert!(!at(&arrow, [30.0, 30.0]));
        let line = object(Kind::Stroke(stroke(&[
            [0.0, 0.0],
            [50.0, 0.0],
            [50.0, 50.0],
        ])));
        assert!(at(&line, [25.0, 6.0]) && at(&line, [50.0, 56.0]) && !at(&line, [25.0, 25.0]));
        let dot = object(Kind::Stroke(stroke(&[[5.0, 5.0]])));
        assert!(at(&dot, [10.0, 5.0]) && !at(&dot, [15.0, 5.0]));
        let words = object(Kind::Text(text()));
        assert!(at(&words, [100.0, 30.0]) && !at(&words, [100.0, 70.0]));
    }

    #[test]
    fn a_handle_leaves_what_is_in_front_of_it_where_it_was() {
        let handles = [
            Handle {
                across: -1,
                down: -1,
            },
            Handle {
                across: 1,
                down: -1,
            },
            Handle { across: 1, down: 1 },
            Handle {
                across: -1,
                down: 1,
            },
            Handle { across: 1, down: 0 },
            Handle {
                across: 0,
                down: -1,
            },
        ];
        let kinds = [
            Kind::Shape(shape(Figure::Rectangle, false)),
            Kind::Stroke(stroke(&[[0.0, 0.0], [70.0, 30.0], [20.0, 80.0]])),
            Kind::Text(text()),
        ];
        for kind in kinds {
            for handle in handles {
                for by in [[30.0, 21.0], [-40.0, -9.0], [-900.0, 900.0]] {
                    for is_regular in [false, true] {
                        let before = object(kind.clone());
                        let mut after = before.clone();
                        after.pull(handle, by, is_regular);
                        let stays = |object: &Object| {
                            let [left, top, right, bottom] = object.kind.area();
                            object.placement.apply([
                                if handle.across < 0 { right } else { left },
                                if handle.down < 0 { bottom } else { top },
                            ])
                        };
                        let is_text_from_one_side = matches!(kind, Kind::Text(_))
                            && (handle.across == 0 || handle.down == 0);
                        let (one, other) = (stays(&before), stays(&after));
                        assert!(
                            is_text_from_one_side || near(one, other),
                            "{kind:?} {handle:?} {by:?}: {one:?} {other:?}"
                        );
                        let [left, top, right, bottom] = after.kind.area();
                        assert!(right - left >= 0.99 && bottom - top >= 0.99);
                    }
                }
            }
        }
    }

    #[test]
    fn a_corner_makes_the_shape_as_large_as_it_is_pulled() {
        let mut object = object(Kind::Shape(shape(Figure::Ellipse, false)));
        object.pull(Handle::LAST, [20.0, -10.0], false);
        assert_eq!(object.kind.area(), [10.0, 20.0, 130.0, 80.0]);
        object.pull(Handle::LAST, [120.0, 0.0], true);
        assert_eq!(object.kind.area(), [10.0, 20.0, 250.0, 140.0]);
        // One that is flat can be opened.
        let mut flat = object.clone();
        let Kind::Shape(shape) = &mut flat.kind else {
            unreachable!()
        };
        shape.ends = [[0.0, 5.0], [100.0, 5.0]];
        flat.pull(Handle::LAST, [0.0, 40.0], false);
        assert_eq!(flat.kind.area(), [0.0, 5.0, 100.0, 45.0]);
    }

    #[test]
    fn a_text_is_pulled_to_larger_letters_or_to_other_lines() {
        let mut object = object(Kind::Text(text()));
        object.pull(Handle::LAST, [100.0, 0.0], false);
        let Kind::Text(larger) = &object.kind else {
            unreachable!()
        };
        assert_eq!(
            (larger.size, larger.extent, larger.width),
            (60, [300.0, 90.0], None)
        );
        object.pull(Handle { across: 1, down: 0 }, [-120.0, 5.0], false);
        let Kind::Text(narrower) = &object.kind else {
            unreachable!()
        };
        assert_eq!((narrower.size, narrower.width), (60, Some(180.0)));
        object.pull(Handle { across: 0, down: 1 }, [0.0, -9e9], false);
        let Kind::Text(smallest) = &object.kind else {
            unreachable!()
        };
        assert_eq!(smallest.size, TEXT_SIZES[0]);
    }

    #[test]
    fn a_turn_leaves_its_middle_where_it_was() {
        for kind in [
            Kind::Text(text()),
            Kind::Stroke(stroke(&[[3.0, 4.0], [90.0, 9.0]])),
        ] {
            let before = object(kind);
            let mut after = before.clone();
            after.turn(1.1);
            let middle = |object: &Object| object.placement.apply(object.centre());
            assert!(near(middle(&before), middle(&after)));
            assert!(!near(before.frame()[0], after.frame()[0]));
            after.turn(TAU - 1.1);
            assert!(near(before.frame()[2], after.frame()[2]));
        }
    }

    #[test]
    fn the_outline_takes_only_the_rectangle_that_was_drawn() {
        for figure in [Figure::Rectangle, Figure::Ellipse] {
            let shape = shape(figure, false);
            let (paths, pen) = shape.paths();
            assert_eq!(pen, Pen::Sharp(8.0));
            let points = paths[0].flat();
            let least = points.iter().map(|point| point[0]).fold(f64::MAX, f64::min);
            let most = points.iter().map(|point| point[1]).fold(f64::MIN, f64::max);
            assert!(
                (least - 14.0).abs() < 1e-9 && (most - 86.0).abs() < 0.01,
                "{figure:?}"
            );
        }
        // The outline of a triangle touches its base from inside.
        let (paths, _) = shape(Figure::Triangle, false).paths();
        assert!((paths[0].flat()[1][1] - 86.0).abs() < 1e-9);
        // Without room for the outline, it is solid.
        for figure in [Figure::Rectangle, Figure::Ellipse, Figure::Triangle] {
            let mut thin = shape(figure, false);
            thin.ends = [[0.0, 0.0], [100.0, 7.0]];
            assert_eq!(thin.paths().1, Pen::Fill, "{figure:?}");
            thin.ends = [[4.0, 4.0]; 2];
            assert_eq!(thin.paths().1, Pen::Fill, "{figure:?}");
        }
    }

    #[test]
    fn the_rectangles_of_a_stroke_have_all_of_it_and_little_more() {
        let round = |count: u16| -> Vec<[f32; 2]> {
            (0..count)
                .map(|at| (f32::from(at) / f32::from(count) * 6.0).sin_cos())
                .map(|(sin, cos)| [cos * 500.0, sin * 500.0])
                .collect()
        };
        for count in [1, 2, 15, 16, 17, 31, 200] {
            let kind = Kind::Stroke(stroke(&round(count)));
            let reaches = kind.reaches();
            let is_in = |[x, y]: Point| {
                let has = |[left, top, right, bottom]: &Area| {
                    (*left..=*right).contains(&x) && (*top..=*bottom).contains(&y)
                };
                reaches.iter().any(has)
            };
            for path in kind.paths().0 {
                let points = path.flat();
                assert!(points.iter().copied().all(is_in), "{count}");
                // The furthest that each curve goes towards its point.
                let mut from = path.start;
                for step in &path.steps {
                    if let Step::Curve(towards, to) = *step {
                        let far =
                            [0, 1].map(|axis| (from[axis] + 2.0 * towards[axis] + to[axis]) / 4.0);
                        assert!(is_in(far), "{count}");
                        from = to;
                    }
                }
            }
            assert!(count < 200 || !is_in([0.0; 2]));
        }
        let shape = Kind::Shape(shape(Figure::Arrow, false));
        assert_eq!(shape.reaches(), [shape.reach()]);
    }

    #[test]
    fn a_stroke_keeps_the_last_point_and_few_of_those_between() {
        let mut points = Points::default();
        for x in 0..=100 {
            points.follow([f64::from(x) / 10.0, 0.0], 1.0);
        }
        let all: Vec<_> = points.iter().collect();
        assert!(all.len() < 14, "{}", all.len());
        assert_eq!((all[0], all[all.len() - 1]), ([0.0, 0.0], [10.0, 0.0]));
        let (paths, _) = stroke(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]).paths();
        assert_eq!(
            paths[0].steps,
            [
                Step::Curve([10.0, 0.0], [10.0, 5.0]),
                Step::Curve([10.0, 10.0], [0.0, 10.0])
            ]
        );
        let (paths, _) = stroke(&[[0.0, 0.0], [10.0, 0.0]]).paths();
        assert_eq!(paths[0].steps, [Step::Line([10.0, 0.0])]);
    }

    #[test]
    fn it_survives_the_trip_to_another_process() {
        let mut geometry = Geometry::default();
        geometry.set_tilt(-137);
        for kind in [
            Kind::Shape(shape(Figure::Arrow, false)),
            Kind::Stroke(stroke(&[[0.1, 0.7], [70.33, 1e-7]])),
            Kind::Text(text()),
        ] {
            let object = Object {
                id: 7,
                placement: geometry.result([4032, 3024]).affine.inverse(),
                kind,
            };
            let text = serde_json::to_string(&object).unwrap();
            assert_eq!(serde_json::from_str::<Object>(&text).unwrap(), object);
        }
    }

    fn hidden(sides: Point, strength: u8) -> Pixelate {
        Pixelate {
            ends: [sides, [0.0; 2]],
            strength,
            seed: 1,
        }
    }

    /// From 16 to 2 blocks along the shorter side, none smaller than 8 pixels.
    #[test]
    fn the_blocks_of_an_area_go_from_fine_to_coarse() {
        let count = |sides, strength| hidden(sides, strength).blocks().count;
        assert_eq!(count([400.0, 160.0], 1), [40, 16]);
        assert_eq!(count([400.0, 160.0], 10), [15, 6]);
        assert_eq!(count([400.0, 160.0], 20), [5, 2]);
        assert_eq!(count([160.0, 400.0], 20), [2, 5]);
        // Nobody should write these.
        assert_eq!(count([400.0, 160.0], 0), [40, 16]);
        assert_eq!(count([400.0, 160.0], 255), [5, 2]);
        // Small ones.
        assert_eq!(
            [1, 20].map(|one| count([80.0, 24.0], one)),
            [[10, 3], [5, 2]]
        );
        assert_eq!(
            [1, 20].map(|one| count([64.0, 16.0], one)),
            [[8, 2], [4, 1]]
        );
        assert_eq!(count([3.0, 0.0], 1), [1, 1]);
        for side in 1..400 {
            let sides = [f64::from(side) * 1.7, f64::from(side)];
            let mut before = 0.0;
            for strength in STRENGTHS[0]..=STRENGTHS[1] {
                let blocks = hidden(sides, strength).blocks();
                let [left, top, right, bottom] = blocks.area;
                for (axis, side) in [right - left, bottom - top].into_iter().enumerate() {
                    let last = side - f64::from(blocks.count[axis] - 1) * blocks.side;
                    assert!(blocks.side >= LEAST_BLOCK - 1e-9 && last >= LEAST_BLOCK - 1e-6);
                    assert!(last < 2.0 * blocks.side, "{side} {strength} {last}");
                }
                // Each strength is coarser than the one before, if there is room for that.
                let is_coarser = blocks.side > before;
                assert!(is_coarser || side <= 8, "{side} {strength}");
                before = blocks.side;
            }
        }
    }

    /// The blocks that were there stay where they are, so that nothing dances while the user pulls from it.
    #[test]
    fn the_blocks_stay_while_an_area_grows() {
        let place = |length: f64, point: Point| {
            let blocks = hidden([length, 60.0], 10).blocks();
            let number = blocks.at(point) as u32;
            [number % blocks.count[0], number / blocks.count[0]]
        };
        for length in 100..300 {
            for x in 0..80 {
                let point = [f64::from(x), 25.0];
                assert_eq!(
                    place(length.into(), point),
                    place(300.0, point),
                    "{length} {x}"
                );
            }
        }
    }

    #[test]
    fn a_hidden_area_is_never_smaller_than_a_block() {
        let mut area = object(Kind::Pixelate(hidden([60.0, 40.0], 10)));
        area.pull(Handle::LAST, [-900.0, -900.0], false);
        assert_eq!(area.kind.area(), [0.0, 0.0, 8.0, 8.0]);
        area.pull(Handle::LAST, [20.0, 10.0], false);
        assert_eq!(area.kind.area(), [0.0, 0.0, 28.0, 18.0]);
        assert!(!area.kind.can_turn() && !area.kind.has_ends());
        assert!(area.is_at(area.placement.apply([14.0, 9.0]), 0.0));
        assert!(!area.is_at(area.placement.apply([40.0, 9.0]), 2.0));
    }

    /// The parts that a drawing of before still shows, and nothing of what it hid already.
    #[test]
    fn what_was_not_hidden_before_is_known() {
        let new = |id, at, sides| Object {
            id,
            placement: Affine::shift(at),
            kind: Kind::Pixelate(hidden(sides, 10)),
        };
        let surface = |parts: Vec<[Point; 4]>| -> f64 {
            let side = |part: &[Point; 4]| (part[2][0] - part[0][0]) * (part[2][1] - part[0][1]);
            parts.iter().map(side).sum()
        };
        let old = new(1, [10.0, 10.0], [100.0, 50.0]);
        let letters = Object {
            id: 2,
            ..object(Kind::Text(text()))
        };
        let shown = |now: &[Object], before: &[Object]| surface(uncovered(now, before, 0.0));
        assert_eq!(shown(slice::from_ref(&old), slice::from_ref(&old)), 0.0);
        assert_eq!(shown(slice::from_ref(&old), &[]), 5000.0);
        assert_eq!(shown(&[], slice::from_ref(&old)), 0.0);
        // It has moved 10 to the right, and it has grown.
        let moved = new(1, [20.0, 10.0], [100.0, 50.0]);
        assert_eq!(shown(&[moved], slice::from_ref(&old)), 500.0);
        let grown = new(1, [5.0, 5.0], [110.0, 60.0]);
        assert_eq!(shown(&[grown], slice::from_ref(&old)), 1600.0);
        // It was below the text, and now it is over it.
        let (over, under) = ([letters.clone(), old.clone()], [old, letters]);
        assert_eq!(shown(&over, &under), 5000.0);
        assert_eq!(shown(&under, &over), 0.0);
        // Another strength hides the same.
        let mut weak = over.clone();
        weak[1].kind = Kind::Pixelate(hidden([100.0, 50.0], 1));
        assert_eq!(shown(&weak, &over), 0.0);
    }
}
