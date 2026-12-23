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

## 모듈 <!-- Modules -->

| 모듈 | 기능 | 감싼 크레이트 | 하는 일 |
| --- | --- | --- | --- |
| `discovery` | `discovery` | mDNS와 DNS-SD의 Rust 구현 `mdns-sd`, iOS에서는 시스템 DNS-SD 바인딩 `astro-dnssd` | `Advertiser`는 놓을 때까지 호스트의 모든 주소나 서비스가 기다리는 주소로 서비스를 네트워크에 알린다. `Browser`는 한 종류의 서비스를 찾아 출현, 변경, 사라짐 이벤트를 채널로 보낸다. |
| `input` | `input` | 여기서 Rust로 짠 기능 밑에 macOS Core Graphics(`core-graphics`, `objc2-core-graphics`)와 Windows Win32(`windows-sys`) 운영체제 API 바인딩을 둔다. | 포인터가 지켜보던 화면 가장자리를 넘으면 `Capture`가 이 컴퓨터의 마우스와 키보드를 잡고 풀 때까지 사용자 동작을 채널로 보낸다. Mac에서는 트랙패드 제스처도 단계마다 `Input::Gesture`로 보낸다. `Emulator`는 다른 컴퓨터의 입력을 넣고 해제할 때 진행 중인 제스처를 취소한다. 스스로 키를 반복하지 않는다. 해제할 때, 놓을 때, 패닉으로 스택을 풀 때 누른 모든 키와 버튼을 떼는 이벤트를 보낸다. `panic = "abort"`에서는 다른 스레드의 패닉 훅만 할 수 있다. 이벤트를 운영체제에 건넬 뿐 반영 여부는 모른다(`docs/ko/input.md`의 ‘프로세스가 끝날 때’). |
| `tray` | `tray` | AppKit(`objc2-app-kit`)과 Win32(`windows-sys`) 바인딩 위에 Rust로 구현했다. | `Tray`가 아이콘을 표시하고 그림과 말풍선, 메뉴를 바꾼다. 누른 아이콘의 사각형이나 메뉴에서 고른 항목의 번호를 보낸다. |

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
| 트랙패드 제스처 | 시스템 스와이프와 핀치, 앱 확대·축소, 회전, 스마트 확대를 잡고 넣는다. | 스와이프, 앱 확대·축소, 회전을 터치 접점으로 넣는다. 제스처는 잡지 않는다. | `Error::Unsupported` |
| 캡처 중 커서 | 넘어간 자리에 고정하고 이동이 커서를 옮길 때마다 되돌린다. 앞에 있지 않은 프로세스에 허용되는 만큼 숨기며, 앱이 허용하면 비공개 속성으로 뒤에서도 숨긴다. | 디스플레이 가운데에서 빈 커서를 쓰는 1픽셀 창 아래에 고정 | |
| 에뮬레이션 | HID와 세션 위치의 `CGEventPost` | `SendInput`으로 키는 스캔 코드로, 이동은 가속이 한 번만 적용되도록 절대 좌표로 | `Error::Unsupported` |
| 넣은 입력의 표식 | 이벤트 소스의 사용자 데이터 | `SendInput`의 `dwExtraInfo`, 터치에서 생긴 마우스 입력의 터치 표식 | |
| 권한 | 손쉬운 사용, 캡처에는 입력 모니터링도 필요(`permitted`, `ask`) | 없음 | |

