/// Monitor only. A cold return is primed before its first audible frame.
pub struct Compare {
    mix: f32,
    warm: u32,
    ramp: f32,
    prime: u32,
}
impl Compare {
    pub fn new(rate: u32) -> Self {
        Self {
            mix: 0.,
            warm: 0,
            ramp: 1. / (rate as f32 * 0.015),
            prime: rate / 100,
        }
    }
    pub fn cold(&self) -> bool {
        self.warm == 0 && self.mix == 0.
    }
    pub fn reset(&mut self) {
        self.mix = 0.;
        self.warm = 0;
    }
    pub fn process(
        &mut self,
        out: &mut [f32],
        enabled: bool,
        mut residual: impl FnMut([f32; 2]) -> [f32; 2],
    ) {
        if !enabled && self.mix == 0. {
            self.warm = 0;
            return;
        }
        for frame in out.chunks_exact_mut(2) {
            if !enabled && self.mix == 0. {
                self.warm = 0;
                break;
            }
            let delta = residual([frame[0], frame[1]]);
            if self.warm < self.prime {
                self.warm += 1;
                continue;
            }
            self.mix = (self.mix + if enabled { self.ramp } else { -self.ramp }).clamp(0., 1.);
            if self.mix > 0. {
                for ch in 0..2 {
                    frame[ch] = (frame[ch] + self.mix * delta[ch]).clamp(-1., 1.);
                }
            }
        }
    }
}
