//! Backend-independent scene model.

use std::sync::Arc;

use kurbo::{Affine, BezPath, Rect, Stroke};
use peniko::{Color, Fill};

/// Identifies the model object a primitive was generated from, for hit testing.
///
/// Backends only carry it along; several primitives may share one id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectId(pub u64);

/// A complete drawing: page size in points plus primitives painted in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    /// Page width in points (1/72 inch).
    pub width_pt: f64,
    /// Page height in points (1/72 inch).
    pub height_pt: f64,
    /// Page background; `None` means transparent.
    pub background: Option<Color>,
    /// Primitives in painting order (later ones on top).
    pub items: Vec<Primitive>,
}

impl Scene {
    /// Creates an empty scene with a transparent background.
    pub fn new(width_pt: f64, height_pt: f64) -> Self {
        Self {
            width_pt,
            height_pt,
            background: None,
            items: Vec::new(),
        }
    }

    /// Appends a primitive.
    pub fn push(&mut self, item: impl Into<Primitive>) {
        self.items.push(item.into());
    }
}

/// One drawing operation. Coordinates are in points, y down.
#[derive(Clone, Debug, PartialEq)]
pub enum Primitive {
    /// Fill the interior of a path.
    FillPath(FillPath),
    /// Stroke the outline of a path.
    StrokePath(StrokePath),
    /// Transformed and optionally clipped group of primitives.
    Group(Group),
    /// Raster image placed in a rectangle.
    Image(Image),
}

impl Primitive {
    /// The object id attached to this primitive, if any.
    pub fn id(&self) -> Option<ObjectId> {
        match self {
            Primitive::FillPath(p) => p.id,
            Primitive::StrokePath(p) => p.id,
            Primitive::Group(p) => p.id,
            Primitive::Image(p) => p.id,
        }
    }
}

/// Fills a path with a solid colour. Text glyphs arrive as this primitive.
#[derive(Clone, Debug, PartialEq)]
pub struct FillPath {
    /// Outline to fill.
    pub path: BezPath,
    /// Rule deciding which regions are inside.
    pub fill_rule: Fill,
    /// Fill colour including alpha.
    pub color: Color,
    /// Optional hit-test id.
    pub id: Option<ObjectId>,
}

impl FillPath {
    /// Non-zero fill without an id.
    pub fn new(path: impl Into<BezPath>, color: Color) -> Self {
        Self {
            path: path.into(),
            fill_rule: Fill::NonZero,
            color,
            id: None,
        }
    }

    /// Sets the fill rule.
    pub fn with_fill_rule(mut self, fill_rule: Fill) -> Self {
        self.fill_rule = fill_rule;
        self
    }

    /// Sets the hit-test id.
    pub fn with_id(mut self, id: ObjectId) -> Self {
        self.id = Some(id);
        self
    }
}

/// Strokes a path with a solid colour.
///
/// `style` carries width, dash array and offset, caps, join and miter limit. The SVG backend
/// can express only one cap per path and uses `style.start_cap`.
#[derive(Clone, Debug, PartialEq)]
pub struct StrokePath {
    /// Centre line to stroke.
    pub path: BezPath,
    /// Stroke geometry (width in points, dashes, caps, join, miter limit).
    pub style: Stroke,
    /// Stroke colour including alpha.
    pub color: Color,
    /// Optional hit-test id.
    pub id: Option<ObjectId>,
}

impl StrokePath {
    /// Stroke without an id.
    pub fn new(path: impl Into<BezPath>, style: Stroke, color: Color) -> Self {
        Self {
            path: path.into(),
            style,
            color,
            id: None,
        }
    }

    /// Sets the hit-test id.
    pub fn with_id(mut self, id: ObjectId) -> Self {
        self.id = Some(id);
        self
    }
}

/// Group of primitives drawn with an extra transform and an optional clip.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// Maps the group's coordinates into the parent's coordinates.
    pub transform: Affine,
    /// Clip outline in the group's own (transformed) coordinates, non-zero rule.
    pub clip: Option<BezPath>,
    /// Children in painting order.
    pub children: Vec<Primitive>,
    /// Optional hit-test id.
    pub id: Option<ObjectId>,
}

impl Group {
    /// Untransformed, unclipped empty group.
    pub fn new() -> Self {
        Self {
            transform: Affine::IDENTITY,
            clip: None,
            children: Vec::new(),
            id: None,
        }
    }

    /// Sets the transform.
    pub fn with_transform(mut self, transform: Affine) -> Self {
        self.transform = transform;
        self
    }

    /// Sets the clip path.
    pub fn with_clip(mut self, clip: impl Into<BezPath>) -> Self {
        self.clip = Some(clip.into());
        self
    }

    /// Sets the hit-test id.
    pub fn with_id(mut self, id: ObjectId) -> Self {
        self.id = Some(id);
        self
    }

    /// Appends a child primitive.
    pub fn push(&mut self, item: impl Into<Primitive>) {
        self.children.push(item.into());
    }
}

impl Default for Group {
    fn default() -> Self {
        Self::new()
    }
}

/// Straight-alpha (not premultiplied) RGBA8 pixel data, rows top to bottom.
///
/// The pixel buffer is shared, so cloning a scene does not copy images.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    width: u32,
    height: u32,
    data: Arc<Vec<u8>>,
}

impl RgbaImage {
    /// Wraps pixel data; `None` if a side is zero or `data.len() != width * height * 4`.
    pub fn new(width: u32, height: u32, data: Vec<u8>) -> Option<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        (width > 0 && height > 0 && data.len() == expected).then(|| Self {
            width,
            height,
            data: Arc::new(data),
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// RGBA8 bytes, straight alpha, row-major.
    pub fn data(&self) -> &[u8] {
        &self.data
    }
}

/// Raster image stretched to fill a destination rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    /// Pixel data.
    pub image: RgbaImage,
    /// Destination rectangle in points.
    pub dest: Rect,
    /// Optional hit-test id.
    pub id: Option<ObjectId>,
}

impl Image {
    /// Image without an id.
    pub fn new(image: RgbaImage, dest: Rect) -> Self {
        Self {
            image,
            dest,
            id: None,
        }
    }

    /// Sets the hit-test id.
    pub fn with_id(mut self, id: ObjectId) -> Self {
        self.id = Some(id);
        self
    }
}

impl From<FillPath> for Primitive {
    fn from(p: FillPath) -> Self {
        Primitive::FillPath(p)
    }
}

impl From<StrokePath> for Primitive {
    fn from(p: StrokePath) -> Self {
        Primitive::StrokePath(p)
    }
}

impl From<Group> for Primitive {
    fn from(p: Group) -> Self {
        Primitive::Group(p)
    }
}

impl From<Image> for Primitive {
    fn from(p: Image) -> Self {
        Primitive::Image(p)
    }
}
