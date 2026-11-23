#!/usr/bin/env bash
# Installe cachy-viewer pour l'utilisateur courant et le définit comme visionneuse d'images par défaut
# (=> double-clic sur une image dans Dolphin / Nautilus / Thunar / etc. l'ouvre dedans).
set -euo pipefail
cd "$(dirname "$0")"

cargo build --release
install -Dm755 target/release/cachy-viewer "$HOME/.local/bin/cachy-viewer"
install -Dm644 packaging/cachy-viewer.desktop "$HOME/.local/share/applications/cachy-viewer.desktop"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true

for m in image/png image/jpeg image/gif image/bmp image/webp image/x-icon image/vnd.microsoft.icon image/tiff; do
  xdg-mime default cachy-viewer.desktop "$m"
done

echo "OK. Vérifie que ~/.local/bin est dans ton PATH (le .desktop appelle 'cachy-viewer')."
