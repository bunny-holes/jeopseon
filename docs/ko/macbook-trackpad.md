# input: MacBook 커서를 움직이지 않고 입력을 받을 수 있을까? <!-- input: can the MacBook cursor stay still? -->

**시험한 백그라운드 구성 중 커서 정지와 쓸 수 있는 움직임을 동시에 얻은 경우는 없었다.** 매니저로 트랙패드를 독점하자
커서 위치를 2,994번 읽는 동안 이동이 없었지만 HID 콜백과 비공개 MultitouchSupport(MT) 콜백에도 보낼 입력이 없었다.
독점하지 않으면 같은 Mac에서 접촉 프레임 수백 개가 들어오는 동안 커서도 움직였다.
장치 독점으로 바꾸지 말고 이벤트 탭과 [#32](https://github.com/bunny-holes/jeopseon/pull/32)에서 제안한 커서 되돌리기를 유지하자.

## Universal Control이 입력을 받는 방식 <!-- How Universal Control takes input -->

핵심은 더 빠른 탭이 아니라 **시스템 HID 서비스 필터와 권한이 있는 클라이언트**다.
macOS 27.3(26C60)의 arm64e 바이너리를 `dyld_info`(`-objc`, `-disassemble`, `-imports`),
`swift-demangle`, `codesign`으로 정적 분석했다. 주소는 실행 시 재배치 전 기준이다.

1. `/System/Library/CoreServices/UniversalControl.app`의 실행 파일은 `initWithType:0`으로
   `HIDEventSystemClient` 두 개를 만든다(Admin, `0x1001c00dc`와 `0x1001c00fc`).
   첫 번째 설정 경로는 `setEventHandler:`, `setMatching:`을 호출한 뒤 `ClientEventFilter`를
   `[1]`(제조사 정의 이벤트)로 설정하고 `activate`를 호출한다. 앱에서 `setEventFilterHandler:`나
   `IOHIDEventSystemClientRegisterEventFilterCallback` 직접 임포트는 **찾지 못했다**.
   이벤트를 구독하는 것과 원래 이벤트를 소비하는 콜백은 다르다.
2. 앱은 `0x1001bfcbc`의 `setProperty:forKey:`에 `UniversalControlFilterState` 키로 데이터를 건넨다.
   로그 형식에 서비스별 **filter**, **copy**, **notify** 마스크가 따로 있다.
   `/System/Library/HIDPlugins/ServiceFilters/UniversalControlServiceFilter.plugin`(199.2.2)은
   `HIDServiceFilter`를 구현한다. 속성 설정 경로에서 `EnsembleHID.ServiceFilterReport`를 해석하기
   전(`0xf520`)에 클라이언트 연결 권한을 확인한다(`0xf470` → `0x111a8` → `0x17668`, 0번 비트).
   `unauthorized client` 분기도 있다. 이 빌드에서 IOKit은 `com.apple.private.hid.client.admin`에
   이 비트를 설정한다(`0x184f4c0b0`–`0x184f4c0fc`).
3. 플러그인은 `filterEvent:`(`0x1127c`)를 구현하고 `filterGroupedEvent`를 호출한다.
   `PointerFilter`, `ScrollFilter`, `DigitizerFilter`, `FluidTouchGestureFilter`, `KeyboardFilter`가 있다.
   [Apple의 서비스 필터 규약](https://github.com/apple-oss-distributions/IOHIDFamily/blob/777ccd9698845aadf711e32d843c8c9b777431d9/HID/PrivateHeaders/HIDServiceFilter.h)에
   따르면 이 단계는 이벤트를 바꿔 반환하거나 `nil`을 반환해 버릴 수 있다. 플러그인은 제조사 정의 보고서(페이지 `0xff1a`, `0xd258`)를 만들고
   특정 연결에 보낸다(`0x11f68` → `0x1115c` → `IOHIDEventSystemConnectionDispatchEvent`).
   앱은 `0x1001c0c98`에서 `0xff1a`를 확인하고 `0x1001c0ee4`에서 데이터를 읽는다.
   물리 트랙패드의 `ff00:0c` 인터페이스와는 **다르다**.

이 구조라면 시스템은 해석된 HID 입력을 에이전트로 복사하면서 평소 커서 처리 경로로는 보내지 않을 수 있다.
실제 전환 시 적용된 마스크 값이나 최종 macOS 가속까지 적용된 이동량인지는 **확인하지 못했다**.
실제 Universal Control 세션을 추적하지 않았다. `HIDVirtualEventService`와 `IOHIDEventCreateRelativePointerEvent`는
입력 재생과 부합하지 캡처 근거는 아니다. 커서 숨기기·되돌리기·이벤트 억제 호출도 있다. 앱에는 Admin 외에
`com.apple.private.hid.client.event-dispatch`, `com.apple.private.skylight.universal-control`,
`com.apple.hid.manager.user-access-device` 권한이 있다. 이들 권한과 개별 호출의 대응 관계는 확인하지 못했고,
SkyLight만으로 물리 이동을 가로챈다는 증거도 찾지 못했다.

## 일반 프로세스도 구독하거나 걸러낼 수 있을까? <!-- Can a normal process subscribe or filter? -->

5번 시험은 독점이나 MT 없이 `IOHIDEventSystemClientCreateWithType`을 썼다. 생성자 다섯 개가 모두 객체를 반환했다.
아래 이름은 `IOHIDEventSystemClientGetTypeString`에서 읽었다. 0–4번 표에 별도 Rich 유형은 없다.
서비스 목록을 얻는 것만으로 해당 이벤트를 받을 수 있다고 볼 수 없다.

| 유형 | `CopyServices`(Mouse 서비스 수) | 상대 포인터 이벤트 / 상대 이동 필터 호출 |
| --- | --- | --- |
| 0 Administrative | null | 0 / 0 |
| 1 Monitor | 247 (1) | 0 / 0 |
| 2 Passive | 247 (1) | 0 / 0 |
| 3 Rate Controlled | 247 (1) | 0 / 0 |
| 4 Simple | 247 (1) | 0 / 0 |

Rust 시험은 각 클라이언트를 실행 루프에 등록하기 전에 이벤트 콜백과 필터 콜백을 등록했다.
필터는 상대 포인터 이벤트만 소비하도록 했다. 7.5초 동안 CG 탭에 이동 834개가 들어오고 커서 위치를 2,984번 읽어
합산한 경로는 **32,004.409포인트**였다. 상대 포인터 콜백이 한 번도 호출되지 않아 소비할 기회가 없었다.
HID 스크롤도 없었지만 이 구간에서는 CG에도 스크롤이 없었다(준비 중에는 143개).

6번은 **필터 없는** Monitor를 사용했다. 준비 구간까지 포함하면 HID 이벤트 388개 중 Scroll은 146개,
Pointer와 VendorDefined는 각각 0개였다. CG 스크롤은 준비 중 204개, 측정 구간에서는 0개였다.
5번과 6번은 하위 이벤트가 아닌 최상위 이벤트를 셌다. 포인터를 받지 못한다는 말이 HID 이벤트를 하나도 받지 못한다는 뜻은 아니다.
7번에서는 하위 이벤트와 0이 아닌 스크롤 값도 확인하려 했으나 독점하지 않은 준비 구간 90초 동안 이동과 보조 키 변화가 없어 종료했다.
스크롤 출처와 실제 이동량, 하위 포인터 이벤트 전달 여부는 확인하지 못했다.

[Apple의 클라이언트 헤더](https://github.com/apple-oss-distributions/IOHIDFamily/blob/777ccd9698845aadf711e32d843c8c9b777431d9/HID/Headers/HIDEventSystemClient.h)에
따르면 포인터를 받으려면 event-monitor나 Admin 권한이 필요하고 일반 필터 콜백에는 별도 event-filter 권한이 필요하다.
IOKit에 `com.apple.private.hid.client.event-monitor`와 `com.apple.private.hid.client.event-filter` 비공개 키가 있다.
에이전트 서명에는 후자가 없다. 시스템에 설치된 서비스 필터가 중요한 차이다. Rust 프로세스는 링커의 임시 서명으로 실행했고
Developer ID로 서명하지 않았다. [Developer ID 서명 자체로 제한된 권한이 생기지는 않는다](https://developer.apple.com/documentation/technotes/tn3125-inside-code-signing-provisioning-profiles).
플러그인은 단순히 서명이 있는지가 아니라 연결 권한을 확인한다. Developer ID로 직접 서명하거나 권한 있는 클라이언트를 흉내 내지 않았다.

## 어느 장치가 트랙패드인가? <!-- Which device is the trackpad? -->

macOS 27.3(26C60) MacBook에서 내장 트랙패드만 썼다. 시험 프로세스는 입력 모니터링과 손쉬운 사용을 허용한 환경에서
Apple 전용 권한 없이 백그라운드로 실행했다. 사용자 환경설정은 바꾸지 않았다. **커서가 정지한 동안 보낼 움직임도 들어와야** 성공이다.
커서를 숨기거나 이벤트마다 제자리로 옮기는 것은 정지로 치지 않는다.

| HID 용도(페이지:용도, 16진수) | 이번 부팅의 레지스트리 항목 |
| --- | --- |
| Generic Desktop Mouse `01:02` | `100000ccd` |
| Generic Desktop Pointer `01:01` | `100000ccd` |
| Digitizers Touch Pad `0d:05` | `100000ccd` |
| Apple 제조사 전용 `ff00:0c` | `100000ccd` |
| Generic Desktop Keyboard `01:06`(내장) | `100000caf` |

Mouse와 Pointer를 함께 찾자 `IOHIDManagerCopyDevices`가 **같은 레지스트리 항목의 핸들 두 개**를 돌려주었다.
`IOHIDDeviceGetService`와 `IORegistryEntryGetRegistryEntryID`로 두 장치가 아님을 확인했다. 주 용도는 Mouse이고
나머지 세 조건으로 찾아도 같은 인터페이스다. 용도로 찾되 열기 전에 서비스 기준으로 중복을 걸러야 한다.
표의 ID를 코드에 고정하면 안 된다. 키보드는 제품명만 같고 서비스는 다르다. Karabiner 가상 키보드도 있었다.

## 시험 기록 <!-- Run log -->

기존 Swift 시험과 이번 독립 Rust 시험은 측정 방법이 다르다. 한 바퀴를 돌아도 **시작점과 끝점의 거리**는 0이 될 수 있다.
Rust 시험은 실행 루프에서 2ms씩 기다리며 `CGEventCreate(NULL)`로 읽은 연속 위치 사이의 거리를 합산했다.
읽기 전용 HID 이벤트 탭에서도 이벤트 수를 셌다. 커서를 되돌리지 않았다. 경로 길이 0은 **관측한 이동이 없다**는 뜻이지
표본 사이에도 정지했음을 보장하지는 않는다. 매니저를 계속 살려 두고 공유로 연 뒤 독점으로 바꾸는 대신 처음부터 독점으로 열었다.

| 시험 | 구성 | 커서(포인트) | MT 프레임 | 그 밖의 입력 |
| --- | --- | ---: | ---: | --- |
| 기존, 10초 | Mouse와 Pointer, 첫 독점 성공, 둘째 `0xe00002c5` | 두 점 거리 0.0 | 미측정 | HID 값 0개 |
| 기존, 10초 | MT 시작, 매니저 공유 열기, Mouse 장치 열기 0 반환 | 경로 16,860 | 934 | 접촉 있는 프레임 922개 |
| 1 | MT 시작 후 Pointer 장치 | 경로 0.0 | 0 | 보조 키·움직임 모두 없어 판정 제외 |
| 2 | 사전 입력 확인, MT 시작 후 Pointer 장치 | 경로 23.654 | 0 | 보고서·값·CG 이동 모두 0개, 보조 키 변화 6회 |
| 3 | 독점 없이 MT, `SetsCursorInBackground`, `CGAssociateMouseAndMouseCursorPosition(false)` | 경로 1,492.364 | 786 | CG 이동 194개, 스크롤 197개, 버튼 누름·뗌 한 쌍 |
| 4 | 매니저로 `ff00:0c` 독점, `IOHIDDeviceSuspend=false`, 그 뒤 `MTDeviceStart` | 경로 0.000 | 0 | 보고서·값·CG 이동 모두 0개, 보조 키 변화 8회 |
| 5 | 독점 없이 HID 클라이언트 5개와 필터 | 경로 32,004.409 | 미측정 | CG 이동 834개, HID 상대 포인터 없음 |
| 6 | 독점 없이 MT, Monitor, 비공개 백그라운드 속성과 1포인트 SkyLight 영역 | 경로 13,532.053 | 769 | CG 이동 507개, 버튼 누름·뗌 두 쌍 |
| 7 | Monitor 준비 구간만 실행, 필터 미활성 | 미실시 | 미측정 | 사용자 입력 미확인, 판정 제외 |

2번부터는 시작 전에 커서 이동 100포인트 이상과 보조 키 변화 두 번(Shift 누르고 떼기 요청)을 확인했다.
MT가 이미 동작 중이면 한 손가락 경로도 확인했다. 이 준비 구간은 7.5초 측정에 넣지 않았다.
Glass로 시작을, Hero로 해제를 알렸다. 별도로 9초 알람을 걸어 시간 상한을 뒀다.
2번은 준비 중 프레임 174개와 CG 이동 167개가 들어왔다. 독점 중에는 이동 이벤트가 없었지만 측정 경로가 0이 아니므로
완전히 정지했다고 볼 수 없다. 3번은 두 호출 모두 성공을 반환했고 이동 전부가 첫 100ms 이후에 일어났다.
공개 커서 연결 API의 문서에는 포그라운드에서 쓴다고 명시돼 있다.

4번은 준비 중 이동 8,228포인트, CG 이동 1,034개와 보조 키 변화 두 번을 확인했다. 일부러 독점 **뒤에** MT를 시작했다.
속성 설정은 true를 반환했다. Rust 시험에서 독점 열기와 닫기는 모두 0을 반환했다.
6번은 프로세스 자신의 연결에 `SetsCursorInBackground`를 설정하고 `SLSSetCursorRegionLock`으로 커서 위치에
한 변이 1포인트인 정사각형 영역을 요청했다. 두 설정과 두 해제 모두 0을 반환했지만 첫 100ms가 지난 뒤에만
13,532포인트를 움직였다. 접촉이 있는 프레임 763쌍의 콜백 도착 간격은 중앙값 8.222ms, 95백분위수 8.637ms였다(중앙값 기준 약 122Hz).

기존 Mouse 단독 시험은 공유로 연 다음 독점을 요청했고 매니저 변수를 준비 구간 안에만 뒀다.
독점이 계속 유지됐다는 증거는 아니며 어느 차이로 결과가 달라졌는지도 알 수 없다.
2번과 4번은 캡처 **전** 움직임을 확인했지만 입력이 끊긴 **동안** 실제로 손가락이 움직였는지는 별도의 센서로 검증할 수 없었다.
같은 장치를 중복으로 여는 시험은 반복하지 않았다.

## 시간, 버튼과 키보드 <!-- Timing, buttons and keyboard -->

- 3번의 786프레임 중 접촉이 있는 것은 778개, 여러 개가 닿은 것은 429개였다. 빈 시간을 포함한 7.5초 평균은 초당 약 105회였다.
  접촉이 연속된 프레임의 타임스탬프 간격 중 30ms 미만인 769개의 중앙값과 95백분위수는 모두 8ms(명목상 125Hz)였다.
  **지연 시간은 아니다.** 콜백 진입 시각(`CLOCK_UPTIME_RAW`)에서 프레임 타임스탬프를 뺀 값은 4,162.862초에서 4,163.065초로 변했다.
  두 시계가 맞지 않는다. 독점 중에는 잴 프레임 자체가 없었고 지연을 측정하려면 먼저 두 시계의 관계를 보정해야 한다.
- 트랙패드를 잡기 위해 내장 키보드까지 독점할 필요는 없었다. 사전 입력을 확인한 두 독점 시험 모두 보조 키 변화가 탭에 도달했다.
  로컬 키 입력까지 막으려면 키보드를 따로 처리해야 한다. 키 종류나 입력한 글자 대신 보조 키 상태 변화 횟수만 세었으므로
  모든 키가 전달됨을 입증한 것은 아니다.
- 탭하여 클릭하기가 켜져 있었고(`Clicking=true`), 장치는 압력을 지원하며 `ForceSuppressed=false`였다.
  3번에서 MT가 동작할 때도 macOS 버튼과 스크롤 이벤트가 들어왔다. 2번과 4번은 버튼 이벤트가 없었다.
  탭·누르기·세게 클릭을 따로 요청해 시험하지 않았으므로 의도적으로 클릭해도 전달되지 않는다고 결론 낼 수 없다.

## API로 가능한 범위 <!-- Where the APIs stop -->

- 공개 API인 `IOHIDEventSystemClientCreateSimpleClient`에서 `CopyServices`와 `IOHIDServiceClientConformsTo`로
  Mouse 서비스 하나를 찾았다. SDK의 `IOHIDProperties.h`에는 가속과 버튼 모드 같은 설정은 있지만 움직임을 가로채는 수단은 없다.
  `IOHIDDeviceSetProperty`의 `IOHIDDeviceSuspend`는 시스템 포인터가 아니라 **호출한 클라이언트의 콜백**에 전달할지 정한다.
  시스템 전체 설정은 건드리지 않는다.
- [BetterTouchTool 개발자](https://community.folivora.ai/t/public-private-apis/43479/2)는 트랙패드에 비공개 API를 쓴다고 밝혔다.
  [MiddleClick](https://github.com/artginzburg/MiddleClick/blob/46a7fe7ebaca9cf8e5998f92d46706d03807f8ae/MiddleClick/TouchHandler.swift)은
  비공개 터치 프레임을 읽고 손쉬운 사용 권한으로 클릭을 넣는다. 제스처를 인식한다고 입력을 독점할 수도 있다는 뜻은 아니다.
- [Karabiner-Elements](https://github.com/pqrs-org/Karabiner-Elements/blob/9231c440ec04755d0061c352ece58425821b7151/src/apps/CoreService/include/core_service/daemon/device_grabber.hpp)는
  입력을 잡는 부분과 [DriverKit 가상 키보드·마우스](https://github.com/pqrs-org/Karabiner-DriverKit-VirtualHIDDevice)가 별개다.
  후자는 시스템 확장 승인과 관리자 권한으로 실행하는 클라이언트가 필요하다. 직접 드라이버를 배포하려면 Apple의 DriverKit 권한 승인과 서명도 필요하다.
  출력 수단이지 독점한 트랙패드에서 입력을 읽는 수단이 아니다.

## 구현 비용과 권장안 <!-- Cost and recommendation -->

나중에 커서를 정지시킨 채 접촉 정보를 얻는다면 한 손가락은 ID로 추적하고 물리 단위로 환산한 위치의 차이에 감도와 가속을 적용한다.
손을 떼거나 손가락 수가 바뀌면 기준점을 새로 잡는다. 두 손가락은 중심 이동을 확대·축소 및 회전과 구별하고
스크롤 단계와 방향, 관성을 구현해야 한다. 가능하면 시스템 버튼 이벤트를 쓴다. 없으면 짧고 움직임이 작은 탭을 드래그와 구분하고
탭하여 클릭하기와 보조 클릭 설정을 반영한다. Force Touch는 누르고 떼는 압력 기준을 별도로 보정해야 한다.
직접 만든 클릭과 시스템 클릭을 중복으로 보내지 않는다.

이벤트 탭의 옵션 하나를 바꾸는 일이 아니라 제스처 인식기를 만들고 조율하는 일이다. 비공개 MT 호출과 접촉 자료 구조는
실행 중 검증하고 실패하면 기존 방식으로 돌아가야 하며 하드웨어나 macOS가 바뀔 때 다시 시험해야 한다.
그렇게 해도 끊긴 프레임을 되살릴 수는 없다. 외장 상대 좌표 마우스는 독점하면 시스템 가속 전의 X/Y를 줄 수도 있으나
연결된 장치가 없어 측정하지 못했다.

백그라운드 앱은 탭의 이동량을 쓰고 가능할 때 커서를 숨기며 필요하면 제자리로 되돌리자.
커서를 붙들 수 없으면 캡처를 푼다. 겉으로는 정지에 가까워질 수 있지만 로컬 커서가 전혀 움직이지 않는다고 보장할 수는 없다.
포그라운드 전용 방식은 초점을 가져가는 대가가 있다. 별도로 시험한다면 앱이 활성 상태일 때 공개 API로 커서 연결을 끊고
초점을 잃으면 풀어야 한다.
