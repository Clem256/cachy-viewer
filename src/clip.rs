use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};

pub enum Job {
    Text(String),
    PngFile(PathBuf),
    Rgba { w: u32, h: u32, px: Vec<u8> },
}

fn tools(text: bool) -> Vec<(&'static str, Vec<&'static str>)> {
    let wl = ("wl-copy", if text { vec![] } else { vec!["--type", "image/png"] });
    let x = (
        "xclip",
        if text {
            vec!["-selection", "clipboard", "-t", "UTF8_STRING", "-i"]
        } else {
            vec!["-selection", "clipboard", "-t", "image/png", "-i"]
        },
    );
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        vec![wl, x]
    } else {
        vec![x, wl]
    }
}

fn run(tool: &str, args: &[&str], data: &[u8]) -> std::io::Result<()> {
    let mut child = Command::new(tool)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    child.stdin.take().expect("stdin").write_all(data)?;
    // wl-copy and xclip fork into the background to keep serving the clipboard
    let st = child.wait()?;
    if st.success() {
        Ok(())
    } else {
        Err(std::io::Error::new(ErrorKind::Other, format!("{tool} failed")))
    }
}

pub fn perform(job: Job) -> Result<(), String> {
    let (text, data) = match job {
        Job::Text(s) => (true, s.into_bytes()),
        Job::PngFile(p) => (false, std::fs::read(&p).map_err(|e| e.to_string())?),
        Job::Rgba { w, h, px } => {
            let mut out = Vec::new();
            PngEncoder::new(&mut out)
                .write_image(&px, w, h, ExtendedColorType::Rgba8)
                .map_err(|e| e.to_string())?;
            (false, out)
        }
    };
    let mut missing = Vec::new();
    for (tool, args) in tools(text) {
        match run(tool, &args, &data) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => missing.push(tool),
            Err(e) => return Err(e.to_string()),
        }
    }
    Err(format!("{} not found: sudo pacman -S wl-clipboard xclip", missing.join(" / ")))
}