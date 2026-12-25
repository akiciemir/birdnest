use std::sync::atomic::{AtomicIsize, AtomicU8, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};
use std::{ptr, thread};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIN_BALLOONUSERCLICK, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    GetCursorPos, GetMessageW, IDI_APPLICATION, LoadIconW, MF_STRING, MSG, PostMessageW,
    RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_LBUTTONUP, WM_RBUTTONUP,
    WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_sys::w;

use crate::i18n::{Lang, Texts};

const WM_TRAY: u32 = WM_APP + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Lock,
    Quit,
}

static ACTION: AtomicU8 = AtomicU8::new(0);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static TEXTS: Mutex<Option<&'static Texts>> = Mutex::new(None);

pub fn is_running() -> bool {
    WINDOW.load(Ordering::Relaxed) != 0
}

/// In which language the menu is.
pub fn set_texts(texts: &'static Texts) {
    *TEXTS.lock().unwrap_or_else(PoisonError::into_inner) = Some(texts);
}

pub fn take_action() -> Option<Action> {
    match ACTION.swap(0, Ordering::Relaxed) {
        1 => Some(Action::Open),
        2 => Some(Action::Lock),
        3 => Some(Action::Quit),
        _ => None,
    }
}

/// Creates the icon on its own thread. `wake` is called after a tray action.
pub fn start(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(wake));
    let (ready, done) = mpsc::sync_channel(1);
    // SAFETY: the strings are static and terminated, the structures are zeroed or filled
    // as Windows expects them, and the window belongs to this thread, which never ends.
    thread::spawn(move || unsafe {
        let class = w!("BirdNestTray");
        let module = GetModuleHandleW(ptr::null());
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: module,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&window_class);
        // A real top-level window, not message-only, so it hears Explorer restarts.
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            ptr::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            module,
            ptr::null(),
        );
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );
        // Without an icon there would be no way back to a hidden window.
        if !window.is_null() && add(window) {
            WINDOW.store(window as isize, Ordering::Relaxed);
        }
        let _ = ready.send(());
        let mut message = MSG::default();
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    });
    let _ = done.recv();
}

/// Used on exit, so no dead icon stays behind.
pub fn remove() {
    let window = WINDOW.swap(0, Ordering::Relaxed) as HWND;
    if !window.is_null() {
        // SAFETY: only reads the structure.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &data(window)) };
    }
}

/// Windows keeps what it shows, so the text must not tell who wrote or what.
pub fn notify(text: &str) {
    let window = WINDOW.load(Ordering::Relaxed) as HWND;
    if window.is_null() {
        return;
    }
    let mut data = data(window);
    data.uFlags = NIF_INFO;
    put(&mut data.szInfoTitle, "BirdNest");
    put(&mut data.szInfo, text);
    // SAFETY: only reads the structure.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

/// Cuts what does not fit and leaves a zero at the end.
fn put(place: &mut [u16], text: &str) {
    let room = place.len() - 1;
    for (to, from) in place[..room].iter_mut().zip(text.encode_utf16()) {
        *to = from;
    }
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    }
}

fn add(window: HWND) -> bool {
    let mut data = data(window);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    put(&mut data.szTip, "BirdNest");
    // SAFETY: the icon is a resource of this program or one of Windows; the call only
    // reads the structure.
    unsafe {
        data.hIcon = LoadIconW(GetModuleHandleW(ptr::null()), 1 as _);
        if data.hIcon.is_null() {
            data.hIcon = LoadIconW(ptr::null_mut(), IDI_APPLICATION);
        }
        Shell_NotifyIconW(NIM_ADD, &data) != 0
    }
}

fn act(id: u8) {
    ACTION.store(id, Ordering::Relaxed);
    if let Some(wake) = WAKE.get() {
        wake();
    }
}

fn menu(window: HWND) {
    let texts = *TEXTS.lock().unwrap_or_else(PoisonError::into_inner);
    let t = texts.unwrap_or_else(|| Lang::of_windows().texts());
    // SAFETY: the menu is destroyed after use, and the strings outlive the calls that
    // read them.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (id, text) in [(1, t.tray_open), (2, t.lock), (3, t.tray_quit)] {
            let text: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
            AppendMenuW(menu, MF_STRING, id, text.as_ptr());
        }
        let mut at = POINT::default();
        GetCursorPos(&mut at);
        // Without this the menu does not close on an outside click.
        SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, 0, window, ptr::null());
        PostMessageW(window, 0, 0, 0);
        DestroyMenu(menu);
        chosen
    };
    if chosen > 0 {
        act(chosen as u8);
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_TRAY {
        match l as u32 & 0xffff {
            WM_LBUTTONUP | NIN_BALLOONUSERCLICK => act(1),
            WM_RBUTTONUP => menu(window),
            _ => {}
        }
        return 0;
    }
    if message != 0 && message == TASKBAR_CREATED.load(Ordering::Relaxed) {
        add(window);
        return 0;
    }
    // SAFETY: passes on what Windows gave us.
    unsafe { DefWindowProcW(window, message, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_are_cut_and_terminated() {
        let mut place = [0; 4];
        put(&mut place, "abcdef");
        assert_eq!(place, [97, 98, 99, 0]);
    }
}
