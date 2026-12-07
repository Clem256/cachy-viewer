use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};

// color

const PANEL_BG: u32 = 0x1E2126;
const TEXT: u32 = 0xE9EBEE;
const TEXT_MUTED: u32 = 0x8D939C;
const ACCENT: u32 = 0x3B82F6;
const SWITCH_ON: u32 = 0x34C759;
const SWITCH_OFF: u32 = 0x585E68;
const FIELD_BG: u32 = 0x2C3037;
const WHITE: u32 = 0xFFFFFF;
const BLACK: u32 = 0x000000;


#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }

    fn right(&self) -> f32 {
        self.x + self.w
    }

    fn center_y(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

fn mix(dst: u32, src: u32, alpha: f32) -> u32 {
    let channel = |shift: u32| {
        let d = ((dst >> shift) & 255) as f32;
        let s = ((src >> shift) & 255) as f32;
        (d + (s - d) * alpha).round().clamp(0.0, 255.0) as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

fn round_rect_distance(r: Rect, radius: f32, px: f32, py: f32) -> f32 {
    let half_w = r.w / 2.0 - radius;
    let half_h = r.h / 2.0 - radius;
    let dx = (px - (r.x + r.w / 2.0)).abs() - half_w;
    let dy = (py - (r.y + r.h / 2.0)).abs() - half_h;
    let outside = (dx.max(0.0) * dx.max(0.0) + dy.max(0.0) * dy.max(0.0)).sqrt();
    let inside = dx.max(dy).min(0.0);
    outside + inside - radius
}

pub struct Canvas<'a> {
    buf: &'a mut [u32],
    w: usize,
    h: usize,
}

impl<'a> Canvas<'a> {
    pub fn new(buf: &'a mut [u32], w: usize, h: usize) -> Canvas<'a> {
        Canvas { buf, w, h }
    }

    fn blend(&mut self, x: i32, y: i32, color: u32, alpha: f32) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h || alpha <= 0.0 {
            return;
        }
        let i = y as usize * self.w + x as usize;
        self.buf[i] = mix(self.buf[i], color, alpha.min(1.0));
    }

    fn for_each_near(&mut self, r: Rect, radius: f32, margin: f32, mut f: impl FnMut(&mut Self, i32, i32, f32)) {
        let x0 = (r.x - margin).floor() as i32;
        let x1 = (r.right() + margin).ceil() as i32;
        let y0 = (r.y - margin).floor() as i32;
        let y1 = (r.y + r.h + margin).ceil() as i32;
        for y in y0..y1 {
            for x in x0..x1 {
                let d = round_rect_distance(r, radius, x as f32 + 0.5, y as f32 + 0.5);
                f(self, x, y, d);
            }
        }
    }

    pub fn round_rect(&mut self, r: Rect, radius: f32, color: u32, alpha: f32) {
        self.for_each_near(r, radius, 1.0, |c, x, y, d| {
            let coverage = (0.5 - d).clamp(0.0, 1.0);
            c.blend(x, y, color, alpha * coverage);
        });
    }

    pub fn round_rect_outline(&mut self, r: Rect, radius: f32, width: f32, color: u32, alpha: f32) {
        self.for_each_near(r, radius, 1.0, |c, x, y, d| {
            let outer = (0.5 - d).clamp(0.0, 1.0);
            let inner = (0.5 - (d + width)).clamp(0.0, 1.0);
            c.blend(x, y, color, alpha * (outer - inner));
        });
    }

    pub fn shadow(&mut self, r: Rect, radius: f32, blur: f32, offset_y: f32, alpha: f32) {
        let shifted = Rect::new(r.x, r.y + offset_y, r.w, r.h);
        self.for_each_near(shifted, radius, blur, |c, x, y, d| {
            let t = (d / blur).clamp(0.0, 1.0);
            let fade = 1.0 - t * t * (3.0 - 2.0 * t);
            c.blend(x, y, BLACK, alpha * fade);
        });
    }

    fn hline(&mut self, x0: f32, x1: f32, y: f32, thickness: f32, color: u32, alpha: f32) {
        let rows = thickness.max(1.0).round() as i32;
        for dy in 0..rows {
            for x in x0.round() as i32..x1.round() as i32 {
                self.blend(x, y.round() as i32 + dy, color, alpha);
            }
        }
    }
}

// text

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Weight {
    Regular,
    SemiBold,
}

pub struct Ui {
    regular: FontRef<'static>,
    semibold: FontRef<'static>,
}

impl Ui {
    pub fn new() -> Ui {
        let load = |bytes: &'static [u8]| FontRef::try_from_slice(bytes).expect("police embarquée invalide");
        Ui {
            regular: load(include_bytes!("../assets/Inter-Regular-subset.otf")),
            semibold: load(include_bytes!("../assets/Inter-SemiBold-subset.otf")),
        }
    }

    fn font(&self, weight: Weight) -> &FontRef<'static> {
        match weight {
            Weight::Regular => &self.regular,
            Weight::SemiBold => &self.semibold,
        }
    }

    fn printable(font: &FontRef<'static>, ch: char) -> char {
        if ch.is_control() {
            ' '
        } else if font.glyph_id(ch).0 == 0 {
            '?'
        } else {
            ch
        }
    }

    pub fn text_width(&self, text: &str, size: f32, weight: Weight) -> f32 {
        let font = self.font(weight);
        let scaled = font.as_scaled(PxScale::from(size));
        let mut width = 0.0;
        for ch in text.chars() {
            width += scaled.h_advance(scaled.glyph_id(Self::printable(font, ch)));
        }
        width
    }

    pub fn line_height(&self, size: f32) -> f32 {
        size * 1.4
    }

    pub fn draw_text(&self, canvas: &mut Canvas, x: f32, y_center: f32, text: &str, size: f32, weight: Weight, color: u32, alpha: f32) {
        let font = self.font(weight);
        let scaled = font.as_scaled(PxScale::from(size));
        let baseline = y_center + size * 0.365;
        let mut pen_x = x;
        for ch in text.chars() {
            let id = scaled.glyph_id(Self::printable(font, ch));
            let glyph = id.with_scale_and_position(PxScale::from(size), point(pen_x, baseline));
            if let Some(outline) = font.outline_glyph(glyph) {
                let bounds = outline.px_bounds();
                let (left, top) = (bounds.min.x.floor() as i32, bounds.min.y.floor() as i32);
                outline.draw(|gx, gy, coverage| {
                    canvas.blend(left + gx as i32, top + gy as i32, color, alpha * coverage);
                });
            }
            pen_x += scaled.h_advance(id);
        }
    }
}

impl Default for Ui {
    fn default() -> Self {
        Ui::new()
    }
}

pub fn wrap_text(ui: &Ui, text: &str, size: f32, weight: Weight, max_width: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();

    for word in text.split(' ') {
        let candidate = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
        if ui.text_width(&candidate, size, weight) <= max_width {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        for ch in word.chars() {
            let mut longer = current.clone();
            longer.push(ch);
            if !current.is_empty() && ui.text_width(&longer, size, weight) > max_width {
                lines.push(std::mem::take(&mut current));
            }
            current.push(ch);
        }
    }
    lines.push(current);
    lines
}

// menu

#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    Action,
    Switch(bool),
    Field { text: String, editing: bool },
}

#[derive(Clone, Debug)]
pub struct Row {
    pub label: String,
    pub hint: String,
    pub kind: RowKind,
    pub separator_above: bool,
}

pub struct MenuLayout {
    pub rect: Rect,
    rows: Vec<Rect>,
}

impl MenuLayout {
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.rows.iter().position(|r| r.contains(x, y))
    }
}

