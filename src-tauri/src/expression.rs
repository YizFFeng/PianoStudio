pub const CHORD: u64 = 1;
pub const DAMPER: u64 = 2;
pub const PHRASE: u64 = 4;
/// Causal performance state, updated at attacks, never from a timer.
#[derive(Default)]
pub struct Expression {
    group: Option<u64>,
    last: Option<u64>,
    top: u8,
    notes: u128,
    motion: i16,
    pace: u8,
    previous: u8,
}
impl Expression {
    pub fn attack(
        &mut self,
        flags: u64,
        now: u64,
        key: u8,
        base: u8,
        block: u128,
        held: u128,
    ) -> (u8, u64) {
        let gap = self.last.map_or(u64::MAX, |t| now.saturating_sub(t));
        if self.group.is_none_or(|t| now - t > 65) {
            self.group = Some(now);
            self.previous = self.top;
            self.top = 0;
            self.notes = 0;
            self.pace = if gap < 190 {
                (self.pace + 1).min(6)
            } else if gap > 600 {
                0
            } else {
                self.pace.saturating_sub(1)
            };
            if gap > 900 {
                self.motion = 0;
                self.previous = 0;
            }
        }
        self.last = Some(now);
        self.notes |= block | (1u128 << key);
        let top = 127 - self.notes.leading_zeros() as u8;
        if top != self.top {
            self.top = top;
            if self.previous != 0 {
                let interval = top as i16 - self.previous as i16;
                let direction = if interval.abs() <= 10 {
                    interval.signum()
                } else {
                    0
                };
                self.motion = (self.motion * 2 / 3 + direction * 2).clamp(-5, 5);
            }
        }
        let voices = self.notes | held;
        let high = 127 - voices.leading_zeros() as u8;
        let count = voices.count_ones();
        let mut velocity = base as i16;
        if flags & CHORD != 0 && count >= 2 {
            let distance = high - key;
            if distance == 0 && count >= 3 {
                velocity += if count >= 5 { 3 } else { 4 };
            } else if distance >= 3 {
                velocity -= (if count >= 4 { 6 } else { 3 }) + if distance >= 12 { 3 } else { 0 };
            }
        }
        if flags & PHRASE != 0 {
            // Leave headroom at a gentle entrance, return towards unity as motion builds.
            let energy = (self.pace as i16 + self.motion).clamp(-3, 5);
            velocity += (-4 + energy).min(0);
        }
        let tail = if flags & DAMPER == 0 {
            100
        } else if count >= 5 || self.pace >= 3 {
            if key < 60 {
                82
            } else {
                91
            }
        } else if count >= 3 {
            96
        } else if key >= 60 {
            108
        } else {
            103
        };
        (velocity.clamp(1, 127) as u8, tail)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn voicing() {
        let mask = (1u128 << 48) | (1u128 << 60) | (1u128 << 67);
        let mut e = Expression::default();
        assert!(e.attack(1, 0, 48, 119, mask, 0).0 < 119);
        assert!(e.attack(1, 0, 67, 123, mask, 0).0 > 123);
        assert_eq!(e.attack(0, 0, 60, 113, mask, 0), (113, 100));
    }
    #[test]
    fn motion() {
        let mut e = Expression::default();
        let a = e.attack(6, 0, 66, 127, 0, 0);
        for i in 1..4 {
            e.attack(6, i * 130, 66 + i as u8, 127, 0, 0);
        }
        let b = e.attack(6, 520, 70, 127, 0, 0);
        assert!(a.0 < b.0 && a.1 > b.1);
        assert_eq!(a, e.attack(6, 2000, 66, 127, 0, 0));
    }
}
