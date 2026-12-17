<div align="center">

# Pinlet

**Live-Web-Widgets mit direkter Interaktion anheften, scrollende Screenshots aufnehmen, mit Anmerkungen vergrößern und Text offline kopieren – ein schnelles, natives Toolkit ohne Telemetrie, geschrieben in reinem Rust.**

<p>
  <a href="../../README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja-JP.md">日本語</a> ·
  <a href="README.ko-KR.md">한국어</a> ·
  <a href="README.es-ES.md">Español</a> ·
  <a href="README.fr-FR.md">Français</a> ·
  <b>Deutsch</b>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/tag/v1.0.1"><img alt="Version v1.0.1" src="https://img.shields.io/badge/release-v1.0.1-4C8DFF?style=flat-square" /></a>
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows%2010%20%2F%2011-x64-0078D4?style=flat-square&logo=windows&logoColor=white" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable%20%C2%B7%202021-B7410E?style=flat-square&logo=rust&logoColor=white" />
  <a href="#lizenz"><img alt="Lizenz: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2EA44F?style=flat-square" /></a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/latest"><b>Download</b></a> &nbsp;·&nbsp;
  <a href="#hauptfunktionen"><b>Funktionen</b></a> &nbsp;·&nbsp;
  <a href="#unterstützte-sprachen"><b>Sprachen</b></a> &nbsp;·&nbsp;
  <a href="#standard-tastenkombinationen-und-bedienung"><b>Tastenkombinationen</b></a> &nbsp;·&nbsp;
  <a href="#architektur-und-build-aus-dem-quellcode"><b>Aus dem Quellcode erstellen</b></a>
</p>

<img src="../../assets/banner.jpeg" alt="Pinlet: interaktive Live-Web-Widgets, scrollende Screenshots, Zoom und Anmerkungen sowie Offline-OCR für Windows" width="100%" />

</div>

## Inhaltsverzeichnis

