use crate::{engine::*, midi::*};
use cpal::{traits::*, *};
use crossbeam_queue::ArrayQueue;
use std::sync::{
    atomic::{AtomicU64 as A, Ordering::Relaxed},
    Arc,
};
use std::time::Instant;
pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn host() -> Host {
    host_from_id(HostId::Wasapi).unwrap()
}
pub fn rate_for(name: &str) -> Result<u32, String> {
    let d = host()
        .output_devices()
        .map_err(err)?
        .find(|d| d.name().ok().as_deref() == Some(name))
        .ok_or("找不到音频设备")?;
    let config = d.default_output_config().map_err(err)?;
    Ok(config.sample_rate().0)
}
pub fn devices() -> Vec<String> {
    host()
        .output_devices()
        .into_iter()
        .flatten()
        .filter_map(|d| d.name().ok())
        .collect()
}
pub fn default() -> String {
    host()
        .default_output_device()
        .and_then(|d| d.name().ok())
        .unwrap_or_default()
}
#[derive(Default)]
pub struct Meter {
    pub running: A,
    pub mode: A,
    pub monitor: A,
    pub voiced: A,
    pub expression: A,

    pub shaped: A,
    pub cleaned: A,
    pub hold: A,
    pub pending: A,
    pub expired: A,
    pub repeated: A,
    pub scheduled: A,
    pub max_hold: A,
    pub tail: A,
    pub count: A,
    pub frames: A,
    pub calls: A,
    pub errors: A,
    pub late: A,
    pub lost: A,
    pub panic: A,
    pub gain: A,
    pub peak: A,
    pub high: A,
    pub on: A,
    pub off: A,
    pub pedal: A,
    pub key: A,
    pub vel: A,
    pub down: [A; 2],
    pub delay: A,
    pub max_delay: A,
    pub buffer: A,
    pub stamp: A,
    pub active: A,
    pub poly: A,
    pub minv: A,
    pub maxv: A,
}
pub struct Audio {
    pub bus: Arc<crate::deck::Bus>,
    pub visual: Arc<ArrayQueue<(u8, u8)>>,
    pub m: Arc<Meter>,
    pub q: Arc<ArrayQueue<Event>>,
}
impl Default for Audio {
    fn default() -> Self {
        let m = Meter::default();
        m.mode.store(1, Relaxed);
        m.gain.store(35, Relaxed);
        m.minv.store(128, Relaxed);
        Self {
            m: Arc::new(m),
            bus: Default::default(),
            visual: Arc::new(ArrayQueue::new(2048)),
            q: Arc::new(ArrayQueue::new(2048)),
        }
    }
}
impl Audio {
    pub fn start(&self, name: &str, hz: u32, block: u32, s: Synth) -> Result<Stream, String> {
        let device = host()
            .output_devices()
            .map_err(err)?
            .find(|d| d.name().ok().as_deref() == Some(name))
            .ok_or("找不到音频设备")?;
        let config = StreamConfig {
            channels: 2,
            sample_rate: SampleRate(hz),
            buffer_size: if block == 0 {
                BufferSize::Default
            } else {
                BufferSize::Fixed(block)
            },
        };
        let m = self.m.clone();
        let error = m.clone();
        let mut render = self.renderer(hz, s);
        let stream = device
            .build_output_stream(
                &config,
                move |out: &mut [f32], info| {
                    let ts = info.timestamp();
                    if let Some(t) = ts.playback.duration_since(&ts.callback) {
                        m.buffer.store(t.as_micros() as u64, Relaxed)
                    }
                    render(out);
                },
                move |_| {
                    error.errors.fetch_add(1, Relaxed);
                    error.panic.store(1, Relaxed);
                },
                None,
            )
            .map_err(err)?;
        stream.play().map_err(err)?;
        Ok(stream)
    }
    fn renderer(&self, hz: u32, mut s: Synth) -> impl FnMut(&mut [f32]) + Send + 'static {
        let m = self.m.clone();
        let q = self.q.clone();
        let bus = self.bus.clone();
        let visual = self.visual.clone();
        let mut reader = crate::deck::Reader::default();

        let (mut l, mut r) = ([0f32; 1024], [0f32; 1024]);
        let mut release = [None::<(u64, u8)>; 128];
        let builtin = s.2;
        let mut resonance = crate::resonance::Resonance::new(hz);
        resonance.set(7);
        let mut eq = crate::presence::Presence::new(hz);
        let mut detail = crate::detail::Detail::new(hz);
        let mut compare = crate::compare::Compare::new(hz);
        let mut touch = crate::touch::Touch::default();