const FONT: f32 = 14.0;
const HINT_FONT: f32 = 12.0;
const ROW_H: f32 = 30.0;
const MENU_PAD: f32 = 6.0;
const TEXT_PAD: f32 = 12.0;
const SEP_GAP: f32 = 9.0;
const COLUMN_GAP: f32 = 28.0;
const SWITCH_W: f32 = 34.0;
const SWITCH_H: f32 = 18.0;
const FIELD_H: f32 = 22.0;
const MENU_RADIUS: f32 = 10.0;

fn field_width(ui: &Ui, text: &str, s: f32) -> f32 {
    (ui.text_width(&format!("{text} s"), FONT * s, Weight::Regular) + 20.0 * s).max(64.0 * s)
}

fn right_column_width(ui: &Ui, row: &Row, s: f32) -> f32 {
    let hint = if row.hint.is_empty() { 0.0 } else { ui.text_width(&row.hint, HINT_FONT * s, Weight::Regular) };
    match &row.kind {
        RowKind::Action => hint,
        RowKind::Switch(_) => SWITCH_W * s + if hint > 0.0 { hint + 10.0 * s } else { 0.0 },
        RowKind::Field { text, .. } => field_width(ui, text, s),
    }
}

pub fn menu_layout(ui: &Ui, window: (usize, usize), anchor: (f32, f32), rows: &[Row], s: f32) -> MenuLayout {
    let mut widest = 0.0f32;
    for row in rows {
        let label = ui.text_width(&row.label, FONT * s, Weight::Regular);
        widest = widest.max(label + COLUMN_GAP * s + right_column_width(ui, row, s));
    }
    let width = widest + 2.0 * (TEXT_PAD + MENU_PAD) * s;

    let mut height = 2.0 * MENU_PAD * s;
    for (i, row) in rows.iter().enumerate() {
        height += ROW_H * s;
        if row.separator_above && i > 0 {
            height += SEP_GAP * s;
        }
    }

    let margin = 4.0 * s;
    let x = anchor.0.min(window.0 as f32 - width - margin).max(margin);
    let y = anchor.1.min(window.1 as f32 - height - margin).max(margin);
    let rect = Rect::new(x, y, width, height);

    let mut row_rects = Vec::with_capacity(rows.len());
    let mut cursor_y = y + MENU_PAD * s;
    for (i, row) in rows.iter().enumerate() {
        if row.separator_above && i > 0 {
            cursor_y += SEP_GAP * s;
        }
        row_rects.push(Rect::new(x + MENU_PAD * s, cursor_y, width - 2.0 * MENU_PAD * s, ROW_H * s));
        cursor_y += ROW_H * s;
    }
    MenuLayout { rect, rows: row_rects }
}

