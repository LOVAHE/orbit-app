use super::paths::Paths;
use super::tasks::{self, Task, WM_TASKS};
use super::{dialog, system, view};
use orbit::bridge::{self, Message};
use orbit::placement::Placement;
use orbit::policy::{Origin, Policy};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Controller, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
};
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, FillRect, InvalidateRect, UpdateWindow, HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

const MIN_WIDTH: i32 = 420;
const MIN_HEIGHT: i32 = 600;
const START_WIDTH: i32 = 1180;
const START_HEIGHT: i32 = 800;
const WTS_SESSION_UNLOCK: usize = 0x8;
const DWMWA_USE_IMMERSIVE_DARK_MODE_OLD: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(19);

pub struct Shell {
    pub hwnd: HWND,
    token: RefCell<String>,
    relaunch: Box<dyn Fn() -> Result<(u16, String), String>>,
    parked: Cell<bool>,
    pub policy: RefCell<Policy>,
    pub controller: RefCell<Option<ICoreWebView2Controller>>,
    pub webview: RefCell<Option<ICoreWebView2>>,
    dark: Cell<Option<bool>>,
    placement: PathBuf,
    theme: PathBuf,
}

impl Shell {
    pub fn origin(&self) -> Origin {
        self.policy.borrow().origin().clone()
    }

    pub fn parked(&self) -> bool {
        self.parked.get()
    }

    pub fn enter_url(&self) -> String {
        self.origin().enter_url(&self.token.borrow())
    }

    pub fn dark(&self) -> bool {
        self.dark.get().unwrap_or(false)
    }

    pub fn apply_theme(&self, dark: bool) {
        if self.dark.get() == Some(dark) {
            return;
        }
        let changed = self.dark.get().is_some();
        self.dark.set(Some(dark));
        unsafe {
            let value = BOOL::from(dark);
            let size = std::mem::size_of::<BOOL>() as u32;
            if DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &value as *const _ as *const _,
                size,
            )
            .is_err()
            {
                let _ = DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE_OLD,
                    &value as *const _ as *const _,
                    size,
                );
            }
            let caption = COLORREF(system::colorref(dark));
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_CAPTION_COLOR,
                &caption as *const _ as *const _,
                std::mem::size_of::<COLORREF>() as u32,
            );
            if changed {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            let _ = InvalidateRect(Some(self.hwnd), None, true);
        }
        if let Some(controller) = self.controller.borrow().as_ref() {
            view::set_background(controller, dark);
        }
    }

    pub fn fit(&self) {
        if let Some(controller) = self.controller.borrow().as_ref() {
            let mut rect = RECT::default();
            unsafe {
                let _ = GetClientRect(self.hwnd, &mut rect);
                let _ = controller.SetBounds(rect);
            }
        }
    }

    pub fn script(&self, source: &str) {
        if let Some(webview) = self.webview.borrow().as_ref() {
            view::execute(webview, source);
        }
    }

    fn save_placement(&self) {
        let mut placement = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        if unsafe { GetWindowPlacement(self.hwnd, &mut placement) }.is_err() {
            return;
        }
        let r = placement.rcNormalPosition;
        let maximized = placement.showCmd == SW_SHOWMAXIMIZED.0 as u32
            || (placement.showCmd == SW_SHOWMINIMIZED.0 as u32
                && placement.flags.contains(WPF_RESTORETOMAXIMIZED));
        let saved = Placement {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
            maximized,
        };
        let _ = std::fs::write(&self.placement, saved.format());
    }

    fn restore_placement(&self) -> bool {
        let Some(saved) = std::fs::read_to_string(&self.placement)
            .ok()
            .and_then(|t| Placement::parse(&t))
        else {
            return false;
        };
        let placement = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            showCmd: if saved.maximized {
                SW_SHOWMAXIMIZED.0 as u32
            } else {
                SW_SHOWNORMAL.0 as u32
            },
            rcNormalPosition: RECT {
                left: saved.left,
                top: saved.top,
                right: saved.right,
                bottom: saved.bottom,
            },
            ..Default::default()
        };
        unsafe { SetWindowPlacement(self.hwnd, &placement) }.is_ok()
    }

    fn resume(&self) {
        if self.parked.get() {
            return;
        }
        if orbit_local::resume().is_ok() {
            self.script(bridge::RESUME);
        } else {
            self.restart();
        }
    }

    fn restart(&self) {
        let webview = self.webview.borrow().clone();
        let Some(webview) = webview else {
            self.relaunch_core();
            return;
        };
        self.parked.set(true);
        if unsafe { webview.Navigate(w!("about:blank")) }.is_err() {
            orbit_local::stop();
            tasks::post(Task::Fatal(
                "The connection to Orbit's core was lost. Open Orbit again to continue.".into(),
            ));
        }
    }

    fn relaunch_core(&self) {
        self.parked.set(false);
        orbit_local::stop();
        match (self.relaunch)() {
            Ok((port, token)) => {
                *self.policy.borrow_mut() = Policy::new(Origin::local(port));
                *self.token.borrow_mut() = token;
                if let Some(webview) = self.webview.borrow().as_ref() {
                    unsafe {
                        let _ = webview.Navigate(&HSTRING::from(self.enter_url().as_str()));
                    }
                }
            }
            Err(e) => tasks::post(Task::Fatal(e)),
        }
    }

    fn handle(&self, task: Task) {
        match task {
            Task::Bridge(Message::Save { id, name }) => self.save(id, name),
            Task::Bridge(Message::Copy { text }) => {
                system::copy_text(self.hwnd, &text);
            }
            Task::Bridge(Message::Open { url }) => {
                let target = self.policy.borrow().open(&url);
                if let Some(url) = target {
                    system::open_url(&url);
                }
            }
            Task::Bridge(Message::Theme { dark }) => {
                self.apply_theme(dark);
                let _ = std::fs::write(&self.theme, if dark { "dark" } else { "light" });
            }
            Task::Browser(url) => system::open_url(&url),
            Task::Back => self.script(bridge::BACK),
            Task::DevTools => {
                if let Some(webview) = self.webview.borrow().as_ref() {
                    unsafe {
                        let _ = webview.OpenDevToolsWindow();
                    }
                }
            }
            Task::SaveFailed(reason) => {
                dialog::error(Some(self.hwnd), "The file couldn't be saved", &reason)
            }
            Task::Relaunch => {
                if self.parked.get() {
                    self.relaunch_core();
                }
            }
            Task::Fatal(reason) => {
                dialog::error(Some(self.hwnd), "Orbit stopped", &reason);
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
        }
    }

    fn save(&self, id: String, name: String) {
        let path = match dialog::save_path(self.hwnd, &name) {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(e) => {
                dialog::error(Some(self.hwnd), "The file couldn't be saved", &e.message());
                return;
            }
        };
        let port = self.origin().port();
        let token = self.token.borrow().clone();
        std::thread::spawn(move || {
            let result = std::fs::File::create(&path).and_then(|file| {
                let mut writer = std::io::BufWriter::new(file);
                orbit::fetch::get_blob(port, &token, &id, &mut writer)?;
                std::io::Write::flush(&mut writer)?;
                writer.into_inner().map_err(|e| e.into_error())?.sync_all()
            });
            if let Err(e) = result {
                let _ = std::fs::remove_file(&path);
                tasks::post(Task::SaveFailed(e.to_string()));
            }
        });
    }
}

