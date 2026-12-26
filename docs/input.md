# input: the design

The `input` module takes this computer's mouse, keyboard and Mac trackpad gestures when the pointer crosses an edge of its screen
(*capture*), and puts in another computer’s input as if a person used them here (*emulation*). What
goes between the two computers, and when, stays with the app. This document says how two well-known projects do the
same on macOS and Windows, what goes wrong there, and what this module chooses. It came before the code, and was kept
in step with it (#17).

## Licences: what was read, and how

jeopseon is MIT OR Apache-2.0. The projects below are GPL-2.0 (Deskflow), AGPL-3.0 (RustDesk) and GPL-3.0 (lan-mouse,
whose crates the apps use today). They were read to learn what the OS does and where it bites; nothing of theirs is
copied, translated or paraphrased into this repository. The code here is written from Apple's and Microsoft's
documentation and from the design below, which is in our own words. Links point at the commits read:

- Deskflow [`554230c`](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/) (28 November 2026). It renamed `OSXScreen` and `MSWindowsScreen` to
  `OSXComputer` and `MSWindowsComputer`; the files are in `src/lib/platform`.
- RustDesk [`8a94172`](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/) (11 December 2026), with its fork of enigo in `libs/enigo`.
- lan-mouse [`69958c6`](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/) (25 October 2026).

The gesture section links to observations in iss (0BSD), dockswipe and Hammerspoon (MIT), and WebKit's
two-clause BSD test header. Only numeric facts and event layouts were used. The Windows desktop-switching test
used interface identifiers from [VirtualDesktop](https://github.com/MScholtes/VirtualDesktop/blob/a725cbd3cdb9e977678eeaf034a7cc96d2e74bc6/VirtualDesktop11-24H2.cs)
(MIT) to create and remove a temporary desktop outside the module.

## How others do it

### Deskflow

**macOS, capture.** One event tap for every event type at the HID location, inserted first, able to drop events
([`OSXComputer.mm` L704](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L704)). When the pointer leaves for another computer,
the cursor is hidden and the mouse is disconnected from the cursor with `CGAssociateMouseAndMouseCursorPosition(false)`
([L819–L833](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L819-L833)); from then on motion is read from the event's delta fields
rather than from positions ([L1013–L1022](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L1013-L1022)), and every
captured event is dropped. That came in July 2026
([`96f544d`](https://github.com/deskflow/deskflow/commit/96f544de6d8b48deebb86405afb9fd8eec210342)); before it, each motion
warped the cursor back to the middle of the screen and the event was let through, as a comment there said the system did
not take the warp of a dropped event. Its issue [#10225](https://github.com/deskflow/deskflow/issues/10225) reports the
parting undone where the pointer leaves past the Dock or the menu bar, the cursor then moving on both computers. Hiding the cursor from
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
Deskflow ([L866](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-capture/src/macos.rs#L866)). It never
parts mouse and cursor: its tap, at the session location rather than HID, warps the cursor back to where it entered on
every motion, reads the motion from the delta fields and drops the event
([L519–L527](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-capture/src/macos.rs#L519-L527),
[L551](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-capture/src/macos.rs#L551)). It sets the local
events suppression interval of a session-state event source to 50 ms, with a comment that zero kept the warp from
holding ([L856–L861](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-capture/src/macos.rs#L856-L861)).

## What goes wrong

**Keys left down.** A down without its up leaves a key or button held: the connection drops, an up is lost or dropped,
the sending side stops capturing mid-chord, the process panics or is killed. Deskflow lets go of everything when the
pointer leaves; RustDesk on a timer, at exit and at disconnect. A repeat loop on the receiving side turns a lost up into
endless typing. Here: every key and button put in is tracked, and an up is posted for everything held when the app asks
and when the handle is dropped; where panics unwind, also as the module's thread unwinds from a panic of its own. Where they
abort, or when the process ends without dropping the handle, what is held may stay down: "When the process ends", below,
says case by case. A key left down is let go by one press of it on that computer: nothing here repeats it.

**Auto-repeat.** The OS repeats a held key on the computer the keyboard is on. If the receiving side repeats too, a
key types twice as often, or forever when the up is lost. Here: the receiving side never repeats. Capture reports each
of the OS's repeats as a key down marked as a repeat; emulation puts it in as a repeat (on macOS, the autorepeat field
set; on Windows, a down for a key already down, which Windows itself reports as a repeat to applications). macOS never
repeats a modifier or Caps Lock, while Windows repeats them as it does any key: on macOS a repeat of one is left out,
since posting it would be another change of the flags, which Caps Lock or a shortcut of modifiers alone may take for
another press.

**Modifiers out of step.** A modifier can be down on one side and up on the other: the up was dropped, the capture
began with a modifier already held, or the receiving OS carries flags from earlier events. Here: emulation computes the
flags of every event from the modifiers it holds, posts modifier keys as modifier changes (on macOS), and a key down for
a held modifier without the repeat mark changes nothing. Capture does not report a key whose down it never saw (one held
when capture began) going up; the receiving side ignores an up for what it does not hold.

**macOS Secure Input.** While a password field or a terminal asks for Secure Input, keys go only to that program, and
event taps do not see them. If the pointer were on another computer then, the mouse would go there and the keys would
stay here, typed into the field. Here: Secure Input is not detected. The system says whether it is on through
`IsSecureEventInputEnabled` (Carbon) or the session dictionary of `CGSessionCopyCurrentDictionary`, and neither has a
safe binding whose values can be read without unsafe code. The module's documentation says that keys stay here while it
is on. When the system turns the tap off for the user's input (`tapDisabledByUserInput`), the capture ends.

**Hiding, holding and warping the cursor.** On macOS, `CGDisplayHideCursor` affects the cursor only for the foreground
application in most cases ([Apple](https://developer.apple.com/documentation/coregraphics/cgdisplayhidecursor(_:))), and
the way around it is a private property; disconnecting the mouse from the cursor is also documented for the foreground
application ([Apple](https://developer.apple.com/documentation/coregraphics/cgassociatemouseandmousecursorposition(_:))).
Warping can briefly suppress local motion, making the cursor seem stuck. Neither call is documented
to wait on the other, and a warp may be taken a few motions after it is asked for. On Windows, `ShowCursor`
keeps a count per thread and only hides the cursor over that thread's windows, so a hook thread with no window cannot
hide it; the position a low-level hook reports may be clamped at the desktop's border, so motion beyond an edge can be
lost. An event tap that drops a mouse motion keeps it from programs, not from the cursor: the cursor follows the mouse
whatever the tap does, unless the two are disconnected. Here, on macOS: the mouse is disconnected from the cursor, which
stays where it crossed, and motion is read from the events' deltas, which go on at the border. The system may connect
them again without being asked (as programs come to the front), or not disconnect them for a process it does not count
as in front though it reports success, as it does for an app that captures from behind the program in front; then each
motion moves the cursor here while the input goes to the other computer. So while captured, each motion of this
computer's mouse is checked against where the cursor is held. A cursor found moved is disconnected again and warped
back, motion after motion, as lan-mouse does, for as long as the capture lasts: it never gets farther than a few
motions from where it crossed. Since a warp may be taken late, a cursor no farther from the hold than the last 8
motions could have moved it, and 2 points more, is held all the same. A cursor found farther than that is put back
too: the capture never ends for where the cursor is here, since dropping the other computer in the middle of what the
user does is far worse than a hidden cursor drifting a few points. Before #30 a cursor found more than 2 points away
on 8 motions in a row ended it, and where the system does not part them any steady stroke did, within a second; until
#37 one found farther than the last 8 motions explain, for 8 motions and 300 ms, did, and with a MacBook's trackpad
from behind that still came every second or two, the cursor 8 to 25 points off as the system took the warps late.
On release, capture reads the cursor again. If it is less than one point from the crossing on both axes, it needs
no further warp. If it moved or the read failed, capture puts it back before reconnecting the mouse. No distance
is added to the next stroke. A correction during capture can be the last one before release, so every warp, not
just the one on release, requests zero local event suppression on a combined-session source and restores that
source's previous interval immediately afterwards (#42). If the source could not be created, the warp still runs.
This is best effort: on macOS 27.3 the setter for this source also calls the window server, but Apple documents
the interval for events posted from the source, not for warps. Reading another source's interval does not test
whether a physical stroke resumes. The cursor is hidden as far as the system allows a
process that may not be in front, so it can stay in sight at the edge, unless the app allows the private property
Deskflow and lan-mouse use: then `SetsCursorInBackground` is set on the process's connection before the hide, and
cleared once the cursor is shown again after the app takes it back, or as the capture is dropped (#33). Its two calls
are looked up at run time, so a macOS without them still loads and the cursor then stays in sight, as without it. The events put in
come from a source whose suppression interval is zero, so they hold back none of this computer's own input. On Windows:
as Deskflow does, a one-pixel window of the module's own with an empty cursor is put under the held cursor; the cursor
is held in the middle of a display, away from the borders, and put back where it crossed on release. The hook eats
every move, so the cursor stays without being confined.

**Several displays and DPI.** Displays need not form a rectangle: an edge of one display may meet another display along
part of its length. An edge here is where the pointer is pushed out of the display it is on and no display lies beyond
that point. Display arrangements change (a lid closes, a display is added), so the displays are read again: on macOS at
most a second after the last read, on Windows every quarter second. macOS gives positions and deltas in points. On
Windows, a low-level mouse hook gives positions in physical pixels
([`MSLLHOOKSTRUCT`](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-msllhookstruct)), whatever the
process's DPI awareness; motion is divided by the scale of the display the pointer is on, so it goes out in points as
well, and emulation multiplies it back.

**macOS privacy permissions.** A tap that receives keys needs Accessibility (or root)
([Apple](https://developer.apple.com/documentation/coregraphics/cgevent/tapcreate(tap:place:options:eventsofinterest:callback:userinfo:))),
and listening to input needs Input Monitoring; posting events needs Accessibility. Without them a tap cannot be made and
posted events vanish without an error. Here: `start` checks first and returns which permission is missing; the app can
ask the system to show its prompt.

`CGPreflightPostEventAccess` and `CGPreflightListenEventAccess` go on saying what the permission was when the process
started. For Input Monitoring that is what the process has: macOS applies a change once it has ended, and offers to start
it again. Accessibility is given and taken while a process runs, and a tap that is left running without it can stall the
input of the whole Mac. The system decides anew each time a process asks for a tap that may hold events back, so
`permitted` asks for one and drops it. On macOS 27.3 it refused one for a tablet's pen to a process without Accessibility
and gave it to one with it, in 0.15 ms. A listening tap is no measure: it was given to both.

**Windows UIPI, the secure desktop and UAC.** `SendInput` may put input only into windows of the same or a lower
integrity level, and fails without saying it was UIPI
([`SendInput`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-sendinput)); low-level hooks of a
process that is not elevated do not see input for an elevated window either, unless the process has UI Access
([UI Automation security](https://learn.microsoft.com/windows/win32/winauto/uiauto-securityoverview)). The lock screen,
Ctrl+Alt+Del and the UAC prompt run on the secure desktop, which only a process running as SYSTEM can reach. Here: no
service and no elevation; an app that needs those runs its process as SYSTEM in the user's session (a service of its
own starts it there) or elevated or with UI Access itself. Capture and emulation follow the desktop that takes input
whenever the process may open it, as Deskflow and RustDesk do (above); a process that may not open it stays on its
desktop, where capture ends and emulation puts nothing in, and says so in its log. An app that runs as SYSTEM to reach
elevated windows may still leave the secure desktop to the person at the computer:
`Emulator::start_without_secure_desktop` follows it there too, but puts in only the ups of what was down before. A down
left without its up would stay down after the lock screen, and an up alone does nothing. A trackpad gesture is judged by
each key it goes in as: a pinch that ends there lets go of its Ctrl, and a swipe presses no shortcut. Windows shows
elevation prompts on the ordinary desktop when it is told not to dim it for them, and there the emulator cannot tell them
from an app.

**Windows with no mouse.** Windows draws the pointer only while it counts a mouse
([`GetSystemMetrics`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getsystemmetrics),
`SM_MOUSEPRESENT`). A computer only ever driven from another may have none, and the pointer put in then moves unseen,
on the sign-in screen as on the desktop. The MouseKeys accessibility feature makes Windows count one. Deskflow turns it
on for its client when no mouse is there, with the number pad still typing numbers while Num Lock is on, and since
2025 leaves it on: turning it off again lost the pointer for good
([deskflow/deskflow@51e467d](https://github.com/deskflow/deskflow/commit/51e467d4)). Here: emulation does the same, as
it looks for the desktop that takes input, and says once in its log when it turned MouseKeys on.

**Sleep and the lock screen.** Sleep and the lock screen take the input away without an up. On macOS the lock screen
holds Secure Input; on Windows it is the secure desktop. Both end a capture as above, the secure desktop even for a
process that follows it, since what was down stays on the desktop it left. The receiving side lets go of
everything when the app asks; an app that sees the other computer go quiet asks.

**Timeouts.** macOS disables a tap whose callback is slow (`tapDisabledByTimeout`) and can be turned back on. Windows
removes a low-level hook whose procedure takes longer than `LowLevelHooksTimeout` (at most one second) without telling
anyone, from Windows 7 on ([`LowLevelKeyboardProc`](https://learn.microsoft.com/windows/win32/winmsg/lowlevelkeyboardproc)).
Here: the callbacks only update state and send on a channel, never wait; either disabled tap ends capture before it is turned back on.

**Floods.** Input from the network is a claim. A peer can send a key code that means nothing here, a motion of a million
points, or more input than the OS can take. Here: values out of range are dropped (motion and smooth scrolling past
10 000 points or not finite, a wheel past a hundred notches); the queue to the emulation thread holds 256 inputs,
motion and scrolling waiting there join into one, and when it is full new motion, scrolling, gesture starts and changes, and downs are dropped while
ups always get in, as many as there are downs in, since an up only lets go of what is held.

## Choices here

### Shape

Two handles, each with a thread of its own and no async runtime, as every jeopseon module has
(README, "How it is built"). The owner agreed to this API before the code (#17):

- `Capture::start(&[Edge]) -> Result<(Capture, Receiver<Event>), Error>`, then `watch(&[Edge])`, `release()`,
  `release_to(Edge, along)` (#44), `watch_own_input(bool)` and `allow_private_cursor_hiding(bool)` (#33); dropping it
  releases and stops. `Event` is `Crossed { edge, along }`, `Reached { edge, along }`, `Input(Input)`, `Released` or
  `OwnInput`. One capture runs in a process at a time.
- `along` is where along the edge, over all displays together: 0 at the top or left end, 1 at the bottom or right end.
  The same fraction is the same place on a screen of any size, so the pointer goes on at the same height (#44).
- `Emulator::start() -> Result<Emulator, Error>`, or `start_without_secure_desktop()` (#60), then `put(Input)`,
  `enter(Edge, along)` (#44), `release_all()`, `take_refused() -> Refused` (#40) and `releaser() -> Releaser`, whose
  `release_all(patience) -> bool` waits at most `patience`, and not at all on the emulator's own thread. `Refused` holds
  the `Kind`s of input the OS refused since it was last taken: `Motion` (an entry too), `Button`, `Key`, `Wheel`, `Scroll`
  or `Gesture`, with no value of the input, so an app may log them.
- `Input` is `Motion { dx, dy }`, `ButtonDown(Button)`, `ButtonUp(Button)`, `KeyDown { key, repeat }`, `KeyUp(Key)`,
  `Wheel { dx, dy }`, `Scroll { dx, dy }` and `Gesture(Gesture)`. `Key` is a USB HID usage; there is no modifier mask: a modifier is a
  key like any other.
- `permitted(Permission)` and `ask(Permission)` for macOS's Accessibility and Input Monitoring.
- `Error` is `Invalid`, `Permission(Permission)`, `Unsupported` and `Failed`.

What each part is:

- `Capture` watches the edges it is given. When this computer's pointer crosses one, it captures: the cursor is held,
  this computer's mouse and keyboard reach no program here, and what the user does comes over a `std::sync::mpsc`
  channel as input, until the app releases it or the OS takes it away. Every crossing is followed by one release. The
  pointer moved by input put in here reaching an edge is told apart from a crossing: nothing is captured then.
- `Emulator` puts in what it is given, as if a person did it here, from its own thread, and lets go of everything it
  holds on `release_all`, on drop and, where panics unwind, when its thread unwinds. A clone-able handle lets a panic
  hook on another thread let go too.
- Input is one enum: motion in points, buttons, keys with a repeat mark, wheel notches in 120ths, smooth scrolling in
  points and trackpad gestures. Keys are named by their USB HID usage on the keyboard page, which says where a key is and not what it types,
  and which Microsoft's scan code table and Apple's virtual key codes both map from.
- One `Error` that tells a wrong value from a missing permission, a platform without this module, and a failed
  mechanism.
- Why each capture ended is one line under the target `jeopseon::input::capture`: `info` for a release by the app, a
  stop, or the OS taking the input. On macOS it says what the hold's motions found: how many there were, how many found the
  cursor moved and put it back (none where the system parts mouse and cursor), how many calls the system refused, and
  the farthest one found it, in points. On macOS, `local motion after release` gives two times in microseconds from
  release: the first nonzero local delta (`first_motion_us`) and the first such motion whose location is away from
  the crossing (`moved_us`). Both include any pause by the user. This measures the tap, not display refresh. A new
  capture or motion put in here ends the measurement without a line. These lines carry no key code or position.

### Invariants

1. **Every down put in gets its up.** Emulation tracks the keys and buttons it put in. It lets go of them, in reverse
   order, when the app calls `release_all`, when the handle is dropped (the thread lets go before it ends), when its
   thread unwinds from a panic (a guard lets go as it drops), and from a panic hook through the clone-able handle,
   which waits for the thread unless it runs on that thread (a panic there), where it cannot wait for itself. Letting
   go is posting an up for each; an up the OS refuses is logged and not tried again, and some OS calls do not say. With
   `panic = "abort"` nothing unwinds: see "When the process ends". The
   other side going quiet is the app's to notice; it then calls `release_all`. An up for what is not held, and a second
   down without the repeat mark, change nothing. A down the OS refused is not counted as held.
2. **The receiving side does not repeat.** No timer here puts a key in again. A repeat comes from the sending side as a
   down with the repeat mark, and goes in as the OS's own repeat, or not at all where the OS does not repeat that key.
   A repeat or an up the app puts after a release, sent before the other side heard of it, finds nothing held and
   changes nothing; only a new down presses the key again.
3. **What is put in is marked.** On macOS, events come from an event source of this module's with its user data set to
   one constant; on Windows, `dwExtraInfo` carries the same constant. Capture tells input with the mark from this
   computer's own hardware: marked motion reaching an edge is reported as reached, not crossed, and never captured, and
   only unmarked input counts as a person here.
4. **A bound on what queues up.** At most 256 inputs wait for the emulation thread. Beyond it, matching ups and gesture finishes still get in.
   Other input is dropped with a log line.
5. **Every crossing is released once.** Capture reports the release after the ups of whatever it reported down and not
   yet up, so the app can pass them on before control moves.

### Trackpad gestures

A Mac sends one `Input::Gesture` at each step. Forward `Phase::Began`, each `Changed`, then `Ended` or `Cancelled`
in order. Smart zoom is a single event. The Mac's trackpad settings decide what the Dock recognizes.
The receiving computer uses its own pointer, and a Mac its own gesture settings.

| Gesture | Units and positive direction | macOS | Windows |
| --- | --- | --- | --- |
| `System` with `Horizontal` | Cumulative transitions towards the desktop on the right, fingers left | Spaces | The desktop on that side: Win+Ctrl+Right or Left |
| `System` with `Vertical` | Cumulative transitions upwards | Mission Control or App Exposé | Up opens Task View (Win+Tab); down closes the Task View it opened (Escape), else nothing |
| `System` with `Pinch` | Cumulative transitions outwards | Show desktop or Launchpad where available | Spreading shows the desktop (Win+D), pinching hides it again; else pinching opens Start (Windows key) |
| `Magnify` | Fractional change per step, 0.1 enlarges by 10% | App pinch | Ctrl and the wheel at the pointer, a notch for each tenth |
| `Rotate` | Degrees per step, counterclockwise | App rotation | Nothing |
| `SmartZoom` | One request | App smart magnification | Nothing |

For system gestures one unit is a full transition. Velocity is signed transitions per second on release.
The emulator accepts one open gesture. It drops a second beginning, a change or finish without its own beginning,
and nonfinite or out-of-range values. Limits are ±8 transitions, ±100 transitions per second, magnification
greater than −1 and at most 4, and ±180 degrees per step. When 256 inputs wait, new starts, changes and smart
zooms are dropped. A matching end or cancellation always gets in. Capture cancels before `Released`, including
when either tap is disabled. On disconnect the app calls `release_all` or drops the emulator. Both cancel
what actually reached the OS, as does unwinding on the emulator thread.

**Mac session events.** An active tap at the head of the session passes through marked events, gestures begun
before capture, and everything outside capture. It [removes](https://developer.apple.com/documentation/coregraphics/cgeventtapcallback)
each step it forwards and the paired Dock marker. If the tap cannot start, a warning is logged and gestures stay local.
The receiving Mac posts the same types at the session tap with the source user data mark. No shortcut is sent.

These fields are undocumented and can change. Field 132 carries 1, 2, 4 or 8 for begin, change, end or cancel.
Type 30 with field 110 equal to 23 is Dock control. Field 123 selects horizontal (1), vertical (2) or pinch (3).
Field 124 carries progress and 129 or 130 carries velocity. Horizontal progress and velocity towards the next
desktop are positive on macOS 26 and negative on 27. Each Mac converts its own sign. A zero beginning waits
for direction before posting. Each Dock step precedes its type 29 companion. Older systems also use aliases
119, 134, 135, 139 and 165. On 27 the Dock needs flavor 3 (138) and a serialized IOHID queue in field 4205
with 16.16 progress and a velocity child on release. The field layout and signs come from
[iss](https://github.com/joshuarli/iss/blob/13d5dfbba1aaf1e711ca8b6896e3b9b2680dc76e/iss.c) and
[dockswipe](https://github.com/oomol-lab/dockswipe/blob/1a761f6f47bdb3259bdbac5d207fefd82fe364d8/dockswipe.m).

For apps, type 29 with field 110 equal to 8, 5 or 22 carries magnification (113), rotation (114) or smart zoom.
See [WebKit's field numbers](https://github.com/WebKit/WebKit/blob/main/Tools/TestRunnerShared/spi/CoreGraphicsTestSPI.h)
and [Hammerspoon's subtypes](https://github.com/Hammerspoon/hammerspoon/blob/f3928953b584a91ed74d0402ddd6dfb2f9b97629/extensions/eventtap/TouchEvents.h).
Two-finger page navigation still travels as `Scroll`. It preserves pixel deltas but loses scroll and momentum
phases, so a browser that tracks a phased swipe cannot rely on it for Back. A test with two local pages in
`WKWebView` on macOS 27 stayed on page two with back and forward gestures enabled.

**Windows: by what a gesture means.** Windows captures no gestures, and a program cannot put input into a touchpad
there: [`CreateSyntheticPointerDevice`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-createsyntheticpointerdevice)
makes touch and pen devices only, and asked for `PT_TOUCHPAD` it fails with error 87 (measured on Windows 11 25H2, in
the signed-in user's session and as SYSTEM in that session). Synthetic touch, used before, is not what a touchpad does
either: Windows takes three- and four-finger touch for its own gestures only where
[touch gestures](https://support.microsoft.com/en-gb/windows/hardware/input-devices/touch-gestures-for-windows) are
turned on in the touch settings, and two contacts zoom only an app that takes touch. So each gesture goes in as the keys
and the wheel that do there what a Windows precision touchpad does for the same intent (the touchpad list of the same
page), in plain code tested on every host (`src/input/meaning.rs`):

- **Pinch** holds Ctrl for the gesture and turns the vertical wheel, a notch (120) for each tenth of magnification. A
  zoom gesture an app leaves to Windows becomes `WM_MOUSEWHEEL` with `MK_CONTROL`
  ([Windows Touch Gestures Overview](https://learn.microsoft.com/windows/win32/wintouch/windows-touch-gestures-overview)),
  and Ctrl and the wheel is how Windows' programs zoom. Only whole notches go in, since many programs zoom a step for
  each message whatever its delta. The wheel goes to the window under the pointer where Windows scrolls inactive
  windows on hover, as on the computer measured; otherwise to the focus window
  ([`WM_MOUSEWHEEL`](https://learn.microsoft.com/windows/win32/inputdev/wm-mousewheel)). A Ctrl the user holds is
  neither pressed nor let go, and one pressed during the pinch stays down.
- **System swipes** do what they mean once the fingers lift: Windows' shortcuts follow no fingers. A swipe counts when
  what it travelled, and what it would travel in a quarter second at the speed it ended with, reach half a transition.
  Swipes captured on a Mac ended at 0.12 to 0.43 transitions and 2.5 to 5.9 transitions a second, so a flick counts and
  a swipe drawn back does not. A cancelled swipe does nothing. The shortcuts are Microsoft's
  ([Keyboard shortcuts in Windows](https://support.microsoft.com/en-us/accessibility/windows/keyboard-shortcuts-in-windows)).
- **Spaces** go to the desktop on that side, Win+Ctrl+Right or Left, as four fingers left or right on a touchpad do.
- **Mission Control** opens Task View with Win+Tab, as three fingers up do. Down closes it with Escape while no key or
  click came between: Win+Tab again leaves Task View open (measured). Up again while it is open does nothing.
- **App Exposé**, down otherwise, does nothing: Windows has no view of one program's windows. Three fingers down on a
  touchpad show the desktop, which is another intent.
- **Show desktop**, spreading, is Win+D; pinching back hides it again with Win+D. **Launchpad**, pinching otherwise,
  opens Start with the Windows key.
- **Rotation and smart zoom** do nothing. A Windows touchpad does neither, and Ctrl with the wheel would zoom, a
  surprise in place of a rotation.

Smooth scrolling and its momentum travel as `Scroll` and go in as wheel deltas below a notch, which reach the window as
they are (measured: deltas of 30 and −45 arrived as 30 and −45). The keys a gesture presses are marked like any input
put in, and their order is a shortcut's: down in order, up last first. What the last system gesture opened is
forgotten at the next key or click.

### When the process ends

What is let go depends on how the process ends and how the app is built: with `panic = "unwind"`, Rust's default, a
panic runs the drops of the panicking thread; with `panic = "abort"`, often chosen for release builds, the panic hook
runs on the panicking thread and the process ends right after it, with no drop anywhere.

| How it ends | Unwind | Abort |
| --- | --- | --- |
| The app calls `release_all`, or drops the `Emulator` | The thread posts an up for each key and button it holds. A drop returns once it has, and has ended | The same |
| An app's thread panics, and its unwinding drops the `Emulator` | The ups are posted by the drop | No drop: only the hook's `Releaser`, below |
| An app's thread panics, and the `Emulator` lives elsewhere | Nothing by itself: the process goes on, holding, until the app releases or drops it | Only the hook's `Releaser` |
| The panic hook of a thread other than the emulator's calls `Releaser::release_all(patience)` | The thread posts the ups while the hook waits, at most `patience`. True once it has, or had ended; false if not confirmed (below) | The same, then the process aborts. True: the ups were posted before that. False: unknown, as the thread may post some or all of them before the process ends |
| The emulator's own thread panics (in a call to the OS) | The hook's `Releaser` returns false at once, as the thread cannot wait for itself; the thread posts the ups as it unwinds, after the hook | The hook's `Releaser` returns false at once, and the process aborts: **no up is posted** |
| The process ends without a drop: `std::process::exit`, `main` returning while the `Emulator` lives in a static or another thread, a signal, a crash | **No up is posted** | **No up is posted** |

What the answer of `Releaser::release_all` says. True: the emulator's thread has handled the release, posting an up
for each key and button it held, last down first; or it had ended, which did the same as it ended. It does not say the
OS let each go: an up the OS refuses is logged and not tried again, macOS's posting answers nothing, and Windows says
nothing when input meets a window of a higher integrity level. False: the release was not confirmed, which is not to say
it failed. The patience ran out (the thread slow, or stuck, in a call to the OS); or the call ran on the emulator's own
thread; or that thread panicked while handling this release, which closes the answer's channel at once. After a false
the ups may still be posted: the release waits its turn in the queue and is handled while the process lives, the thread
that panicked posts them as it unwinds, and under abort the thread may post some or all of them between the timeout and
the end of the process. A larger patience is no help on the emulator's own thread, where it is not used.

To end cleanly, the app drops the `Emulator`, or calls `Releaser::release_all` with a patience and reads the answer,
before it ends the process, and calls it from its panic hook too. A key or button left down stays down on this computer
until it is pressed and let go here: nothing here repeats it, so it does not type on.

### macOS

Capture: one tap at the HID location, inserted at the head, that may drop events, for mouse, scroll and key events, on
the module's thread with its run loop. Outside a capture it lets everything through and watches mouse motion for an
edge. On a crossing it notes the point, holds the cursor there (see above), hides it as far as it can, and from then on
drops every mouse, scroll and key event after turning it into input, putting the cursor back whenever a motion finds
it moved, however far it ran (see above). What the hold took it gives back
once, however the capture ends (a release, the tap turned off by user input, the capture dropped,
its thread unwinding from a panic): the cursor where it crossed, the mouse
connected again, and one show for the hide the system took, none for one it refused, so the count of hides comes back to
where it was. Keys: `keyDown` and `keyUp` with the autorepeat
field for repeats, and `flagsChanged` turned into the down or up of the one modifier whose flag changed, by its key
code. Releasing corrects the cursor if needed, reconnects the mouse, shows the cursor and reports the ups
and the release. A timeout or a tap disabled by user input ends capture before the tap is turned on again. Caps Lock, one change of the flags, is reported as its down and its up. The HID tap is made with the
`core-graphics` crate's safe event tap; the thread runs its run loop in slices of 50 ms and reads the app's commands
between them, and a command cuts a slice short.

Grabbing the pointing devices (`IOHIDDeviceOpen` with `kIOHIDOptionsTypeSeizeDevice`) would keep the window server
from moving the cursor at all, and was weighed and left out (#33). IOHIDFamily lets a process that is not root seize a
device unless it is a keyboard; but a Mac's built-in and Magic trackpads move the cursor through the multitouch driver,
whose reports are touch frames, not motion. Tried on a MacBook whose only pointing device is the built-in trackpad, from
a process with Input Monitoring: the seize of the first device succeeded and the cursor stayed still for seconds of
moving on the trackpad, but no input value came to the device's or the manager's callbacks, so there was no motion to
send; the second device and a seize through the manager were refused as exclusive access (`0xe00002c5`). An external
mouse may send its X and Y, but before macOS's pointer acceleration, so the motion sent would not be the motion the user
feels, and a keyboard is seized only by an administrator. The system's own pointer sharing does this through private
entitlements of the HID event system that no other program can have.

Emulation: an event source of the module's own (the HID system's state), its user data the mark and its local events
suppression interval zero, through `objc2-core-graphics`. Keys by virtual key code, with flags from the held modifiers
(each with the bit of its side), Caps Lock as the session has it, and the keypad and Fn flags the system sets on the
keys that have them; modifier keys go in as `flagsChanged` events, which the system makes of a modifier's key code,
and a repeat of a modifier or of Caps Lock is left out.
Motion moves the cursor from where it is by the delta, kept on the displays, with the delta fields set (programs that
lock the pointer read them) and the dragged event type while a button is held. The system shows a moved cursor at its
old place for a moment, so for 50 ms after a move the next motion or click starts from where that move put it. Asked
each time instead, ten motions of 12 points posted together moved the cursor by 12 points, not 120 (#50). Clicks carry
a click count for clicks that come within half a second and a few points of the last one. Wheel notches go in as line
scrolling, smooth scrolling as pixel scrolling. Mouse and keyboard events are posted at the HID location, so a tap of
this module sees marked motion reach an edge.
Posting needs no main thread: only virtual key codes are used, never the keyboard layout. The location an event carries
is where the cursor goes; the system applies no acceleration to it.

### Windows

Capture: `WH_KEYBOARD_LL` and `WH_MOUSE_LL` hooks installed by the module's thread, which runs a message loop and
nothing else, so the hook procedures return at once. The thread is per-monitor DPI aware, so the display rectangles it
reads are in the same physical pixels as the hook's positions. On a crossing it notes the point, moves the cursor to the
middle of the display, hides it under a one-pixel window of the module's with an empty cursor, and from then on eats
every mouse and key event after turning it into input; motion is the hook's position less where the cursor is, since an
eaten motion leaves the cursor where it was, divided by the display's scale. Keys: the scan code and the extended flag
give the HID usage, Pause and Num Lock (both 0x45) their virtual key; a down for a key already down is a repeat. A key
that went down before the crossing stays here: its repeats are eaten and its up goes to the programs here. Releasing
puts the cursor back where it crossed, hides the window and reports the ups and the release. Every quarter second the
thread reads the displays again and looks which desktop takes input. When it is another the process may open, the
thread ends a capture, drops its hooks and its window (Windows moves no thread that has either), moves to that desktop
(`SetThreadDesktop`) and sets them again there; hooks it could not set are tried at the next tick. When it is one the
process may not open, the secure desktop to a process not running as SYSTEM, a capture ends there.

Emulation: `SendInput` with `dwExtraInfo` set to the mark, from the desktop that takes input: before an input, at most
every quarter second, and at once when Windows refuses one, the thread looks for it and moves there when the process
may open it; a refused input goes in once more after a move. Keys by scan code, layout-independent; Pause and Num Lock by
virtual key, since Windows reads their shared scan code as Num Lock's. Wheel notches as `MOUSEEVENTF_WHEEL` and
`MOUSEEVENTF_HWHEEL`; smooth scrolling as wheel deltas, three 120ths a point.

**Pointer acceleration is applied once.** The motion a capture reports is what the capturing OS made of the hand's
motion: macOS's deltas and the positions Windows' hook reports both come after that OS's acceleration. A relative
`SendInput` move (`MOUSEEVENTF_MOVE` alone) goes through the receiving computer's "Enhance pointer precision" curve
again, so the pointer would be accelerated twice, and further the faster the hand. Deskflow turns the setting off around
each relative move, a global change another program can see half done. Here no move is relative: the emulator reads
where the cursor is (`GetCursorPos`, in physical pixels on its per-monitor aware thread), adds the motion times the
scale of the display it is on, keeps what is below a pixel for the next motion, brings the point onto a display, and
sends `MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK` with the point's place on the scale of 0 to
65535 across the rectangle of all displays: the least value that Windows, which takes a value to `value × size / 65536`
rounded down, brings back to that pixel. Windows applies no acceleration to an absolute move. The cost: a program that
reads raw input sees absolute moves, not relative ones.

### Other platforms

Linux, iOS and the rest build, and `start` returns `Error::Unsupported`. Linux (Wayland's input capture portal and
libei, X11) comes when an app needs it.

### Bindings and unsafe code

On macOS, `core-graphics` 0.25 safely wraps the HID tap, displays and cursor. Its event enum has no Dock control
value. The session tap in `src/input/macos/sys.rs` uses the open event type of `objc2-core-graphics` 0.3. It catches
panics in the callback and invalidates the run loop source and port before dropping the callback. A safe binding
that takes arbitrary event types could replace it. Permissions, event sources and posting use safe functions. The
private property for hiding the cursor from behind, which no crate binds, is in the same file: it looks up
`_CGSDefaultConnection` and `CGSSetConnectionProperty` with `dlsym` and calls them, and only when the app asks (#33).
What could replace it: a public call that hides the cursor for a process that is not in front, if Apple adds one. On
Windows, every function of `windows-sys` and of the
`windows` crate is an `unsafe fn`, and no MIT or Apache-2.0 crate found wraps low-level hooks that can eat events,
report the injected flag and `dwExtraInfo`, and stop from another thread (willhook only listens; inputs is new).

The owner chose (#17): `unsafe_code` goes from `forbid` to `deny`, and OS FFI lives in one `sys.rs` per OS, the only
file that says `#![expect(unsafe_code, reason = "…")]`; nowhere else. For Windows that is `src/input/windows/sys.rs`,
through `windows-sys` 0.61. Each unsafe block there says in a `// SAFETY:` comment why it is sound; a panic in a hook
procedure is caught before it can unwind into Windows; and what leaves the file is the module's own types (`Hooked`,
`Put`, `Rect`, `Button`), never a type of `windows-sys`. What could replace it: a safe binding of the low-level hooks,
`SendInput` and the message loop, found or written here, would leave the file with no unsafe code.

### Tests

Plain tests for the pure parts: what is held and its release order, the queue and its bound, the edges of display
layouts that are not rectangles, the key tables both ways, the capture's state from crossing to release (the ups before
`Released`), and the emulator letting go when dropped, when the app's thread panics, when its own thread panics and from
a panic hook, with a fake OS in place of the real one. Tests unwind, so they do not show the abort cases above. A fake
OS that holds the emulator's thread inside each input until the test lets it go makes the races plain and the same on every run: a release or a drop while a down is going
in, the repeats and ups that come after a release, a `Releaser` told only once every up is posted, and a panic hook on the
emulator's own thread. A fake cursor counts the hides and shows and checks what a capture gives back on macOS, when the
system refuses a call, when the cursor moves though held, and when the capture is dropped or panics. Whether a macOS
hold finds the cursor held, moved or away is decided apart from the system calls, by plain code with plain tests: a cursor the system
parts from the mouse, one that each motion moves and each warp puts back (what the report of #30 saw), warps taken
late, a fast flick, and a cursor that runs away though put back, put back for as long as the hold lasts. A model system that may or may not part mouse and cursor, and may or may not take a warp, runs
ten seconds of strokes through the cursor's hold for each case. The macOS flags of
the modifiers held, side by side, and the keys the Mac does not repeat are
plain tests too. So are gesture phases, sign conversion, queue limits, event fields, the keys and the wheel each
gesture goes in as on Windows, and the kinds of input the OS refused.
One ignored Mac test checks Quartz fields without posting. Another posts and cancels a short swipe. An ignored Windows
test swipes up and down, and checks that Task View comes in front and goes again.

Tests that need a real screen, keyboard and mouse are ignored by
default and short (`tests/input.rs`), one test whose steps run one after the other, since they share the one pointer:
one capture runs at a time and its channel closes when it is dropped; input put in pushing at an edge is `Reached` once,
never a crossing or a person's input; and on a Mac, input with no mark, as this computer's own mouse and keyboard make
it, crosses the edge, a key goes down and the mouse moves while captured, and the release reports the key's up before
`Released` and returns the cursor to the crossing. The first unmarked move sent immediately after `Released` must
be local input. The desktop test moves the pointer to the right edge and part of the way back,
captures there briefly on a Mac, checks the phases of two swipes and the cancellation of a third on release,
presses F19 only while captured, and presses no button.

**Check a physical stroke on one Mac.** A posted move cannot tell whether the trackpad keeps moving the cursor.
When no other program is capturing at the right edge, run this in a terminal with Accessibility and Input Monitoring:

```sh
cargo run --locked --features input --example return_stroke
```

Within 15 seconds, slide to the right edge and immediately back to the left without lifting your finger. Do not
click or type. Crossing captures the mouse and keyboard once. The first leftward motion requests release; the
example gives up after half a second even if you keep pushing out. It sends nothing to another computer.

The example times the request to `Released`, then measures both the first `OwnInput` and the first observed
leftward cursor displacement from `Released`. It samples the cursor about every millisecond after `OwnInput`.
Only times are printed. Repeat slowly and quickly. Finger pauses and scheduling can lengthen a sample; these
are not display refresh times or a measurement of network delay.

## Later

- Linux.
- Keeping Caps Lock and Num Lock in step between the two computers: for now a lock key goes in as a key and toggles the
  lock of the computer it goes into.
- Detecting Secure Input on macOS, and telling the app which program holds it, once a safe binding can read it.
- Seeing a display change at once, through the system's reconfiguration callbacks, not within a second.
- Hiding the cursor on macOS from a process the system does not count as in front through a public interface. Every
  public way found needs the process in front or a window under the cursor; the private property is used when the app
  allows it (#33).
