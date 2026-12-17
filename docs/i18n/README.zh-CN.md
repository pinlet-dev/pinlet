<div align="center">

# Pinlet

**固定实时可交互的网页小组件，捕捉滚动截图，带标注放大画面，离线复制文本——一款用纯 Rust 编写、快速、原生、零遥测的工具集。**

<p>
  <a href="../../README.md">English</a> ·
  <b>简体中文</b> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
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
  <a href="#许可证"><img alt="许可证：MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2EA44F?style=flat-square" /></a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/latest"><b>下载</b></a> &nbsp;·&nbsp;
  <a href="#主要功能"><b>功能</b></a> &nbsp;·&nbsp;
  <a href="#支持的语言"><b>语言</b></a> &nbsp;·&nbsp;
  <a href="#默认快捷键与操作"><b>快捷键</b></a> &nbsp;·&nbsp;
  <a href="#架构与从源码构建"><b>从源码构建</b></a>
</p>

<img src="../../assets/banner.jpeg" alt="Pinlet：实时交互式网页小组件、滚动截图、缩放与标注，以及适用于 Windows 的离线 OCR" width="100%" />

</div>

## 目录

- [主要功能](#主要功能)
- [支持的语言](#支持的语言)
- [下载与安装](#下载与安装)
- [默认快捷键与操作](#默认快捷键与操作)
- [架构与从源码构建](#架构与从源码构建)
- [许可证](#许可证)

## 主要功能

- **桌面上的实时交互式网页小组件。** 按 `Ctrl+Alt+W`，即可将网页或应用窗口的某个区域固定为始终置顶的浮动卡片。传统固定工具只能固定静态、冻结的图像，而 Pinlet 的网页小组件**完全实时且可直接交互**：你可以直接在卡片内**点击按钮、滚动页面、输入搜索词并操作网页应用**，无需切回浏览器。隐藏或最小化原始窗口后，小组件仍会在后台持续刷新。你可以随时调整不透明度、锁定位置、启用鼠标点击穿透，或在**实时**与**快照**模式之间切换。
- **一键区域截图。** 按 `Ctrl+Alt+P` 冻结屏幕，多显示器环境同样适用。拖动框选一个区域，然后复制、保存为 PNG 或 JPEG，或将其固定到桌面。
- **滚动截图，边滚动边拼接。** 选定区域后，选择**滚动捕捉**，然后用鼠标滚轮滚动目标窗口。Pinlet 会实时拼接各帧，并显示实时侧边预览。粘性页眉、页脚和滚动条不会重复出现。图像高度最高可达 20,000 px。
- **无需额外软件的屏幕录制。** 将捕捉栏切换到**录制区域**或**全屏**，也可以从托盘启动录制。你可以暂停、继续、放弃，或**停止并保存**为 `.mp4` 文件。帧率可配置。
- **带丰富标注的光学缩放。** 按 `Ctrl+Alt+Z` 冻结屏幕。滚动滚轮可放大查看细节，按住 `Space` 可平移画面。你可以用画笔、箭头、矩形、马赛克、橡皮擦和**可拖动的文本框**在屏幕上进行标注。**屏幕取色器**可将任意像素的颜色复制为 `#RRGGBB`。使用 `Ctrl+Z` 撤销，使用 `Ctrl+C` 复制结果。
- **按住修饰键，离线划选并复制文本。** 在缩放模式下，按住 `Alt`（或 `Shift`，可配置）并拖动划过屏幕上的文本，松开后文本即进入剪贴板。在截图栏中，**OCR 文本**模式可复制框选区域内的全部文本。识别使用设备本机的 Windows OCR 引擎，不会上传任何内容。
- **纯 Rust 编写，零遥测。** Pinlet 是一个单一的原生 `pinlet.exe`，自身不含分析、账户、更新检查或网络相关代码。只有在固定网页时，网页小组件才会通过 Microsoft Edge WebView2 Runtime 渲染页面。详见[隐私与存储](../privacy.md)。
- **内置通俗易懂的帮助。** 将鼠标悬停在设置页面上的 `?` 图标上，即可查看每个热键和 OCR 按住键作用的简短说明。无需先阅读手册。

<table align="center">
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-widgets.jpeg" alt="固定在桌面上的实时交互式网页小组件" width="100%" />
      <br /><b>实时交互式网页小组件</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>W</kbd>
      <p><sub>将实时网页或应用区域固定为始终置顶的卡片。无需切回浏览器，即可在其中点击、滚动和输入。</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-scroll.jpeg" alt="正在拼接长截图的滚动捕捉" width="100%" />
      <br /><b>滚动捕捉与长截图</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>P</kbd> &rarr; <b>滚动捕捉</b>
      <p><sub>滚动鼠标滚轮，Pinlet 实时拼接各帧，最高可达 20,000 px，且不会重复粘性页眉。</sub></p>
    </td>
  </tr>
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-zoom.jpeg" alt="带屏幕标注的光学缩放" width="100%" />
      <br /><b>光学缩放与丰富标注</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Z</kbd>
      <p><sub>冻结屏幕，放大查看细节，并用画笔、箭头、形状、马赛克、文本框和取色器进行标注。</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-ocr.jpeg" alt="从屏幕离线提取 OCR 文本" width="100%" />
      <br /><b>离线 OCR 文本提取</b><br />
      <kbd>Alt</kbd> / <kbd>Shift</kbd> + 拖动
      <p><sub>拖动划过屏幕上的任意文本，松开后即进入剪贴板；识别由设备本机的 Windows OCR 引擎完成，不会上传任何内容。</sub></p>
    </td>
  </tr>
</table>

## 支持的语言

Pinlet 内置 **8 种 UI 语言**。你可以随时在**设置 → 通用 → 语言**中切换语言。

| 代码    | 本地名称    | 英文名称              |
| ------- | ----------- | --------------------- |
| `en-US` | English     | English               |
| `zh-CN` | 简体中文    | Chinese (Simplified)  |
| `zh-TW` | 繁體中文    | Chinese (Traditional) |
| `ja-JP` | 日本語      | Japanese              |
| `ko-KR` | 한국어      | Korean                |
| `es-ES` | Español     | Spanish               |
| `fr-FR` | Français    | French                |
| `de-DE` | Deutsch     | German                |

语言的选择方式：

- **跟随系统：** 当 Windows 显示语言属于上述语言之一时，Pinlet 会使用该语言。任何未内置的语言都会**自动回退到英文**。中文区域设置按文字体系或地区映射：`Hans`/`CN`/`SG` 使用简体中文，`Hant`/`TW`/`HK` 使用繁体中文，其他中文区域设置则使用英文。
- **安装版：** 你在安装向导中选择的语言也会用于 Pinlet 的首次启动。
- **便携版：** Pinlet 默认**以英文启动**。如有需要，可在设置中更改语言。

## 下载与安装

从[最新发布页面](https://github.com/pinlet-dev/pinlet/releases/latest)获取最新版本，然后选择安装版或便携版。

| | 安装版 | 便携版 |
| --- | --- | --- |
| **文件** | `Pinlet-v1.0.1-win64-setup.exe` | `Pinlet-v1.0.1-win64-portable.zip` |
| **安装方式** | 带开始菜单和可选桌面快捷方式的分步向导 | 解压并运行单个 `pinlet.exe` |
| **语言** | 在向导中选择，首次启动时应用 | 默认英文（可在设置中更改） |
| **安装位置** | 默认为 `D:\Pinlet`；如果没有 D 盘，则为 `C:\Pinlet` | 任意文件夹 |
| **管理员权限** | 不需要（按用户安装） | 不需要 |
| **卸载** | Windows 的**应用和功能** | 删除该文件夹 |

**系统要求：** Windows 10（1903 及以上）或 Windows 11，64 位（x64）。

> [!NOTE]
> 截图、录制、缩放、标注和 OCR 无需任何额外运行时即可使用。网页小组件需要 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)，Windows 11 和大多数保持更新的 Windows 10 系统已预装该运行时。要识别文本，Windows 需要安装对应文本语言的 OCR 语言包（设置 → 时间和语言 → 语言）。

## 默认快捷键与操作

| 快捷键 / 操作 | 作用 |
| --- | --- |
| `Ctrl+Alt+P` | **普通截图。** 冻结屏幕，以便截取区域、开始滚动截图、录制屏幕或区域，或在 **OCR 文本**模式下复制文本。 |
| `Ctrl+Alt+W` | **实时交互式小组件。** 将当前网页或应用窗口的实时区域固定为始终置顶的浮动卡片。网页小组件保持完全可交互：可直接在卡片内点击、滚动和输入。在桌面上按下时，会打开内置的网页选择器。 |
| `Ctrl+Alt+Z` | **屏幕缩放与标注。** 冻结屏幕，以便缩放、绘图、添加文本和取色。 |
| `Alt/Shift + Drag` | 在缩放与标注模式下，按住 OCR 键（默认为 `Alt`，也可选 `Shift`）并拖动划过屏幕上的文本。松开时即复制文本。 |
| `Mouse Wheel` | 在缩放与标注模式下放大或缩小。将鼠标悬停在小组件上时调整其不透明度。在目标窗口中推动滚动截图。 |

你可以在**设置 → 快捷键**中更改热键，在**设置 → 通用**中更改 OCR 按住键。标注时其他有用的按键：`Space` + 拖动平移，`Ctrl+Z` 撤销，`Ctrl+C` 复制，`Del` 删除选中的文本框，`Enter` 提交文本（`Shift+Enter` 换行），`Esc` 退出。

> [!TIP]
> 要滚动没有焦点的小组件，请在 Windows 鼠标设置中开启**悬停时滚动非活动窗口**。

## 架构与从源码构建

Pinlet 是一个分层的 Cargo 工作区。与平台无关的逻辑位于一个纯粹、可测试的核心中。所有 Win32 和 `unsafe` 代码都隔离在单个平台 crate 中。

```text
pinlet/
├── crates/
│   ├── pinlet-app/               # 组合根：启动引导、CLI、执行器、持久化 → pinlet.exe
│   ├── pinlet-ui/                # 即时模式 UI 套件与设置界面（主题、缓动、绘制器）
│   ├── pinlet-core/              # 纯 Rust 逻辑，不含 Windows 类型
│   │   └── src/
│   │       ├── controller/       #   应用状态机 / reducer
│   │       ├── config/           #   config.toml 模型、默认值、校验
│   │       ├── i18n/             #   8 种内置语言包 + 区域设置解析
│   │       ├── geometry/         #   虚拟桌面物理像素几何
│   │       ├── selection/        #   区域选择
│   │       ├── scroll_capture/   #   滚动截图拼接器
│   │       ├── screen_annotate/  #   缩放与标注模型
│   │       ├── ocr/              #   OCR 词命中测试与选择
│   │       ├── widget/  web/     #   浮动小组件与网页小组件模型
│   │       └── export/  hotkey/  #   图像导出、热键解析
│   ├── pinlet-platform/          # 平台抽象 trait（捕捉、覆盖层、托盘、剪贴板……）
│   └── pinlet-platform-windows/  # Win32 / Direct3D / WGC / WebView2 / WinRT OCR 实现（唯一包含 `unsafe` 的 crate）
├── installer/                    # Inno Setup 脚本 + 额外的向导语言
├── scripts/                      # 打包与验证脚本
├── assets/                       # 应用/托盘图标资源与 README 展示图片
├── docs/                         # 架构、ADR、隐私、测试指南
└── xtask/                        # 工作区自动化
```

**前置条件：** Rust 稳定版工具链（MSVC），以及包含 C++ x64 工具和 Windows SDK 的 Visual Studio Build Tools。

```powershell
# 1. 添加 MSVC 目标
rustup target add x86_64-pc-windows-msvc

# 2. 构建发布版二进制文件
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
# 输出：target\x86_64-pc-windows-msvc\release\pinlet.exe

# 3. （可选）运行与 CI 相同的检查
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 4. （可选）打包
.\scripts\package-zip.ps1        # dist\Pinlet-v1.0.1-win64-portable.zip
.\scripts\package-installer.ps1  # dist\Pinlet-v1.0.1-win64-setup.exe（需要 Inno Setup 6）
```

更多详情，请参阅[架构](../architecture.md)、[v2 架构变更](../architecture-v2.md)、[配置参考](../config-reference.md)和[贡献者指南](../../CONTRIBUTING.md)。

## 许可证

Pinlet 采用双许可，你可以任选以下之一：

- MIT 许可证（[LICENSE-MIT](../../LICENSE-MIT)）
- Apache 许可证 2.0 版（[LICENSE-APACHE](../../LICENSE-APACHE)）

SPDX：`MIT OR Apache-2.0`。除非你明确另行声明，否则你有意提交以纳入 Pinlet 的任何贡献均按上述双许可方式授权，不附加任何额外条款或条件。

JPEG 导出使用 `jpeg-encoder`。本软件部分基于 Independent JPEG Group 的工作成果。
