<div align="center">

# Pinlet

**Épinglez des widgets web interactifs en direct, réalisez des captures d’écran avec défilement, agrandissez avec des annotations et copiez du texte hors ligne — une boîte à outils rapide, native et sans télémétrie, écrite en Rust pur.**

<p>
  <a href="../../README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja-JP.md">日本語</a> ·
  <a href="README.ko-KR.md">한국어</a> ·
  <a href="README.es-ES.md">Español</a> ·
  <b>Français</b> ·
  <a href="README.de-DE.md">Deutsch</a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/tag/v1.0.1"><img alt="Version v1.0.1" src="https://img.shields.io/badge/release-v1.0.1-4C8DFF?style=flat-square" /></a>
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows%2010%20%2F%2011-x64-0078D4?style=flat-square&logo=windows&logoColor=white" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable%20%C2%B7%202021-B7410E?style=flat-square&logo=rust&logoColor=white" />
  <a href="#licence"><img alt="Licence : MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2EA44F?style=flat-square" /></a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/latest"><b>Télécharger</b></a> &nbsp;·&nbsp;
  <a href="#fonctionnalités-clés"><b>Fonctionnalités</b></a> &nbsp;·&nbsp;
  <a href="#langues-prises-en-charge"><b>Langues</b></a> &nbsp;·&nbsp;
  <a href="#raccourcis-et-commandes-par-défaut"><b>Raccourcis</b></a> &nbsp;·&nbsp;
  <a href="#architecture-et-compilation-depuis-les-sources"><b>Compiler depuis les sources</b></a>
</p>

<img src="../../assets/banner.jpeg" alt="Pinlet : widgets web interactifs en direct, captures d’écran défilantes, zoom et annotations, et OCR hors ligne pour Windows" width="100%" />

</div>

## Table des matières

