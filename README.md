# cachy-viewer

Visionneuse d'images **ultra-légère** pour Linux (CachyOS / Arch), dans l'esprit de qView, écrite en Rust.

- **← / →** : image précédente / suivante du même dossier
- **Double-clic** sur une image dans le gestionnaire de fichiers : elle s'ouvre dans cachy-viewer
- **Diaporama** avec délai réglable et **ordre aléatoire** (sans répétition)
- **Menu clic droit** (image aléatoire, diaporama, délai, infos, copier…)
- **Infos / prompt** des images IA (ComfyUI, Stable Diffusion WebUI / Forge) lus dans les PNG
- **Copie** de l'image ou de son chemin dans le presse-papier
- ~3,5 Mo de binaire, ~40 Mo de RAM, **aucun GPU utilisé** (rendu logiciel) : tes modèles IA gardent toute la VRAM
- X11 et Wayland

---

## 1. Ce qu'il faut installer (Arch / CachyOS)

### Pour compiler

```bash
sudo pacman -S --needed base-devel rustup
rustup default stable
```

- `base-devel` : fournit `gcc` / `make`, nécessaires à Rust pour lier le binaire
- `rustup` : installe `cargo` et `rustc`

### Pour que tout fonctionne à l'exécution

```bash
sudo pacman -S --needed wl-clipboard xclip xdg-utils desktop-file-utils
```

| Paquet | Pourquoi | Obligatoire ? |
|---|---|---|
| `wl-clipboard` | copier avec `Ctrl+C` sous **Wayland** | seulement pour la copie (Wayland) |
| `xclip` | copier avec `Ctrl+C` sous **X11** | seulement pour la copie (X11) |
| `xdg-utils` | `xdg-mime` / `xdg-open` : associer les images à l'app (double-clic) | oui pour le double-clic |
| `desktop-file-utils` | `update-desktop-database`, `desktop-file-validate` | recommandé |

Pas besoin d'installer de bibliothèque graphique : un bureau KDE / GNOME / Hyprland / etc. fournit déjà
Wayland ou X11 et `libxkbcommon`, que l'app charge à l'exécution.
Pas de GPU, d'OpenGL, de Vulkan ni de CUDA requis.

Pas sûr de ta session ? `echo $XDG_SESSION_TYPE` répond `wayland` ou `x11`.

---

## 2. Installation

```bash
git clone https://github.com/Clem256/cachy-viewer.git   # ou ton dossier du projet
cd cachy-viewer
./install.sh
```

Le script :
1. compile en release (`cargo build --release`)
2. copie le binaire dans `~/.local/bin/cachy-viewer`
3. installe `~/.local/share/applications/cachy-viewer.desktop`
4. déclare cachy-viewer visionneuse **par défaut** des types d'images (PNG, JPEG, GIF, BMP, WebP, ICO, TIFF) via `xdg-mime`

