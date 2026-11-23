//! Vue (zoom / décalage) et rendu logiciel dans un tampon 0x00RRGGBB.

use crate::loader::{Image, Level};

pub const BG: [u8; 3] = [18, 18, 18];
pub const BG_U32: u32 = ((BG[0] as u32) << 16) | ((BG[1] as u32) << 8) | BG[2] as u32;
pub const MIN_ZOOM: f32 = 0.01;
pub const MAX_ZOOM: f32 = 64.0;

/// `zoom` = pixels écran par pixel image ; (`ox`, `oy`) = position écran du coin haut-gauche de l'image.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub zoom: f32,
    pub ox: f32,
    pub oy: f32,
    /// true = « ajusté à la fenêtre » (se recalcule au redimensionnement)
    pub fit: bool,
}

impl Default for View {
    fn default() -> Self {
        View { zoom: 1.0, ox: 0.0, oy: 0.0, fit: true }
    }
}

/// Zoom d'ajustement : l'image tient dans la fenêtre, sans jamais être agrandie au-delà de 100 %.
pub fn fit_zoom(iw: usize, ih: usize, ww: usize, wh: usize) -> f32 {
    if iw == 0 || ih == 0 || ww == 0 || wh == 0 {
        return 1.0;
    }
    (ww as f32 / iw as f32).min(wh as f32 / ih as f32).min(1.0)
}

impl View {
    pub fn fit_to(&mut self, iw: usize, ih: usize, ww: usize, wh: usize) {
        self.zoom = fit_zoom(iw, ih, ww, wh);
        self.fit = true;
        self.clamp(iw, ih, ww, wh);
    }

    /// Centre l'image si elle est plus petite que la fenêtre, sinon empêche de sortir des bords.
    pub fn clamp(&mut self, iw: usize, ih: usize, ww: usize, wh: usize) {
        let (sw, sh) = (iw as f32 * self.zoom, ih as f32 * self.zoom);
        let (ww, wh) = (ww as f32, wh as f32);
        self.ox = if sw <= ww { (ww - sw) / 2.0 } else { self.ox.clamp(ww - sw, 0.0) };
        self.oy = if sh <= wh { (wh - sh) / 2.0 } else { self.oy.clamp(wh - sh, 0.0) };
    }

    /// Zoom multiplicatif autour du point écran (cx, cy). Revient en mode « ajusté » en dessous du zoom d'ajustement.
    pub fn zoom_at(&mut self, factor: f32, cx: f32, cy: f32, iw: usize, ih: usize, ww: usize, wh: usize) {
        let fz = fit_zoom(iw, ih, ww, wh);
        let new = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if new <= fz {
            self.fit_to(iw, ih, ww, wh);
            return;
        }
        let (sx, sy) = ((cx - self.ox) / self.zoom, (cy - self.oy) / self.zoom);
        self.zoom = new;
        self.ox = cx - sx * new;
        self.oy = cy - sy * new;
        self.fit = false;
        self.clamp(iw, ih, ww, wh);
    }

    /// Zoom absolu (ex. 1.0 = 100 %), centré sur (cx, cy).
    pub fn set_zoom_at(&mut self, zoom: f32, cx: f32, cy: f32, iw: usize, ih: usize, ww: usize, wh: usize) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let (sx, sy) = ((cx - self.ox) / self.zoom, (cy - self.oy) / self.zoom);
        self.zoom = zoom;
        self.ox = cx - sx * zoom;
        self.oy = cy - sy * zoom;
        self.fit = false;
        self.clamp(iw, ih, ww, wh);
    }

    pub fn pan(&mut self, dx: f32, dy: f32, iw: usize, ih: usize, ww: usize, wh: usize) {
        self.ox += dx;
        self.oy += dy;
        self.clamp(iw, ih, ww, wh);
    }
}

/// Pour une coordonnée écran, renvoie (i0, i1, poids 0..=256 de i1) dans un niveau de `n` pixels.
#[inline]
fn axis(p: usize, o: f32, s: f32, n: usize, nearest: bool) -> (usize, usize, u32) {
    let u = (p as f32 + 0.5 - o) / s;
    if nearest {
        let i = (u.floor().max(0.0) as usize).min(n - 1);
        (i, i, 0)
    } else {
        let u = (u - 0.5).clamp(0.0, (n - 1) as f32);
        let i0 = u.floor() as usize;
        let i1 = (i0 + 1).min(n - 1);
        (i0, i1, ((u - i0 as f32) * 256.0) as u32)
    }
}

