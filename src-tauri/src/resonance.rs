// Output-driven modal synthesis. Decaying complex poles with near-unity gain at resonance.
#[derive(Clone, Copy, Default)]
struct Pole {
    a: f64,
    b: f64,
    drive: f64,
    x: f64,
    y: f64,
}
impl Pole {
    fn new(rate: f64, hz: f64, t60: f64) -> Self {
        if hz > rate * 0.43 {
            return Self::default();
        }
        let r = (-6.907755 / (t60 * rate)).exp();
        let (s, c) = (std::f64::consts::TAU * hz / rate).sin_cos();
        Self {
            a: r * c,
            b: r * s,
            drive: 2. * (1. - r),
            x: 0.,
            y: 0.,
        }
    }
    #[inline]
    fn tick(&mut self, input: f64) -> f64 {
        let x = self.a * self.x - self.b * self.y + self.drive * input;
        self.y = self.b * self.x + self.a * self.y;
        self.x = x;
        if self.x.abs() + self.y.abs() < 1e-22 {
            self.clear()
        }
        x
    }
    fn clear(&mut self) {
        self.x = 0.;
        self.y = 0.;
    }
}
struct StringMode {
    fundamental: Pole,
    partial: Pole,
    attack: Pole,
    pan: f64,
    gate: f64,
    open: bool,
    last: Option<u64>,
    cycle: usize,
    shade: f64,
}
impl StringMode {
    fn clear(&mut self) {
        self.fundamental.clear();
        self.partial.clear();
        self.attack.clear();
        self.open = false;
        self.gate = 0.;
        self.last = None;
        self.shade = 0.;
        self.cycle = 0;
    }
}
pub struct Resonance {
    strings: Vec<StringMode>,
    body: [Pole; 6],
    active: u128,
    pedal: bool,
    rate: u64,

