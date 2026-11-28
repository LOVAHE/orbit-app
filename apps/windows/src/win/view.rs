use super::system;
use super::tasks::{self, Task};
use super::window::Shell;
use orbit::bridge;
use orbit::policy::Navigation;
use std::path::Path;
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler,
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    ExecuteScriptCompletedHandler, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler, ProcessFailedEventHandler,
    WebMessageReceivedEventHandler,
};
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{E_POINTER, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_BROWSER_BACK, VK_BROWSER_FORWARD, VK_F12, VK_LEFT, VK_RIGHT,
};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

pub fn runtime_installed() -> bool {
    let mut version = PWSTR::null();
    let found =
        unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) }
            .is_ok();
    if version.is_null() {
        return false;
    }
    !take_pwstr(version).is_empty() && found
}

pub fn set_background(controller: &ICoreWebView2Controller, dark: bool) {
    let (r, g, b) = system::background(dark);
    if let Ok(controller) = controller.cast::<ICoreWebView2Controller2>() {
        unsafe {
            let _ = controller.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                A: 255,
                R: r,
                G: g,
                B: b,
            });
        }
    }
}

pub fn execute(webview: &ICoreWebView2, source: &str) {
    let done = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        let _ = webview.ExecuteScript(&HSTRING::from(source), &done);
    }
}

fn read(get: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> String {
    let mut raw = PWSTR::null();
    match get(&mut raw) {
        Ok(()) if !raw.is_null() => take_pwstr(raw),
        _ => String::new(),
    }
}

fn fatal(reason: impl Into<String>) {
    tasks::post(Task::Fatal(reason.into()));
}

pub fn create(shell: Rc<Shell>, user_data: &Path) -> windows::core::Result<()> {
    std::fs::create_dir_all(user_data).map_err(|e| {
        windows::core::Error::new(
            windows::core::HRESULT::from_win32(e.raw_os_error().unwrap_or(0) as u32),
            e.to_string(),
        )
    })?;
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe {
        options.set_exclusive_user_data_folder_access(true);
        options.set_are_browser_extensions_enabled(false);
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let hwnd = shell.hwnd;
    let environment_done = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |result, environment| {
            if let Err(e) = result {
                fatal(format!(
                    "The web view could not be created.\n\n{}",
                    e.message()
                ));
                return Ok(());
            }
            let Some(environment) = environment else {
                fatal("The web view could not be created.");
                return Ok(());
            };
            let controller_done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                move |result, controller| {
                    let ready = result
                        .and_then(|()| {
                            controller.ok_or_else(|| windows::core::Error::from(E_POINTER))
                        })
                        .and_then(|controller| attach(&shell, controller));
                    if let Err(e) = ready {
                        fatal(format!(
                            "The web view could not be created.\n\n{}",
                            e.message()
                        ));
                    }
                    Ok(())
                },
            ));
            unsafe { environment.CreateCoreWebView2Controller(hwnd, &controller_done) }
        },
    ));
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &HSTRING::from(user_data.as_os_str()),
            &options,
            &environment_done,
        )
    }
}

