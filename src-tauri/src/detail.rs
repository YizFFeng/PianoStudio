/// Stereo-linked transient return. No per-key RNG, event modification or dry delay.
pub struct Detail {
    low: [f32; 2],
    high: [f32; 2],
    fast: f32,
    slow: f32,
    strength: f32,
    coeff: [f32; 5],
}
impl Detail {
    pub fn new(hz: u32) -> Self {
        let alpha = |x: f32| 1. - (-x / hz as f32).exp();
        Self {
            low: [0.; 2],
            high: [0.; 2],
            fast: 0.,
            slow: 0.,
            strength: 0.,
            coeff: [
                alpha(1450. * std::f32::consts::TAU),
                alpha(6200. * std::f32::consts::TAU),
                alpha(800.),
                alpha(12.),
                alpha(320.),
            ],
        }
    }
    pub fn clear(&mut self) {
        self.low = [0.; 2];
        self.high = [0.; 2];
        self.fast = 0.;
        self.slow = 0.;
        self.strength = 0.;
    }
    #[inline]
    pub fn residual(&mut self, x: [f32; 2]) -> [f32; 2] {
        let [lo, hi, fast, slow, smooth] = self.coeff;
        let peak = x[0].abs().max(x[1].abs());
        self.fast += fast * (peak - self.fast);
        self.slow += slow * (peak - self.slow);
        // Dense notes inherit the previous decay and receive less transient gain.
        let contrast = (self.fast - self.slow).max(0.) / (self.fast + 0.0003);
        self.strength += smooth * (contrast - self.strength);
        let amount = 0.16 * self.strength * (1. - self.fast * 2.).max(0.);
        let mut y = [0.; 2];
        for i in 0..2 {
            self.low[i] += lo * (x[i] - self.low[i]);
            self.high[i] += hi * (x[i] - self.high[i]);
            y[i] = amount * (self.high[i] - self.low[i]);
        }
        if peak == 0. && self.fast < 1e-16 {
            self.clear();
            return [0.; 2];
        }
        let headroom = 0.8 * (1. - peak);
        let limit = (headroom / (y[0].abs().max(y[1].abs()) + 1e-12)).min(1.);
        [y[0] * limit, y[1] * limit]
    }
}
