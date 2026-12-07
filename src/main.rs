//! cachy-viewer: ultra-lightweight image viewer (qView-inspired) for Linux.
//!
//! - `cachy-viewer image.jpg` opens an image; ← / → browse images in the same directory
//! - CPU rendering (softbuffer), background decoding thread, preloading only immediate neighbors

mod clip;
mod files;
mod loader;
mod meta;
mod overlay;
mod render;

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::exit;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use clip::Job;
use loader::{Image, Loader};
use render::{View, BG_U32};

/// Skip preloading neighbor files larger than this threshold to save RAM.
const PRELOAD_MAX_BYTES: u64 = 25 * 1024 * 1024;
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// Hide cursor after this idle duration in fullscreen mode.
const HIDE_CURSOR_AFTER: Duration = Duration::from_secs(2);
const STATUS_TTL: Duration = Duration::from_secs(3);

/// Preset intervals (seconds) when stepping slideshow delay with Ctrl+←/→.
const STEPS: [f32; 9] = [1.0, 2.0, 3.0, 5.0, 10.0, 15.0, 30.0, 60.0, 300.0];

enum UserEvent {
    Loaded(PathBuf, Result<Image, String>),
    Status(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum MenuAction {
    RandomNow,
    ToggleSlideshow,
    ToggleRandom,
    EditDelay,
    Info,
    CopyImage,
    Fullscreen,
    Quit,
}

struct Options {
    slideshow: bool,
    interval: f32,
    random: bool,
}

struct App {
    loader: Loader,
    proxy: EventLoopProxy<UserEvent>,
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

    ui: overlay::Ui,
    menu: Option<(f32, f32)>,
    menu_hover: Option<usize>,
    delay_edit: Option<String>,
    /// True until the first keystroke replaces the pre-filled delay value.
    delay_fresh: bool,

    info: bool,
    info_lines: Vec<String>,
    status: Option<(String, Instant)>,
    cursor_hidden: bool,
    last_move: Instant,

    ctrl: bool,
    shift: bool,
    slideshow: bool,
    interval: f32,
    random: bool,
    next_tick: Instant,
    seen: Vec<bool>,
    rng: u64,
}

impl App {
    fn new(loader: Loader, proxy: EventLoopProxy<UserEvent>, path: &Path, opts: &Options) -> App {
        let mut app = App {
            loader,
            proxy,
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
            ui: overlay::Ui::new(),
            menu: None,
            menu_hover: None,
            delay_edit: None,
            delay_fresh: false,
            info: false,
            info_lines: Vec::new(),
            status: None,
            cursor_hidden: false,
            last_move: Instant::now(),
            ctrl: false,
            shift: false,
            slideshow: opts.slideshow,
            interval: opts.interval,
            random: opts.random,
            next_tick: Instant::now() + Duration::from_secs_f32(opts.interval),
            seen: Vec::new(),
            rng: SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1,
        };
        app.set_target(path);
        app
    }

    /// Populates the directory image list for `path` (file or folder). Returns `false` if empty.
    fn set_target(&mut self, path: &Path) -> bool {
        let (dir, current) = if path.is_dir() {
            (path.to_path_buf(), None)
        } else {
            (path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")), Some(path.to_path_buf()))
        };
        let mut list = files::list_images(&dir);
        if let Some(c) = &current {
            if !list.contains(c) {
                // Attempt to open explicitly passed files even with unusual extensions
                list.push(c.clone());
                files::sort_paths(&mut list);
            }
        }
        if list.is_empty() {
            return false;
        }
        self.idx = current.and_then(|c| list.iter().position(|p| *p == c)).unwrap_or(0);
        self.files = list;
        self.dir = dir;
        self.seen.clear();
        true
    }

    fn rand(&mut self) -> usize {
        // xorshift64 PRNG for slideshow shuffle
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as usize
    }

    fn reset_timer(&mut self) {
        self.next_tick = Instant::now() + Duration::from_secs_f32(self.interval);
    }

    fn toggle_slideshow(&mut self) {
        self.slideshow = !self.slideshow;
        self.reset_timer();
        self.update_title();
    }

    fn toggle_random(&mut self) {
        self.random = !self.random;
        self.seen.clear();
        self.update_title();
    }

    fn change_interval(&mut self, up: bool) {
        let cur = self.interval;
        self.interval = if up {
            STEPS.iter().copied().find(|&s| s > cur + 0.01).unwrap_or(STEPS[STEPS.len() - 1])
        } else {
            STEPS.iter().rev().copied().find(|&s| s < cur - 0.01).unwrap_or(STEPS[0])
        };
        self.reset_timer();
        self.update_title();
    }

    fn advance_slideshow(&mut self) {
        if self.random {
            self.go_random();
        } else {
            self.navigate(1);
        }
    }

    /// Jumps to an unseen random image in the current cycle.
    fn go_random(&mut self) {
        let n = self.files.len();
        if n <= 1 {
            return;
        }
        if self.seen.len() != n {
            self.seen = vec![false; n];
        }
        self.seen[self.idx] = true;
        let mut candidates: Vec<usize> = (0..n).filter(|&i| !self.seen[i]).collect();
        if candidates.is_empty() {
            self.seen.fill(false);
            self.seen[self.idx] = true;
            candidates = (0..n).filter(|&i| i != self.idx).collect();
        }
        let pick = candidates[self.rand() % candidates.len()];
        self.go_to(pick);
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
        self.reset_timer();
        self.show_current();
    }

    fn go_to(&mut self, idx: usize) {
        if idx != self.idx && idx < self.files.len() {
            self.forward = idx > self.idx;
            self.idx = idx;
            self.reset_timer();
            self.show_current();
        }
    }

    fn show_current(&mut self) {
        if self.seen.len() == self.files.len() {
            self.seen[self.idx] = true;
        }
        let path = self.current().to_path_buf();
        if let Some(img) = self.cache.get(&path).cloned() {
            self.loading = false;
            self.set_image(img);
        } else {
            self.loading = true;
            self.update_title();
        }
        self.refresh_info();
        self.schedule();
    }

    /// Keeps only the current image and its immediate neighbors in cache, and queues decoding.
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
        // Count slideshow interval from the moment the image is actually displayed
        self.reset_timer();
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
        self.refresh_info();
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

    /// Re-scans the directory for added/removed files while preserving the current image if possible.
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
        self.seen.clear();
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
        let mut pos = format!("{}/{}", self.idx + 1, self.files.len());
        if self.slideshow {
            pos += &format!(" ▶ {} s{}", seconds_to_text(self.interval), if self.random { " random" } else { "" });
        } else if self.random {
            pos += " (random)";
        }
        let title = if let Some(e) = &self.error {
            format!("{name} — {pos} — error: {e}")
        } else if let Some(img) = &self.shown {
            let pct = (self.view.zoom * 100.0).round();
            let load = if self.loading { " …" } else { "" };
            format!("{name} — {pos} — {}×{} — {pct}%{load}", img.width(), img.height())
        } else {
            format!("{name} — {pos} …")
        };
        let title = match &self.status {
            Some((m, _)) => format!("{title} — {m}"),
            None => title,
        };
        w.set_title(&title);
    }

    fn ui_scale(&self) -> f32 {
        self.window.as_ref().map_or(1.0, |w| w.scale_factor() as f32)
    }

    fn menu_rows(&self) -> Vec<(MenuAction, overlay::Row)> {
        use overlay::RowKind::{Action, Field, Switch};
        let delay_text = match &self.delay_edit {
            Some(typed) => typed.clone(),
            None => seconds_to_text(self.interval),
        };
        vec![
            menu_row(MenuAction::RandomNow, "Random image", "", Action, false),
            menu_row(MenuAction::ToggleSlideshow, "Slideshow", "S", Switch(self.slideshow), true),
            menu_row(MenuAction::ToggleRandom, "Random order", "R", Switch(self.random), false),
            menu_row(MenuAction::EditDelay, "Interval", "", Field { text: delay_text, editing: self.delay_edit.is_some() }, false),
            menu_row(MenuAction::Info, "Info / prompt", "I", Action, true),
            menu_row(MenuAction::CopyImage, "Copy image", "Ctrl+C", Action, false),
            menu_row(MenuAction::Fullscreen, "Fullscreen", "F", Action, false),
            menu_row(MenuAction::Quit, "Quit", "Q", Action, true),
        ]
    }

    fn menu_layout(&self) -> Option<(overlay::MenuLayout, Vec<MenuAction>, Vec<overlay::Row>)> {
        let anchor = self.menu?;
        let (actions, rows): (Vec<MenuAction>, Vec<overlay::Row>) = self.menu_rows().into_iter().unzip();
        let layout = overlay::menu_layout(&self.ui, self.size, anchor, &rows, self.ui_scale());
        Some((layout, actions, rows))
    }

    fn hide_menu(&mut self) {
        self.menu = None;
        self.menu_hover = None;
        self.delay_edit = None;
        self.redraw();
    }

    fn menu_click(&mut self, el: &ActiveEventLoop) {
        if self.delay_edit.is_some() {
            self.commit_delay();
        }
        let Some((layout, actions, _)) = self.menu_layout() else { return };
        let (x, y) = self.cursor;
        match layout.hit(x, y) {
            Some(i) => {
                let action = actions[i];
                // Keep menu open for toggles and interval editing so multiple settings can be adjusted at once
                let stays_open = matches!(action, MenuAction::ToggleSlideshow | MenuAction::ToggleRandom | MenuAction::EditDelay);
                if !stays_open {
                    self.hide_menu();
                }
                self.run_action(action, el);
            }
            None if layout.rect.contains(x, y) => {}
            None => self.hide_menu(),
        }
        self.redraw();
    }

    fn run_action(&mut self, action: MenuAction, el: &ActiveEventLoop) {
        match action {
            MenuAction::RandomNow => self.go_random(),
            MenuAction::ToggleSlideshow => self.toggle_slideshow(),
            MenuAction::ToggleRandom => self.toggle_random(),
            MenuAction::EditDelay => {
                self.delay_edit = Some(self.interval.to_string());
                self.delay_fresh = true;
            }
            MenuAction::Info => self.toggle_info(),
            MenuAction::CopyImage => self.copy_image(),
            MenuAction::Fullscreen => self.toggle_fullscreen(),
            MenuAction::Quit => el.exit(),
        }
    }

    fn edit_delay_key(&mut self, event: &KeyEvent) {
        match &event.logical_key {
            Key::Named(NamedKey::Enter) => self.commit_delay(),
            Key::Named(NamedKey::Escape) => self.delay_edit = None,
            Key::Named(NamedKey::Backspace) => {
                if let Some(text) = self.delay_edit.as_mut() {
                    if self.delay_fresh {
                        text.clear();
                    } else {
                        text.pop();
                    }
                }
                self.delay_fresh = false;
            }
            other => {
                // Check physical key first so top-row digits work without Shift on AZERTY layouts
                let from_key = match event.physical_key {
                    PhysicalKey::Code(code) => digit_of(code),
                    _ => None,
                };
                let from_text = match other {
                    Key::Character(c) => match c.as_str() {
                        "." | "," => Some('.'),
                        d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => d.chars().next(),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(ch) = from_key.or(from_text) {
                    self.type_into_delay(ch);
                }
            }
        }
        self.redraw();
    }

    fn type_into_delay(&mut self, ch: char) {
        let Some(text) = self.delay_edit.as_mut() else { return };
        if self.delay_fresh {
            text.clear();
            self.delay_fresh = false;
        }
        if ch == '.' && (text.contains('.') || text.len() >= 5) {
            return;
        }
        if text.len() >= 6 {
            return;
        }
        if ch == '.' && text.is_empty() {
            text.push('0');
        }
        text.push(ch);
    }

    fn commit_delay(&mut self) {
        let Some(text) = self.delay_edit.take() else { return };
        match text.parse::<f32>() {
            Ok(secs) if (0.5..=3600.0).contains(&secs) => {
                self.interval = secs;
                self.reset_timer();
                self.update_title();
            }
            _ => self.set_status("Invalid interval (must be between 0.5 and 3600 s)".to_string()),
        }
        self.redraw();
    }

    fn set_status(&mut self, msg: String) {
        self.status = Some((msg, Instant::now()));
        self.update_title();
    }

    fn toggle_info(&mut self) {
        self.info = !self.info;
        self.refresh_info();
        self.redraw();
    }

    fn refresh_info(&mut self) {
        if !self.info {
            return;
        }
        let path = self.current().to_path_buf();
        let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut head = format!("{}/{}", self.idx + 1, self.files.len());
        if !self.loading {
            if let Some(img) = &self.shown {
                head += &format!(" - {}x{}", img.width(), img.height());
            }
        }
        if let Ok(m) = std::fs::metadata(&path) {
            head += &format!(" - {}", human_size(m.len()));
        }
        let mut lines = vec![name, head, self.dir.display().to_string(), String::new()];
        let desc = meta::describe(&meta::png_text(&path));
        if desc.is_empty() {
            lines.push("(no text metadata - PNG only)".to_string());
        } else {
            lines.extend(desc);
        }
        self.info_lines = lines;
    }

    fn spawn_clip(&mut self, job: Job, ok: &'static str) {
        let proxy = self.proxy.clone();
        self.set_status("copying...".to_string());
        std::thread::spawn(move || {
            let msg = match clip::perform(job) {
                Ok(()) => ok.to_string(),
                Err(e) => format!("copy failed: {e}"),
            };
            let _ = proxy.send_event(UserEvent::Status(msg));
        });
    }

    /// Ctrl+C: copies the image to the clipboard (raw PNG if already PNG, otherwise PNG-encoded).
    fn copy_image(&mut self) {
        let path = self.current().to_path_buf();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
            return self.spawn_clip(Job::PngFile(path), "image copied");
        }
        let job = match (&self.shown, self.loading) {
            (Some(img), false) => Job::Rgba { w: img.width() as u32, h: img.height() as u32, px: img.base.px.clone() },
            _ => return self.set_status("image not loaded yet".to_string()),
        };
        self.spawn_clip(job, "image copied");
    }

    /// Ctrl+Shift+C: copies the full file path.
    fn copy_path(&mut self) {
        let p = self.current().display().to_string();
        self.spawn_clip(Job::Text(p), "path copied");
    }

    /// M: copies all extracted metadata text (prompt, seed, etc.).
    fn copy_meta(&mut self) {
        let desc = meta::describe(&meta::png_text(self.current()));
        if desc.is_empty() {
            return self.set_status("no metadata to copy".to_string());
        }
        self.spawn_clip(Job::Text(desc.join("\n")), "metadata copied");
    }

    fn redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn draw(&mut self) {
        let (w, h) = self.size;
        let (Some(nw), Some(nh)) = (NonZeroU32::new(w as u32), NonZeroU32::new(h as u32)) else { return };
        let scale = self.ui_scale();
        let menu = self.menu_layout();
        let hover = self.menu_hover;
        let Some(surface) = self.surface.as_mut() else { return };
        if surface.resize(nw, nh).is_err() {
            return;
        }
        let Ok(mut buf) = surface.buffer_mut() else { return };
        match &self.shown {
            Some(img) => render::render(img, &self.view, &mut buf, w, h),
            None => buf.fill(BG_U32),
        }
        let mut canvas = overlay::Canvas::new(&mut buf, w, h);
        if self.info {
            overlay::draw_panel(&self.ui, &mut canvas, &self.info_lines, scale);
        }
        if let Some((layout, _, rows)) = &menu {
            overlay::draw_menu(&self.ui, &mut canvas, layout, rows, hover, scale);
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

    fn toggle_fullscreen(&mut self) {
        self.last_move = Instant::now();
        if let Some(w) = &self.window {
            let fs = if w.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) };
            w.set_fullscreen(fs);
        }
    }
}

fn seconds_to_text(secs: f32) -> String {
    secs.to_string()
}

fn menu_row(action: MenuAction, label: &str, hint: &str, kind: overlay::RowKind, separator_above: bool) -> (MenuAction, overlay::Row) {
    let row = overlay::Row { label: label.to_string(), hint: hint.to_string(), kind, separator_above };
    (action, row)
}

fn digit_of(code: KeyCode) -> Option<char> {
    let ch = match code {
        KeyCode::Digit0 | KeyCode::Numpad0 => '0',
        KeyCode::Digit1 | KeyCode::Numpad1 => '1',
        KeyCode::Digit2 | KeyCode::Numpad2 => '2',
        KeyCode::Digit3 | KeyCode::Numpad3 => '3',
        KeyCode::Digit4 | KeyCode::Numpad4 => '4',
        KeyCode::Digit5 | KeyCode::Numpad5 => '5',
        KeyCode::Digit6 | KeyCode::Numpad6 => '6',
        KeyCode::Digit7 | KeyCode::Numpad7 => '7',
        KeyCode::Digit8 | KeyCode::Numpad8 => '8',
        KeyCode::Digit9 | KeyCode::Numpad9 => '9',
        KeyCode::NumpadDecimal => '.',
        _ => return None,
    };
    Some(ch)
}

fn human_size(n: u64) -> String {
    if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / (1u64 << 20) as f64)
    } else {
        format!("{} KB", n / 1024 + 1)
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
            // Keep hidden until the first image is decoded to avoid a black flash
            .with_visible(false);
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use winit::platform::{wayland::WindowAttributesExtWayland, x11::WindowAttributesExtX11};
            attrs = WindowAttributesExtWayland::with_name(attrs, "cachy-viewer", "cachy-viewer");
            attrs = WindowAttributesExtX11::with_name(attrs, "cachy-viewer", "cachy-viewer");
        }
        let window = match el.create_window(attrs) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                eprintln!("Failed to create window: {e}");
                exit(1);
            }
        };
        let ctx = softbuffer::Context::new(window.clone()).expect("softbuffer context");
        self.surface = Some(softbuffer::Surface::new(&ctx, window.clone()).expect("softbuffer surface"));
        let s = window.inner_size();
        self.size = (s.width as usize, s.height as usize);
        self.window = Some(window);
        self.show_current();
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, ev: UserEvent) {
        match ev {
            UserEvent::Loaded(path, res) => self.on_loaded(path, res),
            UserEvent::Status(m) => self.set_status(m),
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(win) = self.window.clone() else {
            el.set_control_flow(ControlFlow::Wait);
            return;
        };
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        let mut soonest = |t: Instant| next = Some(next.map_or(t, |n| n.min(t)));

        if let Some(t) = self.status.as_ref().map(|(_, t)| *t + STATUS_TTL) {
            if now >= t {
                self.status = None;
                self.update_title();
            } else {
                soonest(t);
            }
        }
        let fullscreen = win.fullscreen().is_some();
        if fullscreen && !self.cursor_hidden && !self.dragging {
            let at = self.last_move + HIDE_CURSOR_AFTER;
            if now >= at {
                win.set_cursor_visible(false);
                self.cursor_hidden = true;
            } else {
                soonest(at);
            }
        } else if !fullscreen && self.cursor_hidden {
            win.set_cursor_visible(true);
            self.cursor_hidden = false;
        }
        if self.slideshow {
            if now >= self.next_tick {
                if self.loading {
                    // Wait until the current image finishes decoding before advancing
                    self.next_tick = now + Duration::from_millis(200);
                } else {
                    self.advance_slideshow();
                }
            }
            soonest(self.next_tick);
        }
        el.set_control_flow(match next {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                self.hide_menu();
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
            WindowEvent::ModifiersChanged(m) => {
                self.ctrl = m.state().control_key();
                self.shift = m.state().shift_key();
            }
            WindowEvent::DroppedFile(p) => self.open_path(&p),
            WindowEvent::CursorMoved { position, .. } => {
                let new = (position.x as f32, position.y as f32);
                self.last_move = Instant::now();
                if self.menu.is_some() {
                    self.cursor = new;
                    let hover = self.menu_layout().and_then(|(layout, _, _)| layout.hit(new.0, new.1));
                    if hover != self.menu_hover {
                        self.menu_hover = hover;
                        self.redraw();
                    }
                    return;
                }
                if self.cursor_hidden {
                    if let Some(w) = &self.window {
                        w.set_cursor_visible(true);
                    }
                    self.cursor_hidden = false;
                }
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
                (MouseButton::Right, ElementState::Pressed) => {
                    if self.menu.is_some() {
                        self.hide_menu();
                    } else {
                        self.menu = Some(self.cursor);
                        self.menu_hover = None;
                        self.dragging = false;
                        self.redraw();
                    }
                }
                (MouseButton::Left, ElementState::Pressed) if self.menu.is_some() => self.menu_click(el),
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
                if self.menu.is_some() {
                    self.hide_menu();
                } else if steps != 0.0 {
                    self.zoom(1.15f32.powf(steps), self.cursor);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if self.delay_edit.is_some() {
                    self.edit_delay_key(&event);
                    return;
                }
                if self.menu.is_some() {
                    self.hide_menu();
                    if event.logical_key == Key::Named(NamedKey::Escape) {
                        return;
                    }
                }
                // Check physical keys first so 0 and 1 work without Shift on AZERTY layouts
                if let PhysicalKey::Code(code) = event.physical_key {
                    match code {
                        KeyCode::Digit0 | KeyCode::Numpad0 => return self.fit(),
                        KeyCode::Digit1 | KeyCode::Numpad1 => return self.actual_size(),
                        _ => {}
                    }
                }
                match &event.logical_key {
                    Key::Named(NamedKey::ArrowRight) if self.ctrl => self.change_interval(true),
                    Key::Named(NamedKey::ArrowLeft) if self.ctrl => self.change_interval(false),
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
                    Key::Character(c) if self.ctrl => {
                        if c.eq_ignore_ascii_case("c") {
                            if self.shift {
                                self.copy_path();
                            } else {
                                self.copy_image();
                            }
                        }
                    }
                    Key::Character(c) => match c.to_lowercase().as_str() {
                        "i" => self.toggle_info(),
                        "m" => self.copy_meta(),
                        "f" => self.toggle_fullscreen(),
                        "s" | "p" => self.toggle_slideshow(),
                        "r" => self.toggle_random(),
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

const USAGE: &str = "Usage: cachy-viewer [options] <image | directory>
  -s, --slideshow        start directly in slideshow mode
  -i, --interval SECS    delay between images (default: 5, min: 0.5)
  -r, --random           use random order for slideshow";

fn parse_args() -> (PathBuf, Options) {
    let mut opts = Options { slideshow: false, interval: 5.0, random: false };
    let mut path = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        match a.to_string_lossy().as_ref() {
            "-s" | "--slideshow" => opts.slideshow = true,
            "-r" | "--random" => opts.random = true,
            "-i" | "--interval" => {
                let v = args.next().and_then(|v| v.to_string_lossy().replace(',', ".").parse::<f32>().ok());
                match v {
                    Some(v) if v.is_finite() => opts.interval = v.max(0.5),
                    _ => {
                        eprintln!("--interval expects a number of seconds\n{USAGE}");
                        exit(2);
                    }
                }
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                exit(0);
            }
            s if s.starts_with('-') && s.len() > 1 => {
                eprintln!("Unknown option: {s}\n{USAGE}");
                exit(2);
            }
            _ => path = Some(PathBuf::from(a)),
        }
    }
    match path {
        Some(p) => (p, opts),
        None => {
            eprintln!("{USAGE}");
            exit(2);
        }
    }
}

fn main() {
    let (arg, opts) = parse_args();
    let path = match std::fs::canonicalize(&arg) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("File not found: {} ({e})", arg.display());
            exit(1);
        }
    };

    let event_loop = EventLoop::<UserEvent>::with_user_event().build().expect("event loop");
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy: EventLoopProxy<UserEvent> = event_loop.create_proxy();
    let loader_proxy = proxy.clone();
    let loader = Loader::new(Box::new(move |p, r| {
        let _ = loader_proxy.send_event(UserEvent::Loaded(p, r));
    }));

    let mut app = App::new(loader, proxy, &path, &opts);
    if app.files.is_empty() {
        eprintln!("No supported images found for: {}", path.display());
        exit(1);
    }
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("Error: {e}");
        exit(1);
    }
}