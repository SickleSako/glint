#[derive(Copy, Clone, Debug, Default)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    velocity: f32,
}
impl Spring {
    pub fn at(value: f32) -> Self {
        Self {
            value,
            target: value,
            velocity: 0.,
        }
    }
    /// Analytic solution of the critically damped oscillator. Omega is in rad/s.
    pub fn tick(&mut self, dt: f32, omega: f32) -> bool {
        let dt = dt.max(0.);
        let dx = self.value - self.target;
        let e = (-omega * dt).exp();
        let c = self.velocity + omega * dx;
        self.value = self.target + (dx + c * dt) * e;
        self.velocity = (self.velocity - omega * c * dt) * e;
        if (self.value - self.target).abs() < 0.001 && self.velocity.abs() < 0.02 {
            *self = Self::at(self.target);
            false
        } else {
            true
        }
    }
}
#[derive(Copy, Clone, Debug, Default)]
pub struct Spring2D(pub Spring, pub Spring);
impl Spring2D {
    pub fn at(p: crate::Point) -> Self {
        Self(Spring::at(p.x as f32), Spring::at(p.y as f32))
    }
    pub fn aim(&mut self, p: crate::Point) {
        self.0.target = p.x as f32;
        self.1.target = p.y as f32
    }
    pub fn position(self) -> crate::Point {
        crate::Point::new(self.0.value.round() as i32, self.1.value.round() as i32)
    }
    pub fn tick(&mut self, dt: f32, w: f32) -> bool {
        self.0.tick(dt, w) | self.1.tick(dt, w)
    }
}