fn attach(shell: &Rc<Shell>, controller: ICoreWebView2Controller) -> windows::core::Result<()> {
    unsafe {
        set_background(&controller, shell.dark());
        let mut rect = RECT::default();
        let _ = GetClientRect(shell.hwnd, &mut rect);
        controller.SetBounds(rect)?;
        controller.SetIsVisible(true)?;
        let webview = controller.CoreWebView2()?;
        configure(&webview)?;
        let mut token = 0i64;

        webview.add_NavigationStarting(&navigation_handler(shell), &mut token)?;
        webview.add_FrameNavigationStarting(&navigation_handler(shell), &mut token)?;

        let s = shell.clone();
        webview.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                args.SetHandled(true)?;
                if s.parked() {
                    return Ok(());
                }
                let uri = read(|p| args.Uri(p));
                let decision = s.policy.borrow().new_window(&uri);
                if let Navigation::Browser(url) = decision {
                    tasks::post(Task::Browser(url));
                }
                Ok(())
            })),
            &mut token,
        )?;

        let s = shell.clone();
        webview.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let source = read(|p| args.Source(p));
                if s.parked() || !s.origin().owns(&source) {
                    return Ok(());
                }
                let json = read(|p| args.WebMessageAsJson(p));
                if let Some(message) = bridge::parse(&json) {
                    tasks::post(Task::Bridge(message));
                }
                Ok(())
            })),
            &mut token,
        )?;

        let s = shell.clone();
        webview.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let uri = read(|p| args.Uri(p));
                let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
                args.PermissionKind(&mut kind)?;
                let allow = !s.parked()
                    && kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ
                    && s.origin().owns(&uri);
                args.SetState(if allow {
                    COREWEBVIEW2_PERMISSION_STATE_ALLOW
                } else {
                    COREWEBVIEW2_PERMISSION_STATE_DENY
                })
            })),
            &mut token,
        )?;

        let s = shell.clone();
        webview.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |sender, _| {
                if !s.parked() {
                    return Ok(());
                }
                let Some(sender) = sender else { return Ok(()) };
                if read(|p| sender.Source(p)) == "about:blank" {
                    tasks::post(Task::Relaunch);
                }
                Ok(())
            })),
            &mut token,
        )?;

        webview.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |sender, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
                args.ProcessFailedKind(&mut kind)?;
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                    fatal("The web view closed unexpectedly. Open Orbit again to continue.");
                } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
                {
                    if let Some(sender) = sender {
                        let _ = sender.Reload();
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP;
                args.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                {
                    return Ok(());
                }
                let mut key = 0u32;
                args.VirtualKey(&mut key)?;
                let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                args.PhysicalKeyStatus(&mut status)?;
                let alt = status.IsMenuKeyDown.as_bool();
                let back =
                    (alt && key == u32::from(VK_LEFT.0)) || key == u32::from(VK_BROWSER_BACK.0);
                let forward =
                    (alt && key == u32::from(VK_RIGHT.0)) || key == u32::from(VK_BROWSER_FORWARD.0);
                if cfg!(debug_assertions) && key == u32::from(VK_F12.0) {
                    args.SetHandled(true)?;
                    tasks::post(Task::DevTools);
                    return Ok(());
                }
                if back || forward {
                    args.SetHandled(true)?;
                    if back && !status.WasKeyDown.as_bool() {
                        tasks::post(Task::Back);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        *shell.controller.borrow_mut() = Some(controller.clone());
        *shell.webview.borrow_mut() = Some(webview.clone());

        let s = shell.clone();
        webview.AddScriptToExecuteOnDocumentCreated(
            &HSTRING::from(bridge::SCRIPT),
            &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                move |result, _| {
                    if let Err(e) = result {
                        fatal(format!(
                            "The web view could not be prepared.\n\n{}",
                            e.message()
                        ));
                        return Ok(());
                    }
                    if let Some(webview) = s.webview.borrow().as_ref() {
                        webview.Navigate(&HSTRING::from(s.enter_url().as_str()))?;
                    }
                    if let Some(controller) = s.controller.borrow().as_ref() {
                        let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                    }
                    Ok(())
                },
            )),
        )?;
        shell.fit();
    }
    Ok(())
}

fn navigation_handler(shell: &Rc<Shell>) -> ICoreWebView2NavigationStartingEventHandler {
    let s = shell.clone();
    NavigationStartingEventHandler::create(Box::new(move |_, args| unsafe {
        let Some(args) = args else { return Ok(()) };
        let uri = read(|p| args.Uri(p));
        let mut kind = COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT;
        if let Ok(args3) = args.cast::<ICoreWebView2NavigationStartingEventArgs3>() {
            let _ = args3.NavigationKind(&mut kind);
        }
        if s.parked() {
            if uri != "about:blank" {
                args.SetCancel(true)?;
            }
            return Ok(());
        }
        let decision = s
            .policy
            .borrow_mut()
            .navigation(&uri, kind == COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD);
        match decision {
            Navigation::Allow => {}
            Navigation::Browser(url) => {
                args.SetCancel(true)?;
                tasks::post(Task::Browser(url));
            }
            Navigation::Block => args.SetCancel(true)?,
        }
        Ok(())
    }))
}

fn configure(webview: &ICoreWebView2) -> windows::core::Result<()> {
    let debug = cfg!(debug_assertions);
    unsafe {
        let settings = webview.Settings()?;
        settings.SetIsScriptEnabled(true)?;
        settings.SetIsWebMessageEnabled(true)?;
        settings.SetAreDefaultScriptDialogsEnabled(true)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDevToolsEnabled(debug)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetIsBuiltInErrorPageEnabled(true)?;
        if let Ok(s) = settings.cast::<ICoreWebView2Settings3>() {
            s.SetAreBrowserAcceleratorKeysEnabled(false)?;
        }
        if let Ok(s) = settings.cast::<ICoreWebView2Settings4>() {
            s.SetIsPasswordAutosaveEnabled(false)?;
            s.SetIsGeneralAutofillEnabled(false)?;
        }
        if let Ok(s) = settings.cast::<ICoreWebView2Settings5>() {
            s.SetIsPinchZoomEnabled(false)?;
        }
        if let Ok(s) = settings.cast::<ICoreWebView2Settings6>() {
            s.SetIsSwipeNavigationEnabled(false)?;
        }
        if let Ok(s) = settings.cast::<ICoreWebView2Settings8>() {
            s.SetIsReputationCheckingRequired(false)?;
        }
    }
    Ok(())
}
