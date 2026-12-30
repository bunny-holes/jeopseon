# jeopseon <!-- jeopseon -->

접선(*jeopseon*, 한 점에서 곡선에 닿는 선)은 각 앱의 코어 곁에서 여러 앱의 어댑터가 함께 쓰는 기능을 모은다.

포트와 어댑터로 짠 앱은 필요한 것을 자기 말로 표현한 트레이트, 곧 포트를 코어에 둔다.
그 뒤의 어댑터가 바깥일을 맡는다. 가까운 서비스를 찾고 설정 파일을 관리하고 운영체제의 키체인에 비밀을 보관한다.
여러 앱에 같은 기능이 필요하므로 jeopseon에 한 번만 구현한다. 앱은 자기 어댑터 안에서 jeopseon 모듈을 쓰고
jeopseon은 앱의 포트를 알지 못한다. [Burrow](https://github.com/bunny-holes/burrow)가 처음으로 쓸 예정이다.
겉모습을 맡은 짝은 [사선](https://github.com/bunny-holes/saseon)이다.

**[jeopseon.xiyo.dev](https://jeopseon.xiyo.dev)에서** 영어와 [한국어](https://jeopseon.xiyo.dev/ko/)로 볼 수 있다.

## 맡지 않는 일 <!-- What it is not -->

- 포트는 각 앱의 몫이다. 앱에 필요한 것을 표현하는 트레이트는 그 앱의 코어에 둔다.
- 프레임워크 구실을 하지 않는다. 앱의 메인 루프를 맡거나 비동기 런타임을 고르거나 앱 대신 결정하지 않는다.
  모듈은 기능 하나를 수행하고 일어난 일을 알린다.
- 앱에만 쓰이는 말을 담지 않는다. 이름, 필드, 기본값, 문서 어디에도 앱이 무슨 일을 하는지 드러내지 않는다.
- 나중을 위해 미리 짜지 않는다. 앱이 쓸 때 모듈을 만든다.

## 짓는 법 <!-- How it is built -->

NestJS가 모듈을 모으듯 jeopseon은 검증된 크레이트를 모은다. 앱은 필요한 모듈을 고르면 밑에 있는 크레이트를
직접 연결할 일 없이 바로 쓸 수 있다. 모듈마다 같은 이름의 Cargo 기능이 있고 기본으로 켜지는 것은 없다.

jeopseon은 크레이트 가족으로 바뀌고 있다. 라이브러리마다 폴더, 의존성, 라이선스를 따로 갖는 크레이트이고 앱은 쓰는
크레이트의 이름을 적는다. 새 라이브러리는 `jeopseon-yaml`처럼 처음부터 가족의 크레이트로 만든다. 크레이트 `jeopseon`의
모듈 `discovery`와 `input`도 `jeopseon-mdns`와 `jeopseon-input`으로 뒤따른다. 여기서 모듈에 대해 말한 것은 크레이트마다
그대로 적용되며, 그때 기능은 한 크레이트의 일부만을 뜻한다.

두 단계로 짓는다.

1. **지금은 감싼다.** 모듈마다 검증된 크레이트 하나를 감싸 빠르게 준비한다. 모듈 문서에 크레이트 이름과 함께
   기능을 Rust로 구현했는지, 운영체제나 C 라이브러리에 바인딩했는지 적는다.
2. **다음은 Rust 구현이다.** 기능을 Rust로 구현한 것을 찾아 옮기고, 없으면 여기서 직접 짠다.

그래서 공개 API에는 jeopseon의 타입만 쓴다. 모듈이 감싼 크레이트가 바뀌어도 쓰는 앱은 그대로다.

모든 모듈이 지키는 약속이 있다.

- **오류.** 모듈마다 `#[non_exhaustive]`인 `Error` 열거형이 하나다. 앱이 잘못 준 값과 기능 자체의 실패를 구별하고
  감싼 크레이트의 타입을 담지 않는다.
- **스레드.** 비동기 런타임이 필요 없다. 기다리는 모듈은 자체 스레드에서 돌아가고 `std::sync::mpsc` 채널로 알린다.
  앱은 받은 것을 자기 루프나 런타임으로 옮긴다.
- **로그.** `tracing`을 거치며 직접 출력하지 않는다. 구독자는 앱이 설치한다.
- **수명.** 시작하면 핸들을 돌려준다. 핸들을 놓으면 동작을 멈추고 정리한다.
- **외부 값.** 네트워크나 파일에서 온 값은 일단 주장으로 본다. 앱에 넘기기 전에 길이와 문자를 검사해 통과하지 못하면 버린다.
- **안전하지 않은 코드.** 안전한 바인딩이 없는 운영체제 FFI에 한해 운영체제별로 `sys.rs` 하나에만 둔다.
  그 파일은 `#![expect(unsafe_code, reason = "…")]`로 이를 밝히고 각 unsafe 블록이 안전한 이유를 적는다.
  그 밖에는 금지하며(`unsafe_code = "deny"`) 공개 시그니처에는 바인딩의 타입을 쓰지 않는다.

앱이 쓸 때마다 모듈을 하나씩 더한다. 여러 모듈을 함께 시작하고 멈추는 층, 곧 NestJS의 모듈 조립은 두 모듈이 필요로 할 때 만든다.

## 크레이트 <!-- Crates -->

| 크레이트 | 하는 일 | 라이선스 |
| --- | --- | --- |
| `jeopseon` | 아래의 모듈. 로컬 네트워크에서 서비스를 찾고 알리며(`discovery`) 마우스와 키보드 입력을 잡고 넣고(`input`) 원격 데스크톱 연결을 받는지 확인하고 켠다(`remote_desktop`). | MIT OR Apache-2.0 |
| [`jeopseon-ahead`](ahead) | 답이 오는 동안 지난번의 답으로 일을 이어 가고, 온 답이 그것과 같은지 알려 준다 | MIT OR Apache-2.0 |
| [`jeopseon-ansi`](ansi) | 터미널에 쓴 글을 터미널이 보이는 대로 읽는다. 줄을 색이 있는 조각으로 나눈다 | MIT OR Apache-2.0 |
| [`jeopseon-charset`](charset) | 바이트가 이진인지 텍스트인지 가르고 텍스트의 인코딩을 짐작한다. 답은 젬 CharlockHolmes가 ICU로 내는 것과 같다. | (MIT OR Apache-2.0) AND MIT AND Unicode-3.0 AND ICU |
| [`jeopseon-cron`](cron) | cron의 줄을 Ruby 프로그램처럼 읽고(젬 fugit의 문법) 그 시간대에서 다음 때가 언제인지 셈한다 | (MIT OR Apache-2.0) AND MIT |
| [`jeopseon-cvss`](cvss) | CVSS 2.0, 3.0, 3.1, 4.0 벡터의 점수와 심각도를 계산한다 | (MIT OR Apache-2.0) AND MIT |
| [`jeopseon-diff`](diff) | 유니파이드 diff를 줄마다 옛 글과 새 글의 번호와 함께 읽는다 | MIT OR Apache-2.0 |
| [`jeopseon-emoji`](emoji) | 콜론 사이에 쓰는 이름으로 이모지를 찾고 글에서 이모지가 있는 자리를 찾는다. 답은 젬 tanuki_emoji, unicode-emoji와 같다. | (MIT OR Apache-2.0) AND MIT AND Unicode-3.0 |
| [`jeopseon-highlight`](highlight) | 코드를 색칠할 토큰으로 나눈다. 결과와 CSS 클래스는 젬 Rouge와 같다. | (MIT OR Apache-2.0) AND MIT AND BSD-2-Clause |
| [`jeopseon-lanes`](lanes) | 그래프의 마디를 레인에 늘어놓아 한 줄씩 따로 그릴 수 있게 한다 | MIT OR Apache-2.0 |
| [`jeopseon-network`](network) | 이 컴퓨터가 지금 어느 네트워크에 있는지 공유기로 알아내고 Tailscale이 켜져 있는지도 알아내며, 바뀌면 알린다. | MIT OR Apache-2.0 |
| [`jeopseon-openpgp`](openpgp) | OpenPGP 공개 키가 스스로 말하는 것을 읽는다: id, 지문, 이름, 하위 키, 끝나는 날 | (MIT OR Apache-2.0) AND MIT |
| [`jeopseon-otp`](otp) | 인증 앱이 보이는 여섯 자리 번호를 만들고 맞춰 본다(RFC 6238) | MIT OR Apache-2.0 |
| [`jeopseon-photo`](photo) | 사진(JPEG, TIFF)에서 카메라와 다른 프로그램이 적어 넣은 것을 지운다. 보이는 데 필요한 것은 남긴다 | MIT OR Apache-2.0 |
| [`jeopseon-qr`](qr) | 글을 QR 코드로 만들고, 화면이나 창이 그릴 길 하나로 준다 | MIT OR Apache-2.0 |
| [`jeopseon-uri`](uri) | URL을 Ruby 프로그램처럼 읽고 쓴다. 젬 Addressable과 Ruby 자체의 `URI`를 따른다. | (MIT OR Apache-2.0) AND Apache-2.0 AND BSD-2-Clause |
| [`jeopseon-webauthn`](webauthn) | 보안 키와 패스키를 만들 때와 그것으로 로그인할 때 서버가 볼 것을 본다(WebAuthn) | MIT OR Apache-2.0 |
| [`jeopseon-yaml`](yaml) | YAML 1.1을 Ruby의 Psych와 똑같이 읽고 쓴다. 따옴표, 줄바꿈, 오류 문장까지 같다. | (MIT OR Apache-2.0) AND MIT |

각 라이브러리는 패키지 이름으로 추가한다. 폴더마다 README에 의존성과 사용 예가 있다.
`network`는 운영체제의 API를 쓴다. `charset`, `cron`, `cvss`, `emoji`, `highlight`, `uri`, `yaml`은 Rust로 옮겨 Ruby가 필요 없다.
테스트에서 원본 라이브러리의 결과를 기록해 둔 값과 대조한다. `openpgp`는 GnuPG, `photo`는 ExifTool의 결과를 기준으로 삼는다.
`ansi`, `diff`, `lanes`, `photo`는 외부 의존성이 없다. `ahead`는 `futures-util`을 쓰고 `qr`은 `qrcodegen`을 감싸며
`webauthn`은 `p256`과 `rsa`로 서명을 확인한다.

## 모듈 <!-- Modules -->

크레이트 `jeopseon`의 모듈은 다음과 같다.

| 모듈 | 기능 | 감싼 크레이트 | 하는 일 |
| --- | --- | --- | --- |
| `discovery` | `discovery` | mDNS와 DNS-SD의 Rust 구현 `mdns-sd`, iOS에서는 시스템 DNS-SD 바인딩 `astro-dnssd` | `Advertiser`는 놓을 때까지 호스트의 모든 주소나 서비스가 기다리는 주소로 서비스를 네트워크에 알린다. `Browser`는 한 종류의 서비스를 찾아 출현, 변경, 사라짐 이벤트를 채널로 보낸다. |
| `input` | `input` | 여기서 Rust로 짠 기능 밑에 macOS Core Graphics(`core-graphics`, `objc2-core-graphics`)와 Windows Win32(`windows-sys`) 운영체제 API 바인딩을 둔다. | 포인터가 지켜보던 화면 가장자리를 넘으면 `Capture`가 이 컴퓨터의 마우스와 키보드를 잡고 풀 때까지 사용자 동작을 채널로 보낸다. Mac에서는 트랙패드 제스처도 단계마다 `Input::Gesture`로 보낸다. `Emulator`는 다른 컴퓨터의 입력을 넣고 운영체제가 거절한 입력의 종류를 알려 준다. 해제할 때 진행 중인 제스처를 취소한다. 스스로 키를 반복하지 않는다. 해제할 때, 놓을 때, 패닉으로 스택을 풀 때 누른 모든 키와 버튼을 떼는 이벤트를 보낸다. `panic = "abort"`에서는 다른 스레드의 패닉 훅만 할 수 있다. 이벤트를 운영체제에 건넬 뿐 반영 여부는 모른다(`docs/ko/input.md`의 ‘프로세스가 끝날 때’). |
| `remote_desktop` | `remote_desktop` | Win32와 COM 바인딩인 `windows` | `state()`로 이 컴퓨터가 원격 데스크톱 연결을 받는지 확인한다. 꺼져 있을 때 `enable()`로 켠다. |

다음 모듈 후보는 [로드맵](https://github.com/bunny-holes/jeopseon/issues/1)에 있다.

### 플랫폼별 discovery <!-- discovery on each platform -->

| | Windows, Linux | macOS | iOS |
| --- | --- | --- | --- |
| 감싼 크레이트 | `mdns-sd` 0.22, Rust 구현 | `mdns-sd` 0.22, Rust 구현 | `astro-dnssd` 0.3, 시스템 DNS-SD 바인딩 |
| 모든 주소 알리기(`Addresses::All`) | IPv6 링크 로컬 제외 | IPv6 링크 로컬 제외 | 각 링크 로컬 주소를 해당 인터페이스에 알림 |
| IPv4나 한 주소 알리기(`Ipv4`, `Only`) | 가능 | 가능 | 불가, `Error::Unsupported` |
| 출현과 사라짐 | 가능 | 가능 | 가능 |
| 변경 | 포트, TXT 속성, 주소가 바뀔 때 | 포트, TXT 속성, 주소가 바뀔 때 | 다른 인터페이스에서 찾거나 한 인터페이스에서 사라질 때만 |
| 포트를 담은 주소, 링크 로컬에는 범위도 표시 | 예 | 예 | 예 |
| TXT 속성 검증 | 알린 순서대로 | 알린 순서대로 | 키순으로 |
| 로컬 네트워크 거부 알림 | mdns-sd가 조용한 네트워크와 구별하지 못해 불가 | mdns-sd가 조용한 네트워크와 구별하지 못해 불가 | `Event::Refused`, `Error::Refused` |

Mac에서는 `RUSTFLAGS="--cfg jeopseon_dns_sd"`로 iOS 방식을 시험할 수 있다. iOS 앱에는 다음이 적용된다.

- `Info.plist`의 `NSBonjourServices`에 알리거나 찾는 서비스 종류를 모두 적고 `NSLocalNetworkUsageDescription`에 로컬 네트워크를 쓰는 이유를 적는다.
- 사용자가 시스템 질문에 답하기 전에도 로컬 네트워크 접근이 거부될 수 있다. 브라우저는 `Event::Refused`를 보내고 2초마다 다시 묻는다. `Advertiser::start`는 `Error::Refused`를 돌려준다.
- TXT 속성을 키순으로 받는다. 값이 빈 쌍은 찾지 못하고 `=` 없이 알린 키는 그 자체가 값이 된다. 한 쌍은 최대 254바이트까지 알릴 수 있다.
- 서비스를 알리는 동안 포트, TXT 속성, 주소 변경은 통지받지 못한다. 다른 인터페이스에서 찾거나 한 곳에서 사라질 때만 알 수 있다.
- 기기가 속한 네트워크에서 서비스를 찾는다. 공유 네트워크가 없는 기기 사이의 AWDL 피어 연결은 아직 켜지 않았다.
- 앱이 앞에 있을 때만 서비스를 알린다. iOS가 백그라운드 앱을 일시 정지하면 mDNSResponder가 알림을 중단할 수 있다.
- 알리는 쪽과 찾는 쪽이 각각 mDNSResponder에 따로 연결한다.

자세한 내용은 모듈 문서에 있다. 대부분 astro-dnssd의 제약에서 온다(#14). iOS에서 서비스 변경을 추적하거나 IPv4나
한 주소로 알리거나 TXT 속성을 알린 순서대로 받아야 하는 앱이 생기면 직접 짠 바인딩으로 교체한다.

### 플랫폼별 input <!-- input on each platform -->

| | macOS | Windows | Linux, iOS 등 |
| --- | --- | --- | --- |
| 바인딩 | Core Graphics의 `core-graphics` 0.25와 `objc2-core-graphics` 0.3. Dock 탭과 커서를 뒤에서 숨기는 비공개 속성은 `src/input/macos/sys.rs`에 둔다. | `src/input/windows/sys.rs`에서 Win32의 `windows-sys` 0.61 사용 | 없음 |
| 캡처 | HID 탭과 제스처용 세션 탭 | 전용 스레드의 `WH_KEYBOARD_LL`과 `WH_MOUSE_LL` 훅 | `Error::Unsupported` |
| 트랙패드 제스처 | 시스템 스와이프와 핀치, 앱 확대·축소, 회전, 스마트 확대를 잡고 넣는다. | 각 제스처를 그곳에서 같은 일을 하는 키와 휠로 넣는다. 데스크톱 전환, 작업 보기, 바탕 화면 보기, 시작 메뉴, 확대·축소는 Ctrl과 휠이다. 제스처는 잡지 않는다. | `Error::Unsupported` |
| 캡처 중 커서 | 넘어간 자리에 고정하고 이동이 커서를 옮길 때마다 되돌린다. 앞에 있지 않은 프로세스에 허용되는 만큼 숨기며, 앱이 허용하면 비공개 속성으로 뒤에서도 숨긴다. | 디스플레이 가운데에서 빈 커서를 쓰는 1픽셀 창 아래에 고정 | |
| 에뮬레이션 | HID와 세션 위치의 `CGEventPost` | `SendInput`으로 키는 스캔 코드로, 이동은 가속이 한 번만 적용되도록 절대 좌표로 | `Error::Unsupported` |
| 넣은 입력의 표식 | 이벤트 소스의 사용자 데이터 | `SendInput`의 `dwExtraInfo` | |
| 권한 | 손쉬운 사용, 캡처에는 입력 모니터링도 필요(`permitted`, `ask`) | 없음 | |

Mac의 트랙패드 설정에 따라 Dock에 전달되는 시스템 제스처가 정해진다. 세션 탭이 비공개 이벤트를 볼 수 없으면 제스처는 Mac에 남는다.
Windows는 프로그램이 터치패드 입력을 넣을 수 없으므로 제스처를 Windows 정밀 터치패드가 같은 의도로 하는 일로 넣는다. 회전과 스마트 확대는 아무것도 하지 않는다.
[트랙패드 제스처](docs/ko/input.md#트랙패드-제스처)에서 자세히 다룬다.

키는 위치를 나타내는 USB HID 용도 코드로 표현한다. 입력을 받는 컴퓨터의 자판 배열이 문자를 결정한다. 앱에는 다음이 적용된다.

- macOS에서는 입력과 캡처에 손쉬운 사용 권한이, 캡처에는 입력 모니터링 권한도 필요하다. `Error::Permission`이 빠진 권한을 알려 주고 `input::ask`가 시스템 대화 상자를 띄운다.
- macOS에서는 커서가 넘어간 자리에 보일 수 있다. 시스템은 앞에 있다고 보는 프로세스에서만 커서를 숨긴다. 앱이 비공개 인터페이스를 허용하면(`Capture::allow_private_cursor_hiding`) 뒤에서도 숨기지만 Apple이 언제든 바꾸거나 없앨 수 있다.
- macOS의 암호 필드나 터미널이 보안 입력을 쓰면 키는 이 컴퓨터에 남는다. 이를 감지하지 않는다.
- Windows에서는 권한을 높이거나 UI Access로 실행하지 않으면 더 높은 무결성 수준의 창에 입력을 넣거나 그 입력을 볼 수 없다. 보안 데스크톱(잠금 화면, 로그인 화면, Ctrl+Alt+Del, 권한 상승 대화 상자)은 세션 안에서 SYSTEM으로 실행할 때만 따라가고, 그렇지 않으면 그곳에서 캡처가 끝난다. `Emulator::start_without_secure_desktop`은 SYSTEM으로 실행해도 그 화면을 이 컴퓨터 앞의 사람에게 맡긴다.
- 컴퓨터 사이로 입력을 옮기고 제어를 넘길 때를 정하는 일은 앱이 맡는다.

모듈 문서와 `docs/ko/input.md`에 자세히 적었다. 운영체제 자체 인터페이스의 바인딩이므로 같은 호출을 안전하게 감싼
바인딩을 찾거나 직접 짜서 교체하면 `sys.rs`에 안전하지 않은 코드가 남지 않는다. 그 위의 기능은 이미 Rust로 구현했다.

### 플랫폼별 remote_desktop <!-- remote_desktop on each platform -->

Windows에서 정책을 우선한 설정이 연결을 허용하고 `TermService`가 실행 중이며 활성 방화벽 프로필이 모두 연결을
허용하면 `state()`는 `Enabled`를 돌려준다. 정책이 막으면 `BlockedByPolicy`, 로컬 설정이 막거나 서비스가 멈췄거나
프로필 하나라도 막으면 `Disabled`다. Windows Home과 다른 운영체제에서는 두 함수 모두 `Unsupported`를 돌려준다.
판정에 필요한 설정을 읽지 못하면 오류를 돌려준다.

`enable()`은 신뢰하는 네트워크에서 관리자 권한으로 호출한다. `Disabled`일 때만 설정을 바꾼다. 정책이 네트워크
수준 인증(NLA)을 끄거나 활성 방화벽 프로필이 모든 인바운드 트래픽을 차단하면 아무것도 바꾸지 않는다. 그 밖에는
먼저 NLA를 요구하도록 설정하고 다시 읽어 확인한 뒤 서비스를 시작하고 필요한 활성 프로필에서 원격 데스크톱
방화벽 규칙 묶음을 켠다. 로컬 설정이나 정책이 이미 연결을 허용하면 그 허용을 유지한다. 로컬 설정이 연결을
거부할 때만 서비스와 방화벽을 확인한 뒤 허용으로 바꾼다.

실패하면 `enable()`이 직접 해제한 로컬 거부 설정과 변경한 방화벽 규칙을 복원하고 직접 시작한 서비스만 멈춘다.
NLA는 계속 필요할 수 있다. Windows가 복원을 거부하면 오류에 그 사실도 담는다.
두 함수 모두 호출한 스레드에서 끝까지 실행한다. 스레드와 호출 주기, 순서는 앱이 정한다.

## 쓰는 법 <!-- Use -->

앱은 태그를 고정하고 쓰는 모듈을 켠다.

```toml
[dependencies]
jeopseon = { git = "https://github.com/bunny-holes/jeopseon", tag = "v0.2.0", features = ["discovery"] }
```

모듈은 `jeopseon::discovery::Browser`처럼 전체 경로로 쓴다. 프렐류드는 없다. 모듈 문서마다 예제가 있다.

다른 크레이트는 v0.2.0 다음 릴리스부터 같은 저장소에서 자기 이름으로 가져온다.

```toml
jeopseon-network = { git = "https://github.com/bunny-holes/jeopseon", tag = "vX.Y.Z" }
jeopseon-yaml = { git = "https://github.com/bunny-holes/jeopseon", tag = "vX.Y.Z" }
```

## 검사 <!-- Check -->

`scripts/check.sh`는 rustfmt, 모든 크레이트와 기능에서 경고를 오류로 보는 clippy, 테스트(cargo-nextest), 문서 테스트, cargo-deny를 실행한다.
Mac에서는 discovery의 iOS 방식도 검사한다. `aarch64-apple-ios`용 clippy를 돌리고 `target/dns-sd`에서
`--cfg jeopseon_dns_sd`로 clippy와 테스트를 실행한다. 어느 호스트에서나 `target/windows`에서
`x86_64-pc-windows-msvc`용 clippy로 input, remote_desktop, jeopseon-network의 Windows 코드를 검사한다. 이어 사이트 메시지, 타입, 서식과 린트를 검사한다.

`scripts/site.sh`는 두 언어를 `target/site`에 빌드하고 HTML을 검사한다. 사이트는 표를 지원하고 번역 대조에
쓸 제목 토큰을 제공하는 markdown-it을 쓴다. 원시 HTML 처리는 꺼 둔다.

실제 네트워크나 운영체제가 필요한 테스트는 여기서 건너뛴다. 해당 환경에서 `cargo nextest run --workspace --all-features --run-ignored only`로 실행한다.
input에는 데스크톱이 필요하며 macOS에서는 터미널에 손쉬운 사용과 입력 모니터링 권한이 필요하다.
포인터를 오른쪽 가장자리로 옮기고 Mac에서는 거기서 캡처하고 Dock 스와이프 세 번과 F19를 입력한다. Windows 테스트는 위로 쓸어 작업 보기를 열고 아래로 쓸어 닫는다. Mac에서 iOS 방식으로 돌릴 때는
`RUSTFLAGS="--cfg jeopseon_dns_sd"`와 `--target-dir target/dns-sd`를 쓴다. iOS 시뮬레이터에서는
먼저 `rustup target add aarch64-apple-ios-sim`을 실행하고 `cargo test --all-features --target aarch64-apple-ios-sim --no-run`으로
테스트를 빌드해 `xcrun simctl spawn booted <test binary> --ignored`로 하나를 실행한다.

Windows의 `remote_desktop` 테스트는 현재 상태를 읽는다. 이미 켜져 있지 않으면 `enable()` 테스트는 호출 전에 실패한다. 테스트 중에는
설정을 그대로 둔다. 두 호출 사이에 다른 프로세스가 연결 수신을 끄면 테스트가 NLA, 서비스, 방화벽 규칙 묶음과
로컬 연결 설정을 바꿀 수 있다.

## 라이선스 <!-- Licence -->

MIT 또는 Apache-2.0 중에서 선택한다(`LICENSE-MIT`, `LICENSE-APACHE`). 옮긴 코드나 자료가 있는 크레이트는 위 표처럼
원본의 라이선스를 `license` 필드에 더하고 고지를 `Cargo.toml` 곁에 둔다. `Unicode-3.0 AND ICU`인 코드는
`jeopseon-charset`에만 있다. `REUSE.toml`에 모든 파일을 기록한다.
