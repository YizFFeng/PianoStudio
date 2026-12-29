#![cfg_attr(not(test), windows_subsystem = "windows")]
mod audio;
mod compare;
mod deck;
mod detail;
mod engine;
mod expression;
mod midi;
mod presence;
mod resonance;
mod touch;
use audio::*;
use engine::*;
use midir::{MidiInput, MidiInputConnection};
use std::{
    sync::{atomic::Ordering::Relaxed, Arc, Mutex},
    time::Duration,
};
use tauri::Manager;
type Shared = Arc<Mutex<Studio>>;
fn ports() -> Vec<String> {
    let Ok(i) = MidiInput::new("Piano Studio scan") else {
        return vec![];
    };
    i.ports()
        .iter()
        .filter_map(|p| i.port_name(p).ok())
        .collect()
}
#[derive(Default)]
struct Studio {
    deck: deck::Deck,
    instrument: Option<String>,
    a: Audio,
    stream: Option<cpal::Stream>,
    input: Option<MidiInputConnection<()>>,
    name: String,
    output: String,
    hz: u32,
    block: u32,
    info: String,
    error: String,
    inputs: Vec<String>,
    outputs: Vec<String>,
    resets: u64,
    connections: u64,
    starts: u64,
}
impl Studio {
    fn cut(&self) {
        self.a.m.panic.store(1, Relaxed)
    }
    fn finish(&mut self) {
        if let Err(e) = self.deck.stop(&self.a.bus) {
            self.error = e;
        }
    }
    fn stop(&mut self) {
        self.finish();
        self.a.m.running.store(0, Relaxed);
        self.cut();
        if self.stream.is_some() {
            std::thread::sleep(Duration::from_millis(25));
        }
        self.stream = None;
        self.info.clear()
    }
    fn disconnect(&mut self) {
        if self.a.bus.state.load(Relaxed) == 1 {
            self.finish();
        }
        self.a.m.running.store(0, Relaxed);
        self.input = None;
        self.name.clear();
        self.cut()
    }
    fn connect(&mut self, name: &str) -> Result<(), String> {
        self.disconnect();
        let i = MidiInput::new("Piano Studio").map_err(err)?;
        let p = i
            .ports()
            .into_iter()
            .find(|p| i.port_name(p).ok().as_deref() == Some(name))
            .ok_or("MIDI 设备未连接")?;
        let m = self.a.m.clone();
        let q = self.a.q.clone();
        let bus = self.a.bus.clone();
        self.input = Some(
            i.connect(
                &p,
                "Live",
                move |us, msg, _| {
                    if m.running.load(Relaxed) == 0 || bus.state.load(Relaxed) == 2 {
                        return;
                    }
                    if let Some(e) = midi::parse(us, msg) {
                        if q.push(e).is_err() {
                            m.lost.fetch_add(1, Relaxed);
                            m.panic.store(1, Relaxed);
                        }
                    }
                },
                (),
            )
            .map_err(err)?,
        );
        self.name = name.into();
        self.connections += 1;
        Ok(())
    }
    fn load(&mut self, name: &str, hz: u32, b: u32) -> Result<(), String> {
        let s = Synth::load(hz, self.instrument.as_deref().unwrap_or(FILE))?;
        self.install(name, hz, b, s)
    }
    fn install(&mut self, name: &str, hz: u32, b: u32, s: Synth) -> Result<(), String> {
        self.stop();
        self.output = name.into();
        self.hz = hz;
        self.block = b;
        let info = s.1.clone();
        self.a.m.frames.store(0, Relaxed);
        self.stream = Some(self.a.start(name, hz, b, s)?);
        self.info = info;
        Ok(())
    }
    fn play(&mut self) -> Result<(), String> {
        if self.stream.is_none() || self.input.is_none() {
            return Err("请先连接 MIDI 并加载钢琴".into());
        }
        self.a.m.running.store(1, Relaxed);
        self.starts += 1;
        Ok(())
    }
    fn scan(&mut self) {
        self.inputs = ports();
        self.outputs = devices();
        if self.input.is_some() && !self.inputs.contains(&self.name) {
            self.disconnect();
            self.error = "MIDI 已拔出，请重新连接".into()
        }
        let n = self.a.m.errors.load(Relaxed);
        if self.stream.is_some() && (n != self.resets || !self.outputs.contains(&self.output)) {
            self.stop();
            self.error = "音频流异常，请重新加载".into()
        }
        self.resets = n;
    }
    fn replace_instrument(&mut self, file: Option<String>, hz: u32) -> Result<(), String> {
        if let Some(path) = &file {
            let f = std::path::Path::new(path);
            if !f.is_absolute()
                || !f.is_file()
                || !f.extension().is_some_and(|e| e.eq_ignore_ascii_case("sfz"))
            {
                return Err("请选择本地 SFZ 文件".into());
            }
        }
        let rate = if self.stream.is_some() { self.hz } else { hz };
        let synth = Synth::load(rate, file.as_deref().unwrap_or(FILE))?;
        if self.stream.is_some() {
            let resume = self.a.m.running.load(Relaxed) != 0;
            self.install(&self.output.clone(), rate, self.block, synth)?;
            if resume {
                self.play()?
            }
        }

        self.instrument = file;
        Ok(())
    }
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    inputs: Vec<String>,
    outputs: Vec<String>,
    input: String,
    output: String,
    default_device: String,
    hz: u32,
    block: u32,
    frames: u64,
    loaded: bool,
    default_patch: bool,
    live: bool,
    legato: bool,

