use cpui::Waker;
use std::{
    cell::{Cell, OnceCell},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const CLICK: u32 = WM_APP + 12;
const SETTINGS: u32 = WM_APP + 13;
const CLASS: *const u16 = w!("PopupHost.Tray.1");

#[derive(Clone, Copy)]
pub enum Event {
    Settings,
    Quit,
}

// The hidden window belongs to CPUI's event thread. Dispatch UI changes only in App::update.
thread_local! {
    static WAKE:OnceCell<Waker>=const {OnceCell::new()};
    static PENDING:Cell<Option<Event>>=const {Cell::new(None)};
    static RESTART:Cell<u32>=const {Cell::new(0)};
}

fn notify(action: Event) {
    PENDING.set(Some(action));
    WAKE.with(|w| {
        if let Some(w) = w.get() {
            w.wake()
        }
    });
}

pub fn next() -> Option<Event> {
    PENDING.take()
}

fn title() -> Vec<u16> {
    format!("PopupHost {}\0", popuphost::address())
        .encode_utf16()
        .collect()
}

pub fn activate_existing() -> bool {
    unsafe {
        let hwnd = FindWindowW(CLASS, title().as_ptr());
        !hwnd.is_null() && PostMessageW(hwnd, SETTINGS, 0, 0) != 0
    }
}

pub struct Tray(HWND);
impl Tray {
    pub fn new(waker: Waker) -> Option<Self> {
        WAKE.with(|w| {
            let _ = w.set(waker);
        });
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(dispatch),
                hInstance: instance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return None;
            }
            RESTART.set(RegisterWindowMessageW(w!("TaskbarCreated")));
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                title().as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let tray = Self(hwnd);
            icon(hwnd, NIM_ADD).then_some(tray)
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        icon(self.0, NIM_DELETE);
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

fn icon(hwnd: HWND, op: u32) -> bool {
    unsafe {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: CLICK,
            hIcon: LoadIconW(GetModuleHandleW(null()), std::ptr::without_provenance(1)),
            ..Default::default()
        };
        for (dest, c) in data
            .szTip
            .iter_mut()
            .zip("PopupHost · 点击打开设置".encode_utf16())
        {
            *dest = c
        }
        Shell_NotifyIconW(op, &data) != 0
    }
}

fn menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        AppendMenuW(menu, MF_STRING, 1, w!("设置…"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, 2, w!("退出 PopupHost"));
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match choice {
            1 => notify(Event::Settings),
            2 => notify(Event::Quit),
            _ => {}
        }
    }
}

unsafe extern "system" fn dispatch(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        SETTINGS => notify(Event::Settings),
        CLICK => match l as u32 {
            WM_LBUTTONUP => notify(Event::Settings),
            WM_RBUTTONUP => menu(hwnd),
            _ => {}
        },
        _ if msg != 0 && msg == RESTART.get() => {
            icon(hwnd, NIM_ADD);
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    0
}
