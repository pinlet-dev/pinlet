<div align="center">

# Pinlet

**釘選即時互動式網頁小工具、擷取捲動長截圖、放大並加上標註，還能離線複製文字——一款以純 Rust 編寫、快速、原生且零遙測的工具組。**

<p>
  <a href="../../README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <b>繁體中文</b> ·
  <a href="README.ja-JP.md">日本語</a> ·
  <a href="README.ko-KR.md">한국어</a> ·
  <a href="README.es-ES.md">Español</a> ·
  <a href="README.fr-FR.md">Français</a> ·
  <a href="README.de-DE.md">Deutsch</a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/tag/v1.0.1"><img alt="v1.0.1 版本" src="https://img.shields.io/badge/release-v1.0.1-4C8DFF?style=flat-square" /></a>
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows%2010%20%2F%2011-x64-0078D4?style=flat-square&logo=windows&logoColor=white" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable%20%C2%B7%202021-B7410E?style=flat-square&logo=rust&logoColor=white" />
  <a href="#授權條款"><img alt="授權條款：MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2EA44F?style=flat-square" /></a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/latest"><b>下載</b></a> &nbsp;·&nbsp;
  <a href="#主要功能"><b>功能</b></a> &nbsp;·&nbsp;
  <a href="#支援的語言"><b>語言</b></a> &nbsp;·&nbsp;
  <a href="#預設快速鍵與操作"><b>快速鍵</b></a> &nbsp;·&nbsp;
  <a href="#架構與從原始碼建置"><b>從原始碼建置</b></a>
</p>

<img src="../../assets/banner.jpeg" alt="Pinlet：即時互動式網頁小工具、捲動截圖、縮放與標註，以及適用於 Windows 的離線 OCR" width="100%" />

</div>

## 目錄

