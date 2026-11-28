use orbit::bridge::Message;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_TASKS: u32 = WM_APP + 1;

pub enum Task {
    Bridge(Message),
    Browser(String),
    Back,
    DevTools,
    SaveFailed(String),
    Fatal(String),
    Relaunch,
}

static QUEUE: Mutex<VecDeque<Task>> = Mutex::new(VecDeque::new());
static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn attach(hwnd: HWND) {
    WINDOW.store(hwnd.0 as isize, Ordering::SeqCst);
}

pub fn detach() {
    WINDOW.store(0, Ordering::SeqCst);
}

pub fn post(task: Task) {
    QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(task);
    let hwnd = WINDOW.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_TASKS, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn next() -> Option<Task> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).pop_front()
}
