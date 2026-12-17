<div align="center">

# Pinlet

**リアルタイムで操作できる Web ウィジェットをピン留めし、スクロールキャプチャで長いスクリーンショットを撮影し、注釈付きで拡大し、オフラインでテキストをコピー——純粋な Rust で書かれた、高速・ネイティブ・テレメトリゼロのツールキット。**

<p>
  <a href="../../README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <b>日本語</b> ·
  <a href="README.ko-KR.md">한국어</a> ·
  <a href="README.es-ES.md">Español</a> ·
  <a href="README.fr-FR.md">Français</a> ·
  <a href="README.de-DE.md">Deutsch</a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/tag/v1.0.1"><img alt="リリース v1.0.1" src="https://img.shields.io/badge/release-v1.0.1-4C8DFF?style=flat-square" /></a>
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows%2010%20%2F%2011-x64-0078D4?style=flat-square&logo=windows&logoColor=white" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable%20%C2%B7%202021-B7410E?style=flat-square&logo=rust&logoColor=white" />
  <a href="#ライセンス"><img alt="ライセンス: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2EA44F?style=flat-square" /></a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/latest"><b>ダウンロード</b></a> &nbsp;·&nbsp;
  <a href="#主な機能"><b>機能</b></a> &nbsp;·&nbsp;
  <a href="#対応言語"><b>言語</b></a> &nbsp;·&nbsp;
  <a href="#デフォルトのショートカットと操作"><b>ショートカット</b></a> &nbsp;·&nbsp;
  <a href="#アーキテクチャとソースからのビルド"><b>ソースからビルド</b></a>
</p>

<img src="../../assets/banner.jpeg" alt="Pinlet：リアルタイムで操作できる Web ウィジェット、スクロールスクリーンショット、ズームと注釈、Windows 向けオフライン OCR" width="100%" />

</div>

## 目次

