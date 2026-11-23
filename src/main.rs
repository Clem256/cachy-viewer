//! cachy-viewer : visionneuse d'images ultra-légère (équivalent qView) pour Linux.
//!
//! - `cachy-viewer image.jpg` ouvre l'image ; ← / → parcourent les images du même dossier
//! - rendu CPU (softbuffer), décodage dans un thread, préchargement des voisines seulement

mod files;
mod loader;
mod render;

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::exit;
use std::rc::Rc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use loader::{Image, Loader};
use render::{View, BG_U32};

/// Au-delà de cette taille de fichier, on ne précharge pas les voisines (économie de RAM).
const PRELOAD_MAX_BYTES: u64 = 25 * 1024 * 1024;
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

enum UserEvent {
    Loaded(PathBuf, Result<Image, String>),
}

struct App {
    loader: Loader,
    dir: PathBuf,
    files: Vec<PathBuf>,
    idx: usize,
    forward: bool,

    cache: HashMap<PathBuf, Rc<Image>>,
    shown: Option<Rc<Image>>,
    error: Option<String>,
    loading: bool,
    sized: bool,

    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    size: (usize, usize),
    view: View,

    cursor: (f32, f32),
    dragging: bool,
    last_click: Option<(Instant, (f32, f32))>,
}

impl App {
    fn new(loader: Loader, path: &Path) -> App {
        let mut app = App {
            loader,
            dir: PathBuf::new(),
            files: Vec::new(),
            idx: 0,
            forward: true,
            cache: HashMap::new(),
            shown: None,
            error: None,
            loading: false,
            sized: false,
            window: None,
            surface: None,
            size: (0, 0),
            view: View::default(),
            cursor: (0.0, 0.0),
            dragging: false,
            last_click: None,
        };
        app.set_target(path);
        app
    }

