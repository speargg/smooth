//! One bounded, local timeline per receiver. Only the scan thread touches the disk.
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
pub type Point = (u64, u8, bool);
const RETENTION: u64 = 30 * 86400;
static SERIES: LazyLock<Mutex<HashMap<String, Vec<Point>>>> = LazyLock::new(Default::default);
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
pub fn points(id: &str) -> Vec<Point> {
    SERIES.lock().unwrap().get(id).cloned().unwrap_or_default()
}
fn append(v: &mut Vec<Point>, point: Point) -> bool {
    let (t, p, c) = point;
    v.retain(|a| a.0 <= t && t - a.0 <= RETENTION);
    if let Some(&(last, q, d)) = v.last() {
        if t - last < 900 && p == q && c == d {
            return false;
        }
        if t - last < 60 {
            v.pop();
        }
    }
    v.push(point);
    true
}
pub(crate) fn record(id: &str, p: u8, charging: bool) {
    use std::fmt::Write;
    let dir = crate::startup::directory().join("Charge");
    let hash = id.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(1099511628211));
    let path = dir.join(format!("{hash:016x}.txt"));
    let load = !SERIES.lock().unwrap().contains_key(id);
    if load {
        let mut v = vec![];
        if let Ok(data) = std::fs::read_to_string(&path) {
            for row in data.lines().take((RETENTION / 60 + 2) as usize) {
                let mut cols = row.split_whitespace();
                if let (Some(t), Some(p @ 0..=100), Some(c)) = (cols.next().and_then(|s| s.parse().ok()), cols.next().and_then(|s| s.parse().ok()), cols.next().and_then(|s| s.parse().ok())) {
                    if v.last().is_none_or(|a: &Point| a.0 < t) {
                        v.push((t, p, c))
                    }
                }
            }
        }
        SERIES.lock().unwrap().insert(id.into(), v);
    }
    let mut all = SERIES.lock().unwrap();
    let v = all.get_mut(id).unwrap();
    if !append(v, (now(), p, charging)) {
        return;
    }
    let copy = v.clone();
    drop(all);
    let mut data = String::new();
    for (t, p, c) in copy {
        let _ = writeln!(data, "{t} {p} {c}");
    }
    let _ = crate::support::atomic_write(&path, data.as_bytes());
}
pub fn hours(id: &str) -> Option<u64> {
    SERIES.lock().unwrap().get(id).and_then(|v| estimate(v))
}
fn estimate(v: &[Point]) -> Option<u64> {
    let &(end, p, false) = v.last()? else { return None };
    let (mut t, mut q) = (end, p);
    for &(at, level, charging) in v.iter().rev().skip(1) {
        if charging || level < q || t - at > 1800 || end - at > 86400 {
            break;
        }
        (t, q) = (at, level);
    }
    if end - t < 1800 || q - p < 3 || p == 0 {
        return None;
    }
    Some((((end - t) as f64 * p as f64) / (3600. * (q - p) as f64)).round().max(1.) as u64)
}
#[test]
fn discharge_only() {
    let mut v = vec![(0, 80, false), (900, 78, false), (1800, 76, false)];
    assert_eq!(estimate(&v), Some(10));
    assert!(!append(&mut v, (1860, 76, false)));
    append(&mut v, (2000, 81, true));
    assert_eq!(estimate(&v), None);
    append(&mut v, (RETENTION + 3000, 70, false));
    assert_eq!(v.len(), 1);
    assert_eq!(estimate(&v), None);
}
