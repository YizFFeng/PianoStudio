#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub us: u64,
    pub time: std::time::Instant,
    pub kind: u8,
    pub key: u8,
    pub value: u8,
}
pub fn parse(us: u64, m: &[u8]) -> Option<Event> {
    let &[s, k, v] = m else { return None };
    if k > 127 || v > 127 {
        return None;
    }
    let kind = match s >> 4 {
        9 if v > 0 => 9,
        8 | 9 => 8,
        11 if matches!(k, 64 | 120 | 123) => 11,
        _ => return None,
    };
    Some(Event {
        us,
        time: std::time::Instant::now(),
        kind,
        key: k,
        value: v,
    })
}