    /// Construit la liste du dossier pour `path` (fichier ou dossier). Faux si rien d'affichable.
    fn set_target(&mut self, path: &Path) -> bool {
        let (dir, current) = if path.is_dir() {
            (path.to_path_buf(), None)
        } else {
            (path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")), Some(path.to_path_buf()))
        };
        let mut list = files::list_images(&dir);
        if let Some(c) = &current {
            if !list.contains(c) {
                list.push(c.clone()); // fichier à extension inhabituelle : on tente quand même
                files::sort_paths(&mut list);
            }
        }
        if list.is_empty() {
            return false;
        }
        self.idx = current.and_then(|c| list.iter().position(|p| *p == c)).unwrap_or(0);
        self.files = list;
        self.dir = dir;
        true
    }

    fn current(&self) -> &Path {
        &self.files[self.idx]
    }

    fn navigate(&mut self, delta: isize) {
        let n = self.files.len() as isize;
        if n <= 1 {
            return;
        }
        self.idx = (self.idx as isize + delta).rem_euclid(n) as usize;
        self.forward = delta > 0;
        self.show_current();
    }

    fn go_to(&mut self, idx: usize) {
        if idx != self.idx && idx < self.files.len() {
            self.forward = idx > self.idx;
            self.idx = idx;
            self.show_current();
        }
    }

    /// Affiche l'image courante (cache) ou lance son chargement ; met à jour le préchargement.
    fn show_current(&mut self) {
        let path = self.current().to_path_buf();
        if let Some(img) = self.cache.get(&path).cloned() {
            self.loading = false;
            self.set_image(img);
        } else {
            self.loading = true;
            self.update_title();
        }
        self.schedule();
    }

    /// Courante + voisine dans le sens de déplacement + voisine opposée ; le reste est libéré.
    fn schedule(&mut self) {
        let n = self.files.len();
        let step = if self.forward { 1 } else { n - 1 };
        let back = if self.forward { n - 1 } else { 1 };
        let mut wanted = vec![self.idx];
        for off in [step, back] {
            let i = (self.idx + off) % n;
            if !wanted.contains(&i) {
                wanted.push(i);
            }
        }
        let wanted: Vec<PathBuf> = wanted.into_iter().map(|i| self.files[i].clone()).collect();
        self.cache.retain(|p, _| wanted.contains(p));

        let queue: Vec<PathBuf> = wanted
            .iter()
            .enumerate()
            .filter(|(i, p)| !self.cache.contains_key(*p) && (*i == 0 || small_enough(p)))
            .map(|(_, p)| p.clone())
            .collect();
        self.loader.request(queue);
    }

    fn on_loaded(&mut self, path: PathBuf, res: Result<Image, String>) {
        let is_current = path == self.current();
        match res {
            Ok(img) => {
                let img = Rc::new(img);
                if is_current {
                    self.loading = false;
                    self.cache.insert(path, img.clone());
                    self.set_image(img);
                } else if self.is_wanted(&path) {
                    self.cache.insert(path, img);
                }
            }
            Err(e) => {
                if is_current {
                    self.loading = false;
                    self.error = Some(e);
                    self.shown = None;
                    self.reveal_window();
                    self.update_title();
                    self.redraw();
                }
            }
        }
    }

    fn is_wanted(&self, path: &Path) -> bool {
        let n = self.files.len();
        [0, 1, n - 1].iter().any(|off| self.files[(self.idx + off) % n] == path)
    }

    fn set_image(&mut self, img: Rc<Image>) {
        self.error = None;
        self.shown = Some(img.clone());
        if !self.sized {
            self.sized = true;
            if let Some(w) = &self.window {
                if w.fullscreen().is_none() {
                    let m = w.current_monitor().map(|m| m.size()).unwrap_or(PhysicalSize::new(1920, 1080));
                    let fit = |v: usize, max: u32| ((v as u32).max(240)).min((max as f32 * 0.9) as u32);
                    let want = PhysicalSize::new(fit(img.width(), m.width), fit(img.height(), m.height));
                    if let Some(s) = w.request_inner_size(want) {
                        self.size = (s.width as usize, s.height as usize);
                    }
                }
            }
        }
        self.reveal_window();
        self.view.fit_to(img.width(), img.height(), self.size.0, self.size.1);
        self.update_title();
        self.redraw();
    }

    fn reveal_window(&self) {
        if let Some(w) = &self.window {
            if !w.is_visible().unwrap_or(true) {
                w.set_visible(true);
            }
        }
    }

    /// Relit le dossier (nouveaux fichiers / fichiers supprimés) sans changer d'image si possible.
    fn refresh_list(&mut self) {
        if self.files.is_empty() {
            return;
        }
        let cur = self.current().to_path_buf();
        let mut list = files::list_images(&self.dir);
        if !list.contains(&cur) && cur.exists() {
            list.push(cur.clone());
            files::sort_paths(&mut list);
        }
        if list == self.files {
            return;
        }
        if list.is_empty() {
            exit(0);
        }
        let old_idx = self.idx;
        self.files = list;
        match self.files.iter().position(|p| *p == cur) {
            Some(i) => {
                self.idx = i;
                self.schedule();
                self.update_title();
            }
            None => {
                self.idx = old_idx.min(self.files.len() - 1);
                self.show_current();
            }
        }
    }

    fn open_path(&mut self, path: &Path) {
        let Ok(path) = std::fs::canonicalize(path) else { return };
        if self.set_target(&path) {
            self.cache.clear();
            self.forward = true;
            self.show_current();
        }
    }

    fn update_title(&self) {
        let Some(w) = &self.window else { return };
        let name = self.current().file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let pos = format!("{}/{}", self.idx + 1, self.files.len());
        let title = if let Some(e) = &self.error {
            format!("{name} — {pos} — erreur : {e}")
        } else if let Some(img) = &self.shown {
            let pct = (self.view.zoom * 100.0).round();
            let load = if self.loading { " …" } else { "" };
            format!("{name} — {pos} — {}×{} — {pct}%{load}", img.width(), img.height())
        } else {
            format!("{name} — {pos} …")
        };
        w.set_title(&title);
    }

    fn redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn draw(&mut self) {
        let (w, h) = self.size;
        let (Some(nw), Some(nh)) = (NonZeroU32::new(w as u32), NonZeroU32::new(h as u32)) else { return };
        let Some(surface) = self.surface.as_mut() else { return };
        if surface.resize(nw, nh).is_err() {
            return;
        }
        let Ok(mut buf) = surface.buffer_mut() else { return };
        match &self.shown {
            Some(img) => render::render(img, &self.view, &mut buf, w, h),
            None => buf.fill(BG_U32),
        }
        let _ = buf.present();
    }

    fn zoom(&mut self, factor: f32, at: (f32, f32)) {
        let Some(img) = &self.shown else { return };
        let (w, h) = self.size;
        self.view.zoom_at(factor, at.0, at.1, img.width(), img.height(), w, h);
        self.update_title();
        self.redraw();
    }

    fn zoom_center(&mut self, factor: f32) {
        let c = (self.size.0 as f32 / 2.0, self.size.1 as f32 / 2.0);
        self.zoom(factor, c);
    }

    fn actual_size(&mut self) {
        let Some(img) = &self.shown else { return };
        let (w, h) = self.size;
        let c = (w as f32 / 2.0, h as f32 / 2.0);
        self.view.set_zoom_at(1.0, c.0, c.1, img.width(), img.height(), w, h);
        self.update_title();
        self.redraw();
    }

    fn fit(&mut self) {
        let Some(img) = &self.shown else { return };
        self.view.fit_to(img.width(), img.height(), self.size.0, self.size.1);
        self.update_title();
        self.redraw();
    }

    fn toggle_fullscreen(&self) {
        if let Some(w) = &self.window {
            let fs = if w.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) };
            w.set_fullscreen(fs);
        }
    }
}

