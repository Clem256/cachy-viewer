# cachy-viewer

Ultra-light image viewer skeleton for CachyOS / Linux. Minimal repository to start implementing a tiny native image viewer in Rust (no real code yet).

Features (planned)
- Minimal, black window focused on the image
- Native Rust binary (Raylib for rendering)
- .desktop integration with %f and common image MIME types

Quick start

1. Clone the repo:

   git clone https://github.com/Clem256/cachy-viewer.git

2. Add your Rust source (e.g. `src/main.rs`) and implement the viewer. A minimal Cargo manifest is included.

3. Build (once you add source):

   cargo build --release


4. Test

cargo run -- path

Installing the .desktop file locally

- Copy the provided desktop file to your local applications folder:

  cp packaging/cachy-viewer.desktop ~/.local/share/applications/

- Update the desktop database (optional, may require desktop-file-utils):

  update-desktop-database ~/.local/share/applications

License

This project is released under the MIT license. See LICENSE for details.
