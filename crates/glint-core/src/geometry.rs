#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
    pub fn shift(self, x: i32, y: i32) -> Self {
        Self::new(self.x + x, self.y + y)
    }
    pub fn clamp(self, b: Rect) -> Self {
        Self::new(self.x.clamp(b.x, b.right()), self.y.clamp(b.y, b.bottom()))
    }
}
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ResizeHandle {
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
    NW,
    Move,
    Outside,
}
impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn from_points(a: Point, b: Point) -> Self {
        Self::new(
            a.x.min(b.x),
            a.y.min(b.y),
            (a.x - b.x).abs(),
            (a.y - b.y).abs(),
        )
    }
    pub fn origin(self) -> Point {
        Point::new(self.x, self.y)
    }
    pub fn end(self) -> Point {
        Point::new(self.right(), self.bottom())
    }
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn center(self) -> Point {
        Point::new(self.x + self.w / 2, self.y + self.h / 2)
    }
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.right() && p.y < self.bottom()
    }
    pub fn inset(self, n: i32) -> Self {
        let w = (self.w - 2 * n).max(0);
        let h = (self.h - 2 * n).max(0);
        Self::new(self.x + n, self.y + n, w, h)
    }
    pub fn shift(self, x: i32, y: i32) -> Self {
        Self::new(self.x + x, self.y + y, self.w, self.h)
    }
    pub fn intersect(self, b: Self) -> Option<Self> {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        let w = self.right().min(b.right()) - x;
        let h = self.bottom().min(b.bottom()) - y;
        (w > 0 && h > 0).then_some(Self::new(x, y, w, h))
    }
    pub fn fit(self, b: Self) -> Self {
        if b.w <= 0 || b.h <= 0 {
            return self;
        }
        let (w, h) = (self.w.min(b.w), self.h.min(b.h));
        Self::new(
            self.x.clamp(b.x, b.right() - w),
            self.y.clamp(b.y, b.bottom() - h),
            w,
            h,
        )
    }
    /// Keep the selected top-left pixel and trim at most one pixel per dimension.
    pub fn mod2(self) -> Option<Self> {
        (self.w >= 2 && self.h >= 2).then_some(Self {
            w: self.w & !1,
            h: self.h & !1,
            ..self
        })
    }
    pub fn hit(self, p: Point, threshold: i32) -> ResizeHandle {
        use ResizeHandle::*;
        let d = threshold;
        if p.x < self.x - d || p.x > self.right() + d || p.y < self.y - d || p.y > self.bottom() + d
        {
            return Outside;
        }
        let axis = |v: i32, l: i32, r: i32| {
            if (l - v).abs().min((r - v).abs()) > d {
                0
            } else if v - l <= r - v {
                -1
            } else {
                1
            }
        };
        match (
            axis(p.x, self.x, self.right()),
            axis(p.y, self.y, self.bottom()),
        ) {
            (-1, -1) => NW,
            (1, -1) => NE,
            (-1, 1) => SW,
            (1, 1) => SE,
            (-1, 0) => W,
            (1, 0) => E,
            (0, -1) => N,
            (0, 1) => S,
            _ => Move,
        }
    }
    pub fn resize(self, handle: ResizeHandle, delta: Point, b: Self) -> Self {
        use ResizeHandle::*;
        if handle == Move {
            return self.shift(delta.x, delta.y).fit(b);
        }
        let (mut a, mut z) = (self.origin(), self.end());
        if matches!(handle, W | NW | SW) {
            a.x += delta.x
        }
        if matches!(handle, N | NW | NE) {
            a.y += delta.y
        }
        if matches!(handle, E | NE | SE) {
            z.x += delta.x
        }
        if matches!(handle, S | SE | SW) {
            z.y += delta.y
        }
        Self::from_points(a.clamp(b), z.clamp(b))
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorInfo {
    pub bounds: Rect,
    pub dpi: u32,
}
impl MonitorInfo {
    pub fn scale(self) -> f32 {
        self.dpi as f32 / 96.
    }
}

#[derive(Clone)]
pub struct CapturedDesktop {
    pub vx: i32,
    pub vy: i32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub monitors: Vec<MonitorInfo>,
}
impl CapturedDesktop {
    pub fn valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.width <= i32::MAX as u32 / 4
            && self.height <= i32::MAX as u32
            && (self.width as usize)
                .checked_mul(self.height as usize)
                .and_then(|v| v.checked_mul(4))
                == Some(self.pixels.len())
    }
    pub fn bounds(&self) -> Rect {
        Rect::new(self.vx, self.vy, self.width as i32, self.height as i32)
    }
    pub fn blank(r: Rect, monitors: Vec<MonitorInfo>) -> Self {
        Self {
            vx: r.x,
            vy: r.y,
            width: r.w as u32,
            height: r.h as u32,
            pixels: vec![0; r.w as usize * r.h as usize * 4],
            monitors,
        }
    }
    pub fn crop(&self, r: Rect) -> Option<Self> {
        if !self.valid() {
            return None;
        }
        let r = self.bounds().intersect(r)?;
        let mut out = Self::blank(r, vec![]);
        let pitch = r.w as usize * 4;
        for (y, row) in out.pixels.chunks_exact_mut(pitch).enumerate() {
            let start = ((y + (r.y - self.vy) as usize) * self.width as usize
                + (r.x - self.vx) as usize)
                * 4;
            row.copy_from_slice(&self.pixels[start..start + pitch])
        }
        Some(out)
    }
    pub fn sample(&self, p: Point, average: bool) -> crate::Rgba8 {
        if !self.valid() {
            return crate::Rgba8::default();
        }
        let d = if average { 1 } else { 0 };
        let mut c = [0u32; 3];
        let mut n = 0;
        for y in p.y - d..=p.y + d {
            for x in p.x - d..=p.x + d {
                if self.bounds().contains(Point::new(x, y)) {
                    let i =
                        ((y - self.vy) as usize * self.width as usize + (x - self.vx) as usize) * 4;
                    for (sum, v) in c.iter_mut().zip(&self.pixels[i..i + 3]) {
                        *sum += *v as u32
                    }
                    n += 1;
                }
            }
        }
        let [b, g, r] = c.map(|v| ((v + n / 2) / n.max(1)) as u8);
        crate::Rgba8::rgb(r, g, b)
    }
}
