//! One hidden top-level window per icon. Explorer broadcasts to top-level windows in this session.
//! Only the owning thread touches its state, even in the nested menu loop.
#![expect(
    unsafe_code,
    reason = "Win32 has no safe binding for the notification area, window subclass and native menu"
)]

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, GetSystemMetricsForDpi,
    SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER, SetWindowSubclass,
    Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, EndMenu, FindWindowW,
    GetMessageTime, GetMessageW, HICON, HMENU, ICONINFO, MF_CHECKED, MF_SEPARATOR, MF_STRING, MSG,
    MSGFLT_ALLOW, PostMessageW, PostQuitMessage, RegisterWindowMessageW, SM_CXSMICON, SendMessageW,
    SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP,
    WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_NULL, WM_SETTINGCHANGE,
    WM_THEMECHANGED, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_sys::core::w;

use super::menu::Menus;
use super::notify::{Action, Change, ID, Notifications, Request};
use super::{Error, Event, Icon, Item, Rect};

const CLICK: u32 = WM_APP + 1;
const UPDATE: u32 = WM_APP + 2;
const RESTORE: u32 = WM_APP + 3;
const REFRESH: u32 = WM_APP + 4;
const STOP: u32 = WM_APP + 5;

struct Picture {
    icon: Icon,
    tip: String,
}

struct Update {
    picture: Picture,
    items: Vec<Item>,
    reply: Sender<Result<(), Error>>,
}

pub(super) struct Handle {
    window: usize,
    updates: Sender<Update>,
    thread: Option<JoinHandle<()>>,
}

impl Handle {
    pub(super) fn start(
        icon: &Icon,
        tip: &str,
        items: Vec<Item>,
        tx: Sender<Event>,
    ) -> Result<Self, Error> {
        let picture = Picture {
            icon: icon.clone(),
            tip: tip.into(),
        };
        let (updates, rx) = mpsc::channel();
        let (ready, result) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("tray".into())
            .spawn(move || match Window::open(picture, items, tx, rx) {
                Ok(window) => {
                    if ready.send(Ok(window.0 as usize)).is_ok() {
                        Window::run();
                    }
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                }
            })
            .map_err(|_| Error::System("start tray thread"))?;
        let window = result
            .recv()
            .map_err(|_| Error::System("tray thread stopped"))??;
        Ok(Self {
            window,
            updates,
            thread: Some(thread),
        })
    }

    pub(super) fn update(&mut self, icon: &Icon, tip: &str, items: Vec<Item>) -> Result<(), Error> {
        let (reply, result) = mpsc::channel();
        let picture = Picture {
            icon: icon.clone(),
            tip: tip.into(),
        };
        self.updates
            .send(Update {
                picture,
                items,
                reply,
            })
            .map_err(|_| Error::System("tray thread stopped"))?;
        self.wake(UPDATE);
        result
            .recv()
            .map_err(|_| Error::System("tray thread stopped"))?
    }

    fn wake(&self, message: u32) {
        let hwnd = self.window as HWND;
        // SAFETY: The thread owns this window until shutdown. These private notifications carry no pointers.
        unsafe {
            if PostMessageW(hwnd, message, 0, 0) == 0 {
                // A full queue must not leave drop or update waiting for a message that never arrives.
                SendMessageW(hwnd, message, 0, 0);
            }
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            if !thread.is_finished() {
                self.wake(STOP);
            }
            let _ = thread.join();
        }
    }
}

struct State {
    created: u32,
    current: RefCell<Rc<Picture>>,
    updates: Receiver<Update>,
    menus: Menus<Menu>,
    notifications: Notifications,
    events: Sender<Event>,
}

thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

struct Window(HWND);

impl Window {
    fn open(
        picture: Picture,
        items: Vec<Item>,
        events: Sender<Event>,
        updates: Receiver<Update>,
    ) -> Result<Self, Error> {
        // SAFETY: On a new thread, before any UI. STATIC is a built-in class. No parent, title, or creation data.
        let (hwnd, created) = unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let created = RegisterWindowMessageW(w!("TaskbarCreated"));
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            (hwnd, created)
        };
        if hwnd.is_null() {
            return Err(Error::System("create tray window"));
        }
        let window = Self(hwnd);
        let menus = Menus::new();
        let menu = Menu::new(&items)?;
        menus.replace(items, menu);
        // SAFETY: This thread owns the new window. No user pointer is passed to the subclass.
        if created == 0 || unsafe { SetWindowSubclass(hwnd, Some(callback), 1, 0) } == 0 {
            return Err(Error::System("install tray callback"));
        }
        // SAFETY: Permit only Explorer's registered broadcast through the window's message filter.
        unsafe {
            ChangeWindowMessageFilterEx(hwnd, created, MSGFLT_ALLOW, null_mut());
        }
        let picture = Rc::new(picture);
        // Install the receiver before calling Explorer. A broadcast during startup must reach it too.
        STATE.set(Some(Rc::new(State {
            created,
            current: RefCell::new(Rc::clone(&picture)),
            updates,
            menus,
            notifications: Notifications::default(),
            events,
        })));
        picture.show(hwnd, Change::Start)?;
        Ok(window)
    }

    fn run() {
        let mut message = MSG::default();
        // SAFETY: The queue belongs to this thread. Only dispatch initialized messages until quit or error.
        unsafe {
            while GetMessageW(&raw mut message, null_mut(), 0, 0) > 0 {
                TranslateMessage(&raw const message);
                DispatchMessageW(&raw const message);
            }
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let data = identity(self.0);
        // SAFETY: Delete the icon while its owner still exists, then destroy the window on its own thread.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &raw const data);
            DestroyWindow(self.0);
        }
        // Release the native menu before the thread enters Windows TLS teardown.
        STATE.take();
    }
}

unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // Release the borrow before the popup menu starts its own message loop.
    let state = STATE.with_borrow(Clone::clone);
    if state.is_some_and(|state| state.handle(hwnd, msg, w, l)) {
        return 0;
    }
    // SAFETY: Forward the original arguments of this subclass invocation.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

impl State {
    fn handle(&self, hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> bool {
        match msg {
            STOP | WM_CLOSE | WM_ENDSESSION if msg != WM_ENDSESSION || w != 0 => {
                // SAFETY: End any active menu and wake this thread's loop. Window drop does the cleanup.
                unsafe {
                    EndMenu();
                    PostQuitMessage(0);
                }
            }
            UPDATE => {
                if let Ok(update) = self.updates.try_recv() {
                    let result = Menu::new(&update.items).and_then(|menu| {
                        update.picture.show(hwnd, Change::Update)?;
                        self.current.replace(Rc::new(update.picture));
                        self.menus.replace(update.items, menu);
                        Ok(())
                    });
                    let _ = update.reply.send(result);
                }
            }
            CLICK => {
                // SAFETY: Read the timestamp of the message dispatched on this thread.
                let time = unsafe { GetMessageTime() }.cast_unsigned();
                if let Some(action) = self.notifications.action(l, time)
                    && let Some(bounds) = rect(hwnd)
                {
                    self.activate(hwnd, action, bounds);
                }
            }
            RESTORE | REFRESH => {
                // Shell calls can re-enter this callback. Release the borrow before calling out.
                let picture = Rc::clone(&self.current.borrow());
                let change = if msg == RESTORE {
                    Change::Restore
                } else {
                    Change::Update
                };
                if let Err(error) = picture.show(hwnd, change) {
                    tracing::warn!(%error, "could not refresh the tray icon");
                }
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DPICHANGED | WM_DISPLAYCHANGE => {
                // SAFETY: Defer shell calls until after this synchronous broadcast. No pointer is forwarded.
                unsafe {
                    PostMessageW(hwnd, REFRESH, 0, 0);
                }
                return false;
            }
            _ if msg == self.created => {
                // SAFETY: Only this window processes the posted message, with no payload.
                unsafe {
                    PostMessageW(hwnd, RESTORE, 0, 0);
                }
            }
            _ => return false,
        }
        true
    }

    fn activate(&self, hwnd: HWND, action: Action, bounds: RECT) {
        match action {
            Action::Click => {
                let _ = self.events.send(Event::Click(Rect {
                    x: f64::from(bounds.left),
                    y: f64::from(bounds.top),
                    width: f64::from(bounds.right) - f64::from(bounds.left),
                    height: f64::from(bounds.bottom) - f64::from(bounds.top),
                }));
            }
            Action::Menu => self.menus.track(|menu| {
                let command = menu.track(hwnd, bounds);
                if let Some(event) = self.menus.selected(command) {
                    let _ = self.events.send(event);
                }
            }),
        }
    }
}

fn identity(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: u32::try_from(size_of::<NOTIFYICONDATAW>()).expect("fixed shell structure"),
        hWnd: hwnd,
        uID: ID,
        ..Default::default()
    }
}

impl Picture {
    fn show(&self, hwnd: HWND, change: Change) -> Result<(), Error> {
        let mut tip = [0; 128];
        for (dest, unit) in tip.iter_mut().zip(self.tip.encode_utf16()) {
            *dest = unit;
        }
        let icon = render(&self.icon)?;
        let data = NOTIFYICONDATAW {
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE | NIF_SHOWTIP,
            uCallbackMessage: CLICK,
            hIcon: icon,
            szTip: tip,
            ..identity(hwnd)
        };
        let mut version = identity(hwnd);
        version.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let result = change.apply(
            |request| {
                let (op, payload) = match request {
                    Request::Add => (NIM_ADD, &data),
                    Request::Modify => (NIM_MODIFY, &data),
                    Request::Version4 => (NIM_SETVERSION, &version),
                    Request::Delete => (NIM_DELETE, &version),
                };
                // SAFETY: Both structures identify this window. The tip is terminated and the icon is live.
                unsafe { Shell_NotifyIconW(op, payload) != 0 }
            },
            || !taskbar().is_null(),
        );
        // SAFETY: Explorer copies the icon synchronously. We own the original.
        unsafe {
            DestroyIcon(icon);
        }
        result
    }
}

fn rect(hwnd: HWND) -> Option<RECT> {
    let id = NOTIFYICONIDENTIFIER {
        cbSize: u32::try_from(size_of::<NOTIFYICONIDENTIFIER>()).expect("fixed shell structure"),
        hWnd: hwnd,
        uID: ID,
        ..Default::default()
    };
    let mut bounds = RECT::default();
    // SAFETY: The identifier matches the registered icon and bounds is writable for the call.
    if unsafe { Shell_NotifyIconGetRect(&raw const id, &raw mut bounds) } != 0 {
        return None;
    }
    Some(bounds)
}

fn taskbar() -> HWND {
    // SAFETY: The class name is static and terminated. No title filter or ownership transfer.
    unsafe { FindWindowW(w!("Shell_TrayWnd"), null()) }
}

fn light_bar() -> bool {
    let mut light = 0_u32;
    let mut bytes = 4;
    // SAFETY: Read a DWORD into a four-byte buffer, with static terminated names and no type output.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut light).cast(),
            &raw mut bytes,
        )
    };
    status == 0 && light != 0
}

