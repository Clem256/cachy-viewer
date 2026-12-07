# cachy-viewer

An **ultra-lightweight** image viewer for Linux (CachyOS / Arch) inspired by qView and written in Rust.

- **Fast & Lightweight**: ~3.5 MB binary, ~40 MB RAM, **zero GPU usage** (pure CPU rendering — keeping 100% of your VRAM free for local AI models).
- **X11 & Wayland** native support with zero external GUI toolkit dependencies.
- **Slideshow**: Adjustable interval and true **shuffle mode** (no repeats until all images in the folder are shown).
- **AI Metadata Viewer**: Reads embedded PNG generation prompts and parameters from **ComfyUI** and **Stable Diffusion WebUI / Forge**.
- **Context Menu**: Right-click access to random image, slideshow toggles, interval input, metadata info, clipboard copy, and fullscreen.
- **Clipboard**: Copy image data (`Ctrl+C`) or file path (`Ctrl+Shift+C`).
- **Supported Formats**: PNG, JPEG (with EXIF auto-rotation), GIF (first frame), BMP, WebP, ICO, TIFF.

---

## 1. Prerequisites (Arch / CachyOS)

**Build dependencies:**
```bash
sudo pacman -S --needed base-devel rustup
rustup default stable
```

**Runtime dependencies:**
```bash
sudo pacman -S --needed wl-clipboard xclip xdg-utils desktop-file-utils
```
- `wl-clipboard` / `xclip`: Required for `Ctrl+C` image copying on Wayland / X11.
- `xdg-utils` & `desktop-file-utils`: Required to register `cachy-viewer` as your default image viewer.

---

## 2. Installation

```bash
git clone https://github.com/Clem256/cachy-viewer.git
cd cachy-viewer
./install.sh
```

The script compiles the release binary, installs it to `~/.local/bin/cachy-viewer` (along with the `.desktop` entry and icon), and registers it as the default handler for supported image formats via `xdg-mime`. *(Ensure `~/.local/bin` is in your `PATH`).*

### Uninstall

```bash
rm -f ~/.local/bin/cachy-viewer ~/.local/share/applications/cachy-viewer.desktop ~/.local/share/icons/hicolor/256x256/apps/cachy-viewer.png
update-desktop-database ~/.local/share/applications
```

### Troubleshooting
If double-clicking an image still opens your browser, check `~/.config/mimeapps.list` under `[Default Applications]` and remove or replace any overriding lines (e.g., `image/png=firefox.desktop;`) with `cachy-viewer.desktop`.

---

## 3. Usage

```bash
cachy-viewer image.jpg                 # Open an image and browse its directory
cachy-viewer ~/Pictures                # Open the first image in a directory
cachy-viewer -s -i 3 -r ~/Pictures     # Start slideshow: 3s interval, random order
```

| Flag | Description |
|---|---|
| `-s`, `--slideshow` | Start directly in slideshow mode |
| `-i`, `--interval SECS` | Delay between images in seconds (default: `5`, min: `0.5`) |
| `-r`, `--random` | Enable non-repeating random order for slideshow |
| `-h`, `--help` | Print help |

You can also drag and drop image files directly onto the window.

### Shortcuts & Controls

| Action | Shortcut / Mouse |
|---|---|
| Next / Previous image | `→` / `←`, `Space` / `Backspace`, `PgDn` / `PgUp`, Mouse side buttons |
| First / Last image | `Home` / `End` |
| Zoom in / out | Mouse wheel (cursor-centered), `+` / `-`, `↑` / `↓` |
| Actual size (100%) / Fit to window | `1` / `0` |
| Pan zoomed image | Left-click + drag |
| Toggle fullscreen | `F`, `F11`, `Enter`, or Double-click |
| **Context menu** | **Right-click** |
| Slideshow: Start / Pause | `S` or `P` |
| Slideshow: Toggle random order | `R` |
| Slideshow: Decrease / Increase delay | `Ctrl+←` / `Ctrl+→` (or type a custom value in the right-click menu) |
| Toggle AI metadata / info overlay | `I` |
| Copy metadata text (prompt, seed…) | `M` |
| Copy image to clipboard | `Ctrl+C` |
| Copy file path to clipboard | `Ctrl+Shift+C` |
| Exit fullscreen / Close menu / Quit | `Esc` or `Q` |

*Note: In the right-click menu, toggles and the custom delay input keep the menu open so you can configure the slideshow in one go. Press `Enter` to confirm a custom delay (0.5–3600s) and click outside to close.*

---

## 4. Architecture & Development

- **Stack**: `winit` + `softbuffer` (pure software framebuffer, no OpenGL/Vulkan/GTK/Qt overhead), pure-Rust `image` decoders, and custom anti-aliased UI rendering with an embedded Inter font subset (`ab_glyph`).
- **Memory**: Background decoding thread keeping only the current image and its immediate neighbors (< 25 MB) in RAM, using mipmaps and bilinear filtering for smooth zooming.

```bash
cargo test                                    # Run unit tests
cargo run --release -- path/to/image.png      # Build and run locally
```

## License

MIT — see `LICENSE`.