- [Fonctionnalités clés](#fonctionnalités-clés)
- [Langues prises en charge](#langues-prises-en-charge)
- [Téléchargement et installation](#téléchargement-et-installation)
- [Raccourcis et commandes par défaut](#raccourcis-et-commandes-par-défaut)
- [Architecture et compilation depuis les sources](#architecture-et-compilation-depuis-les-sources)
- [Licence](#licence)

## Fonctionnalités clés

- **Des widgets web interactifs en direct sur votre bureau.** Appuyez sur `Ctrl+Alt+W` pour épingler une zone d’une page web ou d’une fenêtre d’application sous forme de carte flottante toujours au premier plan. Contrairement aux outils d’épinglage classiques, qui ne peuvent épingler qu’une image statique et figée, les widgets web de Pinlet sont **entièrement en temps réel et directement interactifs** : vous pouvez **cliquer sur des boutons, faire défiler des pages, saisir des requêtes de recherche et utiliser des applications web** directement dans la carte, sans revenir au navigateur. Les widgets continuent de s’actualiser en arrière-plan après que vous avez masqué ou réduit la fenêtre d’origine. Vous pouvez à tout moment ajuster l’opacité, verrouiller la position, activer le clic à travers la souris ou basculer entre le mode **Direct** et le mode **Instantané**.
- **Capture de zone en une seule frappe.** Appuyez sur `Ctrl+Alt+P` pour figer l’écran, y compris sur plusieurs moniteurs. Faites glisser pour sélectionner une zone, puis copiez-la, enregistrez-la en PNG ou JPEG ou épinglez-la sur le bureau.
- **Des captures longues, assemblées pendant que vous faites défiler.** Après avoir sélectionné une zone, choisissez **Capture avec défilement** et faites défiler la fenêtre cible avec la molette de la souris. Pinlet assemble les images en temps réel et affiche un aperçu latéral en direct. Les en-têtes, pieds de page et barres de défilement fixes ne sont pas répétés. Les images peuvent atteindre 20 000 px de hauteur.
- **Enregistrement d’écran sans logiciel supplémentaire.** Basculez la barre de capture sur **Enregistrer une zone** ou **Plein écran**, ou démarrez un enregistrement depuis la zone de notification. Vous pouvez mettre en pause, reprendre, abandonner ou **Arrêter et enregistrer** dans un fichier `.mp4`. La fréquence d’images est configurable.
- **Zoom optique avec annotations riches.** Appuyez sur `Ctrl+Alt+Z` pour figer l’écran. Faites défiler pour zoomer sur les détails fins et maintenez `Space` pour vous déplacer. Vous pouvez annoter l’écran avec un pinceau, des flèches, des rectangles, un effet de mosaïque, une gomme et des **zones de texte déplaçables**. Le **sélecteur de couleur d’écran** copie n’importe quel pixel au format `#RRGGBB`. Utilisez `Ctrl+Z` pour annuler et `Ctrl+C` pour copier le résultat.
- **Sélectionnez et copiez du texte hors ligne avec une touche de modification.** En mode zoom, maintenez `Alt` (ou `Shift`, configurable) et faites glisser sur le texte à l’écran. Le texte est dans votre presse-papiers lorsque vous relâchez. Dans la barre de capture, le mode **Texte OCR** copie tout le texte contenu dans un cadre. La reconnaissance utilise le moteur OCR Windows de l’appareil, de sorte que rien n’est envoyé.
- **Rust pur, sans télémétrie.** Pinlet est un unique `pinlet.exe` natif, sans analyse, comptes, vérification des mises à jour ni code réseau qui lui soient propres. Les widgets web ne rendent les pages via Microsoft Edge WebView2 Runtime que lorsque vous épinglez une page web. Voir [Confidentialité et stockage](../privacy.md).
- **Aide intégrée en langage clair.** Survolez les icônes `?` de la page Paramètres pour obtenir une courte explication de ce que fait chaque raccourci clavier et de la touche de maintien OCR. Vous n’avez pas besoin de lire un manuel au préalable.

<table align="center">
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-widgets.jpeg" alt="Widgets web interactifs en temps réel épinglés sur le bureau" width="100%" />
      <br /><b>Widgets web interactifs en temps réel</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>W</kbd>
      <p><sub>Épinglez une page web ou une zone d’application en direct sous forme de carte toujours au premier plan. Cliquez, faites défiler et saisissez du texte à l’intérieur sans revenir au navigateur.</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-scroll.jpeg" alt="Capture avec défilement assemblant une longue capture d’écran" width="100%" />
      <br /><b>Capture avec défilement et captures longues</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>P</kbd> &rarr; <b>Capture avec défilement</b>
      <p><sub>Faites défiler à la molette pendant que Pinlet assemble les images en temps réel, jusqu’à 20 000 px de haut, sans répéter les en-têtes fixes.</sub></p>
    </td>
  </tr>
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-zoom.jpeg" alt="Zoom optique avec annotations à l’écran" width="100%" />
      <br /><b>Zoom optique et annotations riches</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Z</kbd>
      <p><sub>Figez l’écran, zoomez sur les détails fins et annotez avec un pinceau, des flèches, des formes, un effet de mosaïque, des zones de texte et un sélecteur de couleur.</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="../../assets/feature-ocr.jpeg" alt="Extraction de texte OCR hors ligne depuis l’écran" width="100%" />
      <br /><b>Extraction de texte OCR hors ligne</b><br />
      <kbd>Alt</kbd> / <kbd>Shift</kbd> + Glisser
      <p><sub>Faites glisser sur n’importe quel texte à l’écran et il arrive dans votre presse-papiers, reconnu par le moteur OCR Windows de l’appareil. Rien n’est envoyé.</sub></p>
    </td>
  </tr>
</table>

## Langues prises en charge

Pinlet est livré avec **8 langues d’interface intégrées**. Vous pouvez changer de langue à tout moment dans **Paramètres → Général → Langue**.

| Code    | Nom natif | Nom anglais            |
| ------- | --------- | ---------------------- |
| `en-US` | English   | English                |
| `zh-CN` | 简体中文  | Chinese (Simplified)   |
| `zh-TW` | 繁體中文  | Chinese (Traditional)  |
| `ja-JP` | 日本語    | Japanese               |
| `ko-KR` | 한국어    | Korean                 |
| `es-ES` | Español   | Spanish                |
| `fr-FR` | Français  | French                 |
| `de-DE` | Deutsch   | German                 |

Comment la langue est choisie :

- **Suivre le système :** Pinlet utilise la langue d’affichage de Windows lorsqu’elle fait partie des langues ci-dessus. Toute langue non intégrée **revient automatiquement à l’anglais**. Les paramètres régionaux chinois sont associés selon le système d’écriture ou la région : `Hans`/`CN`/`SG` utilise le chinois simplifié, `Hant`/`TW`/`HK` utilise le chinois traditionnel, et tout autre paramètre régional chinois utilise l’anglais.
- **Version avec installateur :** la langue que vous sélectionnez dans l’assistant d’installation est également utilisée au premier lancement de Pinlet.
- **Version portable :** Pinlet **démarre en anglais** par défaut. Modifiez la langue dans les paramètres si nécessaire.

## Téléchargement et installation

Obtenez la dernière version sur la [page de la dernière version](https://github.com/pinlet-dev/pinlet/releases/latest), puis choisissez l’installateur ou le paquet portable.

| | Installateur | Portable |
| --- | --- | --- |
| **Fichier** | `Pinlet-v1.0.1-win64-setup.exe` | `Pinlet-v1.0.1-win64-portable.zip` |
| **Installation** | Assistant guidé avec menu Démarrer et raccourcis de bureau facultatifs | Extrayez et exécutez l’unique `pinlet.exe` |
| **Langue** | Sélectionnée dans l’assistant et appliquée au premier lancement | Anglais par défaut (modifiable dans les paramètres) |
| **Emplacement d’installation** | `D:\Pinlet` par défaut, ou `C:\Pinlet` s’il n’y a pas de lecteur D | Tout dossier de votre choix |
| **Droits administrateur** | Non requis (installation par utilisateur) | Non requis |
| **Désinstallation** | **Applications et fonctionnalités** de Windows | Supprimez le dossier |

**Configuration requise :** Windows 10 (1903 ou version ultérieure) ou Windows 11, 64 bits (x64).

> [!NOTE]
> Les captures d’écran, l’enregistrement, le zoom, les annotations et l’OCR fonctionnent sans environnement d’exécution supplémentaire. Les widgets web nécessitent [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/), qui est préinstallé sur Windows 11 et sur la plupart des systèmes Windows 10 à jour. Pour reconnaître du texte, Windows a besoin d’un pack de langue OCR pour la langue du texte (Paramètres → Heure et langue → Langue).

## Raccourcis et commandes par défaut

| Raccourci / Action | Ce qu’il fait |
| --- | --- |
| `Ctrl+Alt+P` | **Capture d’écran standard.** Fige l’écran pour que vous puissiez capturer une zone, démarrer une capture avec défilement, enregistrer l’écran ou une zone, ou copier du texte avec le mode **Texte OCR**. |
| `Ctrl+Alt+W` | **Widget interactif en direct.** Épingle une zone en direct de la page web ou de la fenêtre d’application active sous forme de carte flottante toujours au premier plan. Les widgets web restent entièrement interactifs : cliquez, faites défiler et saisissez directement dans la carte. Sur le bureau, il ouvre le sélecteur web intégré. |
| `Ctrl+Alt+Z` | **Zoom et annotation de l’écran.** Fige l’écran pour zoomer, dessiner, ajouter du texte et prélever des couleurs. |
| `Alt/Shift + Drag` | En mode zoom et annotation, maintenez la touche OCR (`Alt` par défaut, `Shift` en option) et faites glisser sur le texte à l’écran. Le texte est copié lorsque vous relâchez. |
| `Mouse Wheel` | Zoome ou dézoome en mode zoom et annotation. Ajuste l’opacité d’un widget lorsque vous le survolez. Pilote la capture avec défilement dans la fenêtre cible. |

Vous pouvez modifier les raccourcis dans **Paramètres → Raccourcis** et la touche de maintien OCR dans **Paramètres → Général**. Autres touches utiles pendant l’annotation : `Space` + glisser pour déplacer la vue, `Ctrl+Z` pour annuler, `Ctrl+C` pour copier, `Del` pour supprimer une zone de texte sélectionnée, `Enter` pour valider le texte (`Shift+Enter` pour un saut de ligne) et `Esc` pour quitter.

> [!TIP]
> Pour faire défiler un widget qui n’a pas le focus, activez **Défiler les fenêtres inactives lorsque le pointeur les survole** dans les paramètres de souris de Windows.

## Architecture et compilation depuis les sources

Pinlet est un espace de travail Cargo en couches. La logique indépendante de la plateforme réside dans un cœur pur et testable. Tout le code Win32 et `unsafe` est isolé dans une seule crate de plateforme.

```text
pinlet/
├── crates/
│   ├── pinlet-app/               # Racine de composition : amorçage, CLI, exécuteurs, persistance → pinlet.exe
│   ├── pinlet-ui/                # Kit d’interface en mode immédiat et l’interface Paramètres (thème, lissage, peintre)
│   ├── pinlet-core/              # Logique Rust pure, sans types Windows
│   │   └── src/
│   │       ├── controller/       #   Machine à états / réducteur de l’application
│   │       ├── config/           #   Modèle config.toml, valeurs par défaut, validation
│   │       ├── i18n/             #   8 packs de langues intégrés + résolution des paramètres régionaux
│   │       ├── geometry/         #   Géométrie en pixels physiques du bureau virtuel
│   │       ├── selection/        #   Sélection de zone
│   │       ├── scroll_capture/   #   Assembleur de captures avec défilement
│   │       ├── screen_annotate/  #   Modèle de zoom et d’annotation
│   │       ├── ocr/              #   Test de collision et sélection des mots OCR
│   │       ├── widget/  web/     #   Modèles de widget flottant et de widget web
│   │       └── export/  hotkey/  #   Export d’images, analyse des raccourcis clavier
│   ├── pinlet-platform/          # Traits d’abstraction de plateforme (capture, superposition, zone de notification, presse-papiers, …)
│   └── pinlet-platform-windows/  # Implémentation Win32 / Direct3D / WGC / WebView2 / OCR WinRT (seule crate avec `unsafe`)
├── installer/                    # Script Inno Setup + langues supplémentaires de l’assistant
├── scripts/                      # Scripts d’empaquetage et de vérification
├── assets/                       # Ressources d’icônes de l’application et de la zone de notification, et images de présentation du README
├── docs/                         # Architecture, ADR, confidentialité, guides de test
└── xtask/                        # Automatisation de l’espace de travail
```

**Prérequis :** la chaîne d’outils stable de Rust (MSVC) et Visual Studio Build Tools avec les outils C++ x64 et le Windows SDK.

```powershell
# 1. Ajoutez la cible MSVC
rustup target add x86_64-pc-windows-msvc

# 2. Compilez le binaire de release
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
# Sortie : target\x86_64-pc-windows-msvc\release\pinlet.exe

# 3. (Facultatif) Exécutez les mêmes vérifications que la CI
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 4. (Facultatif) Empaquetez
.\scripts\package-zip.ps1        # dist\Pinlet-v1.0.1-win64-portable.zip
.\scripts\package-installer.ps1  # dist\Pinlet-v1.0.1-win64-setup.exe (nécessite Inno Setup 6)
```

Pour plus de détails, consultez l’[architecture](../architecture.md), le [delta d’architecture v2](../architecture-v2.md), la [référence de configuration](../config-reference.md) et le [guide des contributeurs](../../CONTRIBUTING.md).

## Licence

Pinlet est distribué sous double licence, au choix :

- Licence MIT ([LICENSE-MIT](../../LICENSE-MIT))
- Licence Apache, version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE))

SPDX : `MIT OR Apache-2.0`. Sauf indication contraire explicite de votre part, toute contribution que vous soumettez intentionnellement pour inclusion dans Pinlet est placée sous cette double licence, sans conditions ni termes supplémentaires.

L’export JPEG utilise `jpeg-encoder`. Ce logiciel est basé en partie sur les travaux de l’Independent JPEG Group.
