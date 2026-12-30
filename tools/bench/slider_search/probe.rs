use osu_core::{HitObjectKind, Mods, load_playable};
use std::{fs, hint::black_box, time::Instant};

fn main() {
    let mut files: Vec<_> = fs::read_dir(std::env::args().nth(2).unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "osu"))
        .collect();
    files.sort();
    let mode = std::env::args().nth(1).unwrap();
    let mut maps = Vec::new();
    let mut signature = Vec::new();
    let mut sliders = 0;
    for file in files {
        let heavy = file.file_stem().unwrap() == "long_hard";
        if (mode == "train" && !heavy) || (mode == "holdout" && heavy) {
            continue;
        }
        let bytes = fs::read(file).unwrap();
        let map = load_playable(&bytes, &Mods::none()).unwrap();
        if mode == "check" {
            // Cover metadata, timing, samples and playable objects as well as raw geometry.
            signature.extend(osu_core::golden::md5_hex(format!("{map:?}").as_bytes()).bytes());
            for obj in &map.objects {
                if let HitObjectKind::Slider(s) = &obj.kind {
                    sliders += 1;
                    signature.extend(s.path.calculated_distance().to_le_bytes());
                    signature.extend(s.path.distance().to_le_bytes());
                    signature.extend((s.path.calculated_path().len() as u64).to_le_bytes());
                    for v in s.path.calculated_path() {
                        signature.extend(v.x.to_le_bytes());
                        signature.extend(v.y.to_le_bytes());
                    }
                }
            }
        }
        maps.push(bytes);
    }
    assert_eq!(
        maps.len(),
        match mode.as_str() {
            "train" => 1,
            "holdout" => 15,
            "check" => 16,
            _ => panic!("bad mode"),
        }
    );
    if mode == "check" {
        assert!(sliders > 100);
        println!(
            "{} maps, {sliders} sliders, {}",
            maps.len(),
            osu_core::golden::md5_hex(&signature)
        );
        return;
    }
    let rounds = if mode == "train" { 60 } else { 6 };
    let start = Instant::now();
    for _ in 0..rounds {
        for bytes in &maps {
            black_box(load_playable(black_box(bytes), &Mods::none()).unwrap());
        }
    }
    println!(
        "{}",
        start.elapsed().as_secs_f64() * 1000.0 / f64::from(rounds)
    );
}