fn render(icon: &Icon) -> Result<HICON, Error> {
    // SAFETY: The shell window is only queried for DPI. No ownership is transferred.
    let pixels = unsafe {
        let dpi = GetDpiForWindow(taskbar());
        GetSystemMetricsForDpi(SM_CXSMICON, dpi.max(96))
    };
    let (side, mask) = icon.nearest(u16::try_from(pixels).unwrap_or(16));
    let side = i32::from(side);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).expect("fixed bitmap header"),
            biWidth: side,
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    // SAFETY: Request a top-down BGRA DIB with memory allocated by GDI and a writable output pointer.
    let colour = unsafe {
        CreateDIBSection(
            null_mut(),
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut bits,
            null_mut(),
            0,
        )
    };
    if colour.is_null() {
        return Err(Error::System("create tray bitmap"));
    }
    let bgra = super::pixels(mask, !light_bar());
    // SAFETY: A successful 32-bit DIB has one four-byte pixel per mask byte and no padding. The Vec is separate.
    unsafe {
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast(), bgra.len());
    }
    // SAFETY: The monochrome bitmap has at most 32 word-aligned rows of four bytes each. CreateIconIndirect
    // copies both bitmaps. Neither is selected into a DC, so each can be deleted immediately.
    let result = unsafe {
        let and = CreateBitmap(side, side, 1, 1, [0_u8; 128].as_ptr().cast());
        let mut handle = null_mut();
        if !and.is_null() {
            let descriptor = ICONINFO {
                fIcon: 1,
                hbmColor: colour,
                hbmMask: and,
                ..Default::default()
            };
            handle = CreateIconIndirect(&raw const descriptor);
            DeleteObject(and);
        }
        DeleteObject(colour);
        handle
    };
    if result.is_null() {
        Err(Error::System("create tray icon"))
    } else {
        Ok(result)
    }
}

struct Menu(HMENU);

impl Menu {
    fn new(items: &[Item]) -> Result<Self, Error> {
        // SAFETY: No arguments. The returned menu belongs to this thread and is released in Drop.
        let handle = unsafe { CreatePopupMenu() };
        if handle.is_null() {
            return Err(Error::System("create menu"));
        }
        let menu = Self(handle);
        for (index, item) in items.iter().enumerate() {
            let (flags, label) = match item {
                Item::Separator => (MF_SEPARATOR, Vec::new()),
                Item::Action { label, checked } => {
                    let flags = MF_STRING | if *checked { MF_CHECKED } else { 0 };
                    (
                        flags,
                        label.replace('&', "&&").encode_utf16().chain([0]).collect(),
                    )
                }
            };
            let title = if label.is_empty() {
                null()
            } else {
                label.as_ptr()
            };
            // SAFETY: The menu is live. A separator ignores its title, and a string is copied during this call.
            if unsafe { AppendMenuW(handle, flags, index + 1, title) } == 0 {
                return Err(Error::System("append menu item"));
            }
        }
        Ok(menu)
    }

    fn track(&self, hwnd: HWND, bounds: RECT) -> usize {
        // Keyboard invocation has no pointer anchor. Use the icon for both input methods.
        let x = bounds.left.midpoint(bounds.right);
        let y = bounds.top.midpoint(bounds.bottom);
        // SAFETY: The window and menu belong to this thread and outlive the modal loop. No exclusion rectangle.
        unsafe {
            SetForegroundWindow(hwnd);
            let choice = TrackPopupMenu(
                self.0,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                x,
                y,
                0,
                hwnd,
                null(),
            );
            PostMessageW(hwnd, WM_NULL, 0, 0);
            usize::try_from(choice).unwrap_or(0)
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: This is the only owner of the detached popup menu.
        unsafe {
            DestroyMenu(self.0);
        }
    }
}