fn draw_switch(canvas: &mut Canvas, x: f32, y: f32, on: bool, s: f32) {
    let (w, h) = (SWITCH_W * s, SWITCH_H * s);
    let track = Rect::new(x, y, w, h);
    canvas.round_rect(track, h / 2.0, if on { SWITCH_ON } else { SWITCH_OFF }, 1.0);
    let knob_size = h - 4.0 * s;
    let knob_x = if on { x + w - knob_size - 2.0 * s } else { x + 2.0 * s };
    canvas.round_rect(Rect::new(knob_x, y + 2.0 * s, knob_size, knob_size), knob_size / 2.0, WHITE, 1.0);
}

pub fn draw_menu(ui: &Ui, canvas: &mut Canvas, layout: &MenuLayout, rows: &[Row], hover: Option<usize>, s: f32) {
    let frame = layout.rect;
    canvas.shadow(frame, MENU_RADIUS * s, 16.0 * s, 5.0 * s, 0.38);
    canvas.round_rect(frame, MENU_RADIUS * s, PANEL_BG, 0.97);
    canvas.round_rect_outline(frame, MENU_RADIUS * s, s.max(1.0), WHITE, 0.12);

    for (i, row) in rows.iter().enumerate() {
        let area = layout.rows[i];
        let is_editing = matches!(row.kind, RowKind::Field { editing: true, .. });
        let hovered = hover == Some(i) && !is_editing;

        if row.separator_above && i > 0 {
            let y = area.y - SEP_GAP * s / 2.0;
            canvas.hline(area.x + 6.0 * s, area.right() - 6.0 * s, y, s, WHITE, 0.10);
        }
        if hovered {
            canvas.round_rect(area.inset(s), 6.0 * s, ACCENT, 0.95);
        }

        let text_x = area.x + TEXT_PAD * s;
        ui.draw_text(canvas, text_x, area.center_y(), &row.label, FONT * s, Weight::Regular, TEXT, 1.0);

        let right = area.right() - TEXT_PAD * s;
        let hint_color = if hovered { WHITE } else { TEXT_MUTED };
        let hint_width = ui.text_width(&row.hint, HINT_FONT * s, Weight::Regular);
        match &row.kind {
            RowKind::Action => {
                ui.draw_text(canvas, right - hint_width, area.center_y(), &row.hint, HINT_FONT * s, Weight::Regular, hint_color, 0.9);
            }
            RowKind::Switch(on) => {
                let sw_x = right - SWITCH_W * s;
                draw_switch(canvas, sw_x, area.center_y() - SWITCH_H * s / 2.0, *on, s);
                if !row.hint.is_empty() {
                    let hx = sw_x - 10.0 * s - hint_width;
                    ui.draw_text(canvas, hx, area.center_y(), &row.hint, HINT_FONT * s, Weight::Regular, hint_color, 0.9);
                }
            }
            RowKind::Field { text, editing } => {
                let w = field_width(ui, text, s);
                let field = Rect::new(right - w, area.center_y() - FIELD_H * s / 2.0, w, FIELD_H * s);
                canvas.round_rect(field, 6.0 * s, FIELD_BG, 1.0);
                if *editing {
                    canvas.round_rect_outline(field, 6.0 * s, (1.5 * s).max(1.0), ACCENT, 1.0);
                } else {
                    canvas.round_rect_outline(field, 6.0 * s, s.max(1.0), WHITE, 0.15);
                }
                let tx = field.x + 10.0 * s;
                ui.draw_text(canvas, tx, field.center_y(), &format!("{text} s"), FONT * s, Weight::Regular, TEXT, 1.0);
                if *editing {
                    let caret_x = tx + ui.text_width(text, FONT * s, Weight::Regular) + s;
                    let caret = Rect::new(caret_x, field.y + 4.0 * s, (1.5 * s).max(1.0), field.h - 8.0 * s);
                    canvas.round_rect(caret, 0.5, TEXT, 1.0);
                }
            }
        }
    }
}