- [Hauptfunktionen](#hauptfunktionen)
- [Unterstützte Sprachen](#unterstützte-sprachen)
- [Download und Installation](#download-und-installation)
- [Standard-Tastenkombinationen und Bedienung](#standard-tastenkombinationen-und-bedienung)
- [Architektur und Build aus dem Quellcode](#architektur-und-build-aus-dem-quellcode)
- [Lizenz](#lizenz)

## Hauptfunktionen

- **Live-Web-Widgets mit direkter Interaktion auf Ihrem Desktop.** Drücken Sie `Ctrl+Alt+W`, um einen Bereich einer Webseite oder eines App-Fensters als immer im Vordergrund stehende schwebende Karte anzuheften. Anders als herkömmliche Pin-Tools, die nur ein statisches, eingefrorenes Bild anheften können, sind die Web-Widgets von Pinlet **vollständig in Echtzeit und direkt interaktiv**: Sie können **Schaltflächen anklicken, Seiten scrollen, Suchbegriffe eingeben und Web-Apps bedienen** direkt in der Karte, ohne zum Browser zurückzukehren. Widgets aktualisieren sich im Hintergrund weiter, nachdem Sie das ursprüngliche Fenster ausgeblendet oder minimiert haben. Sie können die Deckkraft anpassen, die Position sperren, die Maus-Klickdurchlässigkeit aktivieren oder jederzeit zwischen dem **Live**-Modus und dem **Snapshot**-Modus wechseln.
- **Bereichs-Screenshot mit einem Tastendruck.** Drücken Sie `Ctrl+Alt+P`, um den Bildschirm einzufrieren, auch über mehrere Monitore hinweg. Ziehen Sie einen Bereich auf, kopieren Sie ihn anschließend, speichern Sie ihn als PNG oder JPEG oder heften Sie ihn an den Desktop an.
- **Lange Screenshots, die beim Scrollen zusammengesetzt werden.** Wählen Sie nach der Bereichsauswahl **Scroll-Aufnahme** und scrollen Sie das Zielfenster mit dem Mausrad. Pinlet setzt die Einzelbilder in Echtzeit zusammen und zeigt eine Live-Seitenvorschau an. Fixierte Kopf- und Fußzeilen sowie Scrollleisten werden nicht wiederholt. Bilder können bis zu 20.000 px hoch sein.
- **Bildschirmaufnahme ohne zusätzliche Software.** Wechseln Sie in der Aufnahmeleiste zu **Bereich aufnehmen** oder **Vollbild**, oder starten Sie eine Aufnahme über den Infobereich. Sie können pausieren, fortsetzen, verwerfen oder mit **Stoppen und speichern** in einer `.mp4`-Datei speichern. Die Bildrate ist konfigurierbar.
- **Optischer Zoom mit umfangreichen Anmerkungen.** Drücken Sie `Ctrl+Alt+Z`, um den Bildschirm einzufrieren. Scrollen Sie, um feine Details zu vergrößern, und halten Sie `Space` gedrückt, um den Ausschnitt zu verschieben. Sie können den Bildschirm mit einem Pinsel, Pfeilen, Rechtecken, Mosaik, einem Radiergummi und **verschiebbaren Textfeldern** markieren. Die **Bildschirm-Farbpipette** kopiert jeden Pixel als `#RRGGBB`. Mit `Ctrl+Z` machen Sie rückgängig, mit `Ctrl+C` kopieren Sie das Ergebnis.
- **Text offline mit einer Modifizierertaste auswählen und kopieren.** Halten Sie im Zoommodus `Alt` (oder das konfigurierbare `Shift`) gedrückt und ziehen Sie über Text auf dem Bildschirm. Beim Loslassen befindet sich der Text in Ihrer Zwischenablage. In der Screenshot-Leiste kopiert der Modus **OCR-Text** den gesamten Text innerhalb eines Rahmens. Die Erkennung verwendet die lokale Windows-OCR-Engine, daher wird nichts hochgeladen.
- **Reines Rust ohne Telemetrie.** Pinlet ist eine einzelne native `pinlet.exe` ohne eigene Analysefunktionen, Benutzerkonten, Update-Prüfungen oder Netzwerkcode. Web-Widgets rendern Seiten nur dann über die Microsoft Edge WebView2 Runtime, wenn Sie eine Webseite anheften. Siehe [Datenschutz und Speicherung](../privacy.md).
- **Integrierte Hilfe in verständlicher Sprache.** Fahren Sie mit der Maus über die `?`-Symbole auf der Seite „Einstellungen“, um eine kurze Erklärung zu erhalten, was jeder Hotkey und die OCR-Haltetaste bewirkt. Sie müssen nicht zuerst ein Handbuch lesen.

<table align="center">
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-widgets.jpeg" alt="Interaktive Echtzeit-Web-Widgets, die auf dem Desktop angeheftet sind" width="100%" />
      <br /><b>Interaktive Echtzeit-Web-Widgets</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>W</kbd>
      <p><sub>Heften Sie eine Live-Webseite oder einen App-Bereich als immer im Vordergrund stehende Karte an. Klicken, scrollen und tippen Sie darin, ohne zum Browser zurückzukehren.</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-scroll.jpeg" alt="Scroll-Aufnahme, die einen langen Screenshot zusammensetzt" width="100%" />
      <br /><b>Scroll-Aufnahme und lange Screenshots</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>P</kbd> &rarr; <b>Scroll-Aufnahme</b>
      <p><sub>Scrollen Sie mit dem Mausrad, während Pinlet Einzelbilder in Echtzeit zusammensetzt – bis zu 20.000 px hoch und ohne Wiederholung fixierter Kopfzeilen.</sub></p>
    </td>
  </tr>
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-zoom.jpeg" alt="Optischer Zoom mit Anmerkungen auf dem Bildschirm" width="100%" />
      <br /><b>Optischer Zoom und umfangreiche Anmerkungen</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Z</kbd>
      <p><sub>Frieren Sie den Bildschirm ein, vergrößern Sie feine Details und markieren Sie ihn mit Pinsel, Pfeilen, Formen, Mosaik, Textfeldern und einer Farbpipette.</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-ocr.jpeg" alt="Offline-OCR-Textextraktion vom Bildschirm" width="100%" />
      <br /><b>Offline-OCR-Textextraktion</b><br />
      <kbd>Alt</kbd> / <kbd>Shift</kbd> + Ziehen
      <p><sub>Ziehen Sie über beliebigen Text auf dem Bildschirm, und er landet in Ihrer Zwischenablage – erkannt von der lokalen Windows-OCR-Engine. Nichts wird hochgeladen.</sub></p>
    </td>
  </tr>
</table>

## Unterstützte Sprachen

Pinlet wird mit **8 integrierten UI-Sprachen** ausgeliefert. Sie können die Sprache jederzeit unter **Einstellungen → Allgemein → Sprache** wechseln.

| Code    | Eigenbezeichnung | Englischer Name        |
| ------- | ---------------- | ---------------------- |
| `en-US` | English          | English                |
| `zh-CN` | 简体中文         | Chinese (Simplified)   |
| `zh-TW` | 繁體中文         | Chinese (Traditional)  |
| `ja-JP` | 日本語           | Japanese               |
| `ko-KR` | 한국어           | Korean                 |
| `es-ES` | Español          | Spanish                |
| `fr-FR` | Français         | French                 |
| `de-DE` | Deutsch          | German                 |

Wie die Sprache gewählt wird:

- **Systemeinstellung folgen:** Pinlet verwendet Ihre Windows-Anzeigesprache, wenn sie eine der oben genannten Sprachen ist. Jede nicht integrierte Sprache **fällt automatisch auf Englisch zurück**. Chinesische Gebietsschemata werden nach Schrift oder Region zugeordnet: `Hans`/`CN`/`SG` verwendet vereinfachtes Chinesisch, `Hant`/`TW`/`HK` verwendet traditionelles Chinesisch, und jedes andere chinesische Gebietsschema verwendet Englisch.
- **Installer-Version:** Die im Setup-Assistenten ausgewählte Sprache wird auch beim ersten Start von Pinlet verwendet.
- **Portable Version:** Pinlet **startet standardmäßig auf Englisch**. Ändern Sie die Sprache bei Bedarf in den Einstellungen.

## Download und Installation

Laden Sie den neuesten Build von der [Seite der letzten Version](https://github.com/pinlet-dev/pinlet/releases/latest) herunter und wählen Sie dann den Installer oder das Portable-Paket.

| | Installer | Portable |
| --- | --- | --- |
| **Datei** | `Pinlet-v1.0.1-win64-setup.exe` | `Pinlet-v1.0.1-win64-portable.zip` |
| **Einrichtung** | Geführter Assistent mit Startmenü- und optionalen Desktop-Verknüpfungen | Entpacken und die einzelne `pinlet.exe` ausführen |
| **Sprache** | Im Assistenten ausgewählt und beim ersten Start angewendet | Standardmäßig Englisch (in den Einstellungen änderbar) |
| **Installationsort** | Standardmäßig `D:\Pinlet`, oder `C:\Pinlet`, wenn kein Laufwerk D vorhanden ist | Ein beliebiger Ordner Ihrer Wahl |
| **Administratorrechte** | Nicht erforderlich (Installation pro Benutzer) | Nicht erforderlich |
| **Deinstallation** | Windows **Apps und Features** | Den Ordner löschen |

**Systemanforderungen:** Windows 10 (1903 oder höher) oder Windows 11, 64-Bit (x64).

> [!NOTE]
> Screenshots, Aufnahmen, Zoom, Anmerkungen und OCR funktionieren ohne zusätzliche Laufzeitumgebung. Web-Widgets benötigen die [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/), die unter Windows 11 und den meisten aktuellen Windows 10-Systemen vorinstalliert ist. Zur Texterkennung benötigt Windows ein OCR-Sprachpaket für die Sprache des Textes (Einstellungen → Zeit und Sprache → Sprache).

## Standard-Tastenkombinationen und Bedienung

| Tastenkombination / Aktion | Funktion |
| --- | --- |
| `Ctrl+Alt+P` | **Normaler Screenshot.** Friert den Bildschirm ein, damit Sie einen Bereich aufnehmen, einen scrollenden Screenshot starten, den Bildschirm oder einen Bereich aufnehmen oder Text im Modus **OCR-Text** kopieren können. |
| `Ctrl+Alt+W` | **Interaktives Live-Widget.** Heftet einen Live-Bereich der aktuellen Webseite oder des App-Fensters als immer im Vordergrund stehende schwebende Karte an. Web-Widgets bleiben vollständig interaktiv: Klicken, scrollen und tippen Sie direkt in der Karte. Auf dem Desktop öffnet es die integrierte Web-Auswahl. |
| `Ctrl+Alt+Z` | **Bildschirmzoom und Anmerkungen.** Friert den Bildschirm ein, um zu zoomen, zu zeichnen, Text hinzuzufügen und Farben aufzunehmen. |
| `Alt/Shift + Drag` | Halten Sie im Zoom- und Anmerkungsmodus die OCR-Taste gedrückt (`Alt` standardmäßig, `Shift` optional) und ziehen Sie über Text auf dem Bildschirm. Der Text wird beim Loslassen kopiert. |
| `Mouse Wheel` | Zoomt im Zoom- und Anmerkungsmodus hinein oder heraus. Passt die Deckkraft eines Widgets an, wenn Sie mit der Maus darüberfahren. Treibt den scrollenden Screenshot im Zielfenster voran. |

Sie können die Hotkeys unter **Einstellungen → Hotkeys** und die OCR-Haltetaste unter **Einstellungen → Allgemein** ändern. Weitere nützliche Tasten beim Annotieren: `Space` + Ziehen zum Verschieben, `Ctrl+Z` zum Rückgängigmachen, `Ctrl+C` zum Kopieren, `Del` zum Entfernen eines ausgewählten Textfelds, `Enter` zum Bestätigen von Text (`Shift+Enter` für eine neue Zeile) und `Esc` zum Beenden.

> [!TIP]
> Um ein Widget zu scrollen, das keinen Fokus hat, aktivieren Sie in den Windows-Mauseinstellungen **Inaktive Fenster beim Darüberfahren mit der Maus scrollen**.

## Architektur und Build aus dem Quellcode

Pinlet ist ein geschichteter Cargo-Workspace. Plattformunabhängige Logik liegt in einem reinen, testbaren Kern. Der gesamte Win32- und `unsafe`-Code ist in einer einzigen Plattform-Crate isoliert.

```text
pinlet/
├── crates/
│   ├── pinlet-app/               # Kompositionswurzel: Bootstrap, CLI, Executoren, Persistenz → pinlet.exe
│   ├── pinlet-ui/                # Immediate-Mode-UI-Kit und die Einstellungsoberfläche (Theme, Easing, Painter)
│   ├── pinlet-core/              # Reine Rust-Logik, keine Windows-Typen
│   │   └── src/
│   │       ├── controller/       #   Zustandsautomat / Reducer der App
│   │       ├── config/           #   config.toml-Modell, Standardwerte, Validierung
│   │       ├── i18n/             #   8 integrierte Sprachpakete + Locale-Auflösung
│   │       ├── geometry/         #   Geometrie physischer Pixel des virtuellen Desktops
│   │       ├── selection/        #   Bereichsauswahl
│   │       ├── scroll_capture/   #   Stitcher für scrollende Screenshots
│   │       ├── screen_annotate/  #   Zoom- und Anmerkungsmodell
│   │       ├── ocr/              #   OCR-Wort-Hit-Testing und -Auswahl
│   │       ├── widget/  web/     #   Modelle für schwebende Widgets und Web-Widgets
│   │       └── export/  hotkey/  #   Bildexport, Hotkey-Parsing
│   ├── pinlet-platform/          # Plattform-Abstraktions-Traits (Aufnahme, Overlay, Infobereich, Zwischenablage, …)
│   └── pinlet-platform-windows/  # Win32-/Direct3D-/WGC-/WebView2-/WinRT-OCR-Implementierung (einzige Crate mit `unsafe`)
├── installer/                    # Inno-Setup-Skript + zusätzliche Assistentensprachen
├── scripts/                      # Skripte für Paketierung und Verifikation
├── assets/                       # App-/Infobereich-Icon-Ressourcen und README-Präsentationsbilder
├── docs/                         # Architektur, ADRs, Datenschutz, Testanleitungen
└── xtask/                        # Workspace-Automatisierung
```

**Voraussetzungen:** die stabile Rust-Toolchain (MSVC) und Visual Studio Build Tools mit den C++-x64-Tools und dem Windows SDK.

```powershell
# 1. MSVC-Target hinzufügen
rustup target add x86_64-pc-windows-msvc

# 2. Release-Binärdatei erstellen
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
# Ausgabe: target\x86_64-pc-windows-msvc\release\pinlet.exe

# 3. (Optional) Dieselben Prüfungen wie in der CI ausführen
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 4. (Optional) Paketieren
.\scripts\package-zip.ps1        # dist\Pinlet-v1.0.1-win64-portable.zip
.\scripts\package-installer.ps1  # dist\Pinlet-v1.0.1-win64-setup.exe (erfordert Inno Setup 6)
```

Weitere Details finden Sie in der [Architektur](../architecture.md), im [Architektur-Delta der v2](../architecture-v2.md), in der [Konfigurationsreferenz](../config-reference.md) und im [Leitfaden für Mitwirkende](../../CONTRIBUTING.md).

## Lizenz

Pinlet steht unter einer Doppellizenz – Sie können eine der folgenden wählen:

- MIT-Lizenz ([LICENSE-MIT](../../LICENSE-MIT))
- Apache-Lizenz, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE))

SPDX: `MIT OR Apache-2.0`. Sofern Sie nicht ausdrücklich etwas anderes angeben, wird jeder Beitrag, den Sie absichtlich zur Aufnahme in Pinlet einreichen, wie oben doppelt lizenziert, ohne zusätzliche Bedingungen.

Der JPEG-Export verwendet `jpeg-encoder`. Diese Software basiert teilweise auf der Arbeit der Independent JPEG Group.