`~/.local/bin` doit être dans ton `PATH` (c'est le cas par défaut sur CachyOS).
Si besoin avec fish : `fish_add_path ~/.local/bin`.

### Vérifier

```bash
which cachy-viewer                      # -> ~/.local/bin/cachy-viewer
xdg-mime query default image/png        # -> cachy-viewer.desktop
xdg-mime query default image/jpeg       # -> cachy-viewer.desktop
xdg-open ~/Images/une_image.jpg         # doit ouvrir cachy-viewer (comme le double-clic)
```

### Mettre à jour

Remplace les sources puis relance `./install.sh` (ferme d'abord les fenêtres ouvertes).

### Désinstaller

```bash
rm ~/.local/bin/cachy-viewer ~/.local/share/applications/cachy-viewer.desktop
update-desktop-database ~/.local/share/applications
```

### Dépannage : ça ouvre encore le navigateur

- `grep image/ ~/.config/mimeapps.list` : une ligne `image/png=firefox.desktop;` dans `[Default Applications]` prend le dessus.
  Supprime-la ou remplace-la par `cachy-viewer.desktop`.
- `desktop-file-validate ~/.local/share/applications/cachy-viewer.desktop` puis `update-desktop-database ~/.local/share/applications`.
- Si `xdg-open` marche mais pas le double-clic : dans ton gestionnaire de fichiers, *Ouvrir avec → Cachy Viewer → toujours*.
- Déconnecte-toi / reconnecte-toi pour que le cache soit relu.

---

## 3. Utilisation

```bash
cachy-viewer image.jpg                 # ouvre l'image, navigue dans son dossier
cachy-viewer ~/Images                  # ouvre la 1re image du dossier
cachy-viewer -s -i 3 -r ~/Images       # diaporama, 3 s entre les images, ordre aléatoire
```

| Option | Effet |
|---|---|
| `-s`, `--slideshow` | démarre directement en diaporama |
| `-i`, `--interval SECS` | délai entre deux images (défaut 5, minimum 0.5) |
| `-r`, `--random` | ordre aléatoire pour le diaporama |
| `-h`, `--help` | aide |

Tu peux aussi glisser-déposer un fichier sur la fenêtre.

### Raccourcis et souris

| Action | Touche / souris |
|---|---|
| Image suivante / précédente | `→` `←` (aussi `Espace` / `Retour arrière`, `PgDn` / `PgUp`, boutons latéraux de la souris) |
| Première / dernière image | `Début` / `Fin` |
| Zoom | molette (autour du curseur), `+` / `-`, `↑` / `↓` |
| Taille réelle (100 %) / ajuster à la fenêtre | `1` / `0` |
| Déplacer l'image zoomée | clic gauche maintenu + glisser |
| Plein écran | `F`, `F11`, `Entrée` ou double-clic |
| **Menu contextuel** | **clic droit** |
| Diaporama : démarrer / arrêter | `S` ou `P` |
| Diaporama : ordre aléatoire on / off | `R` |
| Diaporama : délai −/+ (1, 2, 3, 5, 10, 15, 30, 60, 300 s) | `Ctrl+←` / `Ctrl+→` (ou saisie libre dans le menu clic droit) |
| Panneau d'infos (nom, poids, prompt / seed du PNG) | `I` |
| Copier le texte des métadonnées (prompt, seed…) | `M` |
| Copier l'image | `Ctrl+C` |
| Copier le chemin du fichier | `Ctrl+Maj+C` |
| Quitter | `Échap` (sort d'abord du plein écran / ferme le menu) ou `Q` |

### Menu clic droit

Image aléatoire · **Diaporama** (interrupteur) · **Ordre aléatoire** (interrupteur) · **Délai** (champ à modifier) ·
Infos / prompt · Copier l'image · Plein écran · Quitter. Les raccourcis clavier sont rappelés à droite de chaque ligne.

- Les interrupteurs et le délai laissent le menu ouvert : tu peux régler le diaporama d'un coup, puis cliquer à côté pour fermer.
- **Régler le délai à la main** : clique sur la case « Délai », tape la durée (`2`, `0,5`, `1,5`, `30`…), puis `Entrée`.
  `Échap` annule. Valeurs acceptées : de 0,5 à 3600 secondes. La virgule et le point marchent, ainsi que le pavé numérique.
- Le menu se ferme avec `Échap`, un clic ailleurs, la molette ou une touche.

### Diaporama et ordre aléatoire

- Le délai se compte à partir du moment où l'image est réellement affichée, et repart à zéro quand tu navigues à la main.
- En mode aléatoire, une image déjà vue ne revient **pas** avant que toutes les autres soient passées (série), puis une nouvelle série commence.
  Jamais deux fois la même image d'affilée.
- Si le dossier change pendant le diaporama (fichier ajouté / supprimé, détecté au retour du focus), la liste des images « déjà vues » est réinitialisée.
- Sans mode aléatoire, le diaporama suit l'ordre du dossier et reboucle.

### Infos et métadonnées des images IA (`I`)

Lit les métadonnées texte des **PNG** :
- **Stable Diffusion WebUI / Forge** : le texte `parameters` (prompt, negative prompt, steps, seed, modèle…) s'affiche tel quel.
- **ComfyUI** : le prompt, la seed, le modèle, le sampler, le scheduler, les steps, le cfg… sont extraits du graphe. Le `workflow` complet n'est pas affiché.
- `M` copie tout ce texte dans le presse-papier. Si le panneau est trop long pour la fenêtre, il est coupé : utilise `M`.
- Les JPEG / WebP ne sont pas lus pour l'instant.

### Presse-papier

`Ctrl+C` copie l'image : un PNG est envoyé tel quel, un autre format est réencodé en PNG pour que toutes les applis puissent le coller.
Nécessite `wl-clipboard` (Wayland) ou `xclip` (X11), voir plus haut. Sinon un message dans le titre de la fenêtre te dit quoi installer.

### Plein écran

Le curseur se masque après 2 s sans mouvement et revient dès que tu bouges la souris.

### Formats et tri

PNG, JPEG (rotation EXIF appliquée), GIF (1re image seulement), BMP, WebP, ICO, TIFF.
Le tri est « naturel » (`img2` avant `img10`, insensible à la casse) et la navigation boucle.
Le dossier est relu quand la fenêtre reprend le focus.

---

## 4. Choix techniques (pour rester léger)

- `winit` (fenêtre) + `softbuffer` (affichage CPU) : pas d'OpenGL / Vulkan, pas de bibliothèque C à lier
- `image` avec uniquement les décodeurs utiles, tous en Rust pur
- décodage dans un thread à part ; seules l'image courante et ses deux voisines sont gardées en mémoire
  (une voisine de plus de 25 Mo sur disque n'est pas préchargée)
- réduction par mipmaps + interpolation bilinéaire (bonne qualité au dézoom, CPU quasi nul au repos)
- menu et panneau d'infos dessinés à la main (coins arrondis, ombre, texte lissé) avec la police Inter embarquée (`ab_glyph`, sous-ensemble Latin de ~45 Ko, licence OFL dans `assets/`), sans toolkit graphique
- presse-papier via `wl-copy` / `xclip` : un presse-papier Linux doit rester servi par un processus qui survit à la fenêtre

Structure : `src/main.rs` (fenêtre, événements), `render.rs` (zoom / rendu), `loader.rs` (décodage),
`files.rs` (liste / tri), `meta.rs` (métadonnées PNG), `overlay.rs` (dessin du menu et du panneau), `clip.rs` (presse-papier),
`assets/` (police Inter et sa licence).

## 5. Développement

```bash
cargo test                                    # tests unitaires
cargo run --release -- chemin/vers/image.png
```

## Licence

MIT, voir `LICENSE`.
