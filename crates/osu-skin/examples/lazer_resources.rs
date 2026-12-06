//! Lists or extracts the resources of a lazer install.
//! `cargo run -p osu-skin --release --example lazer_resources -- list <dll>`
//! `cargo run -p osu-skin --release --example lazer_resources -- extract <lazer dir> <out root>`
use osu_skin::lazer_resources as lr;
use std::path::PathBuf;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("list") => {
            let mut f = std::fs::File::open(&a[1]).expect("open");
            let mut v = lr::list_resources(&mut f).expect("parse");
            v.sort_by(|x, y| x.name.cmp(&y.name));
            for e in v {
                println!("{}\t{}", e.len, e.name);
            }
        }
        Some("extract") => {
            let install = lr::find_lazer_in(&[PathBuf::from(&a[1])]).expect("lazer");
            let t = std::time::Instant::now();
            let ex = lr::ensure_extracted(&install, std::path::Path::new(&a[2])).expect("extract");
            println!("{:?} in {:?}", ex, t.elapsed());
        }
        Some("compare") => {
            // compare <extracted lazer folder> <reference folder>: counts of matched, missing, extra, differing.
            let (got, want) = (std::path::Path::new(&a[1]), std::path::Path::new(&a[2]));
            let c = lr::compare_dirs(got, want).expect("compare");
            println!("matched {} missing {} extra {} differing {}", c.matched, c.missing.len(), c.extra.len(), c.differing.len());
            for (k, v) in [("missing", &c.missing), ("extra", &c.extra), ("differing", &c.differing)] {
                for n in v {
                    println!("  {k}: {n}");
                }
            }
        }
        _ => eprintln!("usage: list <dll> | extract <lazer dir> <out root> | compare <extracted> <reference>"),
    }
}
