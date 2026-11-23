//! Décodage des images dans un thread séparé (l'UI ne bloque jamais).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use image::{DynamicImage, ImageDecoder, ImageReader};

/// Un niveau de pixels RGBA8 (non prémultiplié).
pub struct Level {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Level {
    /// Réduction par 2 (filtre boîte 2x2).
    fn halved(&self) -> Level {
        let nw = (self.w + 1) / 2;
        let nh = (self.h + 1) / 2;
        let mut px = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            let y0 = (y * 2).min(self.h - 1);
            let y1 = (y * 2 + 1).min(self.h - 1);
            for x in 0..nw {
                let x0 = (x * 2).min(self.w - 1);
                let x1 = (x * 2 + 1).min(self.w - 1);
                let idx = [(y0, x0), (y0, x1), (y1, x0), (y1, x1)];
                for c in 0..4 {
                    let mut s = 2u32;
                    for (yy, xx) in idx {
                        s += self.px[(yy * self.w + xx) * 4 + c] as u32;
                    }
                    px[(y * nw + x) * 4 + c] = (s >> 2) as u8;
                }
            }
        }
        Level { w: nw, h: nh, px }
    }
}

/// Image décodée + niveaux réduits (mipmaps) construits à la demande.
pub struct Image {
    pub base: Level,
    mips: RefCell<Vec<Level>>,
}

impl Image {
    pub fn from_rgba(w: usize, h: usize, px: Vec<u8>) -> Image {
        assert_eq!(px.len(), w * h * 4);
        Image { base: Level { w, h, px }, mips: RefCell::new(Vec::new()) }
    }

    pub fn width(&self) -> usize {
        self.base.w
    }
    pub fn height(&self) -> usize {
        self.base.h
    }

    /// Construit les niveaux jusqu'à `k` (ou le dernier possible) et renvoie le niveau réellement atteint.
    pub fn ensure_level(&self, k: usize) -> usize {
        let mut mips = self.mips.borrow_mut();
        while mips.len() < k {
            let last = mips.last().unwrap_or(&self.base);
            if last.w <= 1 && last.h <= 1 {
                break;
            }
            let next = last.halved();
            mips.push(next);
        }
        mips.len().min(k)
    }

    /// Exécute `f` sur le niveau `k` (0 = taille réelle). `k` doit avoir été validé par `ensure_level`.
    pub fn with_level<R>(&self, k: usize, f: impl FnOnce(&Level) -> R) -> R {
        if k == 0 {
            f(&self.base)
        } else {
            f(&self.mips.borrow()[k - 1])
        }
    }
}

pub fn decode(path: &Path) -> Result<Image, String> {
    let reader = ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    if let Some(o) = orientation {
        img.apply_orientation(o); // rotation EXIF
    }
    let rgba = img.into_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    if w == 0 || h == 0 {
        return Err("image vide".into());
    }
    Ok(Image::from_rgba(w, h, rgba.into_raw()))
}

type Callback = Box<dyn Fn(PathBuf, Result<Image, String>) + Send>;
type Queue = Arc<(Mutex<VecDeque<PathBuf>>, Condvar)>;

/// Thread de décodage avec file d'attente : `request` remplace toute la file
/// (la première image est la plus urgente, les suivantes sont du préchargement).
pub struct Loader {
    queue: Queue,
}

impl Loader {
    pub fn new(on_done: Callback) -> Loader {
        let queue: Queue = Arc::new((Mutex::new(VecDeque::new()), Condvar::new()));
        let q = queue.clone();
        thread::Builder::new()
            .name("decoder".into())
            .spawn(move || loop {
                let path = {
                    let (m, cv) = &*q;
                    let mut guard = m.lock().unwrap();
                    while guard.is_empty() {
                        guard = cv.wait(guard).unwrap();
                    }
                    guard.pop_front().unwrap()
                };
                let res = decode(&path);
                on_done(path, res);
            })
            .expect("thread de décodage");
        Loader { queue }
    }

    pub fn request(&self, paths: Vec<PathBuf>) {
        let (m, cv) = &*self.queue;
        *m.lock().unwrap() = paths.into();
        cv.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mips_average() {
        // damier noir/blanc 2x2 -> 1 pixel gris
        let px = vec![
            0, 0, 0, 255, 255, 255, 255, 255, //
            255, 255, 255, 255, 0, 0, 0, 255,
        ];
        let img = Image::from_rgba(2, 2, px);
        assert_eq!(img.ensure_level(1), 1);
        img.with_level(1, |l| {
            assert_eq!((l.w, l.h), (1, 1));
            assert_eq!(&l.px[..], &[128, 128, 128, 255]);
        });
    }

    #[test]
    fn mips_odd_size() {
        let img = Image::from_rgba(3, 5, vec![200; 3 * 5 * 4]);
        assert_eq!(img.ensure_level(2), 2);
        img.with_level(2, |l| assert_eq!((l.w, l.h), (1, 2)));
        // ne descend pas en dessous de 1x1
        assert!(img.ensure_level(20) < 20);
    }
}
