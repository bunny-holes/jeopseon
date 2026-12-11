# input: the design

The `input` module takes this computer's mouse and keyboard when the pointer crosses an edge of its screen
(*capture*), and puts in the mouse and keyboard of another computer as if a person used them here (*emulation*). What
goes between the two computers, and when, stays with the app. This document says how two well-known projects do the
same on macOS and Windows, what goes wrong there, and what this module chooses. It comes before the code (#17).

## Licences: what was read, and how

jeopseon is MIT OR Apache-2.0. The projects below are GPL-2.0 (Deskflow), AGPL-3.0 (RustDesk) and GPL-3.0 (lan-mouse,
whose crates the apps use today). They were read to learn what the OS does and where it bites; nothing of theirs is
copied, translated or paraphrased into this repository. The code here is written from Apple's and Microsoft's
documentation and from the design below, which is in our own words. Links point at the commits read:

- Deskflow [`554230c`](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/) (28 November 2026). It renamed `OSXScreen` and `MSWindowsScreen` to
  `OSXComputer` and `MSWindowsComputer`; the files are in `src/lib/platform`.
- RustDesk [`8a94172`](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/) (11 December 2026), with its fork of enigo in `libs/enigo`.
- lan-mouse [`69958c6`](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/) (25 October 2026).

## How others do it

### Deskflow

**macOS, capture.** One event tap for every event type at the HID location, inserted first, able to drop events
([`OSXComputer.mm` L704](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L704)). When the pointer leaves for another computer,
the cursor is hidden and the mouse is disconnected from the cursor with `CGAssociateMouseAndMouseCursorPosition(false)`
([L819–L833](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L819-L833)); from then on motion is read from the event's delta fields
rather than from positions ([L1013–L1022](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L1013-L1022)). Hiding the cursor from
a process that is not in front needs a private window-server property, `SetsCursorInBackground`
([L667–L677](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L667-L677)). A key's repeat is read from the event's autorepeat field
([L1148](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L1148)). When the system disables the tap for taking too long, it is turned
back on; when it is disabled by the user's input, only an error is logged
([L1711–L1720](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L1711-L1720)). Secure Input is asked about so the app can tell the
user which program holds it ([L1825–L1834](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L1825-L1834)).

**macOS, emulation.** Keys go in through `IOHIDPostEvent` first and `CGEventPost` at the HID location when that
fails, each with flags computed from the modifiers Deskflow believes are down
([`OSXKeyState.cpp` L582–L676](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXKeyState.cpp#L582-L676)). Mouse events carry an event number and
deltas computed from the last position ([`OSXComputer.mm` L473–L501](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L473-L501)).
Events are posted without a source of their own, so nothing marks them as Deskflow's.

**Windows, capture.** `WH_KEYBOARD_LL` and `WH_MOUSE_LL` hooks
([`MSWindowsHook.cpp` L670–L672](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsHook.cpp#L670-L672)), installed on a thread of each
desktop with its own message loop ([`MSWindowsDesks.cpp` L649](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsDesks.cpp#L649)). The
mouse hook watches a zone along each edge and eats motion inside it
([`MSWindowsHook.cpp` L572–L620](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsHook.cpp#L572-L620)). Once the pointer has left, the
cursor is put back in the middle of the screen after every motion and the difference is sent; a difference about as
large as half the screen is taken for an artefact of that warp and dropped
([`MSWindowsComputer.cpp` L1228–L1270](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsComputer.cpp#L1228-L1270),
[L1364–L1410](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsComputer.cpp#L1364-L1410)). The cursor is hidden by a one-pixel window of
Deskflow's own under it ([`MSWindowsDesks.cpp` L562–L645](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsDesks.cpp#L562-L645)). A
low-level hook is not told whether a key down is a repeat
([`MSWindowsHook.cpp` L502](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsHook.cpp#L502)), so a down for the key that went down last
is taken for one ([`MSWindowsKeyState.cpp` L627–L637](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsKeyState.cpp#L627-L637)). Which
desktop takes input is checked, and the hooks follow it to the next one, which needs a service running as SYSTEM to
reach the secure desktop ([L827–L880](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsDesks.cpp#L827-L880)). Sleep and waking are
told by `WM_POWERBROADCAST`, and on Windows 10 waking only by `WM_TIMECHANGE`
([`MSWindowsComputer.cpp` L953–L975](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsComputer.cpp#L953-L975)).

**Windows, emulation.** `SendInput`, one event per call, with `dwExtraInfo` 0
([`MSWindowsDesks.cpp` L86–L107](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsDesks.cpp#L86-L107)). Keys by scan code, with the
extended flag when the scan code needs it ([`MSWindowsKeyState.cpp` L1165–L1200](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsKeyState.cpp#L1165-L1200)).
Relative motion turns the user's pointer acceleration off, moves, and turns it back on, a global setting changed for an
instant ([`MSWindowsDesks.cpp` L466–L492](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsDesks.cpp#L466-L492)).

**Keys held and repeats, both OSes.** The computer in control sends a repeat as its own message with a count; the
receiving side puts it in as that many presses and never repeats on its own
([`KeyState.cpp` L842](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/deskflow/KeyState.cpp#L842)). Every key put in is counted, and when the pointer
leaves the receiving computer everything still counted down is let go
([`KeyState.cpp` L942–L956](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/deskflow/KeyState.cpp#L942-L956),
[`Computer.cpp` L459–L463](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/deskflow/Computer.cpp#L459-L463)).

### RustDesk

RustDesk controls a whole remote desktop, not a pointer crossing an edge, but its controlled side puts input in just as
this module's emulation does, and has met the same trouble.

**Marks.** Its fork of enigo marks every event it posts: the event source user data on macOS and `dwExtraInfo` on
Windows carry one constant ([`macos_impl.rs` L45, L164–L170](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/libs/enigo/src/macos/macos_impl.rs#L164-L170),
[`win_impl.rs` L21](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/libs/enigo/src/win/win_impl.rs#L21)), so RustDesk can tell its own input from a person's.

**Flags.** On macOS, every event is posted with flags computed from the modifiers held, because the system otherwise
carries the previous event's flags into the next one; after a lock screen shortcut the next click came out with Command
and Control ([`macos_impl.rs` L147–L170](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/libs/enigo/src/macos/macos_impl.rs#L147-L170)).

**Clicks.** macOS takes a double click from the event's click state field, not from timing, so the fork counts clicks
that come within the system's double-click interval and writes the count in
([`macos_impl.rs` L267–L306](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/libs/enigo/src/macos/macos_impl.rs#L267-L306)). Windows counts by itself.

**Keys held.** Every key put in is recorded with the time it went down
([`input_service.rs` L505](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L505)). A key down for six minutes is let go by a
thread that looks every ten seconds, everything is let go when the process ends or a connection closes
([L934–L953](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L934-L953), [L1022–L1036](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L1022-L1036),
[`connection.rs` L5968–L5973](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/connection.rs#L5968-L5973)).

**Modifiers in step.** Every key event carries the modifiers held at the controlling side; a modifier down here but not
there is let go before the key goes in ([`input_service.rs` L1038–L1083](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L1038-L1083)),
except Control with Alt on Windows, which is AltGr.

**Timing.** On macOS, keys go in from one queue, each followed by about 12 ms of sleep: without it, a Shift let go just
before a letter sometimes still made a capital ([L865–L876](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L865-L876),
[L1585–L1597](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L1585-L1597)). Keys are posted at the session location, a choice it
notes can mix a person's mouse into a key put in ([L708–L740](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L708-L740)).

**The secure desktop.** On Windows, before each input, the thread checks that it is on the desktop that takes input and
switches to it when not ([`windows.rs` L1034](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/platform/windows.rs#L1034)); reaching the secure desktop needs
the service RustDesk installs as SYSTEM.

### lan-mouse, what the apps use now

lan-mouse's macOS emulation repeats a held key itself: a task posts the key again every interval until it is told to
stop ([`input-emulation/src/macos.rs` L108–L155](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-emulation/src/macos.rs#L108-L155)). The stop is a wake-up
that only reaches a task already waiting for it. If the up arrives while the task is between two waits, the wake-up is
lost: the key goes on repeating, and the code that waits for the task to end waits for ever, so nothing else is put in
either. That is the key that stayed down until the receiving computer was restarted. Its capture finds the edges from the
box around all displays ([`input-capture/src/macos.rs` L92–L113](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-capture/src/macos.rs#L92-L113)), which
misses an edge where displays of different sizes meet, and it hides the cursor with the same private property as
Deskflow ([L866](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-capture/src/macos.rs#L866)).

## What goes wrong

**Keys left down.** A down without its up leaves a key or button held: the connection drops, an up is lost or dropped,
the sending side stops capturing mid-chord, the process panics or is killed. Deskflow lets go of everything when the
pointer leaves; RustDesk on a timer, at exit and at disconnect. A repeat loop on the receiving side turns a lost up into
endless typing. Here: every key and button put in is tracked, and everything held is let go when the app asks, when the
handle is dropped and when the module's thread ends, panicking or not. Only a kill leaves a key down, and then one press
of that key lets it go: nothing here repeats it.

**Auto-repeat.** The OS repeats a held key on the computer the keyboard is on. If the receiving side repeats too, a
key types twice as often, or forever when the up is lost. Here: the receiving side never repeats. Capture reports each
of the OS's repeats as a key down marked as a repeat; emulation puts it in as a repeat (on macOS, the autorepeat field
set; on Windows, a down for a key already down, which Windows itself reports as a repeat to applications).

**Modifiers out of step.** A modifier can be down on one side and up on the other: the up was dropped, the capture
began with a modifier already held, or the receiving OS carries flags from earlier events. Here: emulation computes the
flags of every event from the modifiers it holds, posts modifier keys as modifier changes (on macOS), and a key down for
a held modifier without the repeat mark changes nothing. Capture does not report a key whose down it never saw (one held
when capture began) going up; the receiving side ignores an up for what it does not hold.

**macOS Secure Input.** While a password field or a terminal asks for Secure Input, keys go only to that program, and
event taps do not see them. If the pointer were on another computer then, the mouse would go there and the keys would
stay here, typed into the field. Here: capture does not begin while Secure Input is on, and a capture that is on ends
when Secure Input comes on; the app is told the capture was released. Which program holds it is not reported.

**Hiding, holding and warping the cursor.** On macOS, `CGDisplayHideCursor` affects the cursor only for the foreground
application in most cases ([Apple](https://developer.apple.com/documentation/coregraphics/cgdisplayhidecursor(_:))), and
the way around it is a private property; disconnecting the mouse from the cursor is also documented for the foreground
application ([Apple](https://developer.apple.com/documentation/coregraphics/cgassociatemouseandmousecursorposition(_:))).
Warping sets off a short suppression of local events, during which the cursor seems stuck. On Windows, `ShowCursor`
keeps a count per thread and only hides the cursor over that thread's windows, so a hook thread with no window cannot
hide it; the position a low-level hook reports is clamped to the desktop, so motion beyond an edge is lost. Here, on
macOS: the cursor is held where it crossed, by warping it back there whenever an event shows it moved, with the mouse
also disconnected and the suppression interval set to zero; motion is read from the deltas, which are not clamped. It is
hidden as far as the system allows a process that may not be in front; no private interface is used, so it can stay in
sight at the edge. On Windows: as Deskflow does, a one-pixel window of the module's own with an empty cursor is put under
the held cursor, and the cursor is confined there with `ClipCursor`; the cursor is held in the middle of a display, away
from the clamped borders, and put back where it crossed on release.

**Several displays and DPI.** Displays need not form a rectangle: an edge of one display may meet another display along
part of its length. An edge here is where the pointer is pushed out of the display it is on and no display lies beyond
that point. Display arrangements change (a lid closes, a display is added), so the displays are read again before each
check that finds the pointer on a display's border. macOS gives positions and deltas in points. On Windows, a low-level
mouse hook gives positions in physical pixels ([`MSLLHOOKSTRUCT`](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-msllhookstruct)),
whatever the process's DPI awareness; motion is divided by the scale of the display the pointer is on, so it goes out
in points as well, and emulation multiplies it back.

**macOS privacy permissions.** A tap that receives keys needs Accessibility (or root)
([Apple](https://developer.apple.com/documentation/coregraphics/cgevent/tapcreate(tap:place:options:eventsofinterest:callback:userinfo:))),
and listening to input needs Input Monitoring; posting events needs Accessibility. Without them a tap cannot be made and
posted events vanish without an error. Here: `start` checks first and returns which permission is missing; the app can
ask the system to show its prompt.

**Windows UIPI, the secure desktop and UAC.** `SendInput` may put input only into windows of the same or a lower
integrity level, and fails without saying it was UIPI
([`SendInput`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-sendinput)); low-level hooks of a
process that is not elevated do not see input for an elevated window either, unless the process has UI Access
([UI Automation security](https://learn.microsoft.com/windows/win32/winauto/uiauto-securityoverview)). The lock screen,
Ctrl+Alt+Del and the UAC prompt run on the secure desktop, which only a process running as SYSTEM can reach. Here: no
service and no elevation; an app that needs those runs elevated or with UI Access itself. When the desktop that takes
input is not the user's, capture ends and emulation puts nothing in, and says so in its log.

**Sleep and the lock screen.** Sleep and the lock screen take the input away without an up. On macOS the lock screen
holds Secure Input; on Windows it is the secure desktop. Both end a capture as above. The receiving side lets go of
everything when the app asks; an app that sees the other computer go quiet asks.

**Timeouts.** macOS disables a tap whose callback is slow (`tapDisabledByTimeout`) and can be turned back on. Windows
removes a low-level hook whose procedure takes longer than `LowLevelHooksTimeout` (at most one second) without telling
anyone, from Windows 7 on ([`LowLevelKeyboardProc`](https://learn.microsoft.com/windows/win32/winmsg/lowlevelkeyboardproc)).
Here: the callbacks only update state and send on a channel, never wait; a disabled tap is turned back on; a tap the
user's input disabled ends the capture.

**Floods.** Input from the network is a claim. A peer can send a key code that means nothing here, a motion of a million
points, or more input than the OS can take. Here: values out of range are dropped; the queue to the emulation thread is
bounded, and when it is full new motion, scrolling and downs are dropped while ups always get in, since an up only lets
go of what is held.

## Choices here

### Shape

Two handles, each with a thread of its own and no async runtime, as every jeopseon module has
(README, "How it is built"). The API is agreed with the owner before code: this section names its parts, not its final
form.

- `Capture` watches the edges it is given. When this computer's pointer crosses one, it captures: the cursor is held,
  this computer's mouse and keyboard reach no program here, and what the user does comes over a `std::sync::mpsc`
  channel as input, until the app releases it or the OS takes it away. Every crossing is followed by one release. The
  pointer moved by input put in here reaching an edge is told apart from a crossing: nothing is captured then.
- `Emulator` puts in what it is given, as if a person did it here, from its own thread, and lets go of everything it
  holds on `release_all`, on drop and when its thread ends. A clone-able handle lets a panic hook let go too.
- Input is one enum: motion in points, buttons, keys with a repeat mark, wheel notches in 120ths, smooth scrolling in
  points. Keys are named by their USB HID usage on the keyboard page, which says where a key is and not what it types,
  and which Microsoft's scan code table and Apple's virtual key codes both map from.
- One `Error` that tells a wrong value from a missing permission, a platform without this module, and a failed
  mechanism.

### Invariants

1. **Every down put in gets its up.** Emulation tracks the keys and buttons it put in. It lets go of them, in reverse
   order, when the app calls `release_all`, when the handle is dropped (the thread lets go before it ends), when its
   thread unwinds from a panic (a guard lets go as it drops), and from a panic hook through the clone-able handle. The
   other side going quiet is the app's to notice; it then calls `release_all`. An up for what is not held, and a second
   down without the repeat mark, change nothing. A down the OS refused is not counted as held.
2. **The receiving side does not repeat.** No timer here puts a key in again. A repeat comes from the sending side as a
   down with the repeat mark, and goes in as the OS's own repeat.
3. **What is put in is marked.** On macOS, events come from an event source of this module's with its user data set to
   one constant; on Windows, `dwExtraInfo` carries the same constant. Capture tells input with the mark from this
   computer's own hardware: marked motion reaching an edge is reported as reached, not crossed, and never captured, and
   only unmarked input counts as a person here.
4. **A bound on what queues up.** At most a fixed number of inputs wait for the emulation thread. Beyond it, motion,
   scrolling and downs are dropped and counted in the log; ups always get in.
5. **Every crossing is released once.** Capture reports the release after the ups of whatever it reported down and not
   yet up, so the app can pass them on before control moves.

### macOS

Capture: one tap at the HID location, inserted at the head, that may drop events, for mouse, scroll and key events,
on the module's thread with its run loop. Outside a capture it lets everything through and watches mouse motion for an
edge. On a crossing it notes the point, holds the cursor there (see above), hides it as far as it can, and from then on
drops every mouse, scroll and key event after turning it into input. Keys: `keyDown` and `keyUp` with the autorepeat
field for repeats, and `flagsChanged` turned into the down or up of the one modifier whose flag changed, by its key code.
Releasing shows the cursor, connects the mouse again, warps the cursor to where it crossed, and reports the ups and the
release. A tap disabled by timeout is turned on again; one disabled by user input, Secure Input coming on (checked
while captured), and the tap being lost all release. The tap is made with the `core-graphics` crate's safe event tap.

Emulation: an event source of the module's own (private state), its user data the mark. Keys by virtual key code, with
flags from the held modifiers; modifier keys as `flagsChanged` events. Motion moves the cursor from where it is by the
delta, kept on the displays, with the delta fields set (programs that lock the pointer read them) and the dragged event
type while a button is held. Clicks carry a click count for clicks that come within half a second and a few points of
the last one. Wheel notches go in as line scrolling, smooth scrolling as pixel scrolling. Events are posted at the HID
location, so a tap of this module sees marked motion reach an edge. Posting needs no main thread: only virtual key
codes are used, never the keyboard layout.

### Windows

Capture: `WH_KEYBOARD_LL` and `WH_MOUSE_LL` hooks installed by the module's thread, which runs a message loop and
nothing else, so the hook procedures return at once. The thread is per-monitor DPI aware, so the display rectangles it
reads are in the same physical pixels as the hook's positions. On a crossing it notes the point, moves the cursor to the
middle of the display, hides it under a one-pixel window of the module's with an empty cursor, confines it there with
`ClipCursor`, and from then on eats every mouse and key event after
turning it into input; motion is the hook's position less the middle, since an eaten motion leaves the cursor where it
was. Keys: the scan code and the extended flag give the HID usage; a down for a key already down is a repeat. Releasing
frees the cursor, puts it back where it crossed and reports the ups and the release. While captured, the thread checks
that the desktop taking input is still the user's.

Emulation: `SendInput` with `dwExtraInfo` set to the mark. Keys by scan code, layout-independent. Motion as an absolute
move on the virtual desktop from where the cursor is, so the user's pointer acceleration neither applies nor has to be
turned off. Wheel notches as `MOUSEEVENTF_WHEEL` and `MOUSEEVENTF_HWHEEL`; smooth scrolling as wheel deltas.

### Other platforms

Linux, iOS and the rest build, and `start` returns `Error::Unsupported`. Linux (Wayland's input capture portal and
libei, X11) comes when an app needs it.

### Bindings and unsafe code

jeopseon forbids unsafe code. On macOS that is kept: `core-graphics` 0.25 has a safe event tap, safe events, event
sources and cursor calls, and `objc2-core-graphics` has the permission checks and the session dictionary as safe
functions. On Windows, every function of the `windows` crate is an `unsafe fn`, and no MIT or Apache-2.0 crate found
wraps low-level hooks that can eat events, report the injected flag and `dwExtraInfo`, and stop from another thread
(willhook only listens; inputs is new). How to reach Win32 is the owner's decision (#17).

### Tests

Plain tests for the pure parts: what is held and its release order, the queue and its bound, the edges of display
layouts that are not rectangles, the key tables both ways, turning tap and hook data into input. Tests that need a
real screen, keyboard and mouse are ignored by default and short: they say in the log what they are about to do, and
end within seconds.

## Later

- Linux.
- Keeping Caps Lock and Num Lock in step between the two computers: for now a lock key goes in as a key and toggles the
  lock of the computer it goes into.
- Telling the app which program holds Secure Input.
- Following the secure desktop on Windows, which needs a service running as SYSTEM.
