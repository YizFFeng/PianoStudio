// Stereo RBJ peaking EQ. All coefficients are built before the audio stream starts.
struct Bell {
    b0: f64,
    b1: f64,
    b2: f64,
    a2: f64,
    z: [[f64; 2]; 2],
}
impl Bell {
    fn new(rate: u32, f: f64, q: f64, db: f64) -> Self {
        let a = 10f64.powf(db / 40.);
        let w = std::f64::consts::TAU * f.min(rate as f64 * 0.44) / rate as f64;
        let t = w.sin() / (2. * q);
        let d = 1. + t / a;
        Self {
            b0: (1. + t * a) / d,
            b1: -2. * w.cos() / d,
            b2: (1. - t * a) / d,
            a2: (1. - t / a) / d,
            z: [[0.; 2]; 2],
        }
    }
    #[inline]
    fn tick(&mut self, x: f64, ch: usize) -> f64 {
        let z = &mut self.z[ch];
        let y = x * self.b0 + z[0];
        z[0] = self.b1 * (x - y) + z[1];
        z[1] = self.b2 * x - self.a2 * y;
        if z[0].abs() + z[1].abs() < 1e-24 {
            *z = [0.; 2]
        }
        y
    }
}

// Eight unequal reflection paths and an orthogonal scattering matrix.
// Only the room return is delayed. Buffers are created before streaming.
struct Path {
    samples: Vec<f64>,
    index: usize,
    damping: f64,
    feedback: f64,
}
impl Path {
    fn new(rate: u32, ms: f64) -> Self {
        let n = (rate as f64 * ms * 0.001).round() as usize | 1;
        Self {
            samples: vec![0.; n],
            index: 0,
            damping: 0.,
            feedback: 10f64.powf(-3. * ms / 1070.),
        }
    }
}
pub struct Presence {
    eq: [Bell; 3],
    lines: [Path; 8],
    bass: [f64; 2],
    low: f64,
    high: f64,
}
impl Presence {
    pub fn new(rate: u32) -> Self {
        let alpha = |freq: f64| 1. - (-std::f64::consts::TAU * freq / rate as f64).exp();
        Self {
            eq: [
                Bell::new(rate, 305., 0.85, -2.3),
                Bell::new(rate, 1800., 0.8, 2.25),
                Bell::new(rate, 3450., 0.9, 1.28),
            ],
            lines: [17.3, 22.7, 29.9, 34.1, 39.7, 46.3, 53.9, 61.1].map(|ms| Path::new(rate, ms)),
            bass: [0.; 2],
            low: alpha(235.),
            high: alpha(5400.),
        }
    }
    pub fn reset(&mut self) {
        self.bass = [0.; 2];
        for f in &mut self.eq {
            f.z = [[0.; 2]; 2]
        }
        for d in &mut self.lines {
            d.samples.fill(0.);
            d.index = 0;
            d.damping = 0.;
        }
    }
    #[inline]
    pub fn pair(&mut self, l: f32, r: f32) -> [f32; 2] {
        let mut dry = [l as f64, r as f64];
        let mut send = [0.; 2];
        for i in 0..2 {
            for eq in &mut self.eq {
                dry[i] = eq.tick(dry[i], i)
            }
            dry[i] *= 1.081;
            self.bass[i] += self.low * (dry[i] - self.bass[i]);
            if self.bass[i].abs() < 1e-22 {
                self.bass[i] = 0.;
            }
            send[i] = dry[i] - self.bass[i]
        }
        let [a, b] = send;
        let input = [a, b, -b, a, -a, -b, b, -a];
        let mut sum = 0.;
        let mut wet = [0.; 8];
        for (y, line) in wet.iter_mut().zip(&mut self.lines) {
            line.damping += self.high * (line.samples[line.index] - line.damping);
            if line.damping.abs() < 1e-22 {
                line.damping = 0.;
            }
            *y = line.damping;
            sum += *y
        }
        for i in 0..8 {
            let line = &mut self.lines[i];
            line.samples[line.index] = input[i] + line.feedback * (sum * 0.25 - wet[i]);
            line.index += 1;
            if line.index == line.samples.len() {
                line.index = 0
            }
        }
        let [u, v, w, x, y, z, p, q] = wet;
        [
            (dry[0] + 0.038 * (u - w + x - y) + 0.023 * (z + p)) as f32,
            (dry[1] + 0.038 * (v + y - z + p) + 0.023 * (x - q)) as f32,
        ]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn impulse() {
        for hz in [44100, 48000, 96000, 192000] {
            let mut hall = Presence::new(hz);
            let [first, right] = hall.pair(0.25, 0.);
            assert!(first > 0.2 && right == 0.);
            let mut arrival = 0;
            let mut energy = [0f64; 3];
            for i in 1..hz * 2 {
                let [a, b] = hall.pair(0., 0.);
                assert!(a.is_finite() && b.is_finite());
                if b.abs() > 1e-7 && arrival == 0 {
                    arrival = i;
                }
                let j = if i < hz / 2 {
                    0
                } else if i < hz {
                    1
                } else {
                    2
                };
                energy[j] += (a * a + b * b) as f64
            }
            println!(
                "{hz} Hz first cross reflection {:.2} ms, energy {:?}",
                arrival as f64 * 1000. / hz as f64,
                energy
            );
            assert!(arrival > hz / 65 && arrival < hz / 20);
            assert!(energy[1] > 0. && energy[2] < 0.001 * energy[1]);
            hall.pair(0.8, 0.9);
            hall.reset();
            for _ in 0..hz / 10 {
                assert_eq!(hall.pair(0., 0.), [0., 0.]);
            }
        }
    }
    #[test]
    fn sustained() {
        for hz in [44100, 48000, 192000] {
            let mut hall = Presence::new(hz);
            let mut peak = 0f32;
            for i in 0..hz {
                let t = std::f32::consts::TAU * i as f32 / hz as f32;
                let x = 0.15 * ((220. * t).sin() + (330. * t).sin() + (440. * t).sin());
                let [l, r] = hall.pair(x, x);
                peak = peak.max(l.abs()).max(r.abs())
            }
            println!("sustained {hz} peak {peak}");
            assert!(peak < 0.75)
        }
    }
}