thread_local! {
    static SHELL: RefCell<Option<Rc<Shell>>> = const { RefCell::new(None) };
}

fn shell() -> Option<Rc<Shell>> {
    SHELL.with(|s| s.borrow().clone())
}

pub fn run(
    paths: &Paths,
    port: u16,
    token: String,
    relaunch: Box<dyn Fn() -> Result<(u16, String), String>>,
) -> i32 {
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return 1;
        };
        let instance = module.into();
        let icon = |size: SYSTEM_METRICS_INDEX| {
            LoadImageW(
                Some(instance),
                PCWSTR(1 as _),
                IMAGE_ICON,
                GetSystemMetrics(size),
                GetSystemMetrics(size),
                LR_DEFAULTCOLOR,
            )
            .map(|h| HICON(h.0))
            .unwrap_or_default()
        };
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hIcon: icon(SM_CXICON),
            hIconSm: icon(SM_CXSMICON),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: system::WINDOW_CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return 1;
        }
        let dpi = GetDpiForSystem();
        let scale = |v: i32| v * dpi as i32 / 96;
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            system::WINDOW_CLASS,
            w!("Orbit"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            scale(START_WIDTH),
            scale(START_HEIGHT),
            None,
            None,
            Some(instance),
            None,
        ) else {
            return 1;
        };
        let shell = Rc::new(Shell {
            hwnd,
            token: RefCell::new(token),
            relaunch,
            parked: Cell::new(false),
            policy: RefCell::new(Policy::new(Origin::local(port))),
            controller: RefCell::new(None),
            webview: RefCell::new(None),
            dark: Cell::new(None),
            placement: paths.window.clone(),
            theme: paths.theme.clone(),
        });
        SHELL.with(|s| *s.borrow_mut() = Some(shell.clone()));
        tasks::attach(hwnd);
        shell.apply_theme(remembered_theme(&paths.theme).unwrap_or_else(system::dark_now));
        if !shell.restore_placement() {
            let _ = ShowWindow(hwnd, SW_SHOWDEFAULT);
        }
        let _ = UpdateWindow(hwnd);
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        if let Err(e) = view::create(shell.clone(), &paths.webview) {
            dialog::error(Some(hwnd), "Orbit couldn't start", &e.message());
            let _ = DestroyWindow(hwnd);
        }
        drop(shell);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        tasks::detach();
        SHELL.with(|s| s.borrow_mut().take());
        message.wParam.0 as i32
    }
}

