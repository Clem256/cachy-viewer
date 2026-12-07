set -euo pipefail
cd "$(dirname "$0")"

if ! command -v cargo >/dev/null; then
  echo "cargo introuvable. Installe Rust :  sudo pacman -S --needed base-devel rustup && rustup default stable" >&2
  exit 1
fi
if ! command -v xdg-mime >/dev/null; then
  echo "xdg-mime introuvable. Installe xdg-utils :  sudo pacman -S xdg-utils" >&2
  exit 1
fi

cargo build --release
install -Dm755 target/release/cachy-viewer "$HOME/.local/bin/cachy-viewer"
install -Dm644 packaging/cachy-viewer.png "$HOME/.local/share/icons/hicolor/256x256/apps/cachy-viewer.png"
install -Dm644 packaging/cachy-viewer.desktop "$HOME/.local/share/applications/cachy-viewer.desktop"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true

for m in image/png image/jpeg image/gif image/bmp image/webp image/x-icon image/vnd.microsoft.icon image/tiff; do
  xdg-mime default cachy-viewer.desktop "$m"
done

echo "Installé dans ~/.local/bin/cachy-viewer"
case ":$PATH:" in
  *":$HOME/.local/bin:"*) ;;
  *) echo "Attention : ~/.local/bin n'est pas dans ton PATH (le .desktop appelle 'cachy-viewer')." ;;
esac
if ! command -v wl-copy >/dev/null && ! command -v xclip >/dev/null; then
  echo "Pour la copie (Ctrl+C) :  sudo pacman -S wl-clipboard xclip"
fi
echo "Test : xdg-mime query default image/png   (doit répondre cachy-viewer.desktop)"
