<div align="center">

# Pinlet

**Fija widgets web interactivos en tiempo real, haz capturas de pantalla con desplazamiento, amplía con anotaciones y copia texto sin conexión: un kit de herramientas rápido, nativo y sin telemetría escrito en Rust puro.**

<p>
  <a href="../../README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja-JP.md">日本語</a> ·
  <a href="README.ko-KR.md">한국어</a> ·
  <b>Español</b> ·
  <a href="README.fr-FR.md">Français</a> ·
  <a href="README.de-DE.md">Deutsch</a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/tag/v1.0.1"><img alt="Versión v1.0.1" src="https://img.shields.io/badge/release-v1.0.1-4C8DFF?style=flat-square" /></a>
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows%2010%20%2F%2011-x64-0078D4?style=flat-square&logo=windows&logoColor=white" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable%20%C2%B7%202021-B7410E?style=flat-square&logo=rust&logoColor=white" />
  <a href="#licencia"><img alt="Licencia: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2EA44F?style=flat-square" /></a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/latest"><b>Descargar</b></a> &nbsp;·&nbsp;
  <a href="#funciones-principales"><b>Funciones</b></a> &nbsp;·&nbsp;
  <a href="#idiomas-compatibles"><b>Idiomas</b></a> &nbsp;·&nbsp;
  <a href="#atajos-y-controles-predeterminados"><b>Atajos</b></a> &nbsp;·&nbsp;
  <a href="#arquitectura-y-compilación-desde-el-código-fuente"><b>Compilar desde el código fuente</b></a>
</p>

<img src="../../assets/banner.jpeg" alt="Pinlet: widgets web interactivos en tiempo real, capturas con desplazamiento, zoom y anotaciones, y OCR sin conexión para Windows" width="100%" />

</div>

## Índice

