use std::io;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, SHGetKnownFolderPath, KF_FLAG_CREATE, KF_FLAG_DONT_VERIFY,
};

pub struct Paths {
    pub data: PathBuf,
    pub webview: PathBuf,
    pub key: PathBuf,
    pub window: PathBuf,
    pub theme: PathBuf,
}

impl Paths {
    pub fn locate() -> io::Result<Paths> {
        let root = local_app_data()?.join("Orbit");
        std::fs::create_dir_all(&root)?;
        Ok(Paths {
            data: root.join("Data"),
            webview: root.join("WebView"),
            key: root.join("data.key"),
            window: root.join("window"),
            theme: root.join("theme"),
        })
    }

    pub fn erase(&self) -> io::Result<()> {
        remove_dir(&self.data)?;
        remove_dir(&self.webview)?;
        remove_file(&self.key)?;
        remove_file(&self.window)?;
        remove_file(&self.theme)
    }
}

fn local_app_data() -> io::Result<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(
            &FOLDERID_LocalAppData,
            KF_FLAG_CREATE | KF_FLAG_DONT_VERIFY,
            None,
        )
        .map_err(io::Error::other)?;
        let path = raw.to_string();
        CoTaskMemFree(Some(raw.0 as *const _));
        path.map(PathBuf::from).map_err(io::Error::other)
    }
}

fn remove_dir(path: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn remove_file(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
