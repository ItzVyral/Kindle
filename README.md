<p align="center">
  <img src="assets/logo/kindle-256.png" width="96" alt="Kindle">
</p>

<h1 align="center">Kindle</h1>

<p align="center">
  Lecteur vidéo et visionneuse photo natifs, 100 % Rust, rendus par le GPU.<br>
  Application sœur de <a href="https://github.com/ItzVyral/rustyfiles">rustyfiles</a>.
</p>

<p align="center">
  <img src="docs/screenshots/accueil.png" width="820" alt="Accueil de Kindle">
</p>

## Points forts

- **Interface GPU native** avec [iced](https://iced.rs) (wgpu : DirectX 12 / Vulkan / Metal), sans webview.
- **Démarrage instantané** : fenêtre prête en quelques millisecondes, bibliothèque et cache ouverts en arrière-plan.
- **Photos** : zoom fluide à la molette ou au pincement ancré sous le curseur, panoramique inertiel, ajuster / 100 % / remplir, rotation, miroir, navigation dans le dossier aux flèches, pellicule, préchargement des voisines, diaporama, plein écran, comparaison côte à côte, panneau d'infos (EXIF, résolution, histogramme), copie dans le presse-papiers, fond d'écran, corbeille, retouche non destructive (recadrage, luminosité, contraste, saturation, export).
- **Formats image** : JPEG, PNG, WebP, GIF animé, BMP, TIFF, ICO, TGA, QOI, HDR, SVG (resvg), JPEG XL (jxl-oxide), RAW d'appareil (rawloader), HEIC/HEIF et AVIF via les codecs Windows (WIC). Orientation EXIF respectée.
- **Vidéo** (libmpv, décodage matériel) : sous-titres internes et externes (SRT/ASS), pistes audio, barre de lecture avec aperçus au survol, chapitres, vitesse 0,25× → 4×, boucle A-B, image par image, capture d'écran, reprise de la position, file de lecture, Picture-in-Picture toujours au premier plan, contrôles multimédia Windows (SMTC).
- **Système** : lecteur par défaut (associations par utilisateur), « Ouvrir avec », glisser-déposer, instance unique, démarrage avec Windows, accueil avec accès rapide (récents, favoris, dossiers), recherche, étiquettes de couleur.
- **Rien n'est activé sans votre accord** : la carte « Configuration rapide » propose chaque intégration, toutes réversibles dans les Paramètres.
- **Thème éditable** : `kindle.toml` (couleurs, rayons, polices) rechargé à chaud ; option verre dépoli « HyperGlass ».
- **Barre de titre intégrée** qui conserve les Snap Layouts de Windows 11.

## Captures

| Visionneuse photo | Bibliothèque |
|---|---|
| ![Visionneuse photo](docs/screenshots/visionneuse.png) | ![Bibliothèque](docs/screenshots/bibliotheque.png) |

## Architecture

Le dépôt est un workspace Cargo de trois crates et d'un outil de développement :

```mermaid
flowchart LR
    subgraph app["kindle-app — binaire kindle.exe"]
        A["app.rs<br/>état, boucle iced multi-fenêtres"]
        S["screens/<br/>accueil · bibliothèque · photo · vidéo · PiP · paramètres"]
        C["chrome.rs · tabs.rs<br/>barre de titre, onglets, barre latérale"]
        J["jobs.rs · thumbs.rs · bus.rs<br/>travaux asynchrones"]
        P["platform/<br/>Win32 : DWM, Snap, registre, SMTC"]
        I["ipc.rs<br/>instance unique"]
    end
    subgraph ui["kindle-ui"]
        T["theme · style · icônes · anim"]
        W["widgets GPU<br/>MediaCanvas (WGSL), SeekBar, Toggle, Histogramme"]
    end
    subgraph core["kindle-core"]
        D["decode/<br/>raster · SVG · JXL · RAW · WIC"]
        TH["thumbs.rs<br/>cache SQLite sur disque"]
        L["library.rs<br/>SQLite : médias, récents, favoris, étiquettes"]
        F["folder.rs<br/>navigation dans un dossier"]
        V["video/<br/>libmpv chargée dynamiquement"]
        X["exif · histogram · edit · settings · theme"]
    end
    A --> S --> W
    S --> C
    A --> J --> core
    A --> P
    A --> I
    W --> T
    ui --> core
```

| Crate | Rôle |
|---|---|
| `kindle-core` | Tout ce qui ne dessine pas : décodage d'images, cache de miniatures SQLite, bibliothèque, navigation de dossier, EXIF, histogramme, retouche, réglages et thème TOML, lecteur libmpv. Testé indépendamment de l'interface. |
| `kindle-ui` | Système de design : palette et jetons du thème, styles iced, icônes SVG embarquées, animations, et widgets GPU sur mesure (`MediaCanvas` affiche photos et vidéo dans une texture wgpu avec zoom, panoramique, recadrage et réglages en shader). |
| `kindle-app` | L'application : fenêtres, écrans, raccourcis, intégration Windows. |
| `xtask` | Génération de l'icône multi-résolution et packaging. |

Aucun décodage ni accès disque ne s'exécute sur le fil de l'interface : les travaux passent par des tâches tokio bloquantes et un bus de messages, si bien que l'interface reste à la fréquence de l'écran.

## Compiler et lancer

Prérequis : Rust stable récent (`rustup`), et sous Windows les outils de compilation MSVC.

```powershell
cargo run --release
```

Options de ligne de commande :

| Option | Effet |
|---|---|
| `kindle <fichiers…>` | ouvre des photos, vidéos ou dossiers |
| `--library <dossier>` | ajoute le dossier à la bibliothèque et l'affiche |
| `--new-instance` | ignore l'instance déjà ouverte |
| `--background` | démarrage avec Windows, fenêtre cachée |
| `--from rustyfiles` | ouverture depuis rustyfiles |

### Vidéo : libmpv

La lecture vidéo utilise libmpv, chargée au démarrage de la lecture. L'installeur la fournit déjà. Pour compiler vous-même, placez `libmpv-2.dll` (build « mpv-dev » x86_64, par exemple celle de shinchiro) :

- à côté de `kindle.exe`, ou
- dans `vendor/mpv/` (pris en compte par `cargo run` et par le packaging), ou
- n'importe où, en indiquant son chemin dans la variable `KINDLE_LIBMPV`.

Pour obtenir une vidéo de test (mire, bip et sous-titres) sans autre outil : `cargo run -p kindle-core --example sample_video -- mire.mkv`.

Sans libmpv, Kindle fonctionne normalement pour les photos et affiche un message clair à l'ouverture d'une vidéo.

### HEIC / AVIF

Ces formats passent par les codecs de Windows : installez « Extensions d'image HEIF » et « Extension AV1 » depuis le Microsoft Store si nécessaire.

## Tests

```powershell
cargo test --workspace
```

Les tests couvrent notamment le cache de miniatures (invalidation sur modification, éviction, persistance), la navigation dans un dossier (tri naturel, filtres, suivi des ajouts et suppressions), la bibliothèque, l'EXIF, la retouche et le thème.

## Installeur

Téléchargez `Kindle_<version>_x64-setup.exe` depuis les [releases](https://github.com/ItzVyral/Kindle/releases) (installation par utilisateur, sans droits administrateur).

Pour le construire : `cargo install cargo-packager` puis `cargo packager -p kindle-app --release`.

Variante MSI (WiX Toolset 3) :

```powershell
cargo run -p xtask -- dist
```

Produit `target/dist/Kindle/` (version portable) et, si [WiX Toolset 3](https://wixtoolset.org/docs/wix3/) est installé, `target/dist/Kindle-<version>-x64.msi`. L'installeur est par utilisateur (aucun droit administrateur), ajoute un raccourci au menu Démarrer et embarque `libmpv-2.dll` si elle est trouvée. `cargo wix -p kindle-app` fonctionne aussi.

Pour régénérer l'icône (`assets/logo/kindle.ico`, 16 → 256 px) depuis le SVG :

```powershell
cargo run -p xtask -- icons
```

## Raccourcis principaux

| Touche | Action |
|---|---|
| `Ctrl+O` | ouvrir des fichiers |
| `Ctrl+W` / `Ctrl+Tab` | fermer / changer d'onglet |
| `F11` ou `F` | plein écran |
| `←` `→` | photo précédente / suivante, ou ±5 s en vidéo |
| `Espace` / `K` | lecture / pause |
| `J` / `L` | −10 s / +10 s |
| `M` | couper le son |
| `,` `.` | image par image |
| `+` `−` `0` `1` | zoom avant / arrière / ajuster / 100 % |
| `R` | rotation |

La liste complète est dans **Paramètres → Raccourcis**.

## Licence

[PolyForm Noncommercial 1.0.0](LICENSE.md) — © ItzVyral.
