use std::ffi::{c_void, CStr, CString};
type Ptr = *mut c_void;
extern "C" {
    fn ps_init(hz: i32) -> Ptr;
    fn ps_load(p: Ptr, f: *const i8, text: *const i8) -> i32;
    fn ps_info(p: Ptr) -> *const i8;
    fn ps_event(p: Ptr, op: i32, k: i32, v: i32);
    fn ps_render(p: Ptr, l: *mut f32, r: *mut f32, n: i32);
    fn ps_free(p: Ptr);
}
pub trait AudioEngine: Sized {
    fn load(hz: u32, file: &str) -> Result<Self, String>;
    fn event(&mut self, op: u8, k: u8, v: u8);
    fn render(&mut self, l: &mut [f32], r: &mut [f32]);
    fn silence(&mut self) {
        for k in [64, 123, 120] {
            self.event(11, k, 0)
        }
        self.event(0, 0, 0)
    }
}
pub struct Synth(pub(crate) Ptr, pub String, pub bool);
// Exclusive ownership moves to the CPAL callback. No shared mutable access.
unsafe impl Send for Synth {}
impl AudioEngine for Synth {
    fn load(hz: u32, file: &str) -> Result<Self, String> {
        let path = CString::new(file).map_err(|e| e.to_string())?;
        unsafe {
            let p = ps_init(hz as i32);
            if p.is_null() {
                return Err("sfizz init failed".into());
            }
            let mut s = Self(p, String::new(), file == FILE);
            let source = if file == FILE {
                None
            } else {
                let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
                Some(CString::new(bytes).map_err(|_| "SFZ 文件编码不支持，请使用 UTF-8")?)
            };
            let ok = ps_load(
                p,
                path.as_ptr(),
                source.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            );
            s.1 = CStr::from_ptr(ps_info(p)).to_string_lossy().into_owned();
            if ok == 0 {
                return Err(s.1.clone());
            }
            Ok(s)
        }
    }
    fn event(&mut self, op: u8, k: u8, v: u8) {
        unsafe { ps_event(self.0, op.into(), k.into(), v.into()) }
    }
    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        assert!(l.len() == r.len() && l.len() <= 1024);
        unsafe { ps_render(self.0, l.as_mut_ptr(), r.as_mut_ptr(), l.len() as i32) }
    }
}
impl Drop for Synth {
    fn drop(&mut self) {
        unsafe { ps_free(self.0) }
    }
}
pub const FILE: &str = "Play.sfz";
