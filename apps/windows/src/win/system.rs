use orbit::keyfile::Protector;
use orbit::names;
use std::io;
use std::time::Duration;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, GlobalFree, LocalFree, ERROR_ALREADY_EXISTS, HANDLE, HLOCAL, HWND,
};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOWNORMAL,
};

pub const WINDOW_CLASS: PCWSTR = w!("io.drypeng.orbit.window");
pub const LIGHT: (u8, u8, u8) = (0xf4, 0xf5, 0xf6);
pub const DARK: (u8, u8, u8) = (0x0e, 0x0f, 0x11);
const ENTROPY: &[u8] = b"io.drypeng.orbit data key";

pub struct Instance(HANDLE);

impl Instance {
    pub fn claim() -> Option<Instance> {
        unsafe {
            match CreateMutexW(None, false, w!("Local\\io.drypeng.orbit")) {
                Ok(handle) if GetLastError() == ERROR_ALREADY_EXISTS => {
                    let _ = CloseHandle(handle);
                    None
                }
                Ok(handle) => Some(Instance(handle)),
                Err(_) => Some(Instance(HANDLE::default())),
            }
        }
    }

    pub fn activate_running() {
        for _ in 0..50 {
            unsafe {
                if let Ok(hwnd) = FindWindowW(WINDOW_CLASS, PCWSTR::null()) {
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    }
                    let _ = SetForegroundWindow(hwnd);
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

pub struct Dpapi;

impl Dpapi {
    fn run(input: &[u8], protect: bool) -> io::Result<Vec<u8>> {
        let blob = CRYPT_INTEGER_BLOB {
            cbData: input.len() as u32,
            pbData: input.as_ptr() as *mut u8,
        };
        let entropy = CRYPT_INTEGER_BLOB {
            cbData: ENTROPY.len() as u32,
            pbData: ENTROPY.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB::default();
        unsafe {
            if protect {
                CryptProtectData(
                    &blob,
                    w!("Orbit"),
                    Some(&entropy),
                    None,
                    None,
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            } else {
                CryptUnprotectData(
                    &blob,
                    None,
                    Some(&entropy),
                    None,
                    None,
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            }
            .map_err(io::Error::other)?;
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            if !protect {
                std::ptr::write_bytes(out.pbData, 0, out.cbData as usize);
            }
            let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
            Ok(bytes)
        }
    }
}

impl Protector for Dpapi {
    fn protect(&self, plain: &[u8]) -> io::Result<Vec<u8>> {
        Dpapi::run(plain, true)
    }

    fn unprotect(&self, sealed: &[u8]) -> io::Result<Vec<u8>> {
        Dpapi::run(sealed, false)
    }
}

pub fn open_url(url: &str) {
    let Some(url) = orbit::policy::external(url) else {
        return;
    };
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(url),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn copy_text(hwnd: HWND, text: &str) -> bool {
    let wide: Vec<u16> = names::crlf(text)
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(Some(hwnd)).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if !opened {
            return false;
        }
        let done = (|| -> windows::core::Result<()> {
            EmptyClipboard()?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
            let target = GlobalLock(memory) as *mut u16;
            if target.is_null() {
                let _ = GlobalFree(Some(memory));
                return Err(windows::core::Error::from_thread());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
            let _ = GlobalUnlock(memory);
            if let Err(e) = SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0))) {
                let _ = GlobalFree(Some(memory));
                return Err(e);
            }
            Ok(())
        })()
        .is_ok();
        let _ = CloseClipboard();
        done
    }
}

pub fn dark_now() -> bool {
    let mut value = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    read.is_ok() && value == 0
}

pub fn background(dark: bool) -> (u8, u8, u8) {
    if dark {
        DARK
    } else {
        LIGHT
    }
}

pub fn colorref(dark: bool) -> u32 {
    let (r, g, b) = background(dark);
    u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16
}