        let mut clock = 0u64;
        // Match observed key-down duration, independently of the key-up timestamp.
        let mut pressed_at = [0u64; 128];
        const PIANO_TAIL: [u64; 128] = include!("timing.in");
        let tails = if builtin { PIANO_TAIL } else { [2400; 128] };
        let mut last_mode = None;
        let mut phrase = crate::expression::Expression::default();
        let mut last_flags = 0;
        let mut gates = tails;
        let mut batch = [None::<Event>; 128];
        let mut last_voiced = false;
        let mut blend = 0f32;
        let mut step = 0f32;
        move |out: &mut [f32]| {
            let begin = Instant::now();
            let frames = out.len() / 2;
            m.frames.store(frames as u64, Relaxed);
            let legato = m.mode.load(Relaxed) == 1;
            if last_mode != Some(legato) {
                touch = Default::default();
                if legato {
                    eq.reset();
                    resonance.reset();
                }
                if last_mode.is_none() {
                    blend = if legato { 1. } else { 0. };
                }
                step = (if legato { 1. } else { -1. }) / (hz as f32 * 0.015);
                last_mode = Some(legato);
                if builtin {
                    s.event(11, 20, if legato { 127 } else { 0 });
                }

                if legato {
                    resonance.pedal(m.pedal.load(Relaxed) >= 64);
                }
            }
            if m.panic.swap(0, Relaxed) > 0 {
                for _ in 0..2048 {
                    if q.pop().is_none() {
                        break;
                    }
                }
                s.silence();
                phrase = Default::default();
                last_flags = 0;
                gates = tails;
                if builtin {
                    s.event(11, 22, 0);
                }
                last_voiced = false;
                if builtin {
                    s.event(11, 21, 0);
                }
                compare.reset();
                detail.clear();
                eq.reset();
                resonance.reset();
                let _ = visual.push((0, 0));
                touch = Default::default();
                if builtin {
                    s.event(11, 20, if legato { 127 } else { 0 });
                }
                release.fill(None);
                for d in &m.down {
                    d.store(0, Relaxed)
                }
                m.pedal.store(0, Relaxed);
            }

            // CC21 selects only future attacks; held voices keep their sample.
            let voiced = builtin && m.voiced.load(Relaxed) != 0;
            if voiced != last_voiced {
                s.event(11, 21, if voiced { 127 } else { 0 });
                last_voiced = voiced;
            }
            let flags = if legato && builtin && hz <= 48000 {
                m.expression.load(Relaxed) & 7
            } else {
                0
            };
            if flags != last_flags {
                if (flags ^ last_flags) & 2 != 0 {
                    s.event(11, 22, if flags & 2 != 0 { 127 } else { 0 });
                }
                if flags == 0 || last_flags == 0 {
                    phrase = Default::default();
                }
                last_flags = flags;
            }
            // Compare absolute sample-frame positions. No per-note allocation or wall timer.
            let hold = m.hold.load(Relaxed) * hz as u64 / 1000;
            for (k, item) in release.iter_mut().enumerate() {
                if let Some((at, v)) = *item {
                    let elapsed = if legato {
                        clock - pressed_at[k] >= gates[k] * hz as u64 / 1000
                    } else {
                        clock - at >= hold
                    };
                    if elapsed {
                        resonance.off(k as u8);
                        s.event(8, k as u8, v);
                        *item = None;
                        m.max_hold
                            .fetch_max((clock - at) * 1000 / hz as u64, Relaxed);
                        m.expired.fetch_add(1, Relaxed);
                    }
                }
            }
            // Only inspect events already in this callback. Bypass uses the original pop loop.
            let mut block = 0u128;
            if flags != 0 {
                for item in &mut batch {
                    *item = q.pop();
                    let Some(event) = item else { break };
                    if event.kind == 9 && (21..=108).contains(&event.key) {
                        block |= 1u128 << event.key;
                    }
                }
            }
            for idx in 0..128 {
                let Some(e) = (if flags != 0 { batch[idx] } else { q.pop() }) else {
                    break;
                };
                let mut velocity = e.value;
                if e.kind == 9 || e.kind == 8 {
                    let _ = visual.push((e.key, if e.kind == 9 { e.value } else { 0 }));
                } else if e.key != 64 {
                    let _ = visual.push((0, 0));
                }
                let dt = e.time.elapsed().as_micros() as u64;
                m.stamp.store(e.us, Relaxed);
                m.count.fetch_add(1, Relaxed);
                m.delay.fetch_add(dt, Relaxed);
                m.max_delay.fetch_max(dt, Relaxed);
                let bit = 1u64 << (e.key % 64);
                let bank = &m.down[(e.key / 64) as usize];
                match e.kind {
                    9 => {
                        if let Some((_, v)) = release[e.key as usize].take() {
                            // The public patch allows same-key voices to ring together.
                            if !legato {
                                resonance.off(e.key);
                                s.event(8, e.key, v);
                            }
                            m.repeated.fetch_add(1, Relaxed);
                        }
                        pressed_at[e.key as usize] = clock;
                        gates[e.key as usize] = tails[e.key as usize];
                        m.on.fetch_add(1, Relaxed);
                        m.key.store(e.key.into(), Relaxed);
                        m.vel.store(e.value.into(), Relaxed);
                        m.minv.fetch_min(e.value.into(), Relaxed);
                        m.maxv.fetch_max(e.value.into(), Relaxed);
                        bank.fetch_or(bit, Relaxed);
                        if legato && (!builtin || (21..=108).contains(&e.key)) {
                            let held = if builtin {
                                (m.down[0].load(Relaxed) >> 21).count_ones()
                                    + (m.down[1].load(Relaxed) & ((1u64 << 45) - 1)).count_ones()
                            } else {
                                m.down.iter().map(|a| a.load(Relaxed).count_ones()).sum()
                            };
                            velocity = touch.strike(e.key, clock * 1000 / hz as u64, held);
                            if flags != 0 {
                                let bits = (m.down[0].load(Relaxed) as u128
                                    | ((m.down[1].load(Relaxed) as u128) << 64))
                                    & (((1u128 << 88) - 1) << 21);
                                let (v, percent) = phrase.attack(
                                    flags,
                                    clock * 1000 / hz as u64,
                                    e.key,
                                    velocity,
                                    block,
                                    bits,
                                );
                                velocity = v;
                                gates[e.key as usize] = tails[e.key as usize] * percent / 100;
                            }
                        }
                    }
                    8 => {
                        m.off.fetch_add(1, Relaxed);
                        let was_down = bank.fetch_and(!bit, Relaxed) & bit != 0;
                        let slot = e.key as usize;
                        if !was_down && release[slot].is_some() {
                            continue;
                        }
                        let before_tail =
                            !legato || clock - pressed_at[slot] < gates[slot] * hz as u64 / 1000;
                        if before_tail
                            && (legato || hold > 0)
                            && was_down
                            && m.pedal.load(Relaxed) < 64
                        {
                            release[e.key as usize] = Some((clock, e.value));
                            m.scheduled.fetch_add(1, Relaxed);
                            continue;
                        } else {
                            release[e.key as usize] = None;
                        }
                    }
                    _ if e.key == 64 => {
                        m.pedal.store(e.value.into(), Relaxed);
                    }
                    _ => {
                        touch = Default::default();
                        phrase = Default::default();
                        m.pedal.store(0, Relaxed);
                        s.event(11, 64, 0);
                        release.fill(None);
                        for d in &m.down {
                            d.store(0, Relaxed)
                        }
                    }
                }
                let n = m
                    .down
                    .iter()
                    .map(|d| d.load(Relaxed).count_ones() as u64)
                    .sum();
                m.poly.fetch_max(n, Relaxed);
                match e.kind {
                    9 => {
                        if legato {
                            velocity = resonance.strike(e.key, clock, velocity);
                        }
                        m.shaped.store(velocity.into(), Relaxed);
                    }
                    8 => resonance.off(e.key),
                    _ if e.key == 64 => resonance.pedal(e.value >= 64),
                    _ => resonance.reset(),
                }
                s.event(e.kind, e.key, velocity);
            }
            if legato && m.pedal.load(Relaxed) < 64 {
                if let Some(k) = touch.candidate(clock, hz as u64, &pressed_at, &release) {
                    if let Some((_, v)) = release[k].take() {
                        resonance.off(k as u8);
                        s.event(8, k as u8, v);
                        m.cleaned.fetch_add(1, Relaxed);
                    }
                }
            }
            clock += frames as u64;
            let pending = release.iter().filter(|r| r.is_some()).count() as u64;
            m.pending.store(pending, Relaxed);
            let gain = m.gain.load(Relaxed) as f32 / 100.;

            let mut peak = 0f32;
            for chunk in out.chunks_mut(2048) {
                let n = chunk.len() / 2;
                s.render(&mut l[..n], &mut r[..n]);
                for (i, f) in chunk.chunks_exact_mut(2).enumerate() {
                    blend = (blend + step).clamp(0., 1.);
                    let [left, right] = if blend > 0. {
                        let [dl, dr] = resonance.pair(l[i], r[i]);
                        let [a, b] = eq.pair(dl, dr);
                        if blend == 1. {
                            [a, b]
                        } else {
                            [l[i] + blend * (a - l[i]), r[i] + blend * (b - r[i])]
                        }
                    } else {
                        [l[i], r[i]]
                    };
                    f[0] = (left * gain).clamp(-1., 1.);
                    f[1] = (right * gain).clamp(-1., 1.);
                    peak = peak.max(f[0].abs()).max(f[1].abs());
                }
            }
            let preview = bus.state.load(Relaxed) == 2;
            if !preview {
                let enabled = builtin && legato && hz <= 48000 && m.monitor.load(Relaxed) == 3;
                if compare.cold() {
                    detail.clear();
                }
                compare.process(out, enabled, |x| detail.residual(x));
            } else {
                compare.reset();
            }
            bus.process(out, &mut reader);
            if bus.state.load(Relaxed) == 2 {
                peak = out.iter().fold(0f32, |a, x| a.max(x.abs()))
            }
            let peak = (peak * 1000000.) as u64;
            if pending > 0 && peak > 0 && m.down.iter().all(|d| d.load(Relaxed) == 0) {
                m.tail.fetch_add(1, Relaxed);
            }
            m.peak.store(peak, Relaxed);
            m.high.fetch_max(peak, Relaxed);
            if peak > 0 {
                m.active.fetch_add(1, Relaxed);
            }
            if begin.elapsed().as_secs_f64() * hz as f64 > frames as f64 {
                m.late.fetch_add(1, Relaxed);
            }
            m.calls.fetch_add(1, Relaxed);
        }
    }
}