fn remembered_theme(path: &std::path::Path) -> Option<bool> {
    match std::fs::read_to_string(path).ok()?.trim() {
        "dark" => Some(true),
        "light" => Some(false),
        _ => None,
    }
}

fn min_track(hwnd: HWND) -> (i32, i32) {
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: MIN_WIDTH * dpi as i32 / 96,
            bottom: MIN_HEIGHT * dpi as i32 / 96,
        };
        let style = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32);
        let ex = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
        let _ = AdjustWindowRectExForDpi(&mut rect, style, false, ex, dpi);
        (rect.right - rect.left, rect.bottom - rect.top)
    }
}

fn paint_background(hwnd: HWND, hdc: HDC, dark: bool) {
    unsafe {
        let mut rect = RECT::default();
        let _ = GetClientRect(hwnd, &mut rect);
        let brush = CreateSolidBrush(COLORREF(system::colorref(dark)));
        FillRect(hdc, &rect, brush);
        let _ = DeleteObject(brush.into());
    }
}

extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let shell = shell().filter(|s| s.hwnd == hwnd);
    unsafe {
        match message {
            WM_TASKS => {
                if let Some(shell) = shell {
                    while let Some(task) = tasks::next() {
                        shell.handle(task);
                    }
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => {
                paint_background(
                    hwnd,
                    HDC(wparam.0 as *mut _),
                    shell.map(|s| s.dark()).unwrap_or_else(system::dark_now),
                );
                LRESULT(1)
            }
            WM_SIZE => {
                if let Some(shell) = shell {
                    if let Some(controller) = shell.controller.borrow().as_ref() {
                        let _ = controller.SetIsVisible(wparam.0 as u32 != SIZE_MINIMIZED);
                    }
                    shell.fit();
                }
                LRESULT(0)
            }
            WM_MOVE | WM_MOVING => {
                if let Some(controller) = shell.as_ref().and_then(|s| s.controller.borrow().clone())
                {
                    let _ = controller.NotifyParentWindowPositionChanged();
                }
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
            WM_GETMINMAXINFO => {
                let info = &mut *(lparam.0 as *mut MINMAXINFO);
                let (width, height) = min_track(hwnd);
                info.ptMinTrackSize.x = width;
                info.ptMinTrackSize.y = height;
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let r = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                LRESULT(0)
            }
            WM_SETFOCUS => {
                if let Some(controller) = shell.as_ref().and_then(|s| s.controller.borrow().clone())
                {
                    let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
                LRESULT(0)
            }
            WM_POWERBROADCAST => {
                if let Some(shell) = shell {
                    if wparam.0 as u32 == PBT_APMRESUMEAUTOMATIC
                        || wparam.0 as u32 == PBT_APMRESUMESUSPEND
                    {
                        shell.resume();
                    }
                }
                LRESULT(1)
            }
            WM_WTSSESSION_CHANGE => {
                if let Some(shell) = shell {
                    if wparam.0 == WTS_SESSION_UNLOCK {
                        shell.resume();
                    }
                }
                LRESULT(0)
            }
            WM_SETTINGCHANGE => {
                if let Some(shell) = shell {
                    if shell.webview.borrow().is_none()
                        && lparam.0 != 0
                        && PCWSTR(lparam.0 as *const u16)
                            .to_string()
                            .is_ok_and(|s| s == "ImmersiveColorSet")
                    {
                        shell.apply_theme(
                            remembered_theme(&shell.theme).unwrap_or_else(system::dark_now),
                        );
                    }
                }
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
            WM_CLOSE => {
                if let Some(shell) = shell {
                    shell.save_placement();
                }
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = WTSUnRegisterSessionNotification(hwnd);
                tasks::detach();
                if let Some(shell) = shell {
                    shell.webview.borrow_mut().take();
                    if let Some(controller) = shell.controller.borrow_mut().take() {
                        let _ = controller.Close();
                    }
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}