Mac의 트랙패드 설정에 따라 Dock에 전달되는 시스템 제스처가 정해진다. 세션 탭이 비공개 이벤트를 볼 수 없으면 제스처는 Mac에 남는다.
Windows의 시스템 스와이프에는 터치 제스처 설정이, 확대·축소와 회전에는 터치를 받는 앱이 필요하다.
[트랙패드 제스처](docs/ko/input.md#트랙패드-제스처)에서 자세히 다룬다.

키는 위치를 나타내는 USB HID 용도 코드로 표현한다. 입력을 받는 컴퓨터의 자판 배열이 문자를 결정한다. 앱에는 다음이 적용된다.

- macOS에서는 입력과 캡처에 손쉬운 사용 권한이, 캡처에는 입력 모니터링 권한도 필요하다. `Error::Permission`이 빠진 권한을 알려 주고 `input::ask`가 시스템 대화 상자를 띄운다.
- macOS에서는 커서가 넘어간 자리에 보일 수 있다. 시스템은 앞에 있다고 보는 프로세스에서만 커서를 숨긴다. 앱이 비공개 인터페이스를 허용하면(`Capture::allow_private_cursor_hiding`) 뒤에서도 숨기지만 Apple이 언제든 바꾸거나 없앨 수 있다.
- macOS의 암호 필드나 터미널이 보안 입력을 쓰면 키는 이 컴퓨터에 남는다. 이를 감지하지 않는다.
- Windows에서는 권한을 높이거나 UI Access로 실행하지 않으면 더 높은 무결성 수준의 창에 입력을 넣거나 그 입력을 볼 수 없다. 보안 데스크톱(잠금 화면, 로그인 화면, Ctrl+Alt+Del, 권한 상승 대화 상자)은 세션 안에서 SYSTEM으로 실행할 때만 따라가고, 그렇지 않으면 그곳에서 캡처가 끝난다.
- 컴퓨터 사이로 입력을 옮기고 제어를 넘길 때를 정하는 일은 앱이 맡는다.

모듈 문서와 `docs/ko/input.md`에 자세히 적었다. 운영체제 자체 인터페이스의 바인딩이므로 같은 호출을 안전하게 감싼
바인딩을 찾거나 직접 짜서 교체하면 `sys.rs`에 안전하지 않은 코드가 남지 않는다. 그 위의 기능은 이미 Rust로 구현했다.

### 플랫폼별 tray <!-- tray on each platform -->

`cargo run --features tray --example tray`를 실행하면 이벤트를 한 줄에 하나씩 출력한다. 아이콘을 누르면 정사각형과
마름모를 번갈아 표시하고 말풍선과 메뉴도 바꾼다. 오른쪽 버튼으로 메뉴를 열고 Quit을 고르면 아이콘이 사라진다.
앱은 `Event::Click`이 알려 주는 사각형을 보고 패널을 둘 곳을 정한다.

- Windows에서는 원격 데스크톱을 포함해 호출한 세션에서 전용 스레드로 숨은 창을 돌린다. 사각형의 단위는 물리
  픽셀이다. 주 화면 왼쪽 위가 원점이고 아래로 갈수록 y가 커진다. 시스템 테마와 주 화면 배율을 따른다.
  포커스가 있는 아이콘에서 Space나 Enter를 누르면 아이콘이 활성화되고 Shift+F10을 누르면 그 옆에 메뉴가 열린다.
  작업 표시줄이 없으면 Explorer를 기다리면서도 갱신을 받는다. 작업 표시줄이 처음 뜨거나 다시 뜨면 마지막 설정으로
  아이콘을 표시한다. 강제 종료하면 Explorer가 새로 고칠 때까지 아이콘이 남을 수 있다.
- macOS에서는 메인 스레드에서 시작하고 바꾸고 놓는다. 거기서 앱의 AppKit 루프를 돌리고 다른 스레드에서 이벤트를 받는다.
  사각형의 단위는 포인트다. 주 화면 왼쪽 아래가 원점이고 위로 갈수록 y가 커진다. AppKit이 템플릿에 색을 입힌다.
- 다른 운영체제에서는 `Error::Unsupported`를 돌려준다.

`Icon::draw`는 16, 20, 24, 28, 32픽셀 크기마다 불투명도 마스크를 받는다. Windows는 가장 가까운 크기를 고르고
거리가 같으면 큰 쪽을 쓴다. macOS는 16픽셀과 32픽셀 마스크로 16포인트 이미지 하나를 만든다.

`Tray::update(&mut self, icon: &Icon, tip: &str, menu: Vec<Item>)`는 아이콘과 수신기를 그대로 유지한다.
이미 열린 메뉴는 닫힐 때까지 그대로다. `Event::Selected`는 그때 보이던 메뉴에서 나누는 줄까지 포함해 0부터 센 번호를 보낸다.
다음에 열 때 마지막 갱신이 반영된다. 빈 메뉴를 넘기면 오른쪽 버튼을 눌러도 메뉴가 열리지 않는다. 핸들을 놓으면 아이콘이 사라진다.

## 쓰는 법 <!-- Use -->

앱은 태그를 고정하고 쓰는 모듈을 켠다.

```toml
[dependencies]
jeopseon = { git = "https://github.com/bunny-holes/jeopseon", tag = "v0.2.0", features = ["discovery"] }
```

모듈은 `jeopseon::discovery::Browser`처럼 전체 경로로 쓴다. 프렐류드는 없다. 모듈 문서마다 예제가 있다.

## 검사 <!-- Check -->

`scripts/check.sh`는 rustfmt, 모든 기능에서 경고를 오류로 보는 clippy, 테스트(cargo-nextest), 문서 테스트, cargo-deny를 실행한다.
Mac에서는 discovery의 iOS 방식도 검사한다. `aarch64-apple-ios`용 clippy를 돌리고 `target/dns-sd`에서
`--cfg jeopseon_dns_sd`로 clippy와 테스트를 실행한다. 어느 호스트에서나 `target/windows`에서
`x86_64-pc-windows-msvc`용 clippy로 input과 tray의 Windows 코드를 검사한다. 이어 사이트 메시지, 타입, 서식과 린트를 검사한다.

`scripts/site.sh`는 두 언어를 `target/site`에 빌드하고 HTML을 검사한다. 사이트는 표를 지원하고 번역 대조에
쓸 제목 토큰을 제공하는 markdown-it을 쓴다. 원시 HTML 처리는 꺼 둔다.

실제 네트워크나 운영체제가 필요한 테스트는 여기서 건너뛴다. 해당 환경에서 `cargo nextest run --all-features --run-ignored only`로 실행한다.
input에는 데스크톱이 필요하며 macOS에서는 터미널에 손쉬운 사용과 입력 모니터링 권한이 필요하다.
포인터를 오른쪽 가장자리로 옮기고 Mac에서는 거기서 캡처하고 Dock 스와이프 세 번과 F19를 입력한다. Windows 테스트는 화면 중앙 부근에 접점 네 개를 넣고 취소한다. Mac에서 iOS 방식으로 돌릴 때는
`RUSTFLAGS="--cfg jeopseon_dns_sd"`와 `--target-dir target/dns-sd`를 쓴다. iOS 시뮬레이터에서는
먼저 `rustup target add aarch64-apple-ios-sim`을 실행하고 `cargo test --all-features --target aarch64-apple-ios-sim --no-run`으로
테스트를 빌드해 `xcrun simctl spawn booted <test binary> --ignored`로 하나를 실행한다.

## 라이선스 <!-- Licence -->

MIT 또는 Apache-2.0 중에서 선택한다(`LICENSE-MIT`, `LICENSE-APACHE`). `REUSE.toml`에 모든 파일을 기록한다.