#[cfg(test)]
mod offline {
    use super::*;
    fn fixture() {
        let path = std::env::var("PIANO_FIXTURE")
            .unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_owned() + "/../..");
        std::env::set_current_dir(path).unwrap();
    }
    #[test]
    fn piano_round_trip() {
        fixture();
        let a = Audio::default();
        let mut render = a.renderer(48000, Synth::load(48000, FILE).unwrap());
        let mut deck = crate::deck::Deck::default();
        a.m.mode.store(1, Relaxed);

        deck.start(&a.bus, 48000, true, "").unwrap();
        let mut original = Vec::new();
        for i in 0..220 {
            if i == 0 || i == 14 {
                a.q.push(parse(0, &[if i == 0 { 144 } else { 128 }, 60, 127]).unwrap())
                    .unwrap();
            }
            let mut buf = [0.; 960];
            render(&mut buf);
            original.extend_from_slice(&buf);
        }
        assert!(original[48000..].iter().any(|x| x.abs() > 0.001));
        assert_eq!(a.visual.pop(), Some((60, 127)));
        assert_eq!(a.visual.pop(), Some((60, 0)));
        deck.stop(&a.bus).unwrap();
        let filename = deck.selected.clone();
        let mut other = crate::deck::Deck::default();
        other.scan();
        other.start(&a.bus, 48000, false, &filename).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        a.m.panic.store(1, Relaxed);
        let mut diff = 0f32;
        for chunk in original.chunks_exact(960) {
            let mut buf = [0.; 960];
            render(&mut buf);
            for (x, y) in chunk.iter().zip(buf) {
                diff = diff.max((*x - y).abs())
            }
        }
        assert_eq!(a.bus.gaps.load(Relaxed), 0);
        assert_eq!(a.bus.state.load(Relaxed), 0);
        assert!(diff <= 1. / 32768.);
        println!("B C4 WAV 105600 stereo frames, max error {diff}");
        other.stop(&a.bus).unwrap();
    }
    #[test]
    fn two_modes() {
        fixture();
        for hz in [44100, 48000, 192000] {
            let a = Audio::default();
            let m = &a.m;
            let mut cb = a.renderer(hz, Synth::load(hz, FILE).unwrap());
            let mut buf = [0.; 960];
            let send = |op, key, v| a.q.push(parse(0, &[op, key, v]).unwrap()).unwrap();
            m.mode.store(0, Relaxed);
            let mut peaks = Vec::new();
            for v in [37, 97, 127] {
                m.panic.store(1, Relaxed);
                cb(&mut buf);
                send(144, 60, v);
                let mut peak = 0f32;
                for _ in 0..hz / 2000 {
                    cb(&mut buf);
                    peak = buf.iter().fold(peak, |a, b| a.max(b.abs()))
                }
                peaks.push(peak);
                assert_eq!(m.shaped.load(Relaxed), v as u64);
                send(128, 60, 55);
                cb(&mut buf);
                assert_eq!(m.pending.load(Relaxed), 0);
            }
            println!("classic {hz} velocity 37/97/127 peaks {peaks:?}");
            assert!(peaks[0] > 0. && peaks[0] < peaks[1] && peaks[1] < peaks[2]);
            m.hold.store(400, Relaxed);
            send(144, 64, 86);
            cb(&mut buf);
            send(128, 64, 0);
            cb(&mut buf);
            assert_eq!(m.pending.load(Relaxed), 1);
            for _ in 0..hz / 1500 {
                cb(&mut buf)
            }
            assert_eq!(m.pending.load(Relaxed), 1);
            for _ in 0..hz / 4000 {
                cb(&mut buf)
            }
            assert_eq!(m.pending.load(Relaxed), 0);
            send(176, 64, 127);
            send(144, 60, 80);
            send(128, 60, 0);
            cb(&mut buf);
            assert_eq!(m.pending.load(Relaxed), 0);
            assert_eq!(m.pedal.load(Relaxed), 127);
            send(176, 64, 0);
            cb(&mut buf);
            assert_eq!(m.pedal.load(Relaxed), 0);
            m.mode.store(1, Relaxed);
            send(144, 48, 25);
            cb(&mut buf);
            assert_eq!(m.shaped.load(Relaxed), 119);
            send(128, 48, 0);
            for _ in 0..hz / 800 {
                cb(&mut buf)
            }
            assert_eq!(m.pending.load(Relaxed), 1);
            m.mode.store(0, Relaxed);
            send(144, 48, 25);
            cb(&mut buf);
            assert_eq!(m.shaped.load(Relaxed), 25);
            assert_eq!(m.hold.load(Relaxed), 400);
            m.panic.store(1, Relaxed);
            cb(&mut buf);
            assert_eq!(m.pending.load(Relaxed), 0);
        }
    }
    #[test]
    fn range_and_pedal() {
        fixture();
        for hz in [44100, 48000, 192000] {
            let a = Audio::default();
            let m = &a.m;
            let s = Synth::load(hz, FILE).unwrap();
            println!("{} Hz {}", hz, s.1);
            let mut render = a.renderer(hz, s);
            let send = |op, k, v| a.q.push(parse(0, &[op, k, v]).unwrap()).unwrap();
            let mut buf = [0.; 1024];
            for mode in [0, 1] {
                m.mode.store(mode, Relaxed);
                for key in 21..=108 {
                    m.panic.store(1, Relaxed);
                    render(&mut buf);
                    send(144, key, 87);
                    let mut peak = 0f32;
                    for _ in 0..(hz / 2600 + 1) {
                        render(&mut buf);
                        assert!(buf.iter().all(|v| v.is_finite()));
                        peak = buf.iter().fold(peak, |p, x| p.max(x.abs()));
                    }
                    assert!(
                        peak > 0.0002 && peak < 1.,
                        "{hz} mode {mode} key {key} peak {peak}"
                    );
                    if mode == 0 {
                        assert_eq!(m.shaped.load(Relaxed), 87)
                    }
                    send(128, key, 64);
                    render(&mut buf);
                    assert_eq!(m.pending.load(Relaxed), mode);
                }
                println!("mode {mode}: 88 notes rendered and released");
            }
            m.mode.store(0, Relaxed);
            let mut powers = vec![];
            for pedal in [0, 127] {
                m.panic.store(1, Relaxed);
                render(&mut buf);
                send(176, 64, pedal);
                send(144, 48, 100);
                for _ in 0..hz / 2500 {
                    render(&mut buf)
                }
                send(128, 48, 0);
                for _ in 0..hz / 2100 {
                    render(&mut buf)
                }
                powers.push(buf.iter().map(|v| v * v).sum::<f32>());
                send(176, 64, 0);
                for _ in 0..hz / 2100 {
                    render(&mut buf)
                }
                assert!(buf.iter().all(|v| v.abs() < 0.0001));
            }
            assert!(powers[1] > powers[0] * 10. + 0.0001);
        }
    }
}
