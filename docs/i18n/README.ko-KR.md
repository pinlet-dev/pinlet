<div align="center">

# Pinlet

**실시간으로 상호 작용하는 웹 위젯을 고정하고, 스크롤 스크린샷을 캡처하고, 주석을 달아 확대하고, 오프라인으로 텍스트를 복사하세요 — 순수 Rust로 작성된 빠르고 네이티브이며 텔레메트리가 없는 툴킷.**

<p>
  <a href="../../README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja-JP.md">日本語</a> ·
  <b>한국어</b> ·
  <a href="README.es-ES.md">Español</a> ·
  <a href="README.fr-FR.md">Français</a> ·
  <a href="README.de-DE.md">Deutsch</a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/tag/v1.0.1"><img alt="릴리스 v1.0.1" src="https://img.shields.io/badge/release-v1.0.1-4C8DFF?style=flat-square" /></a>
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows%2010%20%2F%2011-x64-0078D4?style=flat-square&logo=windows&logoColor=white" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable%20%C2%B7%202021-B7410E?style=flat-square&logo=rust&logoColor=white" />
  <a href="#라이선스"><img alt="라이선스: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2EA44F?style=flat-square" /></a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/latest"><b>다운로드</b></a> &nbsp;·&nbsp;
  <a href="#주요-기능"><b>기능</b></a> &nbsp;·&nbsp;
  <a href="#지원-언어"><b>언어</b></a> &nbsp;·&nbsp;
  <a href="#기본-단축키-및-조작"><b>단축키</b></a> &nbsp;·&nbsp;
  <a href="#아키텍처-및-소스에서-빌드"><b>소스에서 빌드</b></a>
</p>

<img src="../../assets/banner.jpeg" alt="Pinlet: 실시간 대화형 웹 위젯, 스크롤 스크린샷, 확대 및 주석, Windows용 오프라인 OCR" width="100%" />

</div>

## 목차