    release: f64,
    fade: f64,
    step: f64,
    mix: [f64; 3],
    target: [f64; 3],
}
impl Resonance {
    pub fn new(hz: u32) -> Self {
        let rate = hz as f64;
        let strings = (21..=108)
            .map(|key| {
                let f = 440. * 2f64.powf((key as f64 - 69.) / 12.);
                let t = (0.77 - 0.00018 * f).clamp(0.22, 0.74);
                StringMode {
                    fundamental: Pole::new(rate, f, t),
                    partial: Pole::new(rate, f * 2.001, t * 0.70),
                    attack: Pole::new(rate, f * if f < 550. { 3. } else { 2. }, 0.045),
                    pan: (key as f64 - 64.) / 155.,
                    gate: 0.,
                    open: false,
                    last: None,
                    cycle: 0,
                    shade: 0.,
                }
            })
            .collect();
        Self {
            strings,
            body: [
                (106., 0.115),
                (158., 0.087),
                (242., 0.066),
                (382., 0.052),
                (626., 0.042),
                (988., 0.029),
            ]
            .map(|(f, t)| Pole::new(rate, f, t)),
            active: 0,
            pedal: false,
            rate: hz as u64,

            release: (-6.91 / (rate * 0.105)).exp(),
            fade: (-1. / (rate * 0.072)).exp(),
            step: 1. / (rate * 0.025),
            mix: [0.; 3],
            target: [0.; 3],
        }
    }
    pub fn set(&mut self, bits: u64) {
        for i in 0..3 {
            self.target[i] = if bits & (1 << i) != 0 { 1. } else { 0. }
        }
    }
    pub fn reset(&mut self) {
        for s in &mut self.strings {
            s.clear()
        }
        for p in &mut self.body {
            p.clear()
        }
        self.active = 0;
        self.pedal = false;
        self.mix = self.target;
    }
    pub fn pedal(&mut self, down: bool) {
        self.pedal = down;
        if down {
            self.active = (1u128 << 88) - 1;
        }
    }
    pub fn off(&mut self, key: u8) {
        if (21..=108).contains(&key) {
            self.strings[(key - 21) as usize].open = false;
        }
    }
    pub fn strike(&mut self, key: u8, clock: u64, vel: u8) -> u8 {
        if !(21..=108).contains(&key) {
            return vel;
        }
        let i = (key - 21) as usize;
        self.active |= 1 << i;
        let s = &mut self.strings[i];
        s.open = true;
        let repeated = s.last.is_some_and(|at| clock - at < self.rate * 62 / 100);
        s.last = Some(clock);
        if !repeated {
            s.cycle = 0;
            s.shade = 0.;
            return vel;
        }
        // Per-key sequence also works when another note intervenes. No pitch or timing changes.
        let d = [-2i16, 1, -3, 0, 2, -1, 1, -2, 0, 2, -1][(s.cycle + i * 3) % 11];
        s.cycle = (s.cycle + 1) % 11;
        if self.target[2] == 0. {
            s.shade = 0.;
            return vel;
        }
        s.shade = if d == 0 { 0.048 } else { d as f64 * 0.032 };
        let v = vel as i16;
        (v + if v >= 100 { d } else { d * v / 110 }).clamp(1, 127) as u8
    }
    #[inline]
    pub fn pair(&mut self, l: f32, r: f32) -> [f32; 2] {
        for i in 0..3 {
            self.mix[i] += (self.target[i] - self.mix[i]).clamp(-self.step, self.step)
        }
        let mono = (l as f64 + r as f64) * 0.5;
        let mut left = 0.;
        let mut right = 0.;
        let mut bits = self.active;
        while bits != 0 {
            let i = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let s = &mut self.strings[i];
            if self.pedal || s.open {
                s.gate = (s.gate + self.step * 5.).min(1.);
            } else {
                s.gate *= self.release;
                if s.gate < 0.0001 {
                    self.active &= !(1 << i);
                    s.gate = 0.;
                    s.fundamental.clear();
                    s.partial.clear();
                    s.attack.clear();
                    s.shade = 0.;
                    continue;
                }
            }
            // The full bridge signal excites each open string at its own frequencies.
            let mut y =
                self.mix[0] * (0.069 * s.fundamental.tick(mono) + 0.042 * s.partial.tick(mono));
            if s.shade.abs() > 1e-6 {
                y += self.mix[2] * s.shade * s.attack.tick(mono);
                s.shade *= self.fade;
            }
            y *= s.gate;
            left += y * (1. - s.pan);
            right += y * (1. + s.pan);
        }
        for (i, b) in self.body.iter_mut().enumerate() {
            let x = b.tick(mono) * self.mix[1] * [0.042, 0.058, 0.036, 0.041, 0.057, 0.047][i];
            let pan = if i % 2 == 0 { 0.18 } else { -0.18 };
            left += x * (1. - pan);
            right += x * (1. + pan);
        }
        [
            l + (left / (1. + left.abs() * 3.)) as f32,
            r + (right / (1. + right.abs() * 3.)) as f32,
        ]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selective_strings() {
        for hz in [44100, 48000, 96000, 192000] {
            let energy = |k: u8, bits: u64| {
                let mut s = Resonance::new(hz);
                s.set(bits);
                s.reset();
                s.strike(k, 0, 127);
                let mut sum = 0.;
                for i in 0..hz / 3 {
                    let x = (std::f32::consts::TAU * 440. * i as f32 / hz as f32).sin() * 0.1;
                    let y = s.pair(x, x)[0];
                    sum += ((y - x) as f64).powi(2)
                }
                sum
            };
            let tuned = energy(57, 1);
            let other = energy(58, 1);
            println!(
                "{hz}: 440Hz drives A3 vs A#3 {:.1} dB",
                10. * (tuned / other).log10()
            );
            assert!(tuned > other * 20.);
            assert!(energy(57, 2) > 0.);
            assert_eq!(energy(57, 0), 0.);
        }
    }
    #[test]
    fn repeat_sequence() {
        {
            let mut s = Resonance::new(48000);
            s.set(7);
            let mut v = Vec::new();
            for i in 0..12 {
                v.push(s.strike(60, i * 9000, 127));
                s.strike(64, i * 9000 + 1, 96);
            }
            assert_eq!(v[0], 127);
            assert!(v.iter().all(|&n| n >= 124));
            v.sort();
            v.dedup();
            assert!(v.len() >= 3);
            assert_eq!(s.strike(60, 190000, 127), 127);
            s.set(0);
            assert_eq!(s.strike(60, 195000, 127), 127);
        }
    }
    #[test]
    fn pedal_and_panic() {
        for hz in [44100, 48000, 192000] {
            let mut s = Resonance::new(hz);
            s.set(7);
            s.reset();
            s.pedal(true);
            s.strike(60, 0, 127);
            s.off(60);
            let begin = std::time::Instant::now();
            let mut peak = 0f32;
            for i in 0..hz / 2 {
                let t = std::f32::consts::TAU * i as f32 / hz as f32;
                let x = 0.12 * ((220. * t).sin() + (330. * t).sin() + (440. * t).sin());
                let [a, b] = s.pair(x, x);
                peak = peak.max(a.abs()).max(b.abs());
                assert!(a.is_finite() && b.is_finite());
            }
            println!(
                "{hz}: full pedal 500ms CPU wall {:?}, peak {peak}",
                begin.elapsed()
            );
            assert!(peak < 0.52);
            assert_eq!(s.active.count_ones(), 88);
            s.pedal(false);
            for _ in 0..hz / 5 {
                s.pair(0., 0.);
            }
            assert_eq!(s.active, 0);
            s.pedal(true);
            s.pair(0.4, 0.2);
            s.reset();
            assert_eq!(s.pair(0., 0.), [0., 0.]);
            s.set(0);
            for _ in 0..hz / 30 {
                s.pair(0.1, 0.1);
            }
            assert_eq!(s.pair(0.2, -0.3), [0.2, -0.3]);
        }
    }
}
