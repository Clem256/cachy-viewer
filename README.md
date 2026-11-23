# cachy-viewer

Visionneuse d'images **ultra-légère** pour Linux (CachyOS), dans l'esprit de qView, écrite en Rust.

- Ouvre une image ; **← / →** passent à l'image précédente / suivante du même dossier
- Double-clic sur une image dans le gestionnaire de fichiers → elle s'ouvre dedans (voir *Installation*)
- ~3,5 Mo de binaire, ~40 Mo de RAM, **aucun GPU utilisé** (rendu logiciel) : tes modèles IA gardent toute la VRAM
- X11 et Wayland

## Utilisation

```
cachy-viewer image.jpg      # ouvre l'image, navigue dans son dossier
cachy-viewer ~/Images       # ouvre la 1re image du dossier
```

Tu peux aussi glisser-déposer un fichier sur la fenêtre.

| Action | Touche / souris |
|---|---|
| Image suivante / précédente | `→` `←` (aussi `Espace`/`Retour arrière`, `PgDn`/`PgUp`, boutons latéraux de la souris) |
| Première / dernière image | `Début` / `Fin` |
| Zoom | molette (autour du curseur), `+` / `-`, `↑` / `↓` |
| Taille réelle (100 %) / ajuster à la fenêtre | `1` / `0` |
| Déplacer l'image zoomée | clic gauche maintenu + glisser |
| Plein écran | `F`, `F11`, `Entrée` ou double-clic |
| Quitter | `Échap` (sort d'abord du plein écran) ou `Q` |

Formats : PNG, JPEG (rotation EXIF appliquée), GIF (1re image), BMP, WebP, ICO, TIFF.
Le tri est « naturel » (`img2` avant `img10`) et la navigation boucle. Le dossier est relu quand la fenêtre reprend le focus.

## Installation

```
./install.sh
```

Compile en release, copie le binaire dans `~/.local/bin`, installe le `.desktop` et déclare cachy-viewer
visionneuse par défaut des types d'images (`xdg-mime`). C'est ce qui fait que le **double-clic** sur une image l'ouvre.
(`~/.local/bin` doit être dans le `PATH`.)

À la main : `cargo build --release`, puis copier `packaging/cachy-viewer.desktop` dans `~/.local/share/applications/`.

## Choix techniques (pour rester léger)

- `winit` (fenêtre) + `softbuffer` (affichage CPU) : pas d'OpenGL/Vulkan, pas de lib C à lier
- `image` avec uniquement les décodeurs utiles, tous en Rust pur
- décodage dans un thread à part ; seules l'image courante et ses deux voisines sont gardées en mémoire
  (une voisine > 25 Mo sur disque n'est pas préchargée)
- réduction par mipmaps + interpolation bilinéaire (qualité correcte au dézoom, ~zéro CPU au repos)

## Développement

```
cargo test
cargo run --release -- chemin/vers/image.png
```

## Licence

MIT, voir `LICENSE`.
