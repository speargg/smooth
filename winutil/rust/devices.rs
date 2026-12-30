//! One scan at a time. Coalesce hotplug and manual refresh requests while USB is busy.
use std::{
    sync::{
        mpsc::{sync_channel, RecvTimeoutError, SyncSender},
        Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END};

use std::sync::atomic::{AtomicU8, Ordering};
// A sleeping worker owns no handles to receivers. The UI, alerts and
// Smooth's island each hold an independent reason for live readings.
static DEMAND: AtomicU8 = AtomicU8::new(0);
pub fn demand(reason: u8, active: bool) {
    let previous = if active { DEMAND.fetch_or(reason, Ordering::Relaxed) } else { DEMAND.fetch_and(!reason, Ordering::Relaxed) };
    if (previous == 0 && active) || (!active && previous == reason) {
        winutil_monitor_refresh()
    }
}
static MONITOR: Mutex<Option<(SyncSender<()>, JoinHandle<()>)>> = Mutex::new(None);

#[no_mangle]
pub extern "C" fn winutil_monitor_start(scan: extern "C" fn()) {
    let mut slot = MONITOR.lock().unwrap();
    if slot.is_some() {
        return;
    }
    let (tx, rx) = sync_channel(1);
    let worker = thread::Builder::new().name("Device scan".into()).stack_size(1024 * 1024).spawn(move || {
        let background = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) != 0 };
        loop {
            if DEMAND.load(Ordering::Relaxed) == 0 {
                if rx.recv().is_err() {
                    break;
                }
                continue;
            }
            scan();
            if let Err(RecvTimeoutError::Disconnected) = rx.recv_timeout(Duration::from_secs(60)) {
                break;
            }
        }
        if background {
            unsafe {
                SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
            }
        }
    });
    if let Ok(handle) = worker {
        *slot = Some((tx, handle))
    }
}

#[no_mangle]
pub extern "C" fn winutil_monitor_refresh() {
    if let Some((tx, _)) = MONITOR.lock().unwrap().as_ref() {
        let _ = tx.try_send(());
    }
}

#[no_mangle]
pub extern "C" fn winutil_monitor_stop() {
    let worker = MONITOR.lock().unwrap().take();
    if let Some((tx, handle)) = worker {
        drop(tx);
        let _ = handle.join();
    }
}

#[test]
fn refresh_and_stop() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    extern "C" fn scan() {
        CALLS.fetch_add(1, Ordering::SeqCst);
    }
    demand(1, true);
    winutil_monitor_start(scan);
    winutil_monitor_refresh();
    winutil_monitor_stop();
    winutil_monitor_stop();
    demand(1, false);
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
}
#[path = "battery.rs"]
pub(crate) mod battery;