fn small_enough(p: &Path) -> bool {
    std::fs::metadata(p).map(|m| m.len() <= PRELOAD_MAX_BYTES).unwrap_or(false)
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes()
            .with_title("Cachy Viewer")
            .with_inner_size(LogicalSize::new(1000.0, 700.0))
            .with_min_inner_size(LogicalSize::new(200.0, 150.0))
            .with_visible(false); // affichée dès que la 1re image est prête : pas de flash noir
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use winit::platform::{wayland::WindowAttributesExtWayland, x11::WindowAttributesExtX11};
            attrs = WindowAttributesExtWayland::with_name(attrs, "cachy-viewer", "cachy-viewer");
            attrs = WindowAttributesExtX11::with_name(attrs, "cachy-viewer", "cachy-viewer");
        }
        let window = match el.create_window(attrs) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                eprintln!("Impossible de créer la fenêtre : {e}");
                exit(1);
            }
        };
        let ctx = softbuffer::Context::new(window.clone()).expect("contexte softbuffer");
        self.surface = Some(softbuffer::Surface::new(&ctx, window.clone()).expect("surface softbuffer"));
        let s = window.inner_size();
        self.size = (s.width as usize, s.height as usize);
        self.window = Some(window);
        self.show_current();
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, ev: UserEvent) {
        match ev {
            UserEvent::Loaded(path, res) => self.on_loaded(path, res),
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                self.size = (s.width as usize, s.height as usize);
                if let Some(img) = &self.shown {
                    let (iw, ih, (w, h)) = (img.width(), img.height(), self.size);
                    if self.view.fit {
                        self.view.fit_to(iw, ih, w, h);
                    } else {
                        self.view.clamp(iw, ih, w, h);
                    }
                    self.update_title();
                }
                self.redraw();
            }
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::Focused(true) => self.refresh_list(),
            WindowEvent::DroppedFile(p) => self.open_path(&p),
            WindowEvent::CursorMoved { position, .. } => {
                let new = (position.x as f32, position.y as f32);
                if self.dragging {
                    if let Some(img) = &self.shown {
                        let (w, h) = self.size;
                        self.view.pan(new.0 - self.cursor.0, new.1 - self.cursor.1, img.width(), img.height(), w, h);
                        self.redraw();
                    }
                }
                self.cursor = new;
            }
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Left, ElementState::Pressed) => {
                    self.dragging = true;
                    let now = Instant::now();
                    let dbl = self.last_click.map_or(false, |(t, p)| {
                        now.duration_since(t) < DOUBLE_CLICK
                            && (p.0 - self.cursor.0).abs() < 6.0
                            && (p.1 - self.cursor.1).abs() < 6.0
                    });
                    if dbl {
                        self.last_click = None;
                        self.toggle_fullscreen();
                    } else {
                        self.last_click = Some((now, self.cursor));
                    }
                }
                (MouseButton::Left, ElementState::Released) => self.dragging = false,
                (MouseButton::Back, ElementState::Pressed) => self.navigate(-1),
                (MouseButton::Forward, ElementState::Pressed) => self.navigate(1),
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0,
                };
                if steps != 0.0 {
                    self.zoom(1.15f32.powf(steps), self.cursor);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                // Touches physiques d'abord : 0 et 1 marchent sans Maj sur AZERTY
                if let PhysicalKey::Code(code) = event.physical_key {
                    match code {
                        KeyCode::Digit0 | KeyCode::Numpad0 => return self.fit(),
                        KeyCode::Digit1 | KeyCode::Numpad1 => return self.actual_size(),
                        _ => {}
                    }
                }
                match &event.logical_key {
                    Key::Named(NamedKey::ArrowRight | NamedKey::PageDown | NamedKey::Space) => self.navigate(1),
                    Key::Named(NamedKey::ArrowLeft | NamedKey::PageUp | NamedKey::Backspace) => self.navigate(-1),
                    Key::Named(NamedKey::Home) => self.go_to(0),
                    Key::Named(NamedKey::End) => self.go_to(self.files.len() - 1),
                    Key::Named(NamedKey::ArrowUp) => self.zoom_center(1.25),
                    Key::Named(NamedKey::ArrowDown) => self.zoom_center(0.8),
                    Key::Named(NamedKey::F11 | NamedKey::Enter) => self.toggle_fullscreen(),
                    Key::Named(NamedKey::Escape) => {
                        if self.window.as_ref().is_some_and(|w| w.fullscreen().is_some()) {
                            self.toggle_fullscreen();
                        } else {
                            el.exit();
                        }
                    }
                    Key::Character(c) => match c.to_lowercase().as_str() {
                        "f" => self.toggle_fullscreen(),
                        "q" => el.exit(),
                        "+" | "=" => self.zoom_center(1.25),
                        "-" => self.zoom_center(0.8),
                        _ => {}
                    },
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn main() {
    let Some(arg) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("Usage : cachy-viewer <image | dossier>");
        exit(2);
    };
    let path = match std::fs::canonicalize(&arg) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Fichier introuvable : {} ({e})", arg.display());
            exit(1);
        }
    };

    let event_loop = EventLoop::<UserEvent>::with_user_event().build().expect("boucle d'événements");
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy: EventLoopProxy<UserEvent> = event_loop.create_proxy();
    let loader = Loader::new(Box::new(move |p, r| {
        let _ = proxy.send_event(UserEvent::Loaded(p, r));
    }));

    let mut app = App::new(loader, &path);
    if app.files.is_empty() {
        eprintln!("Aucune image trouvée pour : {}", path.display());
        exit(1);
    }
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("Erreur : {e}");
        exit(1);
    }
}
