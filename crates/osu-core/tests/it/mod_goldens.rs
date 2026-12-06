//! `System.Random(seed)` of .NET, compared with the numbers lazer's runtime printed (`reference/golden/mod-probe.json`): Random,
//! Target Practice and the seeds of both depend on it being exact.

use std::path::Path;

use osu_core::DotNetRandom;

#[test]
fn dotnet_random_matches_the_oracle_streams() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/golden/mod-probe.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some(), "{} is missing; run make-golden.ps1 -Stage mods", path.display());
        return;
    };
    // one stream per line: {"seed":0,"doubles":[...]}. The numbers are read with `str::parse` (serde_json's default float reader can
    // be one unit in the last place off, and this test is about the last place).
    let mut streams = 0;
    for line in text.lines().filter(|l| l.contains("\"doubles\"")) {
        let seed: i32 = line.split("\"seed\":").nth(1).unwrap().split(',').next().unwrap().trim().parse().unwrap();
        let list = line.split("\"doubles\":[").nth(1).unwrap().split(']').next().unwrap();
        let mut rng = DotNetRandom::new(seed);
        let mut n = 0;
        for (i, want) in list.split(',').enumerate() {
            let want: f64 = want.trim().parse().unwrap();
            assert_eq!(rng.next_double(), want, "seed {seed}, value {i}");
            n += 1;
        }
        assert_eq!(n, 24);
        streams += 1;
    }
    assert!(streams >= 6, "only {streams} streams in {}", path.display());
}
