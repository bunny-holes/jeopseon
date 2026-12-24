//! The Win32 calls of input, each behind a safe function. Windows has no safe binding for the low-level hooks,
//! `SendInput`, touch injection, the message loop or the desktops, so they are called here through `windows-sys`, and
//! nowhere else.
#![expect(
    unsafe_code,
    reason = "Win32 has no safe binding for hooks, SendInput, touch injection, the cursor, the message loop and the desktops; each call says why it is sound"
)]

use std::cell::RefCell;
use std::mem::size_of;
use std::panic::{self, AssertUnwindSafe};
use std::ptr;
use std::time::Duration;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_CREATEWINDOW, DESKTOP_HOOKCONTROL, DESKTOP_JOURNALPLAYBACK,
    DESKTOP_READOBJECTS, DESKTOP_WRITEOBJECTS, DF_ALLOWOTHERACCOUNTHOOK, GetThreadDesktop,
    GetUserObjectInformationW, HDESK, OpenInputDesktop, SetThreadDesktop, UOI_NAME,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::MOUSEKEYS;
use windows_sys::Win32::UI::Controls::{
    CreateSyntheticPointerDevice, DestroySyntheticPointerDevice, HSYNTHETICPOINTERDEVICE,
    POINTER_FEEDBACK_NONE, POINTER_TYPE_INFO, POINTER_TYPE_INFO_0,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC_EX, MOUSEEVENTF_ABSOLUTE,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT,
    MapVirtualKeyW, SendInput,
};
use windows_sys::Win32::UI::Input::Pointer::{
    InjectSyntheticPointerInput, POINTER_FLAG_CANCELED, POINTER_FLAG_DOWN, POINTER_FLAG_INCONTACT,
    POINTER_FLAG_INRANGE, POINTER_FLAG_UP, POINTER_FLAG_UPDATE, POINTER_INFO, POINTER_TOUCH_INFO,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateCursor, CreateWindowExW, DefWindowProcW, DestroyCursor, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, HC_ACTION, HCURSOR, HHOOK,
    HWND_TOPMOST, KBDLLHOOKSTRUCT, KillTimer, LLKHF_EXTENDED, LLKHF_INJECTED, LLKHF_UP,
    LLMHF_INJECTED, MKF_AVAILABLE, MKF_MOUSEKEYSON, MKF_REPLACENUMBERS, MSG, MSLLHOOKSTRUCT,
    PostThreadMessageW, RegisterClassExW, SM_MOUSEPRESENT, SPI_GETMOUSEKEYS, SPI_SETMOUSEKEYS,
    SPIF_SENDCHANGE, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetCursorPos, SetTimer, SetWindowPos,
    SetWindowsHookExW, ShowWindow, SystemParametersInfoW, TranslateMessage, UnhookWindowsHookEx,
    UnregisterClassW, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, XBUTTON1, XBUTTON2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PT_TOUCH, TOUCH_MASK_CONTACTAREA};

use crate::input::edge::Rect;
use crate::input::secure::is_secure;
use crate::input::{Button, MARK, Phase};

/// The mark as `dwExtraInfo` carries it.
const EXTRA: usize = MARK as usize;

/// The message that wakes the capture's thread.
const WAKE: u32 = WM_APP;

/// What a low-level hook saw. `marked`: this module put it in.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Hooked {
    Key {
        vk: u32,
        scan: u32,
        extended: bool,
        up: bool,
        marked: bool,
    },
    /// The pointer is to move to `(x, y)`, in physical pixels; it may lie off the screen.
    Move { x: i32, y: i32, marked: bool },
    /// `None`: a button with no name here.
    Button {
        button: Option<Button>,
        down: bool,
        marked: bool,
    },
    /// In 120ths: away from the user, or to the right when `horizontal`.
    Wheel {
        delta: i32,
        horizontal: bool,
        marked: bool,
    },
}

/// Hears what the hooks saw, and says whether to keep it from the programs.
type Handler = Box<dyn FnMut(Hooked) -> bool>;

thread_local! {
    /// What the hooks of this thread tell. Each hook runs on the thread that set it, in its message loop.
    static HANDLER: RefCell<Option<Handler>> = RefCell::new(None);
}

