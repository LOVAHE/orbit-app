mod dialog;
mod paths;
mod system;
mod tasks;
mod view;
mod window;

use orbit::keyfile::{self, DataKey};
use orbit::secret;
use paths::Paths;
use windows::core::w;
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;

const RUNTIME_PAGE: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

pub fn run() -> i32 {
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(w!("io.drypeng.orbit"));
    }
    let Some(_instance) = system::Instance::claim() else {
        system::Instance::activate_running();
        return 0;
    };
    if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_err() {
        return 1;
    }
    let code = start();
    unsafe { CoUninitialize() };
    code
}

fn start() -> i32 {
    let paths = match Paths::locate() {
        Ok(paths) => paths,
        Err(e) => {
            dialog::error(
                None,
                "Orbit couldn't start",
                &format!("The folder for Orbit's data could not be created.\n\n{e}"),
            );
            return 1;
        }
    };
    if !view::runtime_installed() {
        if dialog::missing_runtime() {
            system::open_url(RUNTIME_PAGE);
        }
        return 1;
    }
    let Some(data_key) = unlock(&paths) else {
        return 0;
    };
    let launch = {
        let data_dir = paths.data.clone();
        move || {
            let token = secret::token();
            let config = orbit_local::Config {
                data_dir: data_dir.clone(),
                data_key,
                token: token.clone(),
                ui_dir: None,
                version: env!("CARGO_PKG_VERSION").to_string(),
                platform: "windows".to_string(),
            };
            orbit_local::start(config).map(|port| (port, token))
        }
    };
    let (port, token) = match launch() {
        Ok(started) => started,
        Err(e) => {
            dialog::error(None, "Orbit couldn't start", &e);
            return 1;
        }
    };
    let code = window::run(&paths, port, token, Box::new(launch));
    orbit_local::stop();
    code
}

fn unlock(paths: &Paths) -> Option<[u8; 32]> {
    loop {
        match keyfile::load_or_create(
            &paths.key,
            keyfile::has_data(&paths.data),
            &system::Dpapi,
            secret::random32,
        ) {
            Ok(DataKey::Ready(key)) => return Some(key),
            Ok(DataKey::Lost) => {
                if !dialog::start_over() {
                    return None;
                }
                if let Err(e) = paths.erase() {
                    dialog::error(None, "Orbit couldn't erase its data", &e.to_string());
                    return None;
                }
            }
            Err(e) => {
                dialog::error(
                    None,
                    "Orbit couldn't start",
                    &format!("The data key could not be stored.\n\n{e}"),
                );
                return None;
            }
        }
    }
}
