use std::fs::File;
use std::io::BufReader;
use std::path::Path;

const MAX_VALUE: usize = 512 * 1024;

pub fn png_text(path: &Path) -> Vec<(String, String)> {
    let Ok(f) = File::open(path) else { return Vec::new() };
    let Ok(reader) = png::Decoder::new(BufReader::new(f)).read_info() else { return Vec::new() };
    let info = reader.info();
    let mut out = Vec::new();
    for c in &info.uncompressed_latin1_text {
        out.push((c.keyword.clone(), c.text.clone()));
    }
    for c in &info.compressed_latin1_text {
        if let Ok(t) = c.get_text() {
            out.push((c.keyword.clone(), t));
        }
    }
    for c in &info.utf8_text {
        if let Ok(t) = c.get_text() {
            out.push((c.keyword.clone(), t));
        }
    }
    for (_, v) in out.iter_mut() {
        if v.len() > MAX_VALUE {
            let mut cut = MAX_VALUE;
            while !v.is_char_boundary(cut) {
                cut -= 1;
            }
            v.truncate(cut);
        }
    }
    out
}

pub fn describe(pairs: &[(String, String)]) -> Vec<String> {
    let mut lines = Vec::new();
    for (key, val) in pairs {
        let v = val.trim();
        if v.is_empty() {
            continue;
        }
        if key == "workflow" {
            lines.push(format!("workflow ComfyUI : {} Ko (non affiché)", v.len() / 1024 + 1));
        } else if key == "prompt" && v.starts_with('{') {
            let found = comfy_summary(v);
            if found.is_empty() {
                lines.push(format!("{key} : (JSON ComfyUI, rien d'extractible)"));
            } else {
                lines.push("ComfyUI :".to_string());
                lines.extend(found);
            }
        } else {
            let mut it = v.lines();
            if let Some(first) = it.next() {
                lines.push(format!("{key} : {first}"));
            }
            lines.extend(it.map(|l| l.to_string()));
        }
    }
    lines
}

const COMFY_KEYS: &[&str] = &[
    "text", "ckpt_name", "unet_name", "lora_name", "sampler_name", "scheduler", "steps", "cfg", "seed",
    "noise_seed", "denoise", "width", "height",
];

pub fn comfy_summary(json: &str) -> Vec<String> {
    let b = json.as_bytes();
    let mut i = 0;
    let mut out: Vec<String> = Vec::new();
    while i < b.len() {
        if b[i] != b'"' {
            i += 1;
            continue;
        }
        let (s, end) = parse_string(b, i);
        i = end;
   
        let mut j = i;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= b.len() || b[j] != b':' {
            continue;
        }
        j += 1;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= b.len() {
            break;
        }
        let interesting = COMFY_KEYS.contains(&s.as_str());
        if b[j] == b'"' {
            let (v, end) = parse_string(b, j);
            i = end;
            if interesting && !v.trim().is_empty() {
                push_unique(&mut out, format!("  {s} : {v}"));
            }
        } else if b[j] == b'-' || b[j].is_ascii_digit() {
            let mut k = j;
            while k < b.len() && (b[k].is_ascii_digit() || matches!(b[k], b'-' | b'+' | b'.' | b'e' | b'E')) {
                k += 1;
            }
            if interesting {
                push_unique(&mut out, format!("  {s} : {}", &json[j..k]));
            }
            i = k;
        } else {
            i = j; 
        }
    }
    out
}

fn push_unique(out: &mut Vec<String>, line: String) {
    if !out.contains(&line) {
        out.push(line);
    }
}

fn parse_string(b: &[u8], start: usize) -> (String, usize) {
    let mut out: Vec<u8> = Vec::new();
    let mut i = start + 1;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                break;
            }
            b'\\' if i + 1 < b.len() => {
                i += 1;
                match b[i] {
                    b'n' => out.push(b'\n'),
                    b't' => out.push(b'\t'),
                    b'r' => {}
                    b'u' if i + 4 < b.len() => {
                        let hex = std::str::from_utf8(&b[i + 1..i + 5]).unwrap_or("");
                        let ch = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).unwrap_or('?');
                        let mut buf = [0u8; 4];
                        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        i += 4;
                    }
                    c => out.push(c),
                }
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    (String::from_utf8_lossy(&out).into_owned(), i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comfy_extracts_prompt_and_params() {
        let json = r#"{"3":{"inputs":{"seed":123456,"steps":20,"cfg":7.5,"sampler_name":"euler","model":["4",0],"positive":["6",0]},"class_type":"KSampler"},
            "4":{"inputs":{"ckpt_name":"sdxl_base.safetensors"},"class_type":"CheckpointLoaderSimple"},
            "6":{"inputs":{"text":"a \"red\" fox\nin snow café","clip":["4",1]},"class_type":"CLIPTextEncode"}}"#;
        let l = comfy_summary(json);
        assert!(l.contains(&"  seed : 123456".to_string()), "{l:?}");
        assert!(l.contains(&"  cfg : 7.5".to_string()));
        assert!(l.contains(&"  ckpt_name : sdxl_base.safetensors".to_string()));
        assert!(l.contains(&"  text : a \"red\" fox\nin snow café".to_string()), "{l:?}");
        assert!(!l.iter().any(|x| x.contains("positive")));
    }

    #[test]
    fn describe_a1111_text() {
        let p = vec![("parameters".to_string(), "a cat\nNegative prompt: blurry\nSteps: 20, Seed: 42".to_string())];
        let d = describe(&p);
        assert_eq!(d[0], "parameters : a cat");
        assert_eq!(d[2], "Steps: 20, Seed: 42");
    }

    #[test]
    fn png_roundtrip_text_chunks() {
        let dir = std::env::temp_dir().join(format!("cachy-meta-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.png");
        {
            let f = std::fs::File::create(&path).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), 1, 1);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.add_text_chunk("parameters".into(), "hello seed 7".into()).unwrap();
            enc.add_itxt_chunk("note".into(), "é accentué".into()).unwrap();
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[1, 2, 3, 255]).unwrap();
        }
        let got = png_text(&path);
        assert!(got.contains(&("parameters".to_string(), "hello seed 7".to_string())), "{got:?}");
        assert!(got.iter().any(|(k, v)| k == "note" && v == "é accentué"), "{got:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
