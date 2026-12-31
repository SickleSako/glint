use crate::{Point, Rect, Rgba8};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Arrow,
    Box,
    Pen,
    Highlighter,
    Mosaic,
    Step,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Annotation {
    Arrow(Point, Point, Rgba8),
    RoundedRect(Rect, Rgba8),
    Freehand(Vec<Point>, Rgba8),
    Highlighter(Point, Point, Rgba8),
    MosaicRedact(Rect),
    StepBadge(Point, u32, Rgba8),
}
impl Annotation {
    pub fn begin(tool: Tool, p: Point, c: Rgba8, n: u32) -> Self {
        match tool {
            Tool::Arrow => Self::Arrow(p, p, c),
            Tool::Box => Self::RoundedRect(Rect::from_points(p, p), c),
            Tool::Pen => Self::Freehand(vec![p], c),
            Tool::Highlighter => Self::Highlighter(p, p, c),
            Tool::Mosaic => Self::MosaicRedact(Rect::from_points(p, p)),
            Tool::Step => Self::StepBadge(p, n, c),
        }
    }
    pub fn update(&mut self, start: Point, p: Point) {
        match self {
            Self::Arrow(_, b, _) | Self::Highlighter(_, b, _) | Self::StepBadge(b, ..) => *b = p,
            Self::RoundedRect(r, _) | Self::MosaicRedact(r) => *r = Rect::from_points(start, p),
            Self::Freehand(pts, _) => {
                if pts.last() != Some(&p) {
                    pts.push(p)
                }
            }
        }
    }
}
#[derive(Default, Debug)]
pub struct History {
    items: Vec<Annotation>,
    undone: Vec<Annotation>,
}
impl History {
    pub fn items(&self) -> &[Annotation] {
        &self.items
    }
    pub fn push(&mut self, a: Annotation) {
        self.items.push(a);
        self.undone.clear()
    }
    pub fn undo(&mut self) {
        if let Some(a) = self.items.pop() {
            self.undone.push(a)
        }
    }
    pub fn redo(&mut self) {
        if let Some(a) = self.undone.pop() {
            self.items.push(a)
        }
    }
}