- [주요 기능](#주요-기능)
- [지원 언어](#지원-언어)
- [다운로드 및 설치](#다운로드-및-설치)
- [기본 단축키 및 조작](#기본-단축키-및-조작)
- [아키텍처 및 소스에서 빌드](#아키텍처-및-소스에서-빌드)
- [라이선스](#라이선스)

## 주요 기능

- **데스크톱에서 실시간으로 상호 작용하는 웹 위젯.** `Ctrl+Alt+W`를 누르면 웹 페이지나 앱 창의 일부 영역을 항상 위에 표시되는 플로팅 카드로 고정할 수 있습니다. 정적으로 멈춘 이미지만 고정할 수 있는 기존 고정 도구와 달리, Pinlet의 웹 위젯은 **완전히 실시간이며 직접 상호 작용할 수 있습니다**. 브라우저로 돌아가지 않고도 카드 안에서 바로 **버튼을 클릭하고, 페이지를 스크롤하고, 검색어를 입력하고, 웹 앱을 조작**할 수 있습니다. 원래 창을 숨기거나 최소화해도 위젯은 백그라운드에서 계속 새로 고쳐집니다. 언제든지 불투명도를 조정하고, 위치를 잠그고, 마우스 클릭 통과를 활성화하거나, **실시간** 모드와 **스냅샷** 모드 사이를 전환할 수 있습니다.
- **한 번의 키 입력으로 영역 스크린샷.** `Ctrl+Alt+P`를 누르면 화면이 고정되며, 여러 모니터에 걸쳐 있는 경우도 지원합니다. 영역을 드래그하여 선택한 다음 복사하거나 PNG 또는 JPEG로 저장하거나 데스크톱에 고정할 수 있습니다.
- **스크롤하는 동안 이어 붙이는 긴 스크린샷.** 영역을 선택한 후 **스크롤 캡처**를 선택하고 마우스 휠로 대상 창을 스크롤하세요. Pinlet이 프레임을 실시간으로 이어 붙이고 실시간 측면 미리 보기를 표시합니다. 고정 헤더, 바닥글, 스크롤바는 중복되지 않습니다. 이미지는 최대 20,000px 높이까지 가능합니다.
- **추가 소프트웨어 없는 화면 녹화.** 캡처 바를 **영역 녹화** 또는 **전체 화면**으로 전환하거나 트레이에서 녹화를 시작하세요. 일시 중지, 재개, 폐기하거나 **중지 및 저장**하여 `.mp4` 파일로 저장할 수 있습니다. 프레임 속도는 설정 가능합니다.
- **풍부한 주석을 지원하는 광학 확대.** `Ctrl+Alt+Z`를 누르면 화면이 고정됩니다. 스크롤하여 세부 사항을 확대하고 `Space`를 누른 채로 화면을 이동하세요. 브러시, 화살표, 사각형, 모자이크, 지우개, **드래그 가능한 텍스트 상자**로 화면에 주석을 달 수 있습니다. **화면 색상 추출기**는 모든 픽셀을 `#RRGGBB` 형식으로 복사합니다. `Ctrl+Z`로 실행 취소하고 `Ctrl+C`로 결과를 복사하세요.
- **보조 키로 오프라인에서 텍스트 선택 및 복사.** 확대 모드에서 `Alt`(또는 설정 가능한 `Shift`)를 누른 채 화면의 텍스트 위로 드래그하세요. 손을 떼면 텍스트가 클립보드에 복사되어 있습니다. 스크린샷 바의 **OCR 텍스트** 모드는 상자 안의 모든 텍스트를 복사합니다. 인식에는 기기 내 Windows OCR 엔진을 사용하므로 아무것도 업로드되지 않습니다.
- **순수 Rust, 텔레메트리 없음.** Pinlet은 자체적인 분석, 계정, 업데이트 확인 또는 네트워크 코드가 없는 단일 네이티브 `pinlet.exe`입니다. 웹 위젯은 웹 페이지를 고정할 때만 Microsoft Edge WebView2 Runtime을 통해 페이지를 렌더링합니다. [개인정보 보호 및 저장소](../privacy.md)를 참조하세요.
- **이해하기 쉬운 기본 제공 도움말.** 설정 페이지의 `?` 아이콘 위에 마우스를 올리면 각 단축키와 OCR 길게 누르기 키의 기능에 대한 간단한 설명이 표시됩니다. 설명서를 먼저 읽을 필요가 없습니다.

<table align="center">
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-widgets.jpeg" alt="데스크톱에 고정된 실시간 대화형 웹 위젯" width="100%" />
      <br /><b>실시간 대화형 웹 위젯</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>W</kbd>
      <p><sub>실시간 웹 페이지나 앱 영역을 항상 위에 표시되는 카드로 고정하세요. 브라우저로 돌아가지 않고 카드 안에서 클릭, 스크롤, 입력할 수 있습니다.</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-scroll.jpeg" alt="긴 스크린샷을 이어 붙이는 스크롤 캡처" width="100%" />
      <br /><b>스크롤 캡처 및 긴 스크린샷</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>P</kbd> &rarr; <b>스크롤 캡처</b>
      <p><sub>마우스 휠로 스크롤하면 Pinlet이 프레임을 실시간으로 이어 붙입니다. 최대 20,000px 높이, 고정 헤더 중복 없음.</sub></p>
    </td>
  </tr>
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-zoom.jpeg" alt="화면 주석이 포함된 광학 확대" width="100%" />
      <br /><b>광학 확대 및 풍부한 주석</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Z</kbd>
      <p><sub>화면을 고정하고 세부 사항을 확대한 다음 브러시, 화살표, 도형, 모자이크, 텍스트 상자, 색상 추출기로 주석을 다세요.</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-ocr.jpeg" alt="화면에서 오프라인으로 OCR 텍스트 추출" width="100%" />
      <br /><b>오프라인 OCR 텍스트 추출</b><br />
      <kbd>Alt</kbd> / <kbd>Shift</kbd> + 드래그
      <p><sub>화면의 아무 텍스트 위로 드래그하면 클립보드에 복사됩니다. 기기 내 Windows OCR 엔진이 인식합니다. 아무것도 업로드되지 않습니다.</sub></p>
    </td>
  </tr>
</table>

## 지원 언어

Pinlet에는 **8개의 기본 UI 언어**가 포함되어 있습니다. **설정 → 일반 → 언어**에서 언제든지 언어를 전환할 수 있습니다.

| 코드    | 원어 이름   | 영어 이름             |
| ------- | ----------- | --------------------- |
| `en-US` | English     | English               |
| `zh-CN` | 简体中文    | Chinese (Simplified)  |
| `zh-TW` | 繁體中文    | Chinese (Traditional) |
| `ja-JP` | 日本語      | Japanese              |
| `ko-KR` | 한국어      | Korean                |
| `es-ES` | Español     | Spanish               |
| `fr-FR` | Français    | French                |
| `de-DE` | Deutsch     | German                |

언어 선택 방식:

- **시스템 설정 따르기:** Windows 표시 언어가 위 언어 중 하나이면 Pinlet은 해당 언어를 사용합니다. 기본 제공되지 않는 언어는 **자동으로 영어로 대체**됩니다. 중국어 로캘은 문자 체계 또는 지역에 따라 매핑됩니다. `Hans`/`CN`/`SG`는 중국어 간체, `Hant`/`TW`/`HK`는 중국어 번체, 그 외의 중국어 로캘은 영어를 사용합니다.
- **설치 프로그램 버전:** 설치 마법사에서 선택한 언어는 Pinlet의 첫 실행에도 사용됩니다.
- **포터블 버전:** Pinlet은 기본적으로 **영어로 시작**합니다. 필요하면 설정에서 언어를 변경하세요.

## 다운로드 및 설치

[최신 릴리스 페이지](https://github.com/pinlet-dev/pinlet/releases/latest)에서 최신 빌드를 받은 다음 설치 프로그램 또는 포터블 패키지를 선택하세요.

| | 설치 프로그램 | 포터블 |
| --- | --- | --- |
| **파일** | `Pinlet-v1.0.1-win64-setup.exe` | `Pinlet-v1.0.1-win64-portable.zip` |
| **설치** | 시작 메뉴와 선택적 바탕 화면 바로 가기가 포함된 안내 마법사 | 압축을 풀고 단일 `pinlet.exe` 실행 |
| **언어** | 마법사에서 선택하며 첫 실행 시 적용 | 기본 영어(설정에서 변경) |
| **설치 위치** | 기본 `D:\Pinlet`, D 드라이브가 없으면 `C:\Pinlet` | 원하는 폴더 |
| **관리자 권한** | 필요 없음(사용자별 설치) | 필요 없음 |
| **제거** | Windows **앱 및 기능** | 폴더 삭제 |

**시스템 요구 사항:** Windows 10(1903 이상) 또는 Windows 11, 64비트(x64).

> [!NOTE]
> 스크린샷, 녹화, 확대, 주석, OCR은 추가 런타임 없이 작동합니다. 웹 위젯에는 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)이 필요하며, Windows 11과 최신 업데이트가 적용된 대부분의 Windows 10 시스템에 미리 설치되어 있습니다. 텍스트를 인식하려면 Windows에 해당 텍스트 언어의 OCR 언어 팩이 필요합니다(설정 → 시간 및 언어 → 언어).

## 기본 단축키 및 조작

| 단축키 / 동작 | 기능 |
| --- | --- |
| `Ctrl+Alt+P` | **일반 스크린샷.** 화면을 고정하여 영역을 캡처하거나, 스크롤 스크린샷을 시작하거나, 화면 또는 영역을 녹화하거나, **OCR 텍스트** 모드로 텍스트를 복사할 수 있습니다. |
| `Ctrl+Alt+W` | **실시간 대화형 위젯.** 현재 웹 페이지 또는 앱 창의 실시간 영역을 항상 위에 표시되는 플로팅 카드로 고정합니다. 웹 위젯은 완전히 상호 작용할 수 있는 상태로 유지됩니다. 카드 안에서 클릭, 스크롤, 입력하세요. 바탕 화면에서 누르면 기본 제공 웹 선택기가 열립니다. |
| `Ctrl+Alt+Z` | **화면 확대 및 주석.** 화면을 고정하여 확대, 그리기, 텍스트 추가, 색상 추출을 할 수 있습니다. |
| `Alt/Shift + Drag` | 확대 및 주석 모드에서 OCR 키(기본 `Alt`, `Shift` 선택 가능)를 누른 채 화면의 텍스트 위로 드래그합니다. 손을 떼면 텍스트가 복사됩니다. |
| `Mouse Wheel` | 확대 및 주석 모드에서 확대 또는 축소합니다. 위젯 위에 마우스를 올리면 위젯의 불투명도를 조정합니다. 대상 창에서 스크롤 스크린샷을 진행합니다. |

**설정 → 단축키**에서 단축키를, **설정 → 일반**에서 OCR 길게 누르기 키를 변경할 수 있습니다. 주석 작업 중 유용한 다른 키: `Space` + 드래그로 화면 이동, `Ctrl+Z`로 실행 취소, `Ctrl+C`로 복사, `Del`로 선택한 텍스트 상자 제거, `Enter`로 텍스트 확정(`Shift+Enter`로 줄 바꿈), `Esc`로 종료.

> [!TIP]
> 포커스가 없는 위젯을 스크롤하려면 Windows 마우스 설정에서 **마우스를 가져가면 비활성 창 스크롤**을 켜세요.

## 아키텍처 및 소스에서 빌드

Pinlet은 계층화된 Cargo 워크스페이스입니다. 플랫폼에 독립적인 로직은 순수하고 테스트 가능한 코어에 있습니다. 모든 Win32 및 `unsafe` 코드는 단일 플랫폼 crate에 격리되어 있습니다.

```text
pinlet/
├── crates/
│   ├── pinlet-app/               # 컴포지션 루트: 부트스트랩, CLI, 실행기, 지속성 → pinlet.exe
│   ├── pinlet-ui/                # 즉시 모드 UI 키트 및 설정 화면(테마, 이징, 페인터)
│   ├── pinlet-core/              # 순수 Rust 로직, Windows 타입 없음
│   │   └── src/
│   │       ├── controller/       #   앱 상태 머신 / 리듀서
│   │       ├── config/           #   config.toml 모델, 기본값, 유효성 검사
│   │       ├── i18n/             #   8개의 기본 언어 팩 + 로캘 확인
│   │       ├── geometry/         #   가상 데스크톱의 물리적 픽셀 지오메트리
│   │       ├── selection/        #   영역 선택
│   │       ├── scroll_capture/   #   스크롤 스크린샷 스티처
│   │       ├── screen_annotate/  #   확대 및 주석 모델
│   │       ├── ocr/              #   OCR 단어 히트 테스트 및 선택
│   │       ├── widget/  web/     #   플로팅 위젯 및 웹 위젯 모델
│   │       └── export/  hotkey/  #   이미지 내보내기, 단축키 구문 분석
│   ├── pinlet-platform/          # 플랫폼 추상화 트레이트(캡처, 오버레이, 트레이, 클립보드, …)
│   └── pinlet-platform-windows/  # Win32 / Direct3D / WGC / WebView2 / WinRT OCR 구현(`unsafe`가 있는 유일한 crate)
├── installer/                    # Inno Setup 스크립트 + 추가 마법사 언어
├── scripts/                      # 패키징 및 검증 스크립트
├── assets/                       # 앱/트레이 아이콘 리소스 및 README 소개 이미지
├── docs/                         # 아키텍처, ADR, 개인정보 보호, 테스트 가이드
└── xtask/                        # 워크스페이스 자동화
```

**필수 구성 요소:** Rust 안정 버전 툴체인(MSVC)과 C++ x64 도구 및 Windows SDK가 포함된 Visual Studio Build Tools.

```powershell
# 1. MSVC 타깃 추가
rustup target add x86_64-pc-windows-msvc

# 2. 릴리스 바이너리 빌드
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
# 출력: target\x86_64-pc-windows-msvc\release\pinlet.exe

# 3. (선택 사항) CI와 동일한 검사 실행
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 4. (선택 사항) 패키징
.\scripts\package-zip.ps1        # dist\Pinlet-v1.0.1-win64-portable.zip
.\scripts\package-installer.ps1  # dist\Pinlet-v1.0.1-win64-setup.exe (Inno Setup 6 필요)
```

자세한 내용은 [아키텍처](../architecture.md), [v2 아키텍처 변경 사항](../architecture-v2.md), [구성 참조](../config-reference.md), [기여자 가이드](../../CONTRIBUTING.md)를 참조하세요.

## 라이선스

Pinlet은 다음 중 하나를 선택할 수 있는 이중 라이선스입니다:

- MIT 라이선스([LICENSE-MIT](../../LICENSE-MIT))
- Apache License 2.0([LICENSE-APACHE](../../LICENSE-APACHE))

SPDX: `MIT OR Apache-2.0`. 명시적으로 달리 밝히지 않는 한, Pinlet에 포함되도록 의도적으로 제출한 모든 기여는 추가 약관이나 조건 없이 위와 같이 이중 라이선스됩니다.

JPEG 내보내기는 `jpeg-encoder`를 사용합니다. 이 소프트웨어는 Independent JPEG Group의 작업을 일부 기반으로 합니다.
