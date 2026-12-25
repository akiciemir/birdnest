use std::sync::OnceLock;
use std::{ptr, thread};

use eframe::egui::{Context, ViewportCommand};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForSingleObject,
};
use windows_sys::w;

static WINDOW: OnceLock<Context> = OnceLock::new();

/// `false` if BirdNest is already running. Its window comes to the front then.
pub fn claim() -> bool {
    // SAFETY: the name is a static, terminated string, and only a handle that was
    // created here is used, until it is closed.
    unsafe {
        let event = CreateEventW(ptr::null(), 0, 0, w!("Local\\birdnest-show"));
        if event.is_null() {
            return true;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            SetEvent(event);
            CloseHandle(event);
            return false;
        }
        // The handle stays open for the life of the process.
        let event = event as usize;
        thread::spawn(move || {
            while WaitForSingleObject(event as _, INFINITE) == WAIT_OBJECT_0 {
                if let Some(window) = WINDOW.get() {
                    show(window);
                }
            }
        });
    }
    true
}

/// Which window a second start brings to the front.
pub fn set_window(window: Context) {
    let _ = WINDOW.set(window);
}

pub fn show(window: &Context) {
    window.send_viewport_cmd(ViewportCommand::Visible(true));
    window.send_viewport_cmd(ViewportCommand::Minimized(false));
    window.send_viewport_cmd(ViewportCommand::Focus);
}