/// Dessine `img` selon `view` dans `out` (ww x wh, pixels 0x00RRGGBB).
pub fn render(img: &Image, view: &View, out: &mut [u32], ww: usize, wh: usize) {
    out.fill(BG_U32);
    if ww == 0 || wh == 0 {
        return;
    }
    // Niveau de mipmap : on réduit par 2 tant que l'échelle restante est <= 0.5
    let mut want = 0usize;
    let mut s = view.zoom;
    while s <= 0.5 && want < 16 {
        s *= 2.0;
        want += 1;
    }
    let k = img.ensure_level(want);
    let s = view.zoom * (1usize << k) as f32;
    let nearest = k == 0 && view.zoom > 2.0;

    img.with_level(k, |lv| {
        // Rectangle écran couvert par l'image
        let (iw, ih) = (img.width() as f32 * view.zoom, img.height() as f32 * view.zoom);
        let x0 = ((view.ox - 0.5).ceil().max(0.0)) as usize;
        let y0 = ((view.oy - 0.5).ceil().max(0.0)) as usize;
        let x1 = (((view.ox + iw - 0.5).ceil().max(0.0)) as usize).min(ww);
        let y1 = (((view.oy + ih - 0.5).ceil().max(0.0)) as usize).min(wh);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let cols: Vec<(usize, usize, u32)> = (x0..x1).map(|x| axis(x, view.ox, s, lv.w, nearest)).collect();

        let rows = y1 - y0;
        let threads = if rows * (x1 - x0) > 250_000 {
            std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(4)
        } else {
            1
        };
        let rows_per = (rows + threads - 1) / threads;
        let region = &mut out[y0 * ww..y1 * ww];
        let (oy, cols) = (view.oy, &cols);
        std::thread::scope(|sc| {
            for (ci, chunk) in region.chunks_mut(rows_per * ww).enumerate() {
                let ys = y0 + ci * rows_per;
                sc.spawn(move || render_rows(lv, cols, x0, ys, chunk, ww, oy, s, nearest));
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_rows(lv: &Level, cols: &[(usize, usize, u32)], x0: usize, ys: usize, chunk: &mut [u32], ww: usize, oy: f32, s: f32, nearest: bool) {
    for (ri, row) in chunk.chunks_mut(ww).enumerate() {
        let (iy0, iy1, fy) = axis(ys + ri, oy, s, lv.h, nearest);
        let r0 = &lv.px[iy0 * lv.w * 4..(iy0 + 1) * lv.w * 4];
        let r1 = &lv.px[iy1 * lv.w * 4..(iy1 + 1) * lv.w * 4];
        let ify = 256 - fy;
        for (ci, &(ix0, ix1, fx)) in cols.iter().enumerate() {
            let (a, b, ifx) = (ix0 * 4, ix1 * 4, 256 - fx);
            let mut p = [0u32; 4];
            for c in 0..4 {
                let t = r0[a + c] as u32 * ifx + r0[b + c] as u32 * fx;
                let u = r1[a + c] as u32 * ifx + r1[b + c] as u32 * fx;
                p[c] = (t * ify + u * fy) >> 16;
            }
            let al = p[3];
            let px = if al >= 255 {
                (p[0] << 16) | (p[1] << 8) | p[2]
            } else {
                let mix = |c: u32, bg: u8| (c * al + bg as u32 * (255 - al) + 127) / 255;
                (mix(p[0], BG[0]) << 16) | (mix(p[1], BG[1]) << 8) | mix(p[2], BG[2])
            };
            row[x0 + ci] = px;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: usize, h: usize, rgba: [u8; 4]) -> Image {
        Image::from_rgba(w, h, rgba.iter().copied().cycle().take(w * h * 4).collect())
    }

    #[test]
    fn fit_never_upscales() {
        assert_eq!(fit_zoom(100, 50, 1000, 1000), 1.0);
        assert!((fit_zoom(2000, 1000, 1000, 1000) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn small_image_is_centered() {
        let img = solid(4, 4, [255, 0, 0, 255]);
        let mut v = View::default();
        v.fit_to(4, 4, 8, 8);
        let mut out = vec![0u32; 64];
        render(&img, &v, &mut out, 8, 8);
        assert_eq!(out[0], BG_U32);
        assert_eq!(out[3 * 8 + 3], 0x00FF0000);
        assert_eq!(out[7 * 8 + 7], BG_U32);
        // exactement 4x4 pixels rouges
        assert_eq!(out.iter().filter(|&&p| p == 0x00FF0000).count(), 16);
    }

    #[test]
    fn downscale_uses_mips_and_stays_solid() {
        let img = solid(64, 64, [10, 200, 30, 255]);
        let mut v = View::default();
        v.fit_to(64, 64, 16, 16);
        assert!((v.zoom - 0.25).abs() < 1e-6);
        let mut out = vec![0u32; 256];
        render(&img, &v, &mut out, 16, 16);
        assert!(out.iter().all(|&p| p == 0x000AC81E), "{:x?}", &out[..4]);
    }

    #[test]
    fn transparent_pixels_show_background() {
        let img = solid(2, 2, [255, 255, 255, 0]);
        let mut v = View::default();
        v.fit_to(2, 2, 2, 2);
        let mut out = vec![0u32; 4];
        render(&img, &v, &mut out, 2, 2);
        assert!(out.iter().all(|&p| p == BG_U32));
    }

    #[test]
    fn zoom_keeps_point_under_cursor() {
        let (iw, ih, ww, wh) = (400, 300, 200, 150);
        let mut v = View::default();
        v.fit_to(iw, ih, ww, wh); // zoom 0.5
        v.zoom_at(4.0, 100.0, 75.0, iw, ih, ww, wh); // -> 2.0
        let src_x = (100.0 - v.ox) / v.zoom;
        assert!((src_x - 200.0).abs() < 0.01, "{src_x}");
        assert!(!v.fit);
        // dézoomer en dessous de l'ajustement revient à fit
        v.zoom_at(0.1, 100.0, 75.0, iw, ih, ww, wh);
        assert!(v.fit);
    }

    #[test]
    fn pan_is_clamped() {
        let mut v = View::default();
        v.set_zoom_at(1.0, 50.0, 50.0, 400, 400, 100, 100);
        v.pan(10_000.0, 10_000.0, 400, 400, 100, 100);
        assert_eq!((v.ox, v.oy), (0.0, 0.0));
        v.pan(-10_000.0, -10_000.0, 400, 400, 100, 100);
        assert_eq!((v.ox, v.oy), (-300.0, -300.0));
    }
}
