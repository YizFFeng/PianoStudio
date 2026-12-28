/// Frame-based performance state. No lookahead, allocations, or wall-clock timers.
#[derive(Default)]
pub struct Touch {
    checked: bool,
    last_damp: Option<u64>,
    group_start: Option<u64>,
    last: Option<u64>,
    group: u16,
    rapid: u8,
}
impl Touch {
    pub fn strike(&mut self, k: u8, now: u64, held: u32) -> u8 {
        let gap = self.last.map_or(u64::MAX, |prev| now - prev);
        if self.group_start.map_or(true, |start| now - start > 65) {
            self.checked = false;
            self.group = 0;
            self.group_start = Some(now);
            self.rapid = if gap < 175 {
                self.rapid.saturating_add(1)
            } else {
                0
            };
        }
        self.group |= 1 << (k % 12);
        self.last = Some(now);
        // With amp_veltrack=100, 127 is unity. Attenuate accompaniment only.
        let bass = match k {
            0..=47 => 11,
            48..=55 => 8,
            56..=63 => 4,
            _ => 0,
        };
        let voices = held.max(self.group.count_ones());
        let dense = match voices {
            0..=2 => 0,
            3 => 4,
            4 => 7,
            _ => 10,
        };
        let penalty =
            bass + if k >= 67 { dense / 2 } else { dense } + if self.rapid >= 2 { 3 } else { 0 };
        127 - penalty
    }
    // Settle the chord only for damping decisions. Note-on remains immediate.
    pub fn candidate(
        &mut self,
        clock: u64,
        hz: u64,
        pressed: &[u64; 128],
        pending: &[Option<(u64, u8)>; 128],
    ) -> Option<usize> {
        let now = clock * 1000 / hz;
        let start = self.group_start?;
        if self.checked || now - start < 85 {
            return None;
        }
        self.checked = true;
        if now - start > 130
            || self.group.count_ones() < 3
            || self.last_damp.is_some_and(|t| now - t < 300)
        {
            return None;
        }
        let mut protected = self.group;
        let mut count = 0;
        for k in 21..=108 {
            if pending[k].is_some() {
                count += 1;
            } else if pressed[k] > 0 && clock - pressed[k] < hz * 3 {
                protected |= 1 << (k % 12);
            }
        }
        if count < 8 {
            return None;
        }
        let oldest = (21..=71)
            .filter(|&k| {
                pending[k].is_some_and(|(off, _)| {
                    protected & (1 << (k % 12)) == 0
                        && (clock - pressed[k]) * 1000 >= 1350 * hz
                        && (clock - off) * 1000 >= 650 * hz
                })
            })
            .min_by_key(|&k| pressed[k])?;
        self.last_damp = Some(now);
        Some(oldest)
    }
}
#[cfg(test)]
mod test {
    use super::*;
    #[test]
    fn balance() {
        let mut t = Touch::default();
        assert!(t.strike(43, 0, 1) < t.strike(72, 1, 2));
        assert!(t.strike(60, 2, 3) < 123);
        assert_eq!(t.strike(72, 2000, 1), 127);
        assert_eq!(t.strike(72, 2200, 1), 127);
        assert_eq!(t.strike(72, 2400, 1), 127);
    }
    #[test]
    fn dense_pedal() {
        let mut t = Touch::default();
        let mut pressed = [0; 128];
        let mut pending = [None; 128];
        for k in 48..56 {
            pressed[k] = 100 + k as u64;
            pending[k] = Some((700, 0));
        }
        pending[49] = Some((1890, 0));
        for k in [60, 64, 67] {
            t.strike(k, 1900, 3);
        }
        assert_eq!(t.candidate(1910, 1000, &pressed, &pending), None);
        assert_eq!(t.candidate(1990, 1000, &pressed, &pending), Some(50));
        assert_eq!(t.candidate(2000, 1000, &pressed, &pending), None);
        for k in [61, 65, 68] {
            t.strike(k, 2020, 3);
        }
        assert_eq!(t.candidate(2110, 1000, &pressed, &pending), None);
    }
}
