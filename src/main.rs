use std::env;
use std::path::Path;
use raylib::prelude::*;

fn main() {
    let args: Vec<String> = env::args().collect();
    let image_path = match args.get(1) {
        Some(p) => p,
        None => {
            eprintln!("Usage: mon_lecteur <chemin_image>");
            return;
        }
    };

    if !Path::new(image_path).exists() {
        eprintln!("Fichier introuvable : {}", image_path);
        return;
    }

    let img = match Image::load_image(image_path) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("Erreur de chargement de l'image : {}", e);
            return;
        }
    };

    let (mut rl, thread) = raylib::init()
        .size(img.width(), img.height())
        .title("Visionneuse")
        .build();

    rl.set_target_fps(60);

    let texture = match rl.load_texture_from_image(&thread, &img) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Erreur GPU : {}", e);
            return;
        }
    };

    while !rl.window_should_close() {
        let mut d = rl.begin_drawing(&thread);
        d.clear_background(Color::BLACK);
        d.draw_texture(&texture, 0, 0, Color::WHITE);
    }
}