- [Funciones principales](#funciones-principales)
- [Idiomas compatibles](#idiomas-compatibles)
- [Descarga e instalación](#descarga-e-instalación)
- [Atajos y controles predeterminados](#atajos-y-controles-predeterminados)
- [Arquitectura y compilación desde el código fuente](#arquitectura-y-compilación-desde-el-código-fuente)
- [Licencia](#licencia)

## Funciones principales

- **Widgets web interactivos en tiempo real en tu escritorio.** Pulsa `Ctrl+Alt+W` para fijar una región de una página web o ventana de aplicación como una tarjeta flotante siempre en primer plano. A diferencia de las herramientas de fijación tradicionales, que solo pueden fijar una imagen estática y congelada, los widgets web de Pinlet son **totalmente en tiempo real y directamente interactivos**: puedes **hacer clic en botones, desplazar páginas, escribir consultas de búsqueda y usar aplicaciones web** directamente dentro de la tarjeta, sin volver al navegador. Los widgets siguen actualizándose en segundo plano después de ocultar o minimizar la ventana original. Puedes ajustar la opacidad, bloquear la posición, activar la penetración de clics del ratón o cambiar entre el modo **En directo** y **Instantánea** en cualquier momento.
- **Captura de región con una sola pulsación.** Pulsa `Ctrl+Alt+P` para congelar la pantalla, incluso en varios monitores. Arrastra para seleccionar una región y luego cópiala, guárdala como PNG o JPEG o fíjala en el escritorio.
- **Capturas largas, unidas mientras desplazas.** Después de seleccionar una región, elige **Captura con desplazamiento** y desplaza la ventana de destino con la rueda del ratón. Pinlet une los fotogramas en tiempo real y muestra una vista previa lateral en directo. Los encabezados y pies de página fijos y las barras de desplazamiento no se repiten. Las imágenes pueden tener hasta 20.000 px de alto.
- **Grabación de pantalla sin software adicional.** Cambia la barra de captura a **Grabar región** o **Pantalla completa**, o inicia una grabación desde la bandeja. Puedes pausar, reanudar, descartar o **Detener y guardar** en un archivo `.mp4`. La velocidad de fotogramas es configurable.
- **Zoom óptico con ricas anotaciones.** Pulsa `Ctrl+Alt+Z` para congelar la pantalla. Desplázate para ampliar los detalles finos y mantén pulsada `Space` para desplazar la vista. Puedes marcar la pantalla con un pincel, flechas, rectángulos, mosaico, un borrador y **cuadros de texto arrastrables**. El **selector de color de pantalla** copia cualquier píxel como `#RRGGBB`. Usa `Ctrl+Z` para deshacer y `Ctrl+C` para copiar el resultado.
- **Selecciona y copia texto sin conexión con una tecla modificadora.** En el modo de zoom, mantén pulsada `Alt` (o `Shift`, configurable) y arrastra sobre el texto de la pantalla. Al soltar, el texto estará en el portapapeles. En la barra de captura, el modo **Texto OCR** copia todo el texto dentro de un recuadro. El reconocimiento utiliza el motor OCR de Windows en el dispositivo, por lo que no se sube nada.
- **Rust puro sin telemetría.** Pinlet es un único `pinlet.exe` nativo sin análisis, cuentas, comprobaciones de actualizaciones ni código de red propios. Los widgets web solo renderizan páginas a través de Microsoft Edge WebView2 Runtime cuando fijas una página web. Consulta [Privacidad y almacenamiento](../privacy.md).
- **Ayuda integrada en lenguaje sencillo.** Pasa el cursor sobre los iconos `?` de la página de Configuración para ver una breve explicación de qué hace cada tecla de acceso rápido y de qué tecla de OCR hay que mantener pulsada. No necesitas leer un manual primero.

<table align="center">
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-widgets.jpeg" alt="Widgets web interactivos en tiempo real fijados en el escritorio" width="100%" />
      <br /><b>Widgets web interactivos en tiempo real</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>W</kbd>
      <p><sub>Fija una página web o una región de una aplicación en directo como una tarjeta siempre en primer plano. Haz clic, desplázate y escribe dentro de ella sin volver al navegador.</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-scroll.jpeg" alt="Captura con desplazamiento uniendo una captura de pantalla larga" width="100%" />
      <br /><b>Captura con desplazamiento y capturas largas</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>P</kbd> &rarr; <b>Captura con desplazamiento</b>
      <p><sub>Desplázate con la rueda del ratón mientras Pinlet une los fotogramas en tiempo real, hasta 20.000 px de alto y sin repetir los encabezados fijos.</sub></p>
    </td>
  </tr>
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-zoom.jpeg" alt="Zoom óptico con anotaciones en pantalla" width="100%" />
      <br /><b>Zoom óptico y anotaciones completas</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Z</kbd>
      <p><sub>Congela la pantalla, amplía los detalles finos y márcala con pincel, flechas, formas, mosaico, cuadros de texto y selector de color.</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-ocr.jpeg" alt="Extracción de texto OCR sin conexión desde la pantalla" width="100%" />
      <br /><b>Extracción de texto OCR sin conexión</b><br />
      <kbd>Alt</kbd> / <kbd>Shift</kbd> + Arrastrar
      <p><sub>Arrastra sobre cualquier texto de la pantalla y se copiará al portapapeles, reconocido por el motor OCR de Windows en el dispositivo. No se sube nada.</sub></p>
    </td>
  </tr>
</table>

## Idiomas compatibles

Pinlet incluye **8 idiomas de interfaz integrados**. Puedes cambiar el idioma en cualquier momento en **Configuración → General → Idioma**.

| Código  | Nombre nativo | Nombre en inglés       |
| ------- | ------------- | ---------------------- |
| `en-US` | English       | English                |
| `zh-CN` | 简体中文      | Chinese (Simplified)   |
| `zh-TW` | 繁體中文      | Chinese (Traditional)  |
| `ja-JP` | 日本語        | Japanese               |
| `ko-KR` | 한국어        | Korean                 |
| `es-ES` | Español       | Spanish                |
| `fr-FR` | Français      | French                 |
| `de-DE` | Deutsch       | German                 |

Cómo se elige el idioma:

- **Seguir el sistema:** Pinlet usa el idioma de visualización de Windows cuando es uno de los idiomas anteriores. Cualquier idioma que no esté integrado **vuelve automáticamente al inglés**. La configuración regional china se asigna según el sistema de escritura o la región: `Hans`/`CN`/`SG` usa chino simplificado, `Hant`/`TW`/`HK` usa chino tradicional y cualquier otra configuración regional china usa inglés.
- **Versión con instalador:** El idioma que seleccionas en el asistente de instalación también se usa en el primer inicio de Pinlet.
- **Versión portátil:** Pinlet **se inicia en inglés** de forma predeterminada. Cambia el idioma en Configuración si es necesario.

## Descarga e instalación

Obtén la compilación más reciente en la [página de la última versión](https://github.com/pinlet-dev/pinlet/releases/latest) y elige el instalador o el paquete portátil.

| | Instalador | Portátil |
| --- | --- | --- |
| **Archivo** | `Pinlet-v1.0.1-win64-setup.exe` | `Pinlet-v1.0.1-win64-portable.zip` |
| **Instalación** | Asistente guiado con menú Inicio y accesos directos opcionales en el escritorio | Extrae y ejecuta el único `pinlet.exe` |
| **Idioma** | Se selecciona en el asistente y se aplica en el primer inicio | Inglés de forma predeterminada (cámbialo en Configuración) |
| **Ubicación de instalación** | `D:\Pinlet` de forma predeterminada, o `C:\Pinlet` si no hay unidad D | Cualquier carpeta que elijas |
| **Permisos de administrador** | No se requieren (instalación por usuario) | No se requieren |
| **Desinstalación** | **Aplicaciones y características** de Windows | Elimina la carpeta |

**Requisitos del sistema:** Windows 10 (1903 o posterior) o Windows 11, de 64 bits (x64).

> [!NOTE]
> Las capturas de pantalla, la grabación, el zoom, las anotaciones y el OCR funcionan sin ningún entorno de ejecución adicional. Los widgets web necesitan [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/), que viene preinstalado en Windows 11 y en la mayoría de los sistemas Windows 10 actualizados. Para reconocer texto, Windows necesita un paquete de idioma de OCR para el idioma del texto (Configuración → Hora e idioma → Idioma).

## Atajos y controles predeterminados

| Atajo / Acción | Qué hace |
| --- | --- |
| `Ctrl+Alt+P` | **Captura de pantalla normal.** Congela la pantalla para que puedas capturar una región, iniciar una captura con desplazamiento, grabar la pantalla o una región, o copiar texto con el modo **Texto OCR**. |
| `Ctrl+Alt+W` | **Widget interactivo en directo.** Fija una región en directo de la página web o ventana de aplicación actual como una tarjeta flotante siempre en primer plano. Los widgets web siguen siendo totalmente interactivos: haz clic, desplázate y escribe directamente dentro de la tarjeta. En el escritorio, abre el selector web integrado. |
| `Ctrl+Alt+Z` | **Zoom y anotación de pantalla.** Congela la pantalla para ampliar, dibujar, añadir texto y elegir colores. |
| `Alt/Shift + Drag` | En el modo de zoom y anotación, mantén pulsada la tecla de OCR (`Alt` de forma predeterminada, `Shift` opcional) y arrastra sobre el texto de la pantalla. El texto se copia al soltar. |
| `Mouse Wheel` | Amplía o reduce en el modo de zoom y anotación. Ajusta la opacidad de un widget cuando pasas el cursor sobre él. Impulsa la captura con desplazamiento en la ventana de destino. |

Puedes cambiar las teclas de acceso rápido en **Configuración → Atajos** y la tecla de OCR que hay que mantener pulsada en **Configuración → General**. Otras teclas útiles al anotar: `Space` + arrastrar para desplazar la vista, `Ctrl+Z` para deshacer, `Ctrl+C` para copiar, `Del` para eliminar un cuadro de texto seleccionado, `Enter` para confirmar el texto (`Shift+Enter` para una nueva línea) y `Esc` para salir.

> [!TIP]
> Para desplazar un widget que no tiene el foco, activa **Desplazar ventanas inactivas al pasar el ratón por encima** en la configuración del ratón de Windows.

## Arquitectura y compilación desde el código fuente

Pinlet es un espacio de trabajo Cargo por capas. La lógica independiente de la plataforma reside en un núcleo puro y comprobable. Todo el código Win32 y `unsafe` está aislado en un único crate de plataforma.

```text
pinlet/
├── crates/
│   ├── pinlet-app/               # Raíz de composición: arranque, CLI, ejecutores, persistencia → pinlet.exe
│   ├── pinlet-ui/                # Kit de interfaz de modo inmediato y la interfaz de Configuración (tema, suavizado, pintor)
│   ├── pinlet-core/              # Lógica de Rust puro, sin tipos de Windows
│   │   └── src/
│   │       ├── controller/       #   Máquina de estados / reductor de la aplicación
│   │       ├── config/           #   Modelo de config.toml, valores predeterminados, validación
│   │       ├── i18n/             #   8 paquetes de idioma integrados + resolución de configuración regional
│   │       ├── geometry/         #   Geometría de píxeles físicos del escritorio virtual
│   │       ├── selection/        #   Selección de región
│   │       ├── scroll_capture/   #   Unidor de capturas con desplazamiento
│   │       ├── screen_annotate/  #   Modelo de zoom y anotación
│   │       ├── ocr/              #   Detección de aciertos y selección de palabras de OCR
│   │       ├── widget/  web/     #   Modelos de widget flotante y widget web
│   │       └── export/  hotkey/  #   Exportación de imágenes, análisis de atajos de teclado
│   ├── pinlet-platform/          # Traits de abstracción de plataforma (captura, superposición, bandeja, portapapeles, …)
│   └── pinlet-platform-windows/  # Implementación de Win32 / Direct3D / WGC / WebView2 / OCR de WinRT (el único crate con `unsafe`)
├── installer/                    # Script de Inno Setup + idiomas adicionales del asistente
├── scripts/                      # Scripts de empaquetado y verificación
├── assets/                       # Recursos de iconos de la aplicación y la bandeja, e imágenes de presentación del README
├── docs/                         # Arquitectura, ADR, privacidad, guías de pruebas
└── xtask/                        # Automatización del espacio de trabajo
```

**Requisitos previos:** la cadena de herramientas estable de Rust (MSVC) y Visual Studio Build Tools con las herramientas C++ x64 y el Windows SDK.

```powershell
# 1. Añade el destino MSVC
rustup target add x86_64-pc-windows-msvc

# 2. Compila el binario de versión
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
# Salida: target\x86_64-pc-windows-msvc\release\pinlet.exe

# 3. (Opcional) Ejecuta las mismas comprobaciones que la CI
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 4. (Opcional) Empaqueta
.\scripts\package-zip.ps1        # dist\Pinlet-v1.0.1-win64-portable.zip
.\scripts\package-installer.ps1  # dist\Pinlet-v1.0.1-win64-setup.exe (requiere Inno Setup 6)
```

Para obtener más información, consulta la [arquitectura](../architecture.md), el [delta de arquitectura de la v2](../architecture-v2.md), la [referencia de configuración](../config-reference.md) y la [guía para colaboradores](../../CONTRIBUTING.md).

## Licencia

Pinlet tiene licencia dual bajo cualquiera de las siguientes, a tu elección:

- Licencia MIT ([LICENSE-MIT](../../LICENSE-MIT))
- Licencia Apache, versión 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE))

SPDX: `MIT OR Apache-2.0`. A menos que lo indiques explícitamente de otro modo, cualquier contribución que envíes intencionadamente para su inclusión en Pinlet se licencia de forma dual como se indica arriba, sin términos ni condiciones adicionales.

La exportación a JPEG utiliza `jpeg-encoder`. Este software se basa en parte en el trabajo del Independent JPEG Group.