/// The keyboard and mouse hooks of this thread, which must then wait in [`next`]. Unhooked when dropped.
pub(crate) struct Hooks {
    keyboard: HHOOK,
    mouse: HHOOK,
}

impl Hooks {
    /// Hooks this computer's keyboard and mouse: `handler` hears each event, and says whether to keep it from the
    /// programs. It must answer fast: Windows drops a hook that takes longer than its timeout, a second at most,
    /// without saying so.
    pub(crate) fn install(handler: impl FnMut(Hooked) -> bool + 'static) -> Result<Hooks, String> {
        HANDLER.with(|slot| *slot.borrow_mut() = Some(Box::new(handler)));
        // SAFETY: a null name asks for this process's own module, which lives as long as the process.
        let module = unsafe { GetModuleHandleW(ptr::null()) };
        // SAFETY: keyboard is a hook procedure of the right signature for WH_KEYBOARD_LL, which lives as long as the
        // process; a low-level hook takes this thread's id as 0.
        let keyboard = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0) };
        if keyboard.is_null() {
            HANDLER.with(|slot| slot.borrow_mut().take());
            return Err(format!(
                "the keyboard hook could not be set: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: as for the keyboard.
        let mouse = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module, 0) };
        if mouse.is_null() {
            let error = std::io::Error::last_os_error();
            // SAFETY: keyboard is the hook set just above, unhooked once.
            unsafe { UnhookWindowsHookEx(keyboard) };
            HANDLER.with(|slot| slot.borrow_mut().take());
            return Err(format!("the mouse hook could not be set: {error}"));
        }
        Ok(Hooks { keyboard, mouse })
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        // SAFETY: each is a hook this value set, unhooked once, here.
        unsafe {
            UnhookWindowsHookEx(self.mouse);
            UnhookWindowsHookEx(self.keyboard);
        }
        HANDLER.with(|slot| slot.borrow_mut().take());
    }
}

/// Hands `hooked` to this thread's handler, and says whether to keep it from the programs. A panic stops here: it
/// must not unwind into Windows. A handler busy already, which cannot be, lets the event through.
fn handle(hooked: Hooked) -> bool {
    panic::catch_unwind(AssertUnwindSafe(|| {
        HANDLER.with(|slot| {
            slot.try_borrow_mut()
                .is_ok_and(|mut handler| handler.as_mut().is_some_and(|handler| handler(hooked)))
        })
    }))
    .unwrap_or(false)
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if u32::try_from(code).is_ok_and(|code| code == HC_ACTION) {
        // SAFETY: with HC_ACTION, lparam points to the KBDLLHOOKSTRUCT of this call, which Windows keeps for it.
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let hooked = Hooked::Key {
            vk: info.vkCode,
            scan: info.scanCode,
            extended: info.flags & LLKHF_EXTENDED != 0,
            up: info.flags & LLKHF_UP != 0,
            marked: info.flags & LLKHF_INJECTED != 0 && info.dwExtraInfo == EXTRA,
        };
        if handle(hooked) {
            return 1;
        }
    }
    // SAFETY: hands the hook's own arguments on; the first is ignored.
    unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if u32::try_from(code).is_ok_and(|code| code == HC_ACTION) {
        // SAFETY: with HC_ACTION, lparam points to the MSLLHOOKSTRUCT of this call, which Windows keeps for it.
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        // Windows replaces extra info with its own touch signature on promotion to mouse input.
        // Touch itself is outside mouse capture. Let these events through without counting a crossing.
        if info.dwExtraInfo & 0xffff_ff80 == 0xff51_5780 {
            // SAFETY: passes the hook arguments on unchanged.
            return unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) };
        }
        let marked = info.flags & LLMHF_INJECTED != 0 && info.dwExtraInfo == EXTRA;
        let button = |button, down| {
            Some(Hooked::Button {
                button: Some(button),
                down,
                marked,
            })
        };
        let x = |down| {
            let button = match high_word(info.mouseData) {
                XBUTTON1 => Some(Button::Back),
                XBUTTON2 => Some(Button::Forward),
                _ => None,
            };
            Some(Hooked::Button {
                button,
                down,
                marked,
            })
        };
        let wheel = |horizontal| {
            Some(Hooked::Wheel {
                delta: i32::from(high_word(info.mouseData).cast_signed()),
                horizontal,
                marked,
            })
        };
        let hooked = match u32::try_from(wparam).unwrap_or(0) {
            WM_MOUSEMOVE => Some(Hooked::Move {
                x: info.pt.x,
                y: info.pt.y,
                marked,
            }),
            WM_LBUTTONDOWN => button(Button::Left, true),
            WM_LBUTTONUP => button(Button::Left, false),
            WM_RBUTTONDOWN => button(Button::Right, true),
            WM_RBUTTONUP => button(Button::Right, false),
            WM_MBUTTONDOWN => button(Button::Middle, true),
            WM_MBUTTONUP => button(Button::Middle, false),
            WM_XBUTTONDOWN => x(true),
            WM_XBUTTONUP => x(false),
            WM_MOUSEWHEEL => wheel(false),
            WM_MOUSEHWHEEL => wheel(true),
            _ => None,
        };
        if hooked.is_some_and(handle) {
            return 1;
        }
    }
    // SAFETY: hands the hook's own arguments on; the first is ignored.
    unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) }
}

