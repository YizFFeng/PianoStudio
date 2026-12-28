use crossbeam_queue::ArrayQueue;
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    sync::{
        atomic::{AtomicU64 as A, Ordering::SeqCst},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const DIR: &str = "Recordings";
const N: usize = 512;
struct Packet {
    n: usize,
    data: [i16; N],
}
impl Default for Packet {
    fn default() -> Self {
        Self { n: 0, data: [0; N] }
    }
}
pub struct Bus {
    pub state: A,
    pub frames: A,
    pub total: A,
    pub gaps: A,
    queue: ArrayQueue<Packet>,
    active: A,
    epoch: A,
    issue: A,
}
impl Default for Bus {
    fn default() -> Self {
        Self {
            queue: ArrayQueue::new(2048),
            state: A::new(0),
            frames: A::new(0),
            total: A::new(0),
            gaps: A::new(0),
            active: A::new(0),
            epoch: A::new(0),
            issue: A::new(0),
        }
    }
}
#[derive(Default)]
pub struct Reader {
    pkt: Packet,
    pos: usize,
    epoch: u64,
}
impl Bus {
    // Control thread changes state to zero before draining or recycling the queue.
    fn halt(&self) {
        self.state.store(0, SeqCst);
        while self.active.load(SeqCst) != 0 {
            thread::yield_now()
        }
    }
    pub fn process(&self, out: &mut [f32], r: &mut Reader) {
        self.active.store(1, SeqCst);
        match self.state.load(SeqCst) {
            1 => {
                for chunk in out.chunks(N) {
                    let mut p = Packet {
                        n: chunk.len(),
                        ..Default::default()
                    };
                    for (d, v) in p.data.iter_mut().zip(chunk) {
                        *d = (v * 32768.).round() as i16
                    }
                    if self.frames.load(SeqCst) + chunk.len() as u64 / 2 > 1_073_741_810
                        || self.queue.push(p).is_err()
                    {
                        self.issue.store(1, SeqCst);
                        self.state.store(0, SeqCst);
                        break;
                    }
                    self.frames.fetch_add(chunk.len() as u64 / 2, SeqCst);
                }
            }
            2 => {
                let epoch = self.epoch.load(SeqCst);
                if epoch != r.epoch {
                    r.epoch = epoch;
                    r.pkt.n = 0;
                    r.pos = 0
                }
                out.fill(0.);
                let mut i = 0;
                while i < out.len() {
                    if r.pos == r.pkt.n {
                        let Some(p) = self.queue.pop() else {
                            if self.frames.load(SeqCst) + ((i / 2) as u64) < self.total.load(SeqCst)
                            {
                                self.gaps.fetch_add(1, SeqCst);
                            }
                            break;
                        };
                        r.pkt = p;
                        r.pos = 0;
                    }
                    let n = (r.pkt.n - r.pos).min(out.len() - i);
                    for (v, x) in out[i..i + n].iter_mut().zip(&r.pkt.data[r.pos..r.pos + n]) {
                        *v = *x as f32 / 32768.
                    }
                    i += n;
                    r.pos += n
                }
                if self.frames.fetch_add(i as u64 / 2, SeqCst) + i as u64 / 2
                    >= self.total.load(SeqCst)
                {
                    self.state.store(0, SeqCst)
                }
            }
            _ => {}
        }
        self.active.store(0, SeqCst)
    }
}
fn header(rate: u32, len: u32) -> [u8; 44] {
    let mut h = *b"RIFF....WAVEfmt \x10\0\0\0\x01\0\x02\0........\x04\0\x10\0data....";
    for (i, n) in [(4, len + 36), (24, rate), (28, rate * 4), (40, len)] {
        h[i..i + 4].copy_from_slice(&n.to_le_bytes())
    }
    h
}
fn save(file: File, rate: u32, b: &Bus) -> io::Result<()> {
    let mut f = BufWriter::with_capacity(65536, file);
    let mut len = 0u32;
    let mut buf = [0u8; N * 2];
    loop {
        if let Some(p) = b.queue.pop() {
            for (d, x) in buf.chunks_exact_mut(2).zip(&p.data[..p.n]) {
                d.copy_from_slice(&x.to_le_bytes())
            }
            f.write_all(&buf[..p.n * 2])?;
            len += p.n as u32 * 2;
        } else if b.state.load(SeqCst) != 1 && b.active.load(SeqCst) == 0 && b.queue.is_empty() {
            break;
        } else {
            thread::sleep(Duration::from_millis(3))
        }
    }
    f.seek(SeekFrom::Start(0))?;
    f.write_all(&header(rate, len))?;
    f.flush()?;
    if b.issue.load(SeqCst) != 0 {
        return Err(io::Error::other("录音缓冲已满或达到 WAV 上限，已保存前段"));
    }
    if len == 0 {
        return Err(io::Error::other("未收到音频帧"));
    }
    Ok(())
}
fn packet(file: &mut impl Read, n: usize) -> io::Result<Packet> {
    let mut p = Packet {
        n,
        ..Default::default()
    };
    let mut buf = [0u8; N * 2];
    file.read_exact(&mut buf[..n * 2])?;
    for (v, d) in p.data.iter_mut().zip(buf.chunks_exact(2)) {
        *v = i16::from_le_bytes([d[0], d[1]])
    }
    Ok(p)
}
fn feed(mut file: BufReader<File>, mut left: usize, b: &Bus) -> io::Result<()> {
    while left > 0 && b.state.load(SeqCst) == 2 {
        if b.queue.is_full() {
            thread::sleep(Duration::from_millis(3));
            continue;
        }
        let n = left.min(N);
        let p = packet(&mut file, n)?;
        if b.queue.push(p).is_err() {
            return Err(io::Error::other("预览队列异常"));
        }
        left -= n;
    }
    Ok(())
}
#[derive(Default)]
pub struct Deck {
    worker: Option<JoinHandle<io::Result<()>>>,
    pub selected: String,
    pub names: Vec<String>,
    recording: bool,
}
impl Deck {
    pub fn scan(&mut self) {
        self.names = fs::read_dir(DIR)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let s = e.file_name().into_string().ok()?;
                if s.starts_with("Take-")
                    && s.ends_with(".wav")
                    && e.file_type().ok()?.is_file()
                    && e.metadata().ok()?.len() > 44
                {
                    Some(s)
                } else {
                    None
                }
            })
            .collect();
        self.names.sort_unstable_by(|a, b| b.cmp(a));
        if !self.names.contains(&self.selected) {
            self.selected = self.names.first().cloned().unwrap_or_default()
        }
    }
    pub fn stop(&mut self, b: &Bus) -> Result<(), String> {
        b.halt();
        if let Some(w) = self.worker.take() {
            let res = w.join().map_err(|_| "录音工作线程异常")?;
            if self.recording {
                self.scan();
                self.recording = false;
            }
            res.map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    pub fn reap(&mut self, b: &Bus) -> Result<(), String> {
        if self.worker.is_some() && b.state.load(SeqCst) == 0 {
            self.stop(b)
        } else {
            Ok(())
        }
    }
    pub fn start(
        &mut self,
        b: &Arc<Bus>,
        rate: u32,
        record: bool,
        name: &str,
    ) -> Result<(), String> {
        if b.state.load(SeqCst) != 0 {
            return Err("请先结束当前录音或预览".into());
        }
        self.stop(b)?;
        while b.queue.pop().is_some() {}
        b.epoch.fetch_add(1, SeqCst);
        for a in [&b.frames, &b.total, &b.gaps, &b.issue] {
            a.store(0, SeqCst)
        }
        self.launch(b, rate, record, name).map_err(|e| {
            b.halt();
            e.to_string()
        })
    }
    fn launch(&mut self, b: &Arc<Bus>, rate: u32, record: bool, name: &str) -> io::Result<()> {
        let dir = std::path::Path::new(DIR);
        let bus = b.clone();
        let job: Box<dyn FnOnce(&Bus) -> io::Result<()> + Send> = if record {
            fs::create_dir_all(dir)?;
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis();
            let filename = (0..1000)
                .map(|n| format!("Take-{}.wav", now + n))
                .find(|n| !dir.join(n).exists())
                .ok_or(io::Error::other("无法创建新录音"))?;
            let mut file = File::create_new(dir.join(&filename))?;
            file.write_all(&header(rate, 0))?;
            self.selected = filename;
            Box::new(move |b| save(file, rate, b))
        } else {
            if !self.names.iter().any(|n| n == name) {
                return Err(io::Error::other("未找到录音"));
            }
            let mut f = BufReader::new(File::open(dir.join(name))?);
            let mut h = [0; 44];
            f.read_exact(&mut h)?;
            let hz = u32::from_le_bytes(h[24..28].try_into().unwrap());
            let bytes = u32::from_le_bytes(h[40..44].try_into().unwrap());
            if bytes == 0
                || bytes % 4 != 0
                || bytes > u32::MAX - 36
                || hz > 768000
                || h != header(hz, bytes)
                || f.get_ref().metadata()?.len() != 44 + bytes as u64
            {
                return Err(io::Error::other("录音文件不完整"));
            }
            if hz != rate {
                return Err(io::Error::other(format!(
                    "请在设备设置选择 {hz} Hz 并加载钢琴，再预览"
                )));
            }
            self.selected = name.into();
            b.total.store(bytes as u64 / 4, SeqCst);
            let mut left = bytes as usize / 2;
            for _ in 0..64 {
                if left == 0 {
                    break;
                }
                let n = left.min(N);
                let _ = b.queue.push(packet(&mut f, n)?);
                left -= n;
            }
            Box::new(move |b| feed(f, left, b))
        };
        self.recording = record;
        b.state.store(if record { 1 } else { 2 }, SeqCst);
        self.worker = Some(thread::Builder::new().spawn(move || {
            let result = job(&bus);
            if result.is_err() {
                bus.state.store(0, SeqCst)
            }
            result
        })?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transport() {
        if let Ok(path) = std::env::var("PIANO_FIXTURE") {
            std::env::set_current_dir(path).unwrap();
        }
        let mut d = Deck::default();
        let b = Arc::new(Bus::default());
        let mut r = Reader::default();
        let mut original = Vec::new();
        d.start(&b, 48000, true, "").unwrap();
        assert!(d.start(&b, 48000, true, "").is_err());
        for i in 0..100 {
            let mut buf = [0f32; 960];
            buf[i] = 0.25;
            buf[959 - i] = -0.5;
            original.extend_from_slice(&buf);
            b.process(&mut buf, &mut r)
        }
        d.stop(&b).unwrap();
        let name = d.selected.clone();
        assert!(d.start(&b, 44100, false, &name).is_err());
        assert!(d.start(&b, 48000, false, "../other.wav").is_err());
        d.start(&b, 48000, false, &name).unwrap();
        thread::sleep(Duration::from_millis(25));
        let mut output = Vec::new();
        for _ in 0..188 {
            let mut chunk = [1.; 512];
            b.process(&mut chunk, &mut r);
            output.extend_from_slice(&chunk)
        }
        assert_eq!(b.state.load(SeqCst), 0);
        assert_eq!(b.frames.load(SeqCst), 48000);
        assert_eq!(b.gaps.load(SeqCst), 0);
        assert!(original == output[..96000]);
        assert!(output[96000..].iter().all(|&s| s == 0.));
        d.stop(&b).unwrap();
        for _ in 0..2 {
            d.start(&b, 48000, false, &name).unwrap();
            let mut buf = [0.; 128];
            b.process(&mut buf, &mut r);
            assert_eq!(buf[0], 0.25);
            d.stop(&b).unwrap();
        }
    }
}
