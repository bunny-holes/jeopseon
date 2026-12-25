# input 설계 <!-- input: the design -->

`input` 모듈은 포인터가 화면 가장자리를 넘으면 이 컴퓨터의 마우스와 키보드, Mac의 트랙패드 제스처를 잡고(*캡처*),
다른 컴퓨터의 입력을 여기서 사람이 쓰듯 넣는다(*에뮬레이션*). 두 컴퓨터 사이에 무엇을 언제 보낼지는 앱이 정한다.
이 문서에서는 잘 알려진 두 프로젝트가 macOS와 Windows에서 같은 일을 하는 방법과 그때 겪는 문제, 이 모듈이 택한 방법을 설명한다.
코드보다 먼저 썼고 이후에도 코드와 맞추어 왔다(#17).

## 라이선스와 참고한 자료 <!-- Licences: what was read, and how -->

jeopseon의 라이선스는 MIT OR Apache-2.0이다. 아래 프로젝트는 각각 GPL-2.0(Deskflow), AGPL-3.0(RustDesk),
GPL-3.0(현재 앱들이 크레이트를 쓰는 lan-mouse)이다. 운영체제가 어떻게 동작하고 어디서 문제가 생기는지 알아보려고 읽었다.
이 저장소에 그 내용을 복사하거나 번역하거나 바꿔 쓰지 않았다. 여기 코드는 Apple과 Microsoft의 문서와 우리 말로 쓴 아래 설계에 따라 작성했다.
링크는 읽은 커밋을 가리킨다.

- Deskflow [`554230c`](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/)(2026년 11월 28일). `OSXScreen`과 `MSWindowsScreen`의 이름을 `OSXComputer`와 `MSWindowsComputer`로 바꿨다. 파일은 `src/lib/platform`에 있다.
- RustDesk [`8a94172`](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/)(2026년 12월 11일). 자체 포크한 enigo가 `libs/enigo`에 있다.
- lan-mouse [`69958c6`](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/)(2026년 10월 25일).

제스처 절에서는 iss(0BSD), dockswipe와 Hammerspoon(MIT), WebKit의 테스트 헤더(BSD 2조항)를 링크했다.
숫자와 이벤트의 필드 배치만 참고했다. Windows 데스크톱 전환을 시험할 때는 모듈 밖에서 임시 데스크톱을 만들고 지우기 위해
[VirtualDesktop](https://github.com/MScholtes/VirtualDesktop/blob/a725cbd3cdb9e977678eeaf034a7cc96d2e74bc6/VirtualDesktop11-24H2.cs)(MIT)의 인터페이스 식별자를 참고했다.

## 다른 프로젝트의 방식 <!-- How others do it -->

### Deskflow <!-- Deskflow -->

**macOS 캡처.** HID 위치 맨 앞에 모든 종류의 이벤트를 대상으로 이벤트를 버릴 수 있는 탭 하나를 둔다([`OSXComputer.mm` L704](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L704)).
포인터가 다른 컴퓨터로 넘어가면 커서를 숨기고 `CGAssociateMouseAndMouseCursorPosition(false)`로 마우스와 커서의 연결을 끊는다([L819–L833](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L819-L833)).
그때부터 위치 대신 이벤트의 델타 필드에서 이동량을 읽고([L1013–L1022](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L1013-L1022)) 캡처한 이벤트는 모두 버린다.
이 방식은 2026년 7월에 들어왔다([`96f544d`](https://github.com/deskflow/deskflow/commit/96f544de6d8b48deebb86405afb9fd8eec210342)).
그 전에는 움직일 때마다 커서를 화면 가운데로 되돌리고 이벤트는 통과시켰다. 이벤트를 버리면 시스템이 그 위치 옮기기를 받아들이지 않는다는 주석이 있었다.
이슈 [#10225](https://github.com/deskflow/deskflow/issues/10225)는 Dock이나 메뉴 막대 쪽으로 포인터가 떠나면 연결 끊기가 풀려 두 컴퓨터의 커서가 함께 움직인다고 보고한다.
앞에 있지 않은 프로세스가 커서를 숨기려면 윈도 서버의
비공개 속성 `SetsCursorInBackground`가 필요하다([L667–L677](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L667-L677)). 키 반복은 이벤트의 자동 반복 필드에서 읽는다([L1148](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L1148)).
처리가 늦어 시스템이 탭을 끄면 다시 켠다. 사용자 입력으로 꺼지면 오류만 기록한다([L1711–L1720](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L1711-L1720)).
어느 프로그램이 보안 입력을 쓰는지 사용자에게 알릴 수 있도록 보안 입력 상태를 조회한다([L1825–L1834](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L1825-L1834)).

**macOS 에뮬레이션.** 키는 먼저 `IOHIDPostEvent`로 넣고 실패하면 HID 위치의 `CGEventPost`로 넣는다.
각각 Deskflow가 눌렸다고 보는 보조 키에서 계산한 플래그를 붙인다([`OSXKeyState.cpp` L582–L676](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXKeyState.cpp#L582-L676)).
마우스 이벤트에는 이벤트 번호와 지난 위치에서 계산한 델타를 담는다([`OSXComputer.mm` L473–L501](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/OSXComputer.mm#L473-L501)).
별도 소스 없이 이벤트를 보내므로 Deskflow의 입력임을 나타내는 표식은 없다.

**Windows 캡처.** 데스크톱마다 자체 메시지 루프가 있는 스레드([`MSWindowsDesks.cpp` L649](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsDesks.cpp#L649))에 `WH_KEYBOARD_LL`과 `WH_MOUSE_LL` 훅([`MSWindowsHook.cpp` L670–L672](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsHook.cpp#L670-L672))을 설치한다.
마우스 훅은 가장자리를 따라 구역을 지켜보다가 그 안의 이동을 가로챈다([`MSWindowsHook.cpp` L572–L620](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsHook.cpp#L572-L620)).
포인터가 넘어가면 움직일 때마다 커서를 화면 가운데로 되돌리고 차이를 보낸다.
화면 절반만큼 큰 차이는 커서를 옮긴 탓으로 보고 버린다([`MSWindowsComputer.cpp` L1228–L1270](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsComputer.cpp#L1228-L1270), [L1364–L1410](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsComputer.cpp#L1364-L1410)).
자체 1픽셀 창을 커서 아래에 두어 커서를 숨긴다([`MSWindowsDesks.cpp` L562–L645](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsDesks.cpp#L562-L645)). 저수준 훅으로는 키 누름이 반복인지 알 수 없어([`MSWindowsHook.cpp` L502](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsHook.cpp#L502))
마지막으로 누른 키가 다시 들어오면 반복으로 본다([`MSWindowsKeyState.cpp` L627–L637](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsKeyState.cpp#L627-L637)). 어느 데스크톱이 입력을 받는지 확인해 훅을 옮긴다.
보안 데스크톱에 접근하려면 SYSTEM으로 실행하는 서비스가 필요하다([L827–L880](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsDesks.cpp#L827-L880)).
절전과 복귀는 `WM_POWERBROADCAST`로, Windows 10에서 복귀는 `WM_TIMECHANGE`로만 알 수 있다([`MSWindowsComputer.cpp` L953–L975](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsComputer.cpp#L953-L975)).

**Windows 에뮬레이션.** `dwExtraInfo`를 0으로 두고 `SendInput`을 한 번 호출할 때 이벤트 하나를 넣는다([`MSWindowsDesks.cpp` L86–L107](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsDesks.cpp#L86-L107)).
키는 스캔 코드로 넣고 필요한 코드에 확장 플래그를 붙인다([`MSWindowsKeyState.cpp` L1165–L1200](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsKeyState.cpp#L1165-L1200)).
상대 이동은 사용자의 포인터 가속을 끄고 움직인 다음 다시 켠다. 잠시 전역 설정이 바뀐다([`MSWindowsDesks.cpp` L466–L492](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/platform/MSWindowsDesks.cpp#L466-L492)).

**두 운영체제의 키 누름과 반복.** 제어하는 컴퓨터는 반복 횟수를 별도 메시지로 보낸다.
받는 쪽은 그만큼 키를 눌러 넣고 스스로 반복하지 않는다([`KeyState.cpp` L842](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/deskflow/KeyState.cpp#L842)).
넣은 키를 모두 세었다가 포인터가 받는 컴퓨터를 떠날 때 아직 눌린 것으로 센 키를 전부 뗀다([`KeyState.cpp` L942–L956](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/deskflow/KeyState.cpp#L942-L956), [`Computer.cpp` L459–L463](https://github.com/deskflow/deskflow/blob/554230c8fd885af8b54f1ba54bbce61f4be2f5c0/src/lib/deskflow/Computer.cpp#L459-L463)).

### RustDesk <!-- RustDesk -->

RustDesk는 가장자리를 넘는 포인터 대신 원격 데스크톱 전체를 제어한다. 그래도 제어받는 쪽에서 이 모듈처럼 입력을 넣으며 같은 문제를 겪었다.

**표식.** 자체 포크한 enigo는 보내는 이벤트마다 macOS의 이벤트 소스 사용자 데이터와 Windows의 `dwExtraInfo`에
같은 상수를 넣어([`macos_impl.rs` L45, L164–L170](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/libs/enigo/src/macos/macos_impl.rs#L164-L170), [`win_impl.rs` L21](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/libs/enigo/src/win/win_impl.rs#L21)) RustDesk의 입력과 사람의 입력을 구별한다.

**플래그.** macOS에서 누르고 있는 보조 키로 플래그를 계산해 모든 이벤트에 붙인다.
그러지 않으면 시스템이 직전 이벤트의 플래그를 이어 쓴다. 화면 잠금 단축키 뒤에 클릭했을 때 Command와 Control이 따라온 적이 있다([`macos_impl.rs` L147–L170](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/libs/enigo/src/macos/macos_impl.rs#L147-L170)).

**클릭.** macOS는 이벤트의 클릭 상태 필드를 보고 더블 클릭을 판단한다.
그래서 시스템의 더블 클릭 시간 안에 들어오는 클릭을 세어 그 수를 적는다([`macos_impl.rs` L267–L306](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/libs/enigo/src/macos/macos_impl.rs#L267-L306)). Windows는 직접 센다.

**누른 키.** 넣은 키마다 누른 시각을 기록한다([`input_service.rs` L505](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L505)). 10초마다 확인하는 스레드가 6분 동안 눌린 키를 떼고,
프로세스가 끝나거나 연결이 닫히면 모두 뗀다([L934–L953](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L934-L953), [L1022–L1036](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L1022-L1036), [`connection.rs` L5968–L5973](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/connection.rs#L5968-L5973)).

**보조 키 동기화.** 키 이벤트마다 제어하는 쪽에서 누른 보조 키를 담는다.
여기서만 눌린 보조 키는 키를 넣기 전에 뗀다([`input_service.rs` L1038–L1083](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L1038-L1083)). Windows의 Control과 Alt 조합은 AltGr이므로 예외다.

**시점.** macOS에서는 큐 하나에서 키를 넣고 매번 약 12밀리초 쉰다. 쉬지 않으면 문자 직전에 Shift를 떼도 가끔 대문자가 됐다([L865–L876](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L865-L876), [L1585–L1597](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L1585-L1597)).
키는 세션 위치에 보낸다. 이때 사람이 쓰는 마우스 입력과 넣은 키가 섞일 수 있다고 적었다([L708–L740](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/server/input_service.rs#L708-L740)).

**보안 데스크톱.** Windows에서는 입력마다 스레드가 입력을 받는 데스크톱에 있는지 확인하고 필요하면 옮긴다([`windows.rs` L1034](https://github.com/rustdesk/rustdesk/blob/8a9417231c921530d75dc7426c44077c27629ced/src/platform/windows.rs#L1034)).
보안 데스크톱에 접근하려면 RustDesk가 SYSTEM으로 설치한 서비스가 필요하다.

**마우스가 없는 Windows.** Windows는 마우스가 있다고 셀 때만 포인터를 그린다(`SM_MOUSEPRESENT`). 다른 컴퓨터로만 다루는 컴퓨터에는 마우스가 없을 수 있고, 그러면 넣은 포인터가 로그인 화면에서도 바탕화면에서도 보이지 않게 움직인다. 손쉬운 사용의 마우스 키(MouseKeys)를 켜면 Windows가 마우스가 있다고 센다. Deskflow는 마우스가 없을 때 클라이언트에서 이것을 켜고(Num Lock이 켜져 있으면 숫자 키패드는 숫자를 친다), 2025년부터는 다시 끄지 않는다. 끄면 포인터를 아예 잃었기 때문이다([deskflow/deskflow@51e467d](https://github.com/deskflow/deskflow/commit/51e467d4)). 여기서는: 넣기가 입력을 받는 데스크톱을 찾을 때 같은 일을 하고, 마우스 키를 켰으면 로그에 한 번 말한다.

### 지금 앱들이 쓰는 lan-mouse <!-- lan-mouse, what the apps use now -->

lan-mouse의 macOS 에뮬레이션은 누른 키를 직접 반복한다. 중지 신호를 받을 때까지 작업이 일정 간격으로 키를 다시 보낸다([`input-emulation/src/macos.rs` L108–L155](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-emulation/src/macos.rs#L108-L155)).
신호는 이미 기다리는 작업만 깨운다. 두 대기 사이에 키를 떼면 신호가 사라진다.
키는 계속 반복되고 작업이 끝나기를 기다리는 코드는 영원히 기다리므로 다른 입력도 들어가지 않는다.
받는 컴퓨터를 다시 시작할 때까지 키가 눌려 있던 이유다. 캡처는 모든 디스플레이를 둘러싼 사각형에서 가장자리를 찾아([`input-capture/src/macos.rs` L92–L113](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-capture/src/macos.rs#L92-L113))
크기가 다른 디스플레이가 맞닿은 곳의 가장자리를 놓친다. Deskflow와 같은 비공개 속성으로 커서를 숨긴다([L866](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-capture/src/macos.rs#L866)).
마우스와 커서의 연결은 끊지 않는다. HID가 아닌 세션 위치의 탭이 움직일 때마다 커서를 들어간 자리로 되돌리고 델타 필드에서 이동량을 읽은 뒤 이벤트를 버린다([L519–L527](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-capture/src/macos.rs#L519-L527), [L551](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-capture/src/macos.rs#L551)).
세션 상태 이벤트 소스의 로컬 이벤트 억제 시간을 50ms로 두며, 0이면 위치 옮기기가 유지되지 않았다는 주석이 있다([L856–L861](https://github.com/feschber/lan-mouse/blob/69958c625163649b69e27d0a6fb5a3edd596a467/input-capture/src/macos.rs#L856-L861)).

## 생기는 문제 <!-- What goes wrong -->

**키가 눌린 채 남는다.** 누른 뒤 떼는 이벤트가 없으면 키나 버튼이 계속 눌려 있다.
연결이 끊기거나 떼는 이벤트가 유실되거나 버려질 수 있다. 조합 키 도중에 보내는 쪽이 캡처를 멈추거나 프로세스가 패닉을 일으키거나 강제 종료되기도 한다.
Deskflow는 포인터가 떠날 때, RustDesk는 타이머가 울릴 때와 종료하거나 연결이 끊길 때 모두 뗀다.
받는 쪽에 반복 루프가 있으면 떼는 이벤트 하나가 사라져도 끝없이 입력된다.
여기서는 넣은 키와 버튼을 모두 추적하고 앱이 요청하거나 핸들을 놓으면 누른 것을 모두 떼도록 이벤트를 보낸다.
패닉으로 스택을 푸는 방식이면 모듈의 스레드 자체에서 패닉이 일어나 스택을 풀 때도 보낸다.
즉시 중단하거나 핸들을 놓지 않고 프로세스가 끝나면 눌린 채 남을 수 있다. 아래 ‘프로세스가 끝날 때’에 경우별로 적었다.
여기서 반복하지 않으므로 남은 키는 그 컴퓨터에서 한 번 눌렀다 떼면 풀린다.

**자동 반복.** 키보드가 있는 컴퓨터의 운영체제가 누른 키를 반복한다. 받는 쪽도 반복하면 두 배로 입력되고 떼는 이벤트가 사라지면 끝없이 입력된다.
여기서는 받는 쪽이 반복하지 않는다. 캡처는 운영체제가 반복할 때마다 반복 표시를 붙인 누름을 보낸다.
에뮬레이션은 macOS에서 자동 반복 필드를 설정하고 Windows에서 이미 눌린 키를 다시 눌러 넣는다. Windows가 이를 응용 프로그램에 반복으로 알린다.
Windows는 보조 키와 Caps Lock도 반복하지만 macOS는 둘 다 반복하지 않는다.
macOS에서는 이 반복을 버린다. 보내면 플래그가 또 바뀌어 Caps Lock이나 보조 키만으로 된 단축키가 한 번 더 눌린 것으로 해석될 수 있다.

**보조 키가 어긋난다.** 떼는 이벤트가 사라지거나 누른 채로 캡처를 시작하거나 받는 운영체제가 이전 플래그를 이어 쓰면 한쪽에서만 보조 키가 눌릴 수 있다.
여기서는 에뮬레이션이 누르고 있는 보조 키로 모든 이벤트의 플래그를 계산하고 macOS에서 보조 키를 보조 키 변경으로 보낸다.
이미 누른 보조 키가 반복 표시 없이 들어와도 바뀌는 것이 없다. 캡처가 누름을 보지 못한 키(캡처 전에 누른 키)를 떼도 알리지 않는다.
받는 쪽은 누르지 않은 키를 떼는 이벤트를 무시한다.

**macOS 보안 입력.** 암호 필드나 터미널이 보안 입력을 요청하는 동안 키는 해당 프로그램에만 전달되고 이벤트 탭에는 보이지 않는다.
포인터가 다른 컴퓨터에 있으면 마우스는 그쪽에 가고 키는 여기 남아 필드에 입력된다.
여기서는 보안 입력을 감지하지 않는다. 시스템은 `IsSecureEventInputEnabled`(Carbon)나 `CGSessionCopyCurrentDictionary`의
세션 사전으로 상태를 알리지만 둘 다 unsafe 코드 없이 값을 읽을 안전한 바인딩이 없다.
모듈 문서에 켜진 동안 키가 여기에 남는다고 적었다. 사용자 입력 때문에 시스템이 탭을 끄면(`tapDisabledByUserInput`) 캡처가 끝난다.

**커서 숨기기와 고정, 위치 옮기기.** macOS에서 `CGDisplayHideCursor`는 대개 앞에 있는 앱에서만 동작하며([Apple](https://developer.apple.com/documentation/coregraphics/cgdisplayhidecursor(_:)))
이를 피하려면 비공개 속성이 필요하다. 마우스와 커서의 연결을 끊는 일도 앞에 있는 앱을 대상으로 문서화되어 있다([Apple](https://developer.apple.com/documentation/coregraphics/cgassociatemouseandmousecursorposition(_:))).
커서를 옮기면 잠시 로컬 이동이 억제되어 커서가 멈춘 듯 보일 수 있다. 두 호출 모두 서로를 기다린다고 문서화되어 있지 않으며 위치 옮기기는 요청한 뒤 몇 번의 이동이 지나서 반영될 수 있다.
Windows의 `ShowCursor`는 스레드별로 횟수를 세고
그 스레드의 창 위에서만 숨기므로 창 없는 훅 스레드로는 숨길 수 없다. 저수준 훅이 알리는 위치가 데스크톱 경계에서 잘리면 경계 밖의 이동이 사라질 수 있다.
이벤트 탭에서 이동을 버려도 프로그램에만 전달되지 않을 뿐, 연결을 끊지 않으면 커서는 마우스를 따라간다.

여기서는 macOS에서 마우스와 커서의 연결을 끊고 커서를 넘어간 자리에 둔다. 경계에서도 계속 들어오는 이벤트 델타로 이동량을 읽는다.
프로그램이 앞으로 나올 때처럼 시스템이 알아서 다시 연결하거나, 앞에 있다고 보지 않는 프로세스에 성공을 알려 주고도 연결을 끊지 않을 수 있다.
앞의 프로그램 뒤에서 캡처하는 앱이 그런 경우다. 그러면 이동할 때마다 입력이 다른 컴퓨터로 가면서 여기 커서도 움직인다.
그래서 캡처 중에는 이 컴퓨터의 마우스가 움직일 때마다 커서가 고정한 위치에 있는지 확인한다.
커서가 옮겨졌으면 lan-mouse처럼 이동할 때마다 다시 연결을 끊고 되돌리며, 캡처가 이어지는 동안 계속 그렇게 한다. 커서는 넘어간 자리에서 이동 몇 번 거리 넘게 벗어나지 않는다.
위치 옮기기가 늦게 반영될 수 있으므로 최근 8번의 이동으로 갈 수 있는 거리에 2포인트를 더한 범위 안이면 고정된 것으로 본다.
그 범위를 넘은 커서도 되돌린다. 여기 커서가 어디 있든 그것 때문에 캡처를 끝내지 않는다. 하던 일 한가운데서 다른 컴퓨터를 놓치는 것이 숨긴 커서가 몇 포인트 새는 것보다 훨씬 나쁘기 때문이다.
#30 전에는 2포인트 넘게 벗어난 이동이 연속 8번이면 캡처를 끝냈고, 시스템이 연결을 끊지 않으면 일정하게 움직이기만 해도 1초 안에 끝났다.
#37 전까지는 최근 8번의 이동으로 설명되지 않는 거리가 이동 8번, 300ms 이어지면 끝냈는데, MacBook 트랙패드로 뒤에서 조종하면 위치 옮기기가 늦게 반영되어 커서가 8~25포인트 벗어나며 1~2초마다 끝났다.
해제할 때 커서 위치를 다시 읽는다. 넘어간 자리와 가로·세로 차이가 모두 1포인트 미만이면 커서를 다시 옮기지 않는다.
커서가 벗어났거나 위치를 읽지 못하면 마우스를 다시 연결하기 전에 커서를 되돌린다. 다음 움직임에 거리를 더하지 않는다.
캡처 중의 보정이 해제 직전의 마지막 보정일 수 있다. 그래서 해제할 때뿐 아니라 커서를 옮길 때마다 통합 세션 이벤트 소스에
로컬 이벤트 억제 시간을 0으로 요청하고, 호출이 끝나면 바로 같은 소스의 이전 값으로 되돌린다(#42). 소스를 만들 수 없어도 커서는 되돌린다.
macOS 27.3에서는 이 소스의 설정 함수가 윈도 서버도 호출하지만, Apple이 문서로 보장하는 것은 소스에서 보낸 이벤트의 억제 시간뿐이다.
커서 위치를 옮길 때도 적용되는지는 보장하지 않는다. 다른 소스에서 읽은 값만으로는 손가락의 움직임이 이어지는지 알 수 없다. 앞에 있지 않을 수도 있는
프로세스에 허용되는 만큼만 숨기므로 가장자리에 커서가 보일 수 있다. 앱이 Deskflow와 lan-mouse가 쓰는 비공개 속성을 허용하면
숨기기 전에 프로세스의 연결에 `SetsCursorInBackground`를 켜고, 앱이 허용을 거둔 뒤 커서를 다시 보이면 또는 캡처를 놓으면 끈다(#33).
두 호출은 실행 중에 찾으므로 이 호출이 없는 macOS에서도 문제없이 실행되며 그때는 허용하지 않았을 때처럼 커서가 보일 수 있다. 넣는 이벤트의 소스는 억제 시간을 0으로 두어 이 컴퓨터의 입력을 막지 않는다.
Windows에서는 Deskflow처럼 빈 커서를 가진 자체 1픽셀 창을 고정한 커서 아래에 둔다. 경계에서 먼 디스플레이 가운데에 고정하고
해제할 때 넘어간 자리로 되돌린다. 훅이 이동을 모두 가로채므로 따로 가두지 않아도 커서가 그대로 있다.

**여러 디스플레이와 DPI.** 디스플레이가 직사각형을 이루지 않아 한쪽 변의 일부만 다른 디스플레이와 맞닿을 수 있다.
여기서 가장자리란 포인터가 현재 디스플레이 밖으로 밀려나고 그 지점 너머에 다른 디스플레이가 없는 곳이다.
덮개를 닫거나 디스플레이를 더하면 배치가 바뀌므로 macOS에서는 지난 조회 후 늦어도 1초 안에, Windows에서는 0.25초마다 다시 읽는다.
macOS는 위치와 델타를 포인트로 준다. Windows 저수준 마우스 훅은 프로세스의 DPI 인식 여부와 무관하게 물리 픽셀로 위치를 준다([`MSLLHOOKSTRUCT`](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-msllhookstruct)).
포인터가 있는 디스플레이의 배율로 이동량을 나눠 포인트로 보내고 에뮬레이션에서 다시 곱한다.

**macOS 개인정보 보호 권한.** 키를 받는 탭에는 손쉬운 사용 권한이나 root가 필요하다([Apple](https://developer.apple.com/documentation/coregraphics/cgevent/tapcreate(tap:place:options:eventsofinterest:callback:userinfo:))).
입력을 들으려면 입력 모니터링, 이벤트를 보내려면 손쉬운 사용 권한이 필요하다.
없으면 탭을 만들 수 없고 보낸 이벤트가 오류 없이 사라진다. 여기서는 `start`가 먼저 검사해 빠진 권한을 알려 준다.
앱은 시스템에 권한 대화 상자를 띄우도록 요청할 수 있다.

`CGPreflightPostEventAccess`와 `CGPreflightListenEventAccess`는 프로세스가 시작할 때의 권한을 계속 말한다. 입력 모니터링은 그것이
프로세스가 실제로 가진 권한이다. macOS는 프로세스가 끝난 뒤에야 바뀐 것을 적용하고, 다시 시작하겠느냐고 묻는다. 손쉬운 사용은 프로세스가
도는 동안 주어지고 거두어지며, 권한 없이 남은 탭은 Mac 전체의 입력을 멈출 수 있다. 시스템은 이벤트를 막을 수 있는 탭을 청할 때마다
새로 판단하므로, `permitted`는 그런 탭을 하나 청했다가 버린다. macOS 27.3에서 태블릿 펜의 이벤트에 거는 탭을 손쉬운 사용 권한이 없는
프로세스에는 거절했고, 있는 프로세스에는 0.15 ms 만에 주었다. 듣기만 하는 탭은 둘 다에게 주어서 기준이 되지 못한다.

**Windows UIPI와 보안 데스크톱, UAC.** `SendInput`은 무결성 수준이 같거나 낮은 창에만 입력을 넣을 수 있다.
실패해도 UIPI 때문이라고 알려 주지 않는다([`SendInput`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-sendinput)). 권한을 높이지 않은 프로세스의 저수준 훅은 UI Access가 없으면
권한을 높인 창의 입력도 보지 못한다([UI Automation security](https://learn.microsoft.com/windows/win32/winauto/uiauto-securityoverview)). 잠금 화면, Ctrl+Alt+Del, UAC 대화 상자는 SYSTEM으로 실행하는 프로세스만
접근할 수 있는 보안 데스크톱에서 동작한다. 여기서는 서비스를 두거나 권한을 높이지 않는다.
필요한 앱이 자기 프로세스를 사용자 세션 안에서 SYSTEM으로 실행하거나(앱의 서비스가 그곳에서 시작한다) 직접 권한을 높이거나 UI Access로 실행한다.
캡처와 에뮬레이션은 Deskflow와 RustDesk처럼(위) 프로세스가 열 수 있으면 입력을 받는 데스크톱을 따라간다.
열 수 없는 프로세스는 자기 데스크톱에 남아 캡처를 끝내고, 에뮬레이션은 입력을 넣지 않고 로그에 남긴다.
권한이 높은 창에 닿으려고 SYSTEM으로 실행하는 앱도 보안 데스크톱은 컴퓨터 앞의 사람에게 맡길 수 있다. `Emulator::start_without_secure_desktop`은 그곳까지 따라가되, 그전에 눌려 있던 것을 떼는 입력만 넣는다.
떼지 않은 키는 잠금 화면 뒤에도 눌린 채로 남고, 떼는 것만으로는 아무 일도 일어나지 않기 때문이다. 트랙패드 제스처는 그것이 넣는 키마다 따로 판단한다. 그곳에서 끝난 확대·축소는 쥐고 있던 Ctrl을 떼고, 쓸어넘기기는 단축키를 누르지 않는다. Windows가 권한 상승 창을 띄울 때 화면을 어둡게 하지 않도록 설정하면 그 창은 보통 데스크톱에 나오고, 에뮬레이터는 그것을 앱과 구별하지 못한다.

**절전과 잠금 화면.** 둘 다 떼는 이벤트 없이 입력을 가져간다. macOS 잠금 화면은 보안 입력을 쓰고 Windows에서는 보안 데스크톱이다.
위에서 설명한 대로 둘 다 캡처를 끝낸다. 보안 데스크톱을 따라가는 프로세스도 그렇다. 눌린 것은 떠난 데스크톱에 남기 때문이다. 받는 쪽은 앱이 요청하면 모두 뗀다. 다른 컴퓨터에서 소식이 끊기면 앱이 요청한다.

**시간 초과.** macOS는 콜백이 느린 탭을 끄며(`tapDisabledByTimeout`) 다시 켤 수 있다.
Windows 7부터는 저수준 훅 처리가 `LowLevelHooksTimeout`(최대 1초)을 넘으면 아무 통지 없이 훅을 제거한다([`LowLevelKeyboardProc`](https://learn.microsoft.com/windows/win32/winmsg/lowlevelkeyboardproc)).
여기서는 콜백이 상태를 갱신하고 채널로 보내기만 하며 기다리지 않는다. 두 탭 중 하나라도 꺼지면 캡처를 끝내고 탭을 다시 켠다.

**입력 폭주.** 네트워크에서 온 입력은 일단 주장으로 본다. 상대가 여기서 뜻이 없는 키 코드나 백만 포인트 이동,
운영체제가 감당하지 못할 양의 입력을 보낼 수 있다. 범위 밖의 값은 버린다. 이동과 부드러운 스크롤은 10,000포인트를 넘거나
유한하지 않은 값, 휠은 100칸을 넘는 값이 해당한다. 에뮬레이션 스레드의 큐는 입력 256개를 담고 대기 중인 이동과 스크롤은 합친다.
가득 차면 새 이동, 스크롤, 제스처 시작과 변화, 누름은 버린다. 누른 것만 뗄 수 있으므로 받아들인 누름 수만큼 떼는 이벤트는 항상 받는다.

## 여기서 택한 방법 <!-- Choices here -->

### 구성 <!-- Shape -->

다른 jeopseon 모듈처럼 비동기 런타임 없이 자체 스레드에서 동작하는 핸들이 둘이다(README의 ‘짓는 법’).
코드를 짜기 전에 소유자가 다음 API에 동의했다(#17).

- `Capture::start(&[Edge]) -> Result<(Capture, Receiver<Event>), Error>`로 시작해 `watch(&[Edge])`, `release()`, `release_to(Edge, along)`(#44), `watch_own_input(bool)`, `allow_private_cursor_hiding(bool)`(#33)을 쓴다.
  놓으면 해제하고 멈춘다. `Event`는 `Crossed { edge, along }`, `Reached { edge, along }`, `Input(Input)`, `Released`, `OwnInput` 중 하나다. 프로세스마다 한 번에 캡처 하나만 실행한다.
- `along`은 모든 디스플레이를 합친 화면에서 가장자리를 따라 어디인지를 나타낸다. 위쪽이나 왼쪽 끝이 0, 아래쪽이나 오른쪽 끝이 1이다.
  같은 값은 크기가 다른 화면에서도 같은 자리라서 포인터가 같은 높이에서 이어진다(#44).
- `Emulator::start() -> Result<Emulator, Error>`나 `start_without_secure_desktop()`(#60)으로 시작해 `put(Input)`, `enter(Edge, along)`(#44), `release_all()`, `take_refused() -> Refused`(#40),
  `releaser() -> Releaser`를 쓴다. `Releaser`의 `release_all(patience) -> bool`은 최대 `patience`만큼 기다리며 에뮬레이터 자체 스레드에서는 전혀 기다리지 않는다.
  `Refused`는 마지막으로 가져간 뒤 운영체제가 거절한 입력의 `Kind`(`Motion`(포인터 진입 포함), `Button`, `Key`, `Wheel`, `Scroll`, `Gesture`)를 담는다.
  입력의 값은 담지 않으므로 앱이 그대로 로그에 남겨도 된다.
- `Input`은 `Motion { dx, dy }`, `ButtonDown(Button)`, `ButtonUp(Button)`, `KeyDown { key, repeat }`, `KeyUp(Key)`, `Wheel { dx, dy }`, `Scroll { dx, dy }`, `Gesture(Gesture)` 중 하나다.
  `Key`는 USB HID 용도 코드다. 보조 키 마스크 없이 보조 키도 다른 키와 똑같이 다룬다.
- macOS의 손쉬운 사용과 입력 모니터링에는 `permitted(Permission)`과 `ask(Permission)`을 쓴다.
- `Error`는 `Invalid`, `Permission(Permission)`, `Unsupported`, `Failed` 중 하나다.

각 부분의 역할은 다음과 같다.

- `Capture`는 지정한 가장자리를 지켜본다. 이 컴퓨터의 포인터가 그중 하나를 넘으면 캡처한다.
  커서를 고정하고 마우스와 키보드가 여기 어떤 프로그램에도 전달되지 않게 한다. 앱이 해제하거나 운영체제가 입력을 가져갈 때까지
  사용자 동작이 `std::sync::mpsc` 채널로 들어온다. 넘어갈 때마다 해제가 한 번 뒤따른다.
  여기서 넣은 입력으로 포인터가 가장자리에 닿은 경우는 따로 구별해 캡처하지 않는다.
- `Emulator`는 받은 입력을 여기서 사람이 한 것처럼 자체 스레드에서 넣는다. `release_all`을 호출하거나 핸들을 놓거나
  패닉으로 스택을 푸는 환경에서 자체 스레드의 스택이 풀릴 때 누르고 있던 것을 모두 뗀다.
  복제할 수 있는 핸들로 다른 스레드의 패닉 훅에서도 뗄 수 있다.
- 입력은 열거형 하나로 나타낸다. 포인트 단위 이동, 버튼, 반복 표시가 있는 키, 1/120칸 단위 휠, 포인트 단위 부드러운 스크롤, 트랙패드 제스처다.
  키는 키보드 페이지의 USB HID 용도 코드로 부른다. 어떤 문자가 나오는지와 무관하게 키 위치를 나타내며 Microsoft의 스캔 코드 표와 Apple의 가상 키 코드 모두 여기에 대응한다.
- `Error` 하나로 잘못된 값, 권한 부족, 모듈을 지원하지 않는 플랫폼과 기능 자체의 실패를 구별한다.
- 캡처가 끝날 때마다 그 이유를 `jeopseon::input::capture` 대상의 줄 하나로 남긴다. 앱의 해제, 중지, 운영체제가 입력을 가져간 경우로 `info`에 남긴다.
  macOS에서는 고정 중 이동이 찾은 것도 적는다. 이동 횟수, 커서가 옮겨져 되돌린 횟수(시스템이 연결을 끊으면 0), 시스템이 거절한 호출 수,
  커서가 가장 멀리 있던 거리(포인트)다. macOS에서는 `local motion after release`에 해제 후 두 시점까지 걸린 시간을 마이크로초로 적는다.
  처음으로 0이 아닌 로컬 이동량이 들어온 때(`first_motion_us`)와 그런 이동의 좌표가 처음으로 넘어간 자리를 벗어난 때(`moved_us`)다.
  둘 다 손을 멈춘 시간을 포함하며, 화면이 갱신된 시점이 아니라 이벤트 탭에서 잰 값이다. 새로 캡처하거나 넣은 이동이 들어오면
  이 줄을 남기지 않고 측정을 끝낸다. 어느 줄에도 키 코드나 위치를 남기지 않는다.

### 항상 지키는 조건 <!-- Invariants -->

1. **넣은 누름마다 떼는 이벤트를 보낸다.** 에뮬레이션은 넣은 키와 버튼을 추적해 누른 순서의 역순으로 뗀다.
   앱이 `release_all`을 호출할 때, 핸들을 놓을 때(스레드가 끝나기 전에 뗀다), 스레드가 패닉으로 스택을 풀 때(가드가 소멸하면서 뗀다),
   패닉 훅에서 복제 가능한 핸들을 쓸 때다. 핸들은 스레드를 기다리되 그 스레드 자체에서 패닉이 나면 자신을 기다릴 수 없으므로 기다리지 않는다.
   떼는 이벤트를 각각 보낸다는 뜻이다. 운영체제가 거절하면 로그를 남기고 재시도하지 않는다. 결과를 알려 주지 않는 호출도 있다.
   `panic = "abort"`에서는 스택이 풀리지 않는다. ‘프로세스가 끝날 때’를 보라.
   상대가 조용해지면 앱이 알아채고 `release_all`을 호출한다. 누르지 않은 것을 떼거나 반복 표시 없이 다시 눌러도 바뀌지 않는다.
   운영체제가 거절한 누름은 누른 것으로 세지 않는다.
2. **받는 쪽은 반복하지 않는다.** 타이머로 키를 다시 넣지 않는다. 보내는 쪽에서 반복으로 표시한 누름을 운영체제 자체의 반복으로 넣는다.
   운영체제가 반복하지 않는 키라면 넣지 않는다. 상대가 해제 소식을 듣기 전에 보낸 반복이나 떼기를 앱이 해제 후에 넣어도
   눌린 키가 없으므로 바뀌지 않는다. 새로 눌러야 다시 입력된다.
3. **넣은 입력에 표식을 남긴다.** macOS에서는 모듈 자체 이벤트 소스의 사용자 데이터에 상수 하나를 설정한다.
   Windows에서는 `dwExtraInfo`에 같은 상수를 담는다. 캡처는 표식으로 이 컴퓨터의 하드웨어 입력과 구별한다.
   표식이 붙은 이동으로 가장자리에 닿으면 도달로 알리고 캡처하지 않는다. 표식이 없는 입력만 여기 있는 사람의 입력으로 센다.
4. **대기량을 제한한다.** 에뮬레이션 스레드를 기다리는 입력은 최대 256개다.
   넘치면 이동, 스크롤, 제스처 시작과 변화, 누름을 버리고 로그를 남긴다. 받아들인 누름에 대응하는 떼기는 항상 받는다.
5. **넘어갈 때마다 한 번 해제한다.** 캡처는 누름을 알리고 아직 떼지 않은 것을 모두 떼도록 알린 뒤 해제를 보고한다.
   앱이 제어를 옮기기 전에 전달할 수 있다.

### 트랙패드 제스처 <!-- Trackpad gestures -->

Mac은 단계마다 `Input::Gesture`를 하나씩 보낸다. 앱은 `Phase::Began`, 각 `Changed`, 마지막 `Ended` 또는
`Cancelled`를 순서대로 전달한다. 스마트 확대는 한 번으로 끝난다. Dock이 알아보는 동작은 Mac의 트랙패드 설정에 따른다.
받는 컴퓨터는 그곳의 포인터 위치를 쓰고, Mac이면 그곳의 제스처 설정도 쓴다.

| 제스처 | 단위와 양의 방향 | macOS | Windows |
| --- | --- | --- | --- |
| `System`의 `Horizontal` | 오른쪽 데스크톱으로 가는 누적 전환량, 손가락은 왼쪽으로 이동 | 스페이스 전환 | 그쪽 데스크톱으로 전환: Win+Ctrl+오른쪽 또는 왼쪽 |
| `System`의 `Vertical` | 위로 움직인 누적 전환량 | Mission Control 또는 앱 Exposé | 위는 작업 보기 열기(Win+Tab), 아래는 그렇게 연 작업 보기 닫기(Escape), 그 밖에는 없음 |
| `System`의 `Pinch` | 바깥으로 벌린 누적 전환량 | 데스크탑 보기 또는 지원하는 버전의 Launchpad | 벌리면 바탕 화면 보기(Win+D), 오므리면 다시 숨김. 그 밖에 오므리면 시작 메뉴(Windows 키) |
| `Magnify` | 단계별 배율 변화량, 0.1은 10% 확대 | 앱 핀치 | 포인터 위치에서 Ctrl과 휠, 0.1마다 한 칸 |
| `Rotate` | 단계별 각도(도), 반시계 방향 | 앱 회전 | 없음 |
| `SmartZoom` | 요청 한 번 | 앱 스마트 확대 | 없음 |

시스템 제스처는 한 번의 온전한 전환을 1로 센다. 손을 뗄 때의 속도는 초당 전환량으로 방향에 따라 부호를 붙인다.
에뮬레이터는 한 번에 한 제스처만 연다. 중복 시작, 시작과 맞지 않는 변화나 종료, 유한하지 않거나 범위를 벗어난 값은 버린다.
진행량은 ±8, 초당 전환량은 ±100, 배율 변화량은 −1 초과 4 이하, 회전은 단계마다 ±180도까지 받는다.
입력 256개가 기다리면 새 시작, 변화, 스마트 확대는 버린다. 이미 받은 시작에 해당하는 종료와 취소는 항상 받는다.
두 탭 중 하나가 꺼지는 경우를 포함해 캡처가 풀리면 `Released` 전에 취소를 보낸다. 연결이 끊기면 앱은 `release_all`을
부르거나 에뮬레이터를 놓는다. 두 경우 모두 운영체제에 넣은 제스처를 취소한다. 에뮬레이터 스레드의 스택이 풀릴 때도 같다.

**Mac 세션 이벤트.** 세션 맨 앞의 활성 탭은 표식이 붙은 이벤트, 캡처 전에 시작한 제스처, 캡처하지 않을 때의 입력을
그대로 통과시킨다. 전달한 단계와 짝이 되는 Dock 표시 이벤트는 모두 [탭에서 버린다](https://developer.apple.com/documentation/coregraphics/cgeventtapcallback).
탭을 만들지 못하면 경고를 기록하고 제스처는 Mac에 남는다. 받는 Mac은 같은 유형의 이벤트에 소스 사용자 데이터 표식을 붙여
세션에 넣는다. 단축키는 보내지 않는다.

필드는 비공개라 바뀔 수 있다. 필드 132의 1, 2, 4, 8이 각각 시작, 변화, 종료, 취소다. 유형 30에서 필드 110이 23이면
Dock 제어다. 필드 123이 가로(1), 세로(2), 핀치(3)를 가른다. 진행량은 124, 속도는 129 또는 130에 담긴다.
다음 데스크톱으로 가는 가로 진행량과 속도는 macOS 26에서 양수, 27에서 음수다. 양쪽 Mac이 각자 부호를 맞춘다.
시작 진행량이 0이면 방향이 정해질 때까지 기다렸다가 넣는다. Dock 단계마다 유형 29를 짝으로 뒤에 보낸다.
이전 버전에서는 119, 134, 135, 139, 165에도 값을 담는다. 27에서는 필드 138에 3, 4205에 직렬화한 IOHID 큐가 필요하다.
큐에는 16.16 고정소수점 진행량을 담고 손을 뗄 때 속도를 자식 이벤트로 붙인다. 필드 배치와 부호는
[iss](https://github.com/joshuarli/iss/blob/13d5dfbba1aaf1e711ca8b6896e3b9b2680dc76e/iss.c)와
[dockswipe](https://github.com/oomol-lab/dockswipe/blob/1a761f6f47bdb3259bdbac5d207fefd82fe364d8/dockswipe.m)에서 확인했다.

앱은 유형 29에서 필드 110이 8, 5, 22일 때 각각 확대·축소(113), 회전(114), 스마트 확대를 받는다.
[WebKit의 필드 번호](https://github.com/WebKit/WebKit/blob/main/Tools/TestRunnerShared/spi/CoreGraphicsTestSPI.h)와
[Hammerspoon의 하위 유형](https://github.com/Hammerspoon/hammerspoon/blob/f3928953b584a91ed74d0402ddd6dfb2f9b97629/extensions/eventtap/TouchEvents.h)을 참고했다.
두 손가락 페이지 넘기기는 여전히 `Scroll`로 전달된다. 픽셀 이동량만 남고 스크롤과 관성 단계가 사라지므로
단계별 스와이프를 추적하는 브라우저에서 뒤로 가기를 보장할 수 없다. macOS 27의 `WKWebView`에서 앞뒤 이동 제스처를 켜고 로컬 페이지 두 개를 열어 시험했을 때 두 번째 페이지에 머물렀다.

**Windows: 제스처의 뜻대로.** Windows에서는 제스처를 잡지 않는다. 또 프로그램이 터치패드에 입력을 넣을 수 없다.
[`CreateSyntheticPointerDevice`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-createsyntheticpointerdevice)는
터치와 펜 장치만 만들고, `PT_TOUCHPAD`를 주면 오류 87로 실패한다(Windows 11 25H2에서 로그인한 사용자 세션과 그 세션의
SYSTEM으로 측정). 전에 쓰던 합성 터치도 터치패드가 하는 일과 다르다. Windows는 터치 설정에서
[터치 제스처](https://support.microsoft.com/en-gb/windows/hardware/input-devices/touch-gestures-for-windows)를 켜 두었을 때만
세 손가락과 네 손가락 터치를 자기 제스처로 받고, 두 접점으로 확대·축소하는 것은 터치를 받는 앱뿐이다. 그래서 각 제스처는
Windows 정밀 터치패드가 같은 의도로 하는 일(같은 페이지의 터치패드 목록)을 그곳에서 하는 키와 휠로 넣는다.
모든 호스트에서 시험하는 순수한 코드다(`src/input/meaning.rs`).

- **핀치**는 제스처 동안 Ctrl을 누르고 세로 휠을 배율 0.1마다 한 칸(120)씩 돌린다. 앱이 Windows에 맡긴 확대·축소 제스처는
  `MK_CONTROL`이 붙은 `WM_MOUSEWHEEL`이 되고([Windows Touch Gestures Overview](https://learn.microsoft.com/windows/win32/wintouch/windows-touch-gestures-overview)),
  Windows 프로그램은 Ctrl과 휠로 확대·축소한다. 많은 프로그램이 값과 상관없이 메시지마다 한 단계씩 확대하므로 온전한 칸만 넣는다.
  Windows가 포인터 아래의 비활성 창도 스크롤하게 되어 있으면 휠은 포인터 아래 창으로 간다. 측정한 컴퓨터가 그랬다.
  그렇지 않으면 포커스 창으로 간다([`WM_MOUSEWHEEL`](https://learn.microsoft.com/windows/win32/inputdev/wm-mousewheel)).
  사용자가 누르고 있는 Ctrl은 누르지도 떼지도 않고, 핀치 도중 누른 Ctrl은 눌린 채로 둔다.
- **시스템 스와이프**는 손가락을 뗀 뒤 뜻한 일을 한다. Windows의 단축키는 손가락을 따라가지 않는다. 움직인 거리에 끝날 때의 속도로
  0.25초 더 갈 거리를 더해 전환 절반에 닿으면 인정한다. Mac에서 캡처한 스와이프는 전환 0.12~0.43, 초당 2.5~5.9 전환으로 끝났으므로
  튕기면 인정되고 되돌리면 인정되지 않는다. 취소된 스와이프는 아무것도 하지 않는다. 단축키는 Microsoft의 것이다
  ([Keyboard shortcuts in Windows](https://support.microsoft.com/en-us/accessibility/windows/keyboard-shortcuts-in-windows)).
- **스페이스 전환**은 터치패드의 네 손가락 좌우 스와이프처럼 그쪽 데스크톱으로 간다(Win+Ctrl+오른쪽 또는 왼쪽).
- **Mission Control**은 세 손가락을 위로 올릴 때처럼 Win+Tab으로 작업 보기를 연다. 그 사이 키나 클릭이 없으면 아래로 쓸 때
  Escape로 닫는다. Win+Tab을 다시 누르면 작업 보기가 열린 채로 남는다(측정). 열려 있을 때 다시 위로 쓸면 아무것도 하지 않는다.
- 그 밖에 아래로 쓰는 **앱 Exposé**는 아무것도 하지 않는다. Windows에는 한 프로그램의 창만 모아 보는 화면이 없다. 터치패드에서
  세 손가락을 내리면 바탕 화면을 보여 주지만 다른 의도다.
- 벌리는 **데스크탑 보기**는 Win+D이고 다시 오므리면 Win+D로 숨긴다. 그 밖에 오므리는 **Launchpad**는 Windows 키로 시작 메뉴를 연다.
- **회전과 스마트 확대**는 아무것도 하지 않는다. Windows 터치패드는 둘 다 하지 않고, Ctrl과 휠은 회전 대신 확대·축소해 놀라게 한다.

부드러운 스크롤과 그 관성은 `Scroll`로 전해져 한 칸보다 작은 휠 값으로 들어가고, 창에는 그 값 그대로 닿는다(측정: 30과 −45가
30과 −45로 도착). 제스처가 누르는 키에도 다른 입력처럼 표식을 붙이고, 단축키처럼 순서대로 눌러 마지막 것부터 뗀다. 마지막 시스템
제스처가 연 것은 다음 키나 클릭에서 잊는다.

### 프로세스가 끝날 때 <!-- When the process ends -->

무엇을 떼는지는 프로세스 종료 방식과 앱의 빌드 설정에 달렸다. Rust 기본값인 `panic = "unwind"`에서는 패닉이 난 스레드의 소멸자가 실행된다.
릴리스 빌드에서 자주 고르는 `panic = "abort"`에서는 패닉이 난 스레드에서 패닉 훅이 실행되자마자 프로세스가 끝나고 어디서도 소멸자가 실행되지 않는다.

| 종료 방식 | Unwind | Abort |
| --- | --- | --- |
| 앱이 `release_all`을 호출하거나 `Emulator`를 놓음 | 스레드가 누른 키와 버튼을 각각 떼도록 보낸다. 핸들을 놓으면 스레드가 다 보내고 끝난 뒤 돌아온다. | 같음 |
| 앱 스레드에서 패닉이 나고 스택이 풀리면서 `Emulator`를 놓음 | 소멸자가 떼는 이벤트를 보낸다. | 소멸자가 실행되지 않아 아래 훅의 `Releaser`만 가능 |
| 앱 스레드에서 패닉이 나고 `Emulator`는 다른 곳에 있음 | 저절로 떼지 않는다. 프로세스는 계속 돌고 앱이 해제하거나 핸들을 놓을 때까지 눌려 있다. | 훅의 `Releaser`만 가능 |
| 에뮬레이터와 다른 스레드의 패닉 훅이 `Releaser::release_all(patience)`를 호출함 | 훅이 최대 `patience`만큼 기다리는 동안 스레드가 떼는 이벤트를 보낸다. 다 보냈거나 이미 끝났으면 참, 확인하지 못하면 거짓이다(아래 참조). | 똑같이 처리한 뒤 프로세스가 중단된다. 참이면 그 전에 보냈다. 거짓이면 종료 전에 일부 또는 전부 보낼 수도 있어 결과를 모른다. |
| 에뮬레이터 자체 스레드가 운영체제 호출 중 패닉을 일으킴 | 자신을 기다릴 수 없어 훅의 `Releaser`가 즉시 거짓을 돌려준다. 훅이 끝나고 스택이 풀리면서 스레드가 떼는 이벤트를 보낸다. | 훅의 `Releaser`가 즉시 거짓을 돌려주고 프로세스가 중단된다. **떼는 이벤트를 보내지 않는다.** |
| 소멸자 실행 없이 종료함. `std::process::exit`, 정적 변수나 다른 스레드에 `Emulator`가 있는 채로 `main` 반환, 시그널, 충돌 | **떼는 이벤트를 보내지 않는다.** | **떼는 이벤트를 보내지 않는다.** |

`Releaser::release_all`이 참을 돌려주면 에뮬레이터 스레드가 해제를 처리해 마지막으로 누른 것부터 키와 버튼을 각각 떼도록 보냈거나
이미 끝나면서 같은 일을 했다는 뜻이다. 운영체제가 실제로 모두 풀었다는 보장은 없다. 운영체제가 거절하면 기록하고 재시도하지 않는다.
macOS에서는 보낸 결과가 없고 Windows는 더 높은 무결성 수준의 창에 입력이 닿아도 아무 말이 없다.
거짓이면 해제를 확인하지 못했다. 실패로 단정할 수 없다. 운영체제 호출이 느리거나 멈춰 대기 시간이 지났을 수도 있고,
에뮬레이터 자체 스레드에서 호출했거나 그 스레드가 이번 해제 도중 패닉을 일으켜 응답 채널이 바로 닫혔을 수도 있다.
거짓을 돌려준 뒤에도 이벤트를 보낼 수 있다. 프로세스가 살아 있으면 큐에서 차례를 기다린 해제를 처리하며,
패닉이 난 스레드는 스택을 풀면서 보낸다. 즉시 중단하는 방식에서도 시간 초과와 프로세스 종료 사이에 일부나 전부를 보낼 수 있다.
자체 스레드에서는 기다리지 않으므로 대기 시간을 늘려도 소용없다.

깔끔하게 끝내려면 프로세스를 끝내기 전에 앱이 `Emulator`를 놓거나 대기 시간을 정해 `Releaser::release_all`을 호출하고 응답을 읽는다.
패닉 훅에서도 호출한다. 키나 버튼이 눌린 채 남으면 이 컴퓨터에서 직접 눌렀다 뗄 때까지 그대로다.
여기서는 반복하지 않으므로 계속 입력되지는 않는다.

### macOS <!-- macOS -->

캡처에는 모듈 스레드의 실행 루프에서 HID 위치 맨 앞에 마우스, 스크롤과 키 이벤트를 버릴 수 있는 탭 하나를 둔다.
캡처 전에는 모두 통과시키고 마우스 이동이 가장자리에 닿는지 지켜본다. 넘어가면 지점을 기록하고 위에서 설명한 대로 커서를 고정하고 가능한 만큼 숨긴다.
이후 마우스, 스크롤과 키 이벤트를 모두 입력으로 변환한 뒤 버린다. 움직일 때마다 커서가 옮겨졌으면 얼마나 멀리 갔든 되돌린다(위 참고).
해제, 사용자 입력에 의한 탭 중단, 핸들 소멸, 패닉에 따른 스택 풀기 중 어떤 이유로 캡처가 끝나든 고정하며 바꾼 것을 한 번씩 되돌린다.
커서를 넘어간 자리에 두고 마우스를 다시 연결한다. 시스템이 숨기기를 받아들였을 때만 한 번 표시해 숨긴 횟수를 원래대로 돌린다.
키는 `keyDown`과 `keyUp`으로 처리하며 자동 반복 필드로 반복을 구분한다. `flagsChanged`는 키 코드로 플래그가 바뀐 보조 키 하나의 누름이나 떼기로 바꾼다.
해제하면 필요할 때만 커서 위치를 바로잡고 마우스를 다시 연결한 뒤 커서를 보이고 떼기와 해제를 알린다.
시간 초과나 사용자 입력으로 탭이 꺼지면 캡처를 끝내고 다시 켠다.
Caps Lock의 플래그 변경 한 번은 누름과 떼기로 알린다. `core-graphics` 크레이트의 안전한 이벤트 탭을 쓴다.
스레드는 50밀리초씩 실행 루프를 돌며 그 사이에 앱의 명령을 읽는다. 명령이 오면 그 구간을 일찍 끝낸다.

포인팅 장치를 독점하면(`kIOHIDOptionsTypeSeizeDevice`로 `IOHIDDeviceOpen`) 윈도 서버가 커서를 아예 움직이지 않겠지만 검토 끝에 쓰지 않았다(#33).
IOHIDFamily는 키보드가 아니면 root가 아닌 프로세스도 장치를 독점하게 둔다. 하지만 Mac의 내장 트랙패드와 Magic Trackpad는
멀티터치 드라이버로 커서를 움직이고 그 보고는 이동이 아니라 터치 프레임이다.
포인팅 장치가 내장 트랙패드뿐인 MacBook에서 입력 모니터링 권한이 있는 프로세스로 해 보았다. 첫 장치의 독점은 성공했고 트랙패드를 몇 초 움직이는 동안
커서는 멈춰 있었지만 장치와 매니저의 콜백에 입력 값이 하나도 오지 않아 보낼 이동이 없었다. 둘째 장치와 매니저를 통한 독점은 배타적 접근(`0xe00002c5`)으로 거절됐다.
외장 마우스는 X와 Y를 보낼 수 있지만 macOS의 포인터 가속 전 값이라 보내는 이동이 사용자가 느끼는 이동과 다르고, 키보드는 관리자만 독점할 수 있다.
시스템 자체의 포인터 공유는 다른 프로그램이 가질 수 없는 HID 이벤트 시스템의 비공개 권한으로 이를 한다.

에뮬레이션은 `objc2-core-graphics`를 통해 모듈 자체 이벤트 소스(HID 시스템 상태)를 쓰며 사용자 데이터에 표식을 넣고
로컬 이벤트 억제 시간을 0으로 둔다. 가상 키 코드로 키를 넣고 누른 보조 키의 플래그(좌우에 해당하는 비트 포함),
세션의 Caps Lock 상태, 시스템이 해당 키에 설정하는 키패드와 Fn 플래그를 붙인다.
보조 키는 시스템이 보조 키 코드로 만드는 `flagsChanged` 이벤트로 넣는다. 보조 키와 Caps Lock의 반복은 버린다.
커서는 현재 위치에서 델타만큼 디스플레이 범위 안에서 움직인다. 포인터를 잠그는 프로그램이 읽을 델타 필드를 채우고
버튼을 누른 동안에는 드래그 이벤트로 보낸다. 시스템은 옮긴 커서를 잠깐 동안 예전 자리로 알려 주므로, 옮긴 뒤 50ms 안에
들어온 이동과 클릭은 그 이동이 커서를 둔 자리에서 시작한다. 매번 시스템에 물으면 12포인트씩 열 번을 한꺼번에 넣어도
커서는 120포인트가 아니라 12포인트만 움직였다(#50). 직전 클릭에서 0.5초 이내, 몇 포인트 이내에 들어온 클릭은 횟수를 담는다.
휠은 줄 단위, 부드러운 스크롤은 픽셀 단위로 넣는다. HID 위치에 보내므로 모듈의 탭이 표식 있는 이동이 가장자리에 닿는 것을 본다.
자판 배열을 쓰지 않고 가상 키 코드만 쓰므로 메인 스레드가 필요 없다. 이벤트가 담은 위치로 커서가 가며 시스템은 가속하지 않는다.

### Windows <!-- Windows -->

캡처에는 모듈 스레드가 설치한 `WH_KEYBOARD_LL`과 `WH_MOUSE_LL` 훅을 쓴다. 스레드는 메시지 루프만 돌려 훅 프로시저가 즉시 반환하게 한다.
모니터별 DPI를 인식하므로 디스플레이 사각형과 훅 위치를 같은 물리 픽셀 단위로 읽는다.
넘어가면 지점을 기록하고 커서를 디스플레이 가운데로 옮겨 빈 커서를 쓰는 모듈 자체의 1픽셀 창 아래에 숨긴다.
이후 마우스와 키 이벤트는 모두 입력으로 바꾸고 가로챈다. 가로챈 이동은 커서 위치를 바꾸지 않으므로 훅의 위치에서
현재 커서 위치를 뺀 뒤 디스플레이 배율로 나누면 이동량이다. 스캔 코드와 확장 플래그로 HID 용도 코드를 구한다.
Pause와 Num Lock은 둘 다 0x45여서 가상 키로 구별한다. 이미 누른 키의 누름은 반복이다.
넘어가기 전에 누른 키는 여기에 남는다. 반복은 가로채고 떼기는 여기 프로그램에 보낸다.
해제하면 커서를 넘어간 자리로 되돌리고 창을 숨기고 떼기와 해제를 알린다. 0.25초마다 디스플레이를 다시 읽고,
어느 데스크톱이 입력을 받는지 본다. 프로세스가 열 수 있는 다른 데스크톱이면 캡처를 끝내고 훅과 창을 거둔 뒤(Windows는 둘 중 하나라도 가진 스레드를 옮기지 않는다)
그 데스크톱으로 옮겨(`SetThreadDesktop`) 그곳에 다시 단다. 달지 못한 훅은 다음 틱에 다시 단다.
열 수 없는 데스크톱이면(SYSTEM으로 실행하지 않는 프로세스에게 보안 데스크톱) 그곳에서 캡처를 끝낸다.

에뮬레이션은 `dwExtraInfo`에 표식을 넣어 입력을 받는 데스크톱에서 `SendInput`을 호출한다. 입력 전에 많아야 0.25초마다,
그리고 Windows가 입력을 거절하면 곧바로 그 데스크톱을 찾아 프로세스가 열 수 있으면 옮긴다. 거절된 입력은 옮긴 뒤 한 번 더 넣는다. 자판 배열과 무관하게 스캔 코드로 키를 넣는다.
Windows가 Pause와 Num Lock의 공통 스캔 코드를 Num Lock으로 읽으므로 둘은 가상 키로 넣는다.
휠은 `MOUSEEVENTF_WHEEL`과 `MOUSEEVENTF_HWHEEL`로, 부드러운 스크롤은 포인트당 3/120칸의 휠 델타로 넣는다.

**포인터 가속은 한 번만 적용한다.** 캡처가 알리는 이동량은 손의 움직임을 캡처 쪽 운영체제가 처리한 결과다.
macOS의 델타와 Windows 훅의 위치 모두 이미 가속이 적용됐다. `SendInput`의 상대 이동(`MOUSEEVENTF_MOVE`만 사용)은
받는 컴퓨터의 ‘포인터 정확도 향상’ 곡선을 다시 거친다. 그러면 가속이 두 번 적용되며 손이 빠를수록 차이가 커진다.
Deskflow는 상대 이동마다 설정을 잠시 끄므로 다른 프로그램이 전역 설정이 바뀐 상태를 볼 수 있다.
여기서는 모두 절대 이동이다. 에뮬레이터는 모니터별 DPI를 인식하는 스레드에서 `GetCursorPos`로 커서 위치를 물리 픽셀로 읽는다.
현재 디스플레이의 배율을 이동량에 곱해 더하고 1픽셀 미만은 다음 이동을 위해 남긴다. 점을 디스플레이 위로 맞추고
모든 디스플레이를 둘러싼 사각형에서 그 점의 위치를 0부터 65535까지의 척도로 바꿔 `MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK`로 보낸다.
Windows가 `value × size / 65536`의 소수점을 버려 해당 픽셀로 되돌리는 가장 작은 값이다. Windows는 절대 이동을 가속하지 않는다.
대신 원시 입력을 읽는 프로그램에도 상대 이동이 아닌 절대 이동으로 보인다.

### 그 밖의 플랫폼 <!-- Other platforms -->

Linux, iOS 등에서도 빌드되며 `start`는 `Error::Unsupported`를 돌려준다.
Linux(Wayland의 입력 캡처 포털과 libei, X11)는 앱이 필요로 할 때 지원한다.

### 바인딩과 unsafe 코드 <!-- Bindings and unsafe code -->

macOS에서는 `core-graphics` 0.25가 HID 탭, 디스플레이와 커서 호출을 안전하게 감싼다. 이 크레이트의 이벤트 열거형에는 Dock 제어 값이 없다.
`src/input/macos/sys.rs`의 세션 탭은 `objc2-core-graphics` 0.3의 임의 번호를 받는 이벤트 타입을 쓴다.
콜백에서 패닉을 잡고 콜백을 놓기 전에 실행 루프 소스와 포트를 무효로 한다. 임의의 이벤트 타입을 받는 안전한 바인딩으로 교체할 수 있다.
`objc2-core-graphics` 0.3은 권한 검사, 사용자 데이터와 억제 시간을 갖춘 이벤트 소스, 이벤트를 넣는 기능을 안전한 함수로 제공한다.
어떤 크레이트도 감싸지 않은, 뒤에서 커서를 숨기는 비공개 속성도 같은 파일에 있다. `src/input/macos/sys.rs`가
`dlsym`으로 `_CGSDefaultConnection`과 `CGSSetConnectionProperty`를 찾아 부르며 앱이 허용할 때만 쓴다(#33).
Apple이 앞에 있지 않은 프로세스도 커서를 숨길 수 있는 공개 호출을 더하면 그것으로 바꿀 수 있다.
Windows의 `windows-sys`와 `windows` 크레이트의 함수는 모두 `unsafe fn`이다. 이벤트를 가로채고 주입 여부 플래그와
`dwExtraInfo`를 알리며 다른 스레드에서 멈출 수 있는 저수준 훅을 감싼 MIT나 Apache-2.0 크레이트는 찾지 못했다.
willhook은 듣기만 하고 inputs는 나온 지 얼마 되지 않았다.

소유자는 `unsafe_code`를 `forbid`에서 `deny`로 바꾸고 운영체제마다 `sys.rs` 하나에만 운영체제 FFI를 두기로 했다(#17).
이 파일에만 `#![expect(unsafe_code, reason = "…")]`를 쓴다. Windows에서는 `src/input/windows/sys.rs`에서 `windows-sys` 0.61을 쓴다.
unsafe 블록마다 `// SAFETY:` 주석으로 안전한 이유를 밝힌다. 훅 프로시저의 패닉은 Windows 쪽으로 스택이 풀리기 전에 잡는다.
파일 밖으로는 `windows-sys` 타입을 내보내지 않고 모듈의 타입(`Hooked`, `Put`, `Rect`, `Button`)만 쓴다.
저수준 훅, `SendInput`과 메시지 루프를 안전하게 감싼 바인딩을 찾거나 직접 짜면 파일에 unsafe 코드가 남지 않는다.

### 테스트 <!-- Tests -->

순수한 부분은 일반 테스트로 확인한다. 누른 것과 떼는 순서, 큐와 그 한도, 직사각형이 아닌 디스플레이 배치의 가장자리,
양방향 키 표, 넘어갈 때부터 해제할 때까지의 캡처 상태(`Released` 전에 떼기)를 검사한다.
가짜 운영체제로 에뮬레이터를 놓을 때, 앱 스레드나 자체 스레드에서 패닉이 날 때, 패닉 훅에서 누른 것을 떼는지도 본다.
테스트는 스택을 풀므로 위의 즉시 중단 사례는 보여 주지 않는다. 가짜 운영체제가 입력마다 테스트가 풀어 줄 때까지 에뮬레이터 스레드를 붙잡아 두면
매번 같은 경쟁 상황을 분명히 볼 수 있다. 누름 도중 해제하거나 핸들을 놓는 경우, 해제 뒤 도착한 반복과 떼기,
모든 떼기를 보낸 뒤에야 응답을 받는 `Releaser`, 에뮬레이터 자체 스레드의 패닉 훅이다.
가짜 커서로 숨기고 표시한 횟수를 센다. macOS에서 시스템이 호출을 거절할 때, 고정했는데도 커서가 움직일 때,
캡처 핸들을 놓거나 패닉이 날 때 원상 복구하는지도 검사한다. macOS에서 커서가 고정됐는지, 옮겨졌는지, 벗어났는지는 시스템 호출과 떼어 낸 순수한 코드가 정하며
일반 테스트로 확인한다. 시스템이 연결을 끊은 커서, 이동마다 옮겨지고 되돌려지는 커서(#30의 보고), 늦게 반영되는 위치 옮기기, 빠르게 튕기는 이동,
되돌려도 벗어나는 커서이며 마지막 경우도 고정이 이어지는 동안 계속 되돌린다.
연결을 끊을지, 위치 옮기기를 받아들일지 정할 수 있는 모형 시스템으로 경우마다 10초 동안의 움직임을 커서 고정에 흘려 본다. macOS에서 누른 보조 키의 좌우 플래그와 Mac이 반복하지 않는 키도 일반 테스트로 확인한다.

제스처 단계, 부호 변환, 큐 한도, 이벤트 필드, Windows에서 각 제스처가 들어가는 키와 휠, 운영체제가 거절한 입력의 종류도 일반 테스트로 확인한다.
기본으로 건너뛰는 Mac 테스트는 Quartz 이벤트를 보내지 않고 필드를 확인한다. 다른 하나는 짧은 스와이프를 넣고 취소한다.
기본으로 건너뛰는 Windows 테스트는 위로 쓸고 아래로 쓸어 작업 보기가 앞에 왔다가 다시 사라지는지 확인한다.

화면과 키보드, 마우스가 실제로 필요한 테스트(`tests/input.rs`)는 짧고 기본으로 건너뛴다.
포인터 하나를 함께 쓰므로 테스트 하나에 단계를 순서대로 담았다.
동시에 캡처 하나만 실행되고 핸들을 놓으면 채널이 닫힌다. 넣은 입력으로 가장자리를 밀면 `Reached` 한 번만 오고 넘어가거나 사람이 입력한 것으로 보지 않는다.
Mac에서는 이 컴퓨터의 마우스와 키보드처럼 표식 없는 입력으로 가장자리를 넘고 캡처 중에 키를 누르고 마우스를 움직인다.
해제하면 `Released` 전에 키 떼기를 알리고 커서를 넘어간 자리로 되돌린다.
`Released` 직후 표식 없이 보낸 첫 이동은 이 컴퓨터의 입력으로 인식해야 한다.
포인터를 오른쪽 가장자리로 옮겼다가 일부 되돌리며 Mac에서는 그곳에서 잠시 캡처한다.
세션 탭에 보낸 스와이프 두 번의 각 단계와 해제할 때 세 번째 스와이프가 취소되는지 확인한다.
캡처 중에만 F19를 누르고 버튼은 누르지 않는다.

**Mac 한 대에서 손가락 움직임 확인하기.** 이벤트를 넣는 테스트만으로는 트랙패드를 계속 밀 때 커서가 따라오는지 알 수 없다.
다른 프로그램이 오른쪽 가장자리에서 입력을 잡지 않을 때, 손쉬운 사용과 입력 모니터링 권한이 있는 터미널에서 실행한다.

```sh
cargo run --locked --features input --example return_stroke
```

15초 안에 오른쪽 끝까지 밀고 손가락을 떼지 않은 채 곧바로 왼쪽으로 민다. 클릭하거나 타이핑하지 않는다.
경계를 넘으면 마우스와 키보드를 한 번만 잡는다. 처음 왼쪽으로 움직일 때 해제를 요청하고, 계속 바깥으로 밀어도
0.5초가 지나면 검사를 중단한다. 다른 컴퓨터로 보내는 입력은 없다.

해제 요청부터 `Released`까지 걸린 시간, `Released`부터 첫 `OwnInput`까지와 커서가 왼쪽으로 움직인 것을 처음 확인할 때까지
걸린 시간을 잰다. `OwnInput` 후 약 1밀리초 간격으로 커서를 확인한다. 시간만 출력한다. 느리게, 빠르게 각각 해 본다.
손을 멈춘 시간이나 스레드가 기다린 시간도 포함되며 화면 갱신이나 네트워크 지연을 잰 값은 아니다.

## 나중에 할 일 <!-- Later -->

- Linux 지원.
- 두 컴퓨터의 Caps Lock과 Num Lock 동기화. 지금은 잠금 키도 일반 키처럼 넣어 받는 컴퓨터의 잠금 상태를 전환한다.
- 안전한 바인딩으로 읽을 수 있게 되면 macOS에서 보안 입력을 감지하고 어느 프로그램이 쓰는지 앱에 알리기.
- 시스템의 재구성 콜백으로 디스플레이 변화를 1초 안에 확인하는 대신 즉시 확인하기.
- macOS에서 시스템이 앞에 있다고 보지 않는 프로세스에서 공개 인터페이스로 커서 숨기기. 찾은 공개 방식은 모두 프로세스가 앞에 있거나 커서 아래에 창이 있어야 한다. 비공개 속성은 앱이 허용할 때 쓴다(#33).