    hold: u64,
    name: Option<String>,
    gain: u64,
    peak: u64,
    pedal: bool,
    pending: u64,
    key: u64,
    velocity: u64,
    shaped: u64,
    low: String,
    high: String,
    visuals: Vec<(u8, u8)>,
    error: String,
    errors: u64,
    lost: u64,
    transport: u64,
    position: u64,
    length: u64,
    gaps: u64,
    selected: String,
    takes: Option<Vec<String>>,
}
#[tauri::command]
async fn pick_sfz(window: tauri::Window) -> Result<Option<String>, String> {
    let parent = window.hwnd().map_err(err)?.0 as usize;
    tauri::async_runtime::spawn_blocking(move || {
        extern "C" {
            fn ps_pick(owner: usize, buf: *mut u16, size: u32) -> i32;
        }
        let mut path = vec![0u16; 32768];
        let n = unsafe { ps_pick(parent, path.as_mut_ptr(), path.len() as u32) };
        if n < 0 {
            return Err("无法打开文件选择器".to_owned());
        }
        if n == 0 {
            return Ok(None);
        }
        String::from_utf16(&path[..n as usize])
            .map(Some)
            .map_err(err)
    })
    .await
    .map_err(err)?
}
impl Drop for Studio {
    fn drop(&mut self) {
        self.disconnect();
        self.stop()
    }
}
#[tauri::command]
fn action(
    state: tauri::State<Shared>,
    op: String,
    name: String,
    hz: u32,
    b: u32,
) -> Result<Status, String> {
    let mut x = state.lock().map_err(err)?;
    let bus = x.a.bus.clone();

    if op != "poll" && op != "takes" {
        x.error.clear()
    }
    if let Err(e) = x.deck.reap(&bus) {
        x.error = e;
    }
    let res = match op.as_str() {
        "record" if x.a.m.running.load(Relaxed) == 0 => Err("请先开始演奏".into()),
        "record" | "preview" if x.stream.is_none() => Err("请先加载钢琴".into()),
        "record" | "preview" => {
            let hz = x.hz;
            let rec = op == "record";
            let answer = x.deck.start(&bus, hz, rec, &name);
            if !rec && answer.is_ok() {
                x.cut()
            }
            answer
        }
        "finish" => x.deck.stop(&bus),
        "load" | "switch" | "import" | "restore" | "connect" | "disconnect"
            if bus.state.load(Relaxed) != 0 =>
        {
            Err("请先结束录音或预览".into())
        }
        "import" => x.replace_instrument(Some(name.clone()), hz),
        "restore" => x.replace_instrument(None, hz),
        "connect" => x.connect(&name),
        "disconnect" => {
            x.disconnect();
            Ok(())
        }
        "load" | "switch" => {
            let resume = x.a.m.running.load(Relaxed) != 0;
            let target = if op == "switch" {
                rate_for(&name)
            } else {
                Ok(hz)
            };
            target
                .and_then(|rate| x.load(&name, rate, b))
                .and_then(|_| if resume { x.play() } else { Ok(()) })
        }
        "start" => x.play(),
        "stop" => {
            x.finish();
            x.a.m.running.store(0, Relaxed);
            x.cut();
            Ok(())
        }
        "reset" if bus.state.load(Relaxed) == 0 => {
            x.disconnect();
            x.stop();
            x.instrument = None;
            x.a.m.gain.store(35, Relaxed);
            x.a.m.mode.store(1, Relaxed);
            x.a.m.hold.store(0, Relaxed);
            Ok(())
        }
        "mode" if b <= 1 => {
            x.a.m.mode.store(b.into(), Relaxed);
            Ok(())
        }
        "mode" => Err("无效的演奏模式".into()),
        "hold" => {
            x.a.m.hold.store(b.min(3000).into(), Relaxed);
            Ok(())
        }
        "gain" => {
            x.a.m.gain.store(b.min(100).into(), Relaxed);
            Ok(())
        }
        "panic" => {
            if bus.state.load(Relaxed) == 2 {
                x.finish()
            }
            x.cut();
            Ok(())
        }
        _ => Ok(()),
    };
    if let Err(e) = res {
        x.error = e
    }
    let mut visuals = Vec::new();
    for _ in 0..512 {
        if let Some(ev) = x.a.visual.pop() {
            visuals.push(ev)
        } else {
            break;
        }
    }
    let m = &x.a.m;
    Ok(Status {
        inputs: x.inputs.clone(),
        outputs: x.outputs.clone(),
        input: x.name.clone(),
        output: x.output.clone(),
        default_device: if op == "rate" {
            rate_for(&name).map(|h| h.to_string()).unwrap_or_default()
        } else if op == "init" {
            default()
        } else {
            String::new()
        },
        hz: x.hz,
        block: x.block,
        frames: m.frames.load(Relaxed),
        loaded: x.stream.is_some(),
        default_patch: std::path::Path::new(FILE).is_file(),
        live: m.running.load(Relaxed) != 0,

        legato: m.mode.load(Relaxed) == 1,
        hold: m.hold.load(Relaxed),
        name: x
            .instrument
            .as_deref()
            .and_then(|f| std::path::Path::new(f).file_name())
            .map(|n| n.to_string_lossy().into_owned()),
        gain: m.gain.load(Relaxed),
        peak: m.peak.load(Relaxed),
        pedal: m.pedal.load(Relaxed) >= 64,
        pending: m.pending.load(Relaxed),
        key: m.key.load(Relaxed),
        velocity: m.vel.load(Relaxed),
        shaped: m.shaped.load(Relaxed),
        low: m.down[0].load(Relaxed).to_string(),
        high: m.down[1].load(Relaxed).to_string(),
        visuals,
        error: x.error.clone(),
        errors: m.errors.load(Relaxed),
        lost: m.lost.load(Relaxed),
        transport: bus.state.load(Relaxed),
        position: bus.frames.load(Relaxed),
        length: bus.total.load(Relaxed),
        gaps: bus.gaps.load(Relaxed),
        selected: x.deck.selected.clone(),
        takes: matches!(op.as_str(), "init" | "finish" | "takes" | "stop")
            .then(|| x.deck.names.clone()),
    })
}
fn main() {
    let dir = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    std::env::set_current_dir(dir).unwrap();
    let mut x = Studio::default();
    x.a.m.voiced.store(1, Relaxed);
    x.a.m.expression.store(7, Relaxed);
    x.a.m.monitor.store(3, Relaxed);
    x.scan();
    x.deck.scan();
    let s = Arc::new(Mutex::new(x));
    let weak = Arc::downgrade(&s);
    std::thread::spawn(move || {
        while let Some(s) = weak.upgrade() {
            if let Ok(mut x) = s.lock() {
                x.scan();
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    tauri::Builder::default()
        .manage(s)
        .invoke_handler(tauri::generate_handler![action, pick_sfz])
        .on_window_event(|w, e| {
            // USB MIDI is independent of keyboard focus. Keep listening for note-offs.
            if matches!(e, tauri::WindowEvent::CloseRequested { .. }) {
                if let Ok(mut x) = w.state::<Shared>().lock() {
                    x.disconnect();
                    x.stop()
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("Tauri");
}

#[cfg(test)]
mod import_tests {
    use super::*;
    #[test]
    fn import_and_restore() {
        let dir = std::env::var("PIANO_FIXTURE").unwrap();
        std::env::set_current_dir(&dir).unwrap();
        let mut studio = Studio::default();
        let f =
            std::path::Path::new(&dir).join(format!("测试音色-单键-{}.sfz", std::process::id()));
        let src = std::fs::read_to_string(FILE).unwrap();
        let line = src.lines().find(|l| l.contains("key=60 ")).unwrap();
        let mut file = std::fs::File::create_new(&f).unwrap();
        use std::io::Write;
        file.write_all(line.as_bytes()).unwrap();
        drop(file);
        let path = f.to_str().unwrap().to_string();
        studio
            .replace_instrument(Some(path.clone()), 48000)
            .unwrap();
        assert_eq!(studio.instrument.as_ref(), Some(&path));
        let mut synth = Synth::load(48000, &path).unwrap();
        synth.event(9, 60, 92);
        let mut peak = 0f32;
        for _ in 0..36 {
            let mut x = [0.; 256];
            synth.render(&mut x, &mut [0.; 256]);
            peak = x.iter().fold(peak, |p, a| p.max(a.abs()));
        }
        assert!(peak > 0.001);
        assert!(studio
            .replace_instrument(Some("missing.wav".into()), 48000)
            .is_err());
        assert_eq!(studio.instrument.as_ref(), Some(&path));
        studio.replace_instrument(None, 48000).unwrap();
        assert!(studio.instrument.is_none());
    }
}
