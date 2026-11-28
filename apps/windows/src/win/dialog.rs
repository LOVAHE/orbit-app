use orbit::names;
use std::path::PathBuf;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Controls::{
    TaskDialogIndirect, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TASKDIALOG_BUTTON,
    TASKDIALOG_COMMON_BUTTON_FLAGS, TDCBF_CLOSE_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION,
    TDF_POSITION_RELATIVE_TO_WINDOW, TDF_SIZE_TO_CONTENT, TD_ERROR_ICON, TD_WARNING_ICON,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileSaveDialog, IFileSaveDialog, FOS_FORCEFILESYSTEM, FOS_NOREADONLYRETURN,
    FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH,
};

const START_OVER: i32 = 1000;
const QUIT: i32 = 1001;
const DOWNLOAD: i32 = 1002;

struct Choice<'a> {
    owner: Option<HWND>,
    icon: PCWSTR,
    instruction: &'a str,
    content: &'a str,
    buttons: &'a [(i32, &'a str)],
    common: TASKDIALOG_COMMON_BUTTON_FLAGS,
    default: i32,
}

fn show(choice: Choice) -> i32 {
    let title = HSTRING::from("Orbit");
    let instruction = HSTRING::from(choice.instruction);
    let content = HSTRING::from(choice.content);
    let labels: Vec<HSTRING> = choice
        .buttons
        .iter()
        .map(|(_, label)| HSTRING::from(*label))
        .collect();
    let buttons: Vec<TASKDIALOG_BUTTON> = choice
        .buttons
        .iter()
        .zip(&labels)
        .map(|((id, _), label)| TASKDIALOG_BUTTON {
            nButtonID: *id,
            pszButtonText: PCWSTR(label.as_ptr()),
        })
        .collect();
    let mut flags = TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT;
    if choice.owner.is_some() {
        flags |= TDF_POSITION_RELATIVE_TO_WINDOW;
    }
    let config = TASKDIALOGCONFIG {
        cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: choice.owner.unwrap_or_default(),
        dwFlags: flags,
        dwCommonButtons: choice.common,
        pszWindowTitle: PCWSTR(title.as_ptr()),
        Anonymous1: TASKDIALOGCONFIG_0 {
            pszMainIcon: choice.icon,
        },
        pszMainInstruction: PCWSTR(instruction.as_ptr()),
        pszContent: PCWSTR(content.as_ptr()),
        cButtons: buttons.len() as u32,
        pButtons: if buttons.is_empty() {
            std::ptr::null()
        } else {
            buttons.as_ptr()
        },
        nDefaultButton: choice.default,
        ..Default::default()
    };
    let mut pressed = 0i32;
    match unsafe { TaskDialogIndirect(&config, Some(&mut pressed), None, None) } {
        Ok(()) => pressed,
        Err(_) => 0,
    }
}

pub fn error(owner: Option<HWND>, instruction: &str, content: &str) {
    show(Choice {
        owner,
        icon: TD_ERROR_ICON,
        instruction,
        content,
        buttons: &[],
        common: TDCBF_CLOSE_BUTTON,
        default: 0,
    });
}

pub fn missing_runtime() -> bool {
    show(Choice {
        owner: None,
        icon: TD_ERROR_ICON,
        instruction: "Orbit needs the Microsoft Edge WebView2 Runtime",
        content: "The WebView2 Runtime is part of Windows 11 and comes with Microsoft Edge on Windows 10, but it is missing on this PC. Download it from Microsoft, install it, then open Orbit again.",
        buttons: &[(DOWNLOAD, "Download"), (QUIT, "Quit")],
        common: TASKDIALOG_COMMON_BUTTON_FLAGS(0),
        default: DOWNLOAD,
    }) == DOWNLOAD
}

pub fn start_over() -> bool {
    show(Choice {
        owner: None,
        icon: TD_WARNING_ICON,
        instruction: "Orbit can't open its data",
        content: "The key that protects Orbit's data on this PC is missing or can no longer be read by this Windows account. This can happen after the account's password was reset, or when the data was copied from another PC.\n\nStart over erases Orbit's servers, sign-ins and settings on this PC.",
        buttons: &[(START_OVER, "Start over"), (QUIT, "Quit")],
        common: TASKDIALOG_COMMON_BUTTON_FLAGS(0),
        default: QUIT,
    }) == START_OVER
}

pub fn save_path(owner: HWND, name: &str) -> windows::core::Result<Option<PathBuf>> {
    let name = names::file_name(name);
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()?;
        dialog.SetOptions(
            options
                | FOS_OVERWRITEPROMPT
                | FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST
                | FOS_NOREADONLYRETURN,
        )?;
        let extension = names::extension(&name);
        let all_label = HSTRING::from("All files");
        let all_spec = HSTRING::from("*.*");
        let (own_label, own_spec) = match &extension {
            Some(ext) => (
                HSTRING::from(format!("{} file", ext.to_uppercase())),
                HSTRING::from(format!("*.{ext}")),
            ),
            None => (HSTRING::new(), HSTRING::new()),
        };
        let mut filters = Vec::new();
        if extension.is_some() {
            filters.push(COMDLG_FILTERSPEC {
                pszName: PCWSTR(own_label.as_ptr()),
                pszSpec: PCWSTR(own_spec.as_ptr()),
            });
        }
        filters.push(COMDLG_FILTERSPEC {
            pszName: PCWSTR(all_label.as_ptr()),
            pszSpec: PCWSTR(all_spec.as_ptr()),
        });
        dialog.SetFileTypes(&filters)?;
        if let Some(ext) = &extension {
            dialog.SetDefaultExtension(&HSTRING::from(ext.as_str()))?;
        }
        dialog.SetFileName(&HSTRING::from(name.as_str()))?;
        if dialog.Show(Some(owner)).is_err() {
            return Ok(None);
        }
        let item = dialog.GetResult()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = raw.to_string();
        windows::Win32::System::Com::CoTaskMemFree(Some(raw.0 as *const _));
        Ok(path.ok().map(PathBuf::from))
    }
}
