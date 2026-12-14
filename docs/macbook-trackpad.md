# input: can the MacBook cursor stay still?

**Not with usable motion in any background configuration tested here.** With the trackpad seized through
the manager, 2,994 cursor samples showed no movement, but neither the HID callbacks nor the private
MultitouchSupport (MT) callback delivered anything to send. Without a seize, the same Mac delivered
hundreds of contact frames while moving the cursor. Keep the event tap and the return warp proposed
in [#32](https://github.com/bunny-holes/jeopseon/pull/32); don't offer device seizure as a replacement.

## How Universal Control takes input

The key is **a system HID service filter and an authorized client**, not just a faster tap. This
is static evidence from the arm64e binaries on macOS 27.3 (26C60), inspected with `dyld_info`
(`-objc`, `-disassemble`, `-imports`), `swift-demangle` and `codesign`. Addresses are unslid.

1. The executable in `/System/Library/CoreServices/UniversalControl.app` creates two
   `HIDEventSystemClient` instances with `initWithType:0` (Admin, `0x1001c00dc` and `0x1001c00fc`).
   The first setup calls `setEventHandler:`, `setMatching:`, sets `ClientEventFilter` to `[1]`
   (vendor-defined events), then `activate`. We found **no** `setEventFilterHandler:` or direct
   `IOHIDEventSystemClientRegisterEventFilterCallback` import in the app. A subscription is not a
   callback that consumes the original event.
2. The app passes data under `UniversalControlFilterState` to `setProperty:forKey:` at `0x1001bfcbc`.
   Its log formats distinguish per-service **filter**, **copy** and **notify** masks.
   `/System/Library/HIDPlugins/ServiceFilters/UniversalControlServiceFilter.plugin` (199.2.2)
   implements `HIDServiceFilter`. Its property path checks the client's connection entitlements
   (`0xf470` → `0x111a8` → `0x17668`, bit 0) before decoding `EnsembleHID.ServiceFilterReport`
   (`0xf520`); there is an `unauthorized client` branch. In this build IOKit sets that bit for
   `com.apple.private.hid.client.admin` (`0x184f4c0b0`–`0x184f4c0fc`).
3. The plug-in implements `filterEvent:` (`0x1127c`), calls `filterGroupedEvent`, and has
   `PointerFilter`, `ScrollFilter`, `DigitizerFilter`, `FluidTouchGestureFilter` and `KeyboardFilter`.
   [Apple's service-filter contract](https://github.com/apple-oss-distributions/IOHIDFamily/blob/777ccd9698845aadf711e32d843c8c9b777431d9/HID/PrivateHeaders/HIDServiceFilter.h)
   lets this stage return a modified event or `nil` to drop it. The plug-in builds vendor reports
   (page `0xff1a`, `0xd258`) and dispatches to a specific connection (`0x11f68` → `0x1115c` →
   `IOHIDEventSystemConnectionDispatchEvent`). The app checks `0xff1a` at `0x1001c0c98` and reads
   payload bytes at `0x1001c0ee4`. This is **not** the physical trackpad's `ff00:0c` interface.

This explains how the system can copy interpreted HID input to the agent while withholding it from
normal cursor processing. It does **not** prove the precise masks active during a handoff or that
the deltas have final macOS acceleration. No live Universal Control session was traced.
`HIDVirtualEventService` and `IOHIDEventCreateRelativePointerEvent` are consistent with recreating
input, not proof of capture. Cursor hide, warp and suppression calls are present too. The app has
`com.apple.private.hid.client.event-dispatch`, `com.apple.private.skylight.universal-control` and
`com.apple.hid.manager.user-access-device` as well as Admin. We did not establish a one-to-one gate
for these other calls or find evidence that SkyLight alone redirects physical motion.

## Can a normal process subscribe or filter?

Run 5 used `IOHIDEventSystemClientCreateWithType` without a seize or MT. All five constructors returned
objects. The type names below come from `IOHIDEventSystemClientGetTypeString`; there is no separate
Rich type in the 0–4 table. A service list is not evidence of access to its events.

| Type | `CopyServices` (Mouse services) | Relative pointer events / filter calls for relative motion |
| --- | --- | --- |
| 0 Administrative | null | 0 / 0 |
| 1 Monitor | 247 (1) | 0 / 0 |
| 2 Passive | 247 (1) | 0 / 0 |
| 3 Rate Controlled | 247 (1) | 0 / 0 |
| 4 Simple | 247 (1) | 0 / 0 |

For each client the Rust probe registered event and event-filter callbacks before scheduling on the
run loop. The filter would consume only relative pointer events. In 7.5 s the CG tap counted 834 moves
and 2,984 cursor samples gave **32,004.409 points**. No relative pointer callback could return
“consumed.” No HID scroll was counted, but CG also saw no scroll in this interval (143 in warm-up).

Run 6 used a Monitor with **no filter**. Including warm-up it saw 388 HID events, 146 of type Scroll,
zero of type Pointer and zero VendorDefined. CG saw 204 scroll events during warm-up and none during
the measured interval. The counts in runs 5 and 6 are top-level events, not nested events.
This is why “no pointer access” should not be read as “no HID events.” Run 7 would also inspect
children and count nonzero scroll values, but its unseized 90 s warm-up timed out without motion
or modifier changes. The scroll source, usable deltas and nested pointer delivery remain unverified.

[Apple's client header](https://github.com/apple-oss-distributions/IOHIDFamily/blob/777ccd9698845aadf711e32d843c8c9b777431d9/HID/Headers/HIDEventSystemClient.h)
requires event-monitor or Admin for pointer delivery and a separate event-filter entitlement for
generic filter callbacks. The corresponding private keys in IOKit include `com.apple.private.hid.client.event-monitor`
and `com.apple.private.hid.client.event-filter`. The latter is absent from the agent's signature;
the installed service filter is the important distinction. The Rust process had an ad hoc linker
signature, not a Developer ID signature. [Developer ID signing alone does not grant restricted entitlements](https://developer.apple.com/documentation/technotes/tn3125-inside-code-signing-provisioning-profiles).
The plug-in checks the connection, not merely the existence of a signature. We did not sign with a
Developer ID or try to impersonate an authorized client.

## Which device is the trackpad?

MacBook, macOS 27.3 (26C60), built-in trackpad only. The test process ran in the background with Input
Monitoring and Accessibility, without an Apple-only entitlement. No preferences were changed. The question is
whether a single interval can show **both** a stationary cursor and movement to send. Hiding a cursor or
moving it back after each event does not count.

| HID usage (page:usage, hex) | Registry entry on this boot |
| --- | --- |
| Generic Desktop Mouse `01:02` | `100000ccd` |
| Generic Desktop Pointer `01:01` | `100000ccd` |
| Digitizers Touch Pad `0d:05` | `100000ccd` |
| Apple vendor `ff00:0c` | `100000ccd` |
| Generic Desktop Keyboard `01:06` (built-in) | `100000caf` |

`IOHIDManagerCopyDevices` with Mouse and Pointer together returned **two handles to the same registry
entry**. `IOHIDDeviceGetService` and `IORegistryEntryGetRegistryEntryID` distinguish this from two devices.
The primary usage is Mouse; the other three matches select the same interface. Match by usage, deduplicate
by service identity before opening, and never hard-code these IDs. The keyboard has the same product string
but a different service. There was also a Karabiner virtual keyboard.

## Run log

The earlier Swift probes and the new standalone Rust probe use different measures. A zero **net displacement**
can hide an entire circle. The Rust probe sums distances between `CGEventCreate(NULL)` locations sampled with a
2 ms run-loop wait and counts events at a listen-only HID tap. It never warps the cursor. A zero path means no
movement **observed**, not proof that no motion occurred between samples. The test process keeps its manager
alive and opens the device exclusively on the first open, not as an upgrade from a shared open.

| Run | Configuration | Cursor (points) | MT frames | Other input |
| --- | --- | ---: | ---: | --- |
| Earlier, 10 s | Mouse + Pointer, first exclusive open succeeded, second `0xe00002c5` | 0.0 net | Not monitored | 0 HID values |
| Earlier, 10 s | MT first, manager opened shared, then Mouse device open returned 0 | 16,860 path | 934 | 922 with contacts |
| 1 | MT then Pointer device | 0.0 path | 0 | No modifier or motion evidence; inconclusive |
| 2 | MT then Pointer device, verified warm-up | 23.654 path | 0 | 0 reports, 0 values, 0 CG moves, 6 modifier changes |
| 3 | MT, `SetsCursorInBackground`, `CGAssociateMouseAndMouseCursorPosition(false)`, no seize | 1,492.364 path | 786 | 194 CG moves, 197 scroll events, 1 button down/up pair |
| 4 | Manager seizes `ff00:0c`, `IOHIDDeviceSuspend=false`, then `MTDeviceStart` | 0.000 path | 0 | 0 reports, 0 values, 0 CG moves, 8 modifier changes |
| 5 | Five HID clients with filters, no seize | 32,004.409 path | Not monitored | 834 CG moves, no HID relative pointer |
| 6 | MT, Monitor, private background property and one-point SkyLight region, no seize | 13,532.053 path | 769 | 507 CG moves, 2 button down/up pairs |
| 7 | Monitor warm-up only; no filter activated | No test | Not monitored | No user input confirmed; excluded |

From run 2, a warm-up required at least 100 points of motion and two modifier changes (asked for a Shift press
and release). With MT already running, it also required a one-finger path. The warm-up is excluded from the
7.5 s measurement. Glass marked the start, Hero the release. A separate 9 s alarm bounded the hold.
Run 2 had 174 warm-up frames and 167 CG moves. No motion arrived during the hold, but the nonzero sampled
path rules out claiming a perfect freeze. In run 3, both calls returned success and the entire path was
after the first 100 ms. The public association call is documented for the foreground.

Run 4 started after 8,228 points of movement, 1,034 CG moves and two modifier changes. MT deliberately
started **after** the seize. The property setter returned true. All Rust exclusive opens and closes returned 0.
In run 6 the process set `SetsCursorInBackground` and requested a one-point square at the cursor with
`SLSSetCursorRegionLock` on its own connection. Both operations and both resets returned 0, but all
13,532 points of movement were after the first 100 ms. The callback arrival interval for 763 pairs
of nonempty frames was 8.222 ms median, 8.637 ms p95 (about 122 Hz at the median).

The earlier Mouse-only probe opened shared before requesting a seize and scoped the manager to setup.
That is not proof of a sustained exclusive hold, nor can we tell which difference explains the result.
In runs 2 and 4 the warm-up confirms motion **before** capture; there was no independent sensor to verify
finger movement **during** a silent capture. We did not repeat the duplicate open.

## Timing, buttons and keyboard

- In run 3, 778 of 786 frames had contacts, 429 had multiple contacts. Over 7.5 s that is about 105
  callbacks/s including gaps. The median and 95th percentile of 769 consecutive nonempty frame timestamp
  intervals under 30 ms were both 8 ms (nominally 125 Hz). **Not a latency measurement:** callback entry
  (`CLOCK_UPTIME_RAW`) minus frame timestamp drifted from 4,162.862 to 4,163.065 seconds. The clocks
  are not aligned. No captured frame exists to time; a latency claim would need a calibrated clock mapping.
- The built-in keyboard did not have to be seized. Modifier changes still reached the tap during both
  verified seizures. A capture that must suppress local keys still needs its own keyboard handling.
  The test counted flag changes, not key identities or text; it does not prove delivery of every key.
- Tap-to-click was enabled (`Clicking=true`); the device reported force support and `ForceSuppressed=false`.
  Run 3 confirms macOS can still generate button and scroll events with MT active. No button events
  were observed in runs 2 or 4. There was no controlled tap, press or force-click sequence, so those
  zeros do not establish what a deliberate click would do.

## Where the APIs stop

- A public `IOHIDEventSystemClientCreateSimpleClient` found one Mouse service via `CopyServices` and
  `IOHIDServiceClientConformsTo`. The SDK's `IOHIDProperties.h` exposes settings such as acceleration
  and button mode, not a way to divert motion. `IOHIDDeviceSetProperty` with `IOHIDDeviceSuspend`
  controls delivery to **that client's callbacks**, not the system pointer. Don't change global preferences.
- [BetterTouchTool's developer](https://community.folivora.ai/t/public-private-apis/43479/2) describes
  private trackpad APIs. [MiddleClick](https://github.com/artginzburg/MiddleClick/blob/46a7fe7ebaca9cf8e5998f92d46706d03807f8ae/MiddleClick/TouchHandler.swift)
  observes private touch frames and posts clicks with Accessibility. Recognizing a gesture does not
  demonstrate exclusive access.
- [Karabiner-Elements](https://github.com/pqrs-org/Karabiner-Elements/blob/9231c440ec04755d0061c352ece58425821b7151/src/apps/CoreService/include/core_service/daemon/device_grabber.hpp)
  grabs input separately from [its DriverKit virtual keyboard and mouse](https://github.com/pqrs-org/Karabiner-DriverKit-VirtualHIDDevice).
  The latter need system extension approval, a privileged client and, to distribute a driver of one's own,
  Apple-approved DriverKit entitlements and signing. They solve output, not reading a seized trackpad.

## Cost and recommendation

If a future test delivers contacts with a still cursor, track a single contact by ID, difference its
positions in physical units, reset on lifts and finger-count changes, and apply sensitivity and acceleration.
For two fingers, distinguish centroid motion from pinch and rotation, then implement scroll phases,
direction and momentum. Prefer system button events when available; otherwise distinguish a short,
stationary tap from a drag, respect tap-to-click and secondary-click preferences, and calibrate pressure
and hysteresis separately for Force Touch. Avoid sending both a synthetic and a system click.

That is a gesture recognizer and tuning effort, not a different event-tap flag. Private MT calls and
contact layouts need runtime checks, a fallback on failure and retesting across hardware and macOS
updates. None of this recovers missing frames. An external relative mouse might supply raw X/Y on
exclusive open, before system acceleration; none was attached, so that is not a measured alternative.

For a background app, use the tap's deltas, hide the cursor where possible and move it back when
necessary. Release if the hold fails. This can approximate the appearance of a still cursor, but it
cannot promise that the local cursor never moves. A foreground-only mode would be a separate trade-off:
test the documented cursor association while active and release on focus loss.