pub fn draw_panel(ui: &Ui, canvas: &mut Canvas, lines: &[String], s: f32) {
    let margin = 12.0 * s;
    let pad = 14.0 * s;
    let max_width = (canvas.w as f32 - 2.0 * margin).min(780.0 * s);
    let text_width = max_width - 2.0 * pad;
    if text_width < 80.0 * s {
        return;
    }

    struct Styled {
        text: String,
        size: f32,
        weight: Weight,
        color: u32,
    }
    let mut shown: Vec<Styled> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let (size, weight, color) = match i {
            0 => (15.5 * s, Weight::SemiBold, WHITE),
            1 | 2 => (12.5 * s, Weight::Regular, TEXT_MUTED),
            _ => (13.5 * s, Weight::Regular, TEXT),
        };
        for text in wrap_text(ui, line, size, weight, text_width) {
            shown.push(Styled { text, size, weight, color });
        }
    }

    let max_height = canvas.h as f32 - 2.0 * margin - 2.0 * pad;
    let mut height = 0.0;
    let mut fitting = 0;
    for line in &shown {
        let h = ui.line_height(line.size);
        if height + h > max_height {
            break;
        }
        height += h;
        fitting += 1;
    }
    if fitting < shown.len() && fitting > 0 {
        shown.truncate(fitting);
        let last = shown.last_mut().unwrap();
        *last = Styled { text: "… (M : copier tout le texte)".to_string(), size: 12.5 * s, weight: Weight::Regular, color: TEXT_MUTED };
    }

    let widest = shown.iter().map(|l| ui.text_width(&l.text, l.size, l.weight)).fold(0.0f32, f32::max);
    let total_height: f32 = shown.iter().map(|l| ui.line_height(l.size)).sum();
    let frame = Rect::new(margin, margin, widest + 2.0 * pad, total_height + 2.0 * pad);

    canvas.shadow(frame, 10.0 * s, 16.0 * s, 5.0 * s, 0.38);
    canvas.round_rect(frame, 10.0 * s, PANEL_BG, 0.95);
    canvas.round_rect_outline(frame, 10.0 * s, s.max(1.0), WHITE, 0.12);

    let mut y = frame.y + pad;
    for line in &shown {
        let h = ui.line_height(line.size);
        ui.draw_text(canvas, frame.x + pad, y + h / 2.0, &line.text, line.size, line.weight, line.color, 1.0);
        y += h;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rows() -> Vec<Row> {
        vec![
            Row { label: "Image aléatoire".into(), hint: "".into(), kind: RowKind::Action, separator_above: false },
            Row { label: "Diaporama".into(), hint: "S".into(), kind: RowKind::Switch(true), separator_above: true },
            Row { label: "Délai".into(), hint: "".into(), kind: RowKind::Field { text: "5".into(), editing: false }, separator_above: false },
        ]
    }

    #[test]
    fn text_width_grows_with_text_and_size() {
        let ui = Ui::new();
        let short = ui.text_width("Salut", 14.0, Weight::Regular);
        assert!(short > 10.0);
        assert!(ui.text_width("Salut tout le monde", 14.0, Weight::Regular) > short);
        assert!(ui.text_width("Salut", 28.0, Weight::Regular) > short * 1.9);
    }

    #[test]
    fn unknown_characters_become_question_marks() {
        let ui = Ui::new();
        assert_eq!(ui.text_width("日", 14.0, Weight::Regular), ui.text_width("?", 14.0, Weight::Regular));
        assert!(ui.text_width("é à ç", 14.0, Weight::Regular) > 0.0);
    }

    #[test]
    fn wrap_respects_width() {
        let ui = Ui::new();
        let text = "un très long prompt avec beaucoup de mots pour forcer le retour à la ligne automatique";
        let lines = wrap_text(&ui, text, 14.0, Weight::Regular, 150.0);
        assert!(lines.len() > 2);
        for l in &lines {
            assert!(ui.text_width(l, 14.0, Weight::Regular) <= 150.0, "trop large : {l}");
        }
        assert_eq!(lines.join(" "), text);
        let long = wrap_text(&ui, &"x".repeat(100), 14.0, Weight::Regular, 100.0);
        assert!(long.len() > 1);
    }

    #[test]
    fn round_rect_is_filled_inside_and_antialiased_on_corners() {
        let (w, h) = (40, 40);
        let mut buf = vec![0u32; w * h];
        let mut canvas = Canvas::new(&mut buf, w, h);
        canvas.round_rect(Rect::new(5.0, 5.0, 30.0, 30.0), 10.0, WHITE, 1.0);
        assert_eq!(buf[20 * w + 20], WHITE);
        assert_eq!(buf[2 * w + 2], 0);
        let corner = buf[5 * w + 5];
        assert!(corner < WHITE, "{corner:x}");
        let edge = buf[20 * w + 5];
        assert_eq!(edge, WHITE);
    }

    #[test]
    fn menu_stays_in_window_and_rows_are_clickable() {
        let ui = Ui::new();
        let rows = sample_rows();
        let layout = menu_layout(&ui, (400, 300), (390.0, 290.0), &rows, 1.0);
        let r = layout.rect;
        assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= 400.0 && r.y + r.h <= 300.0, "{r:?}");
        for i in 0..rows.len() {
            let row = layout.rows[i];
            assert_eq!(layout.hit(row.x + 3.0, row.center_y()), Some(i));
        }
        assert_eq!(layout.hit(r.x - 5.0, r.y + 5.0), None);
        assert!(layout.rows[1].y - (layout.rows[0].y + layout.rows[0].h) > 5.0);
        assert!(layout.rows[2].y - (layout.rows[1].y + layout.rows[1].h) < 1.0);
    }

    #[test]
    fn draw_menu_paints_hover_and_switch() {
        let ui = Ui::new();
        let mut rows = sample_rows();
        rows[2].kind = RowKind::Field { text: "1,5".into(), editing: true };
        let (w, h) = (400, 300);
        let mut buf = vec![0x00101010u32; w * h];
        let layout = menu_layout(&ui, (w, h), (20.0, 20.0), &rows, 1.0);
        draw_menu(&ui, &mut Canvas::new(&mut buf, w, h), &layout, &rows, Some(0), 1.0);
        let count = |c: u32| buf.iter().filter(|&&p| p == c).count();
        let menu_bg = mix(0x00101010, PANEL_BG, 0.97);
        assert!(buf.iter().any(|&p| p == mix(menu_bg, ACCENT, 0.95)), "ligne survolée absente");
        assert!(count(SWITCH_ON) > 50, "interrupteur absent");
        assert!(count(FIELD_BG) > 100, "champ absent");
        assert!(buf.iter().any(|&p| p == ACCENT), "contour de saisie absent");
    }

    #[test]
    fn panel_draws_and_survives_tiny_windows() {
        let ui = Ui::new();
        let lines: Vec<String> = ["photo.png", "1/3 - 800x500 - 120 Ko", "/home/x", "", "parameters : a cat\u{1F600} 日本"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (w, h) = (500, 300);
        let mut buf = vec![0x00FFFFFFu32; w * h];
        draw_panel(&ui, &mut Canvas::new(&mut buf, w, h), &lines, 1.0);
        assert!(buf.iter().any(|&p| p != 0x00FFFFFF));
        let mut tiny = vec![0u32; 30 * 20];
        draw_panel(&ui, &mut Canvas::new(&mut tiny, 30, 20), &lines, 2.0);
    }
}