/// A touch device lives for one gesture. Destroying it also tears down contacts if an up fails.
pub(super) struct Touch(HSYNTHETICPOINTERDEVICE);

impl Touch {
    pub(super) fn new() -> Option<Self> {
        // SAFETY: four is a valid maximum for a touch device. Drop owns the returned handle.
        let device = unsafe { CreateSyntheticPointerDevice(PT_TOUCH, 4, POINTER_FEEDBACK_NONE) };
        if device.is_null() {
            None
        } else {
            Some(Self(device))
        }
    }

    pub(super) fn send(&self, phase: Phase, points: &[(i32, i32)]) -> bool {
        let flags = match phase {
            Phase::Began => POINTER_FLAG_DOWN | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT,
            Phase::Changed => POINTER_FLAG_UPDATE | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT,
            Phase::Ended => POINTER_FLAG_UP,
            Phase::Cancelled => POINTER_FLAG_UP | POINTER_FLAG_CANCELED,
        };
        let mut contacts = [POINTER_TYPE_INFO::default(); 4];
        for ((contact, &(x, y)), id) in contacts.iter_mut().zip(points).zip(1..) {
            *contact = POINTER_TYPE_INFO {
                r#type: PT_TOUCH,
                Anonymous: POINTER_TYPE_INFO_0 {
                    touchInfo: POINTER_TOUCH_INFO {
                        pointerInfo: POINTER_INFO {
                            pointerType: PT_TOUCH,
                            pointerId: id,
                            pointerFlags: flags,
                            ptPixelLocation: POINT { x, y },
                            ..POINTER_INFO::default()
                        },
                        touchMask: TOUCH_MASK_CONTACTAREA,
                        rcContact: RECT {
                            left: x - 4,
                            top: y - 4,
                            right: x + 4,
                            bottom: y + 4,
                        },
                        ..POINTER_TOUCH_INFO::default()
                    },
                },
            };
        }
        let count = u32::try_from(points.len().min(contacts.len())).expect("at most four contacts");
        for attempt in 0..2 {
            // SAFETY: the device is live and the slice covers count initialized PT_TOUCH records.
            if unsafe { InjectSyntheticPointerInput(self.0, contacts.as_ptr(), count) } != 0 {
                return true;
            }
            let error = std::io::Error::last_os_error();
            // Two frames sharing a clock tick can give ERROR_NOT_READY. Retry that frame once.
            if attempt == 0 && error.raw_os_error() == Some(21) {
                std::thread::sleep(Duration::from_millis(1));
            } else {
                tracing::warn!(%error,?phase,"Windows refused a touch frame");
                break;
            }
        }
        false
    }
}

impl Drop for Touch {
    fn drop(&mut self) {
        // SAFETY: this handle came from CreateSyntheticPointerDevice and is destroyed exactly once.
        unsafe { DestroySyntheticPointerDevice(self.0) };
    }
}