- [主な機能](#主な機能)
- [対応言語](#対応言語)
- [ダウンロードとインストール](#ダウンロードとインストール)
- [デフォルトのショートカットと操作](#デフォルトのショートカットと操作)
- [アーキテクチャとソースからのビルド](#アーキテクチャとソースからのビルド)
- [ライセンス](#ライセンス)

## 主な機能

- **デスクトップ上でリアルタイムに操作できる Web ウィジェット。** `Ctrl+Alt+W` を押すと、Web ページやアプリのウィンドウの一部を、常に最前面に表示されるフローティングカードとしてピン留めできます。静的に固定された画像しかピン留めできない従来のピンツールとは異なり、Pinlet の Web ウィジェットは**完全にリアルタイムで、直接操作できます**。ブラウザに戻ることなく、カード内で**ボタンをクリックし、ページをスクロールし、検索クエリを入力し、Web アプリを操作**できます。元のウィンドウを非表示または最小化した後も、ウィジェットはバックグラウンドで更新を続けます。不透明度の調整、位置のロック、マウスクリックの透過の有効化、**ライブ**モードと**スナップショット**モードの切り替えはいつでも行えます。
- **ワンキーで範囲スクリーンショット。** `Ctrl+Alt+P` を押すと画面がフリーズし、複数のモニターにまたがる場合も対応します。範囲をドラッグで選択し、コピー、PNG または JPEG として保存、あるいはデスクトップにピン留めできます。
- **スクロールしながらつなぎ合わせる長いスクリーンショット。** 範囲を選択したら**スクロールキャプチャ**を選び、マウスホイールで対象のウィンドウをスクロールします。Pinlet はフレームをリアルタイムでつなぎ合わせ、横にライブプレビューを表示します。固定表示のヘッダー、フッター、スクロールバーは重複しません。画像の高さは最大 20,000 px です。
- **追加ソフトウェアなしの画面録画。** キャプチャバーを**範囲を録画**または**全画面**に切り替えるか、タスクトレイから録画を開始します。一時停止、再開、破棄、あるいは**停止して保存**により `.mp4` ファイルへ書き出すことができます。フレームレートは設定可能です。
- **豊富な注釈付きの光学ズーム。** `Ctrl+Alt+Z` を押すと画面がフリーズします。スクロールで細部を拡大し、`Space` を押したままにすると画面を移動できます。ブラシ、矢印、矩形、モザイク、消しゴム、**ドラッグ可能なテキストボックス**で画面上に注釈を付けられます。**画面上のカラーピッカー**は任意のピクセルを `#RRGGBB` としてコピーします。`Ctrl+Z` で元に戻し、`Ctrl+C` で結果をコピーします。
- **修飾キーを使ってオフラインでテキストを選択・コピー。** ズームモードで `Alt`（または設定可能な `Shift`）を押したまま画面上のテキストをドラッグでなぞります。離すとテキストがクリップボードに入っています。スクリーンショットバーの **OCR テキスト**モードでは、ボックス内のテキストをすべてコピーします。認識にはデバイス上の Windows OCR エンジンを使用するため、何もアップロードされません。
- **純粋な Rust、テレメトリゼロ。** Pinlet は単一のネイティブな `pinlet.exe` で、独自の分析、アカウント、更新チェック、ネットワークコードは一切ありません。Web ウィジェットが Microsoft Edge WebView2 Runtime を通じてページを描画するのは、Web ページをピン留めしたときだけです。詳しくは[プライバシーとストレージ](../privacy.md)をご覧ください。
- **わかりやすい組み込みヘルプ。** 設定ページの `?` アイコンにマウスを合わせると、各ホットキーと OCR 長押しキーの動作について短い説明が表示されます。マニュアルを先に読む必要はありません。

<table align="center">
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-widgets.jpeg" alt="デスクトップにピン留めされた、リアルタイムで操作できる Web ウィジェット" width="100%" />
      <br /><b>リアルタイムで操作できる Web ウィジェット</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>W</kbd>
      <p><sub>Web ページやアプリの範囲を、常に最前面に表示されるカードとしてピン留めします。ブラウザに戻らず、カード内でクリック、スクロール、入力ができます。</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-scroll.jpeg" alt="長いスクリーンショットをつなぎ合わせているスクロールキャプチャ" width="100%" />
      <br /><b>スクロールキャプチャと長いスクリーンショット</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>P</kbd> &rarr; <b>スクロールキャプチャ</b>
      <p><sub>マウスホイールでスクロールすると、Pinlet がフレームをリアルタイムでつなぎ合わせます。高さ最大 20,000 px、固定ヘッダーの重複なし。</sub></p>
    </td>
  </tr>
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-zoom.jpeg" alt="画面上の注釈付き光学ズーム" width="100%" />
      <br /><b>光学ズームと豊富な注釈</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Z</kbd>
      <p><sub>画面をフリーズして細部を拡大し、ブラシ、矢印、図形、モザイク、テキストボックス、カラーピッカーで注釈を付けられます。</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-ocr.jpeg" alt="画面からのオフライン OCR テキスト抽出" width="100%" />
      <br /><b>オフライン OCR テキスト抽出</b><br />
      <kbd>Alt</kbd> / <kbd>Shift</kbd> + ドラッグ
      <p><sub>画面上の任意のテキストをドラッグでなぞるとクリップボードに入ります。認識はデバイス上の Windows OCR エンジンが行います。何もアップロードされません。</sub></p>
    </td>
  </tr>
</table>

## 対応言語

Pinlet には **8 種類の UI 言語**が組み込まれています。**設定 → 一般 → 言語**でいつでも言語を切り替えられます。

| コード  | ネイティブ名 | 英語名                |
| ------- | ------------ | --------------------- |
| `en-US` | English      | English               |
| `zh-CN` | 简体中文     | Chinese (Simplified)  |
| `zh-TW` | 繁體中文     | Chinese (Traditional) |
| `ja-JP` | 日本語       | Japanese              |
| `ko-KR` | 한국어       | Korean                |
| `es-ES` | Español      | Spanish               |
| `fr-FR` | Français     | French                |
| `de-DE` | Deutsch      | German                |

言語の選択方法：

- **システム設定に従う：** Windows の表示言語が上記のいずれかである場合、Pinlet はその言語を使用します。組み込まれていない言語は**自動的に英語にフォールバック**します。中国語のロケールは文字体系または地域でマッピングされます。`Hans`/`CN`/`SG` は簡体字中国語、`Hant`/`TW`/`HK` は繁体字中国語、その他の中国語ロケールは英語を使用します。
- **インストーラー版：** セットアップウィザードで選択した言語は、Pinlet の初回起動時にも使用されます。
- **ポータブル版：** Pinlet は既定で**英語で起動**します。必要に応じて設定で言語を変更してください。

## ダウンロードとインストール

最新ビルドは[最新リリースページ](https://github.com/pinlet-dev/pinlet/releases/latest)から入手し、インストーラーまたはポータブルパッケージを選んでください。

| | インストーラー | ポータブル |
| --- | --- | --- |
| **ファイル** | `Pinlet-v1.0.1-win64-setup.exe` | `Pinlet-v1.0.1-win64-portable.zip` |
| **セットアップ** | スタートメニューとオプションのデスクトップショートカットを備えたガイド付きウィザード | 展開して単一の `pinlet.exe` を実行 |
| **言語** | ウィザードで選択され、初回起動時に適用 | 既定は英語（設定で変更可能） |
| **インストール先** | 既定は `D:\Pinlet`、D ドライブがない場合は `C:\Pinlet` | 任意のフォルダー |
| **管理者権限** | 不要（ユーザー単位のインストール） | 不要 |
| **アンインストール** | Windows の**アプリと機能** | フォルダーを削除 |

**システム要件：** Windows 10（1903 以降）または Windows 11、64 ビット（x64）。

> [!NOTE]
> スクリーンショット、録画、ズーム、注釈、OCR は追加のランタイムなしで動作します。Web ウィジェットには [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) が必要です。これは Windows 11 と、最新の更新が適用されたほとんどの Windows 10 システムにプレインストールされています。テキストを認識するには、テキストの言語に対応する OCR 言語パックを Windows にインストールする必要があります（設定 → 時刻と言語 → 言語）。

## デフォルトのショートカットと操作

| ショートカット / 操作 | 動作 |
| --- | --- |
| `Ctrl+Alt+P` | **通常のスクリーンショット。** 画面をフリーズし、範囲のキャプチャ、スクロールスクリーンショットの開始、画面または範囲の録画、**OCR テキスト**モードでのテキストのコピーを行えます。 |
| `Ctrl+Alt+W` | **ライブ操作可能なウィジェット。** 現在の Web ページまたはアプリウィンドウのライブ範囲を、常に最前面に表示されるフローティングカードとしてピン留めします。Web ウィジェットは完全に操作可能なままです。カード内でクリック、スクロール、入力ができます。デスクトップ上で押すと、組み込みの Web ピッカーが開きます。 |
| `Ctrl+Alt+Z` | **画面のズームと注釈。** 画面をフリーズして、ズーム、描画、テキストの追加、色の取得を行います。 |
| `Alt/Shift + Drag` | ズームと注釈モードで、OCR キー（既定は `Alt`、`Shift` も選択可能）を押したまま画面上のテキストをドラッグでなぞります。離すとテキストがコピーされます。 |
| `Mouse Wheel` | ズームと注釈モードで拡大・縮小します。ウィジェットにマウスを合わせると不透明度を調整します。対象ウィンドウのスクロールスクリーンショットを進めます。 |

ホットキーは**設定 → ホットキー**で、OCR 長押しキーは**設定 → 一般**で変更できます。注釈時に便利なその他のキー：`Space` + ドラッグで画面移動、`Ctrl+Z` で元に戻す、`Ctrl+C` でコピー、`Del` で選択したテキストボックスを削除、`Enter` でテキストを確定（`Shift+Enter` で改行）、`Esc` で終了。

> [!TIP]
> フォーカスのないウィジェットをスクロールするには、Windows のマウス設定で**マウスを合わせたときに非アクティブ ウィンドウをスクロールする**をオンにしてください。

## アーキテクチャとソースからのビルド

Pinlet はレイヤー化された Cargo ワークスペースです。プラットフォームに依存しないロジックは、純粋でテスト可能なコアに置かれています。Win32 と `unsafe` のコードはすべて、単一のプラットフォーム crate に分離されています。

```text
pinlet/
├── crates/
│   ├── pinlet-app/               # コンポジションルート：ブートストラップ、CLI、エグゼキューター、永続化 → pinlet.exe
│   ├── pinlet-ui/                # イミディエイトモード UI キットと設定画面（テーマ、イージング、ペインター）
│   ├── pinlet-core/              # 純粋な Rust ロジック、Windows 型なし
│   │   └── src/
│   │       ├── controller/       #   アプリ状態マシン / リデューサー
│   │       ├── config/           #   config.toml モデル、既定値、検証
│   │       ├── i18n/             #   8 つの組み込み言語パック + ロケール解決
│   │       ├── geometry/         #   仮想デスクトップの物理ピクセルジオメトリ
│   │       ├── selection/        #   範囲選択
│   │       ├── scroll_capture/   #   スクロールスクリーンショットのスティッチャー
│   │       ├── screen_annotate/  #   ズームと注釈のモデル
│   │       ├── ocr/              #   OCR 単語のヒットテストと選択
│   │       ├── widget/  web/     #   フローティングウィジェットと Web ウィジェットのモデル
│   │       └── export/  hotkey/  #   画像エクスポート、ホットキー解析
│   ├── pinlet-platform/          # プラットフォーム抽象化トレイト（キャプチャ、オーバーレイ、トレイ、クリップボード、…）
│   └── pinlet-platform-windows/  # Win32 / Direct3D / WGC / WebView2 / WinRT OCR の実装（`unsafe` を含む唯一の crate）
├── installer/                    # Inno Setup スクリプト + 追加のウィザード言語
├── scripts/                      # パッケージングと検証のスクリプト
├── assets/                       # アプリ/トレイアイコンリソースと README の紹介画像
├── docs/                         # アーキテクチャ、ADR、プライバシー、テストガイド
└── xtask/                        # ワークスペースの自動化
```

**前提条件：** Rust の安定版ツールチェーン（MSVC）と、C++ x64 ツールおよび Windows SDK を含む Visual Studio Build Tools。

```powershell
# 1. MSVC ターゲットを追加
rustup target add x86_64-pc-windows-msvc

# 2. リリースバイナリをビルド
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
# 出力: target\x86_64-pc-windows-msvc\release\pinlet.exe

# 3. （任意）CI と同じチェックを実行
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 4. （任意）パッケージ化
.\scripts\package-zip.ps1        # dist\Pinlet-v1.0.1-win64-portable.zip
.\scripts\package-installer.ps1  # dist\Pinlet-v1.0.1-win64-setup.exe（Inno Setup 6 が必要）
```

詳細については、[アーキテクチャ](../architecture.md)、[v2 アーキテクチャの差分](../architecture-v2.md)、[設定リファレンス](../config-reference.md)、[コントリビューターガイド](../../CONTRIBUTING.md)をご覧ください。

## ライセンス

Pinlet はデュアルライセンスであり、次のいずれかを選択できます：

- MIT ライセンス（[LICENSE-MIT](../../LICENSE-MIT)）
- Apache License 2.0（[LICENSE-APACHE](../../LICENSE-APACHE)）

SPDX：`MIT OR Apache-2.0`。明示的に別段の定めをしない限り、Pinlet への組み込みを目的としてあなたが意図的に提出した貢献は、追加の条項や条件なしに、上記のデュアルライセンスで提供されます。

JPEG のエクスポートには `jpeg-encoder` を使用しています。本ソフトウェアは Independent JPEG Group の成果物に一部基づいています。