- [主要功能](#主要功能)
- [支援的語言](#支援的語言)
- [下載與安裝](#下載與安裝)
- [預設快速鍵與操作](#預設快速鍵與操作)
- [架構與從原始碼建置](#架構與從原始碼建置)
- [授權條款](#授權條款)

## 主要功能

- **桌面上的即時互動式網頁小工具。** 按 `Ctrl+Alt+W`，即可將網頁或應用程式視窗的某個區域釘選為始終置頂的浮動卡片。傳統釘選工具只能釘選靜態、凍結的影像，而 Pinlet 的網頁小工具**完全即時且可直接互動**：你可以直接在卡片內**點擊按鈕、捲動頁面、輸入搜尋字詞並操作網頁應用程式**，不必切回瀏覽器。隱藏或最小化原始視窗後，小工具仍會在背景持續重新整理。你可以隨時調整不透明度、鎖定位置、啟用滑鼠點擊穿透，或在**即時**與**快照**模式之間切換。
- **一鍵區域截圖。** 按 `Ctrl+Alt+P` 凍結螢幕（跨多部顯示器也適用）。拖曳選取區域，然後複製、儲存為 PNG 或 JPEG，或將其釘選到桌面。
- **邊捲動邊拼接的長截圖。** 選取區域後，選擇**捲動擷取**，再用滑鼠滾輪捲動目標視窗。Pinlet 會即時拼接各影格，並顯示即時側邊預覽。固定顯示的頁首、頁尾與捲軸不會重複出現。影像高度最高可達 20,000 px。
- **無需額外軟體的螢幕錄影。** 將擷取列切換為**錄製區域**或**全螢幕**，或從系統匣開始錄影。你可以暫停、繼續、捨棄，或**停止並儲存**為 `.mp4` 檔案。影格率可設定。
- **搭配豐富標註的光學縮放。** 按 `Ctrl+Alt+Z` 凍結螢幕。捲動滾輪可放大檢視細節，按住 `Space` 則可平移畫面。你可以用畫筆、箭頭、矩形、馬賽克、橡皮擦和**可拖曳的文字方塊**在螢幕上標註。**螢幕色彩挑選器**可將任一像素的顏色複製為 `#RRGGBB`。使用 `Ctrl+Z` 復原，使用 `Ctrl+C` 複製結果。
- **按住修飾鍵，離線選取並複製文字。** 在縮放模式下，按住 `Alt`（或 `Shift`，可設定）並拖曳劃過螢幕上的文字，放開後文字就會進入剪貼簿。在截圖列中，**OCR 文字**模式會複製方框內的所有文字。辨識使用裝置本機的 Windows OCR 引擎，因此不會上傳任何內容。
- **純 Rust 編寫，零遙測。** Pinlet 是單一原生 `pinlet.exe`，本身不含任何分析、帳戶、更新檢查或網路程式碼。網頁小工具僅在釘選網頁時，才會透過 Microsoft Edge WebView2 Runtime 轉譯頁面。請參閱[隱私與儲存](../privacy.md)。
- **內建淺顯易懂的說明。** 將滑鼠游標停留在設定頁面上的 `?` 圖示，即可查看每個快速鍵與 OCR 按住鍵的簡短說明。不需要先閱讀手冊。

<table align="center">
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-widgets.jpeg" alt="釘選在桌面上的即時互動式網頁小工具" width="100%" />
      <br /><b>即時互動式網頁小工具</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>W</kbd>
      <p><sub>將即時網頁或應用程式區域釘選為始終置頂的卡片。不必切回瀏覽器，即可在其中點擊、捲動與輸入。</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-scroll.jpeg" alt="正在拼接長截圖的捲動擷取" width="100%" />
      <br /><b>捲動擷取與長截圖</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>P</kbd> &rarr; <b>捲動擷取</b>
      <p><sub>捲動滑鼠滾輪，Pinlet 會即時拼接各影格，最高可達 20,000 px，且不會重複固定顯示的頁首。</sub></p>
    </td>
  </tr>
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-zoom.jpeg" alt="搭配螢幕標註的光學縮放" width="100%" />
      <br /><b>光學縮放與豐富標註</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Z</kbd>
      <p><sub>凍結螢幕、放大檢視細節，並以畫筆、箭頭、形狀、馬賽克、文字方塊和色彩挑選器標註。</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-ocr.jpeg" alt="從螢幕離線擷取 OCR 文字" width="100%" />
      <br /><b>離線 OCR 文字擷取</b><br />
      <kbd>Alt</kbd> / <kbd>Shift</kbd> + 拖曳
      <p><sub>拖曳劃過螢幕上的任何文字，放開後即進入剪貼簿，由裝置本機的 Windows OCR 引擎辨識。不會上傳任何內容。</sub></p>
    </td>
  </tr>
</table>

## 支援的語言

Pinlet 內建 **8 種 UI 語言**。你可以隨時在**設定 → 一般 → 語言**中切換語言。

| 代碼    | 原生名稱    | 英文名稱              |
| ------- | ----------- | --------------------- |
| `en-US` | English     | English               |
| `zh-CN` | 简体中文    | Chinese (Simplified)  |
| `zh-TW` | 繁體中文    | Chinese (Traditional) |
| `ja-JP` | 日本語      | Japanese              |
| `ko-KR` | 한국어      | Korean                |
| `es-ES` | Español     | Spanish               |
| `fr-FR` | Français    | French                |
| `de-DE` | Deutsch     | German                |

語言的選擇方式：

- **跟隨系統：** 當 Windows 顯示語言是上述語言之一時，Pinlet 會使用該語言。任何未內建的語言都會**自動退回英文**。中文地區設定依文字體系或地區對應：`Hans`/`CN`/`SG` 使用簡體中文，`Hant`/`TW`/`HK` 使用繁體中文，其他中文地區設定則使用英文。
- **安裝程式版：** 你在安裝精靈中選取的語言，也會用於 Pinlet 的首次啟動。
- **免安裝版：** Pinlet 預設**以英文啟動**。如有需要，請在設定中變更語言。

## 下載與安裝

從[最新發行頁面](https://github.com/pinlet-dev/pinlet/releases/latest)取得最新版本，然後選擇安裝程式或免安裝套件。

| | 安裝程式 | 免安裝版 |
| --- | --- | --- |
| **檔案** | `Pinlet-v1.0.1-win64-setup.exe` | `Pinlet-v1.0.1-win64-portable.zip` |
| **安裝方式** | 提供開始功能表與可選桌面捷徑的引導精靈 | 解壓縮並執行單一 `pinlet.exe` |
| **語言** | 在精靈中選取，首次啟動時套用 | 預設為英文（可在設定中變更） |
| **安裝位置** | 預設為 `D:\Pinlet`；若沒有 D 磁碟，則為 `C:\Pinlet` | 你選擇的任何資料夾 |
| **系統管理員權限** | 不需要（依使用者安裝） | 不需要 |
| **解除安裝** | Windows 的**應用程式與功能** | 刪除資料夾 |

**系統需求：** Windows 10（1903 以上）或 Windows 11，64 位元（x64）。

> [!NOTE]
> 截圖、錄影、縮放、標註與 OCR 無需任何額外執行階段即可運作。網頁小工具需要 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)，Windows 11 與大多數維持更新的 Windows 10 系統已預先安裝。若要辨識文字，Windows 需要安裝對應文字語言的 OCR 語言套件（設定 → 時間與語言 → 語言）。

## 預設快速鍵與操作

| 快速鍵 / 動作 | 功能 |
| --- | --- |
| `Ctrl+Alt+P` | **一般截圖。** 凍結螢幕，讓你擷取區域、開始捲動截圖、錄製螢幕或區域，或在 **OCR 文字**模式下複製文字。 |
| `Ctrl+Alt+W` | **即時互動式小工具。** 將目前網頁或應用程式視窗的即時區域釘選為始終置頂的浮動卡片。網頁小工具維持完全可互動：可直接在卡片內點擊、捲動與輸入。在桌面上按下時，會開啟內建的網頁挑選器。 |
| `Ctrl+Alt+Z` | **螢幕縮放與標註。** 凍結螢幕，以便縮放、繪圖、新增文字與挑選顏色。 |
| `Alt/Shift + Drag` | 在縮放與標註模式下，按住 OCR 鍵（預設為 `Alt`，也可選用 `Shift`）並拖曳劃過螢幕上的文字。放開時即複製文字。 |
| `Mouse Wheel` | 在縮放與標註模式下放大或縮小。將滑鼠游標停留在小工具上時調整其不透明度。在目標視窗中推動捲動截圖。 |

你可以在**設定 → 快速鍵**中變更熱鍵，並在**設定 → 一般**中變更 OCR 按住鍵。標註時其他實用的按鍵：`Space` + 拖曳可平移，`Ctrl+Z` 復原，`Ctrl+C` 複製，`Del` 移除選取的文字方塊，`Enter` 確認文字（`Shift+Enter` 換行），`Esc` 結束。

> [!TIP]
> 若要捲動沒有焦點的小工具，請在 Windows 滑鼠設定中開啟**將滑鼠游標停留在非作用中視窗上時捲動該視窗**。

## 架構與從原始碼建置

Pinlet 是分層的 Cargo 工作區。與平台無關的邏輯位於一個純粹、可測試的核心中。所有 Win32 與 `unsafe` 程式碼都隔離在單一平台 crate 中。

```text
pinlet/
├── crates/
│   ├── pinlet-app/               # 組合根：啟動引導、CLI、執行器、持續性儲存 → pinlet.exe
│   ├── pinlet-ui/                # 即時模式 UI 套件與設定介面（主題、緩動、繪製器）
│   ├── pinlet-core/              # 純 Rust 邏輯，不含 Windows 型別
│   │   └── src/
│   │       ├── controller/       #   應用程式狀態機 / reducer
│   │       ├── config/           #   config.toml 模型、預設值、驗證
│   │       ├── i18n/             #   8 種內建語言套件 + 地區設定解析
│   │       ├── geometry/         #   虛擬桌面實體像素幾何
│   │       ├── selection/        #   區域選取
│   │       ├── scroll_capture/   #   捲動截圖拼接器
│   │       ├── screen_annotate/  #   縮放與標註模型
│   │       ├── ocr/              #   OCR 字詞命中測試與選取
│   │       ├── widget/  web/     #   浮動小工具與網頁小工具模型
│   │       └── export/  hotkey/  #   影像匯出、熱鍵解析
│   ├── pinlet-platform/          # 平台抽象 trait（擷取、覆蓋層、系統匣、剪貼簿……）
│   └── pinlet-platform-windows/  # Win32 / Direct3D / WGC / WebView2 / WinRT OCR 實作（唯一包含 `unsafe` 的 crate）
├── installer/                    # Inno Setup 指令碼 + 額外的精靈語言
├── scripts/                      # 封裝與驗證指令碼
├── assets/                       # 應用程式/系統匣圖示資源與 README 展示圖片
├── docs/                         # 架構、ADR、隱私、測試指南
└── xtask/                        # 工作區自動化
```

**先決條件：** Rust 穩定版工具鏈（MSVC），以及包含 C++ x64 工具與 Windows SDK 的 Visual Studio Build Tools。

```powershell
# 1. 新增 MSVC 目標
rustup target add x86_64-pc-windows-msvc

# 2. 建置發行版二進位檔
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
# 輸出：target\x86_64-pc-windows-msvc\release\pinlet.exe

# 3. （選用）執行與 CI 相同的檢查
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 4. （選用）封裝
.\scripts\package-zip.ps1        # dist\Pinlet-v1.0.1-win64-portable.zip
.\scripts\package-installer.ps1  # dist\Pinlet-v1.0.1-win64-setup.exe（需要 Inno Setup 6）
```

更多詳細資訊，請參閱[架構](../architecture.md)、[v2 架構差異](../architecture-v2.md)、[設定參考](../config-reference.md)與[貢獻者指南](../../CONTRIBUTING.md)。

## 授權條款

Pinlet 採用雙重授權，你可任選下列其中之一：

- MIT 授權條款（[LICENSE-MIT](../../LICENSE-MIT)）
- Apache 授權條款 2.0 版（[LICENSE-APACHE](../../LICENSE-APACHE)）

SPDX：`MIT OR Apache-2.0`。除非你明確另行聲明，否則你刻意提交以納入 Pinlet 的任何貢獻，均依上述雙重授權方式授權，不附加任何額外條款或條件。

JPEG 匯出使用 `jpeg-encoder`。本軟體部分基於 Independent JPEG Group 的工作成果。