/// The high word of `mouseData`: a wheel's signed 120ths, or which X button.
fn high_word(data: u32) -> u16 {
    (data >> 16) as u16
}

/// What woke the thread waiting in [`next`].
pub(crate) enum Message {
    /// [`wake`].
    Wake,
    /// A [`Timer`].
    Timer,
    /// The message loop ended, or failed.
    Quit,
}

/// Waits for the next message for this thread, handing a window's message to it; the hooks are called meanwhile.
pub(crate) fn next() -> Message {
    loop {
        let mut message = MSG::default();
        // SAFETY: message is a MSG to write; a null window takes the messages of all of this thread's windows and the
        // thread's own.
        let got = unsafe { GetMessageW(&raw mut message, ptr::null_mut(), 0, 0) };
        if got == 0 || got == -1 {
            return Message::Quit;
        }
        if message.hwnd.is_null() {
            match message.message {
                WAKE => return Message::Wake,
                WM_TIMER => return Message::Timer,
                _ => {}
            }
        }
        // SAFETY: message is the one GetMessageW just filled in.
        unsafe {
            TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}

/// This thread's id, for [`wake`].
pub(crate) fn this_thread() -> u32 {
    // SAFETY: no arguments; it cannot fail.
    unsafe { GetCurrentThreadId() }
}

/// Wakes `thread` waiting in [`next`]. False when it has no message queue, or has ended.
pub(crate) fn wake(thread: u32) -> bool {
    // SAFETY: posts a message with no pointers in it; a thread without a queue makes it fail, which is reported.
    unsafe { PostThreadMessageW(thread, WAKE, 0, 0) != 0 }
}

/// A timer of this thread, which [`next`] hears from at each tick. Stopped when dropped.
pub(crate) struct Timer(usize);

impl Timer {
    pub(crate) fn start(every: Duration) -> Option<Timer> {
        let every = u32::try_from(every.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: a thread timer, with no window and no procedure: it posts WM_TIMER to this thread.
        let id = unsafe { SetTimer(ptr::null_mut(), 0, every, None) };
        (id != 0).then_some(Timer(id))
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        // SAFETY: the thread timer this value started, stopped once.
        unsafe { KillTimer(ptr::null_mut(), self.0) };
    }
}

/// Makes this thread see every display in its physical pixels, as the hooks report the pointer. False when Windows is
/// older than 10's 1703.
pub(crate) fn see_physical_pixels() -> bool {
    // SAFETY: a context Windows defines; on failure it returns null and changes nothing.
    !unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.is_null()
}

/// Whether Windows counts a mouse: with none it draws no pointer, whatever moves it.
pub(crate) fn mouse_present() -> bool {
    // SAFETY: no pointers.
    unsafe { GetSystemMetrics(SM_MOUSEPRESENT) != 0 }
}

/// The `MouseKeys` flags that make Windows count a mouse: on, and kept on whatever Num Lock says, with the number pad
/// typing numbers while Num Lock is on, as Deskflow sets them.
const MOUSE_KEYS: u32 = MKF_AVAILABLE | MKF_MOUSEKEYSON | MKF_REPLACENUMBERS;

/// Turns `MouseKeys` on, so Windows counts a mouse and draws the pointer. True when it changed anything; an error
/// when Windows refused to read or to set it.
pub(crate) fn turn_mouse_keys_on() -> Result<bool, std::io::Error> {
    let mut keys = MOUSEKEYS {
        cbSize: u32::try_from(size_of::<MOUSEKEYS>()).unwrap_or(0),
        ..MOUSEKEYS::default()
    };
    // SAFETY: keys is a MOUSEKEYS of cbSize bytes to write.
    if unsafe { SystemParametersInfoW(SPI_GETMOUSEKEYS, keys.cbSize, (&raw mut keys).cast(), 0) }
        == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    if keys.dwFlags == MOUSE_KEYS {
        return Ok(false);
    }
    keys.dwFlags = MOUSE_KEYS;
    // SAFETY: keys is a MOUSEKEYS of cbSize bytes to read.
    if unsafe {
        SystemParametersInfoW(
            SPI_SETMOUSEKEYS,
            keys.cbSize,
            (&raw mut keys).cast(),
            SPIF_SENDCHANGE,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(true)
}

/// Where the cursor is, in physical pixels.
pub(crate) fn cursor() -> Option<(i32, i32)> {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: at is a POINT to write.
    (unsafe { GetCursorPos(&raw mut at) } != 0).then_some((at.x, at.y))
}

/// Moves the cursor to `(x, y)`, without putting in any input.
pub(crate) fn set_cursor((x, y): (i32, i32)) -> bool {
    // SAFETY: no pointers; it fails on another desktop, which is reported.
    unsafe { SetCursorPos(x, y) != 0 }
}

/// How many physical pixels a point is on the display nearest `(x, y)`.
pub(crate) fn scale((x, y): (i32, i32)) -> f64 {
    // SAFETY: no pointers; with MONITOR_DEFAULTTONEAREST it always returns a display.
    let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    let (mut dpi, mut unused) = (0_u32, 0_u32);
    // SAFETY: monitor is a display handle, and both are u32s to write.
    let read =
        unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi, &raw mut unused) };
    if read >= 0 && dpi > 0 {
        f64::from(dpi) / 96.0
    } else {
        1.0
    }
}

/// The displays, in physical pixels.
pub(crate) fn displays() -> Vec<Rect> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> i32 {
        // SAFETY: found is the Vec passed to EnumDisplayMonitors below, which calls this before it returns.
        let found = unsafe { &mut *(found as *mut Vec<Rect>) };
        let mut info = MONITORINFO {
            cbSize: u32::try_from(size_of::<MONITORINFO>()).unwrap_or(0),
            ..MONITORINFO::default()
        };
        // SAFETY: monitor is the display handle Windows passed; info is a MONITORINFO to write, its size set.
        if unsafe { GetMonitorInfoW(monitor, &raw mut info) } != 0 {
            let RECT {
                left,
                top,
                right,
                bottom,
            } = info.rcMonitor;
            found.push(Rect {
                x: f64::from(left),
                y: f64::from(top),
                width: f64::from(right - left),
                height: f64::from(bottom - top),
            });
        }
        1
    }
    let mut found: Vec<Rect> = Vec::new();
    // SAFETY: no device context nor clip: every display; each gets found, alive for the whole call.
    unsafe {
        EnumDisplayMonitors(
            ptr::null_mut(),
            ptr::null(),
            Some(each),
            (&raw mut found) as LPARAM,
        )
    };
    found
}

/// What a thread of this module does on a desktop: hook its input, show the blank window, and put input in.
const DESKTOP_RIGHTS: u32 = DESKTOP_CREATEWINDOW
    | DESKTOP_HOOKCONTROL
    | DESKTOP_JOURNALPLAYBACK
    | DESKTOP_READOBJECTS
    | DESKTOP_WRITEOBJECTS;

/// Where the desktop that takes input stands for this thread.
pub(crate) enum InputDesktop {
    /// It is this thread's.
    Here,
    /// It is another, which this process may open: this thread may move to it.
    There(Desktop),
    /// It is another, which this process may not open: the secure desktop (the lock screen, the sign-in screen,
    /// Ctrl+Alt+Del, an elevation prompt) opens only to a process running as SYSTEM in the session.
    Closed,
}

impl InputDesktop {
    /// Reads where the desktop that takes input is now.
    pub(crate) fn now() -> InputDesktop {
        // SAFETY: no pointers; a desktop this process may not open returns null.
        let input = unsafe { OpenInputDesktop(DF_ALLOWOTHERACCOUNTHOOK, 0, DESKTOP_RIGHTS) };
        if input.is_null() {
            return InputDesktop::Closed;
        }
        let input = Desktop(input);
        if desktop_name(input.0).is_some_and(|name| Some(name) == own_desktop_name()) {
            InputDesktop::Here
        } else {
            InputDesktop::There(input)
        }
    }
}

/// A desktop this module opened. Closed when dropped: a thread that moved onto it keeps it while it is there.
pub(crate) struct Desktop(HDESK);

impl Desktop {
    /// Whether it is the secure one.
    pub(crate) fn is_secure(&self) -> bool {
        is_secure(desktop_name(self.0).as_deref())
    }

    /// Moves this thread onto this desktop, which it then keeps. Windows refuses while the thread has a hook or a
    /// window on the desktop it is on: drop them first, and make them again after.
    pub(crate) fn enter(self) -> Result<Desktop, String> {
        // SAFETY: self.0 is a desktop opened by OpenInputDesktop and not closed; it stays open while this thread is on
        // it, as the value returned keeps it.
        if unsafe { SetThreadDesktop(self.0) } == 0 {
            return Err(format!(
                "the thread could not move to the desktop that takes input: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(self)
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // SAFETY: the desktop this value opened, closed once. Windows refuses to close it while a thread of this
        // process is on it, which leaves it open and harms nothing.
        unsafe { CloseDesktop(self.0) };
    }
}

/// Whether the desktop this thread is on is the secure one.
pub(crate) fn on_secure_desktop() -> bool {
    is_secure(own_desktop_name().as_deref())
}

fn own_desktop_name() -> Option<String> {
    // SAFETY: no pointers; the handle it returns needs no closing.
    desktop_name(unsafe { GetThreadDesktop(GetCurrentThreadId()) })
}

fn desktop_name(desktop: HDESK) -> Option<String> {
    let mut name = [0_u16; 256];
    let mut needed = 0_u32;
    let size = u32::try_from(size_of::<[u16; 256]>()).unwrap_or(0);
    // SAFETY: desktop is a desktop handle; name is a buffer of size bytes to write, and needed a u32.
    let read = unsafe {
        GetUserObjectInformationW(
            desktop,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            size,
            &raw mut needed,
        )
    };
    let end = name.iter().position(|unit| *unit == 0);
    (read != 0).then(|| String::from_utf16_lossy(&name[..end.unwrap_or(name.len())]))
}

/// The scan code Windows gives the virtual key `vk`, 0xE0 in the high byte for an extended key; 0 for none.
pub(crate) fn scan_code(vk: u32) -> u32 {
    // SAFETY: no pointers.
    unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX) }
}

/// Input to put in, marked.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Put {
    /// A key by its scan code: `extended` for one with the 0xE0 prefix.
    Key {
        scan: u16,
        extended: bool,
        up: bool,
    },
    /// A key by its virtual key code, for those whose scan code Windows reads as another key's.
    VirtualKey {
        vk: u16,
        extended: bool,
        up: bool,
    },
    /// The pointer to `(x, y)`, on the scale of 0 to 65535 across all displays: no acceleration applies.
    MoveTo {
        x: i32,
        y: i32,
    },
    Button {
        button: Button,
        down: bool,
    },
    /// A wheel's 120ths, away from the user, or to the right when `horizontal`.
    Wheel {
        delta: i32,
        horizontal: bool,
    },
}

/// Puts `put` in. False when Windows did not take it: from another desktop than the one that takes input. Into a
/// window of a higher integrity level it is lost without a word.
pub(crate) fn send(put: Put) -> bool {
    let key = |vk: u16, scan: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: EXTRA,
            },
        },
    };
    let mouse = |dx: i32, dy: i32, data: u32, flags: u32| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: EXTRA,
            },
        },
    };
    let flag = |on: bool, flag: u32| if on { flag } else { 0 };
    let input = match put {
        Put::Key { scan, extended, up } => key(
            0,
            scan,
            KEYEVENTF_SCANCODE | flag(extended, KEYEVENTF_EXTENDEDKEY) | flag(up, KEYEVENTF_KEYUP),
        ),
        Put::VirtualKey { vk, extended, up } => key(
            vk,
            0,
            flag(extended, KEYEVENTF_EXTENDEDKEY) | flag(up, KEYEVENTF_KEYUP),
        ),
        Put::MoveTo { x, y } => mouse(
            x,
            y,
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        ),
        Put::Button { button, down } => {
            let (flags, data) = match (button, down) {
                (Button::Left, true) => (MOUSEEVENTF_LEFTDOWN, 0),
                (Button::Left, false) => (MOUSEEVENTF_LEFTUP, 0),
                (Button::Right, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
                (Button::Right, false) => (MOUSEEVENTF_RIGHTUP, 0),
                (Button::Middle, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
                (Button::Middle, false) => (MOUSEEVENTF_MIDDLEUP, 0),
                (Button::Back, true) => (MOUSEEVENTF_XDOWN, u32::from(XBUTTON1)),
                (Button::Back, false) => (MOUSEEVENTF_XUP, u32::from(XBUTTON1)),
                (Button::Forward, true) => (MOUSEEVENTF_XDOWN, u32::from(XBUTTON2)),
                (Button::Forward, false) => (MOUSEEVENTF_XUP, u32::from(XBUTTON2)),
            };
            mouse(0, 0, data, flags)
        }
        Put::Wheel { delta, horizontal } => mouse(
            0,
            0,
            delta.cast_unsigned(),
            if horizontal {
                MOUSEEVENTF_HWHEEL
            } else {
                MOUSEEVENTF_WHEEL
            },
        ),
    };
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or(0);
    // SAFETY: one INPUT, read during the call, with its size.
    unsafe { SendInput(1, &raw const input, size) == 1 }
}

/// A one-pixel window with an empty cursor, the topmost of all: under the held pointer, the cursor shows nothing.
/// Windows shows a cursor for the window under it, so a program cannot hide it otherwise. Gone when dropped.
pub(crate) struct Blank {
    window: HWND,
    cursor: HCURSOR,
}

/// The window class's name, "jeopseon blank" in UTF-16 with its end.
const CLASS: &[u16] = &[
    0x6A, 0x65, 0x6F, 0x70, 0x73, 0x65, 0x6F, 0x6E, 0x20, 0x62, 0x6C, 0x61, 0x6E, 0x6B, 0,
];

impl Blank {
    pub(crate) fn new() -> Option<Blank> {
        // SAFETY: a null name asks for this process's own module.
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        // A 32 by 32 cursor that leaves every pixel as it is: all ones in the AND mask, all zeros in the XOR mask.
        let and = [0xFF_u8; 128];
        let xor = [0_u8; 128];
        // SAFETY: both masks are 32 rows of 32 bits, read during the call.
        let cursor = unsafe {
            CreateCursor(
                instance,
                0,
                0,
                32,
                32,
                and.as_ptr().cast(),
                xor.as_ptr().cast(),
            )
        };
        if cursor.is_null() {
            return None;
        }
        let class = WNDCLASSEXW {
            cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0),
            lpfnWndProc: Some(window_procedure),
            hInstance: instance,
            hCursor: cursor,
            lpszClassName: CLASS.as_ptr(),
            ..WNDCLASSEXW::default()
        };
        // SAFETY: class is filled in, its name a 'static string; registering it twice fails, which is checked.
        let registered = unsafe { RegisterClassExW(&raw const class) } != 0;
        // SAFETY: the class registered above, or before by this process; no parent, no menu, no creation data.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS.as_ptr(),
                ptr::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null(),
            )
        };
        if window.is_null() {
            // SAFETY: the class and the cursor made above, each undone once.
            unsafe {
                if registered {
                    UnregisterClassW(CLASS.as_ptr(), instance);
                }
                DestroyCursor(cursor);
            }
            return None;
        }
        Some(Blank { window, cursor })
    }

    /// Shows it at `(x, y)`, above every window, without taking the focus.
    pub(crate) fn show_at(&self, (x, y): (i32, i32)) {
        // SAFETY: the window this value made.
        unsafe {
            SetWindowPos(
                self.window,
                HWND_TOPMOST,
                x,
                y,
                1,
                1,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
    }

    pub(crate) fn hide(&self) {
        // SAFETY: the window this value made.
        unsafe { ShowWindow(self.window, SW_HIDE) };
    }
}

impl Drop for Blank {
    fn drop(&mut self) {
        // SAFETY: the window, the class and the cursor this value made, each undone once, the window first.
        unsafe {
            DestroyWindow(self.window);
            UnregisterClassW(CLASS.as_ptr(), GetModuleHandleW(ptr::null()));
            DestroyCursor(self.cursor);
        }
    }
}

unsafe extern "system" fn window_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: hands the window's own message to the default procedure.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
