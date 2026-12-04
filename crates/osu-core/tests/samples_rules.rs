//! Rules for resolving hit sounds from timing points, on small maps written inline. The golden files
//! (`golden_samples.rs`) check the same rules against lazer on real maps.

use osu_core::{load_playable, Bank, HitObjectKind, Mods, PlayableBeatmap, SampleName};

fn map(general: &str, timing: &[&str], objects: &[&str]) -> PlayableBeatmap {
    let text = format!(
        "osu file format v14\n\n[General]\n{general}\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n{}\n\n[HitObjects]\n{}\n",
        timing.join("\n"),
        objects.join("\n")
    );
    load_playable(text.as_bytes(), &Mods::from_codes("NM").unwrap()).expect("map loads")
}

#[test]
fn an_object_sees_the_next_timing_point_five_milliseconds_early() {
    let m = map(
        "SampleSet: Normal",
        &["0,500,4,1,0,100,1,0", "1000,500,4,2,0,40,1,0"],
        &["10,10,994,1,0", "10,10,995,1,0", "10,10,1000,1,0"],
    );
    let bank = |i: usize| (m.objects[i].samples[0].bank, m.objects[i].samples[0].volume);
    assert_eq!(bank(0), (Bank::Normal, 100));
    assert_eq!(bank(1), (Bank::Soft, 40));
    assert_eq!(bank(2), (Bank::Soft, 40));
}

#[test]
fn volume_is_clamped_to_the_bindable_range_and_object_volume_is_not() {
    let m = map("", &["0,500,4,1,0,250,1,0", "1000,500,4,1,0,-9,1,0"], &["10,10,0,1,0", "10,10,1500,1,0", "10,10,1600,1,0,0:0:0:120:"]);
    assert_eq!(m.objects[0].samples[0].volume, 100);
    assert_eq!(m.objects[1].samples[0].volume, 0);
    assert_eq!(m.objects[2].samples[0].volume, 120);
}

#[test]
fn short_timing_lines_use_the_general_defaults_and_unknown_sets_keep_their_number() {
    let m = map("SampleSet: Drum\nSampleVolume: 33", &["0,500", "1000,500,4,9,0,50"], &["10,10,0,1,0", "10,10,1500,1,0"]);
    assert_eq!((m.objects[0].samples[0].bank, m.objects[0].samples[0].volume), (Bank::Drum, 33));
    assert_eq!(m.objects[1].samples[0].bank, Bank::Other(9));
    assert_eq!(m.objects[1].samples[0].lookup_names().next().unwrap().to_string(), "Gameplay/9-hitnormal");
}

#[test]
fn without_timing_points_the_default_applies() {
    let m = map("SampleSet: Soft", &[], &["10,10,0,1,0"]);
    assert_eq!((m.objects[0].samples[0].bank, m.objects[0].samples[0].volume), (Bank::Normal, 100));
}

#[test]
fn slider_nodes_use_the_timing_point_at_their_own_time() {
    // Beat length 500, slider multiplier 1.4: 140 px per 500 ms... the slider (280 px, 2 spans) spans 1000 ms.
    let m = map(
        "",
        &["0,500,4,1,0,100,1,0", "1100,500,4,2,0,50,1,0", "1990,500,4,3,0,20,1,0"],
        &["100,100,1000,2,0,L|240:100,2,140"],
    );
    let HitObjectKind::Slider(s) = &m.objects[0].kind else { panic!("slider") };
    assert_eq!(s.node_samples.len(), 3);
    let at = |i: usize| (s.node_samples[i][0].bank, s.node_samples[i][0].volume);
    // head 1000+5: first point; repeat at 1500+5: soft point from 1100; tail at 2000+5: drum point from 1990.
    assert_eq!(at(0), (Bank::Normal, 100));
    assert_eq!(at(1), (Bank::Soft, 50));
    assert_eq!(at(2), (Bank::Drum, 20));
    // The slider's own sounds, its ticks and its sliding loop use the point at start + 6.
    assert_eq!(m.objects[0].samples[0].bank, Bank::Normal);
    assert_eq!(s.tick_sample.as_ref().unwrap().name, SampleName::SliderTick);
    assert_eq!(s.sliding_samples[0].name, SampleName::SliderSlide);
    assert_eq!(s.tail_samples[0].bank, Bank::Drum);
    // The tail circle has no sample of its own; heads and repeats take their node's.
    let nested: Vec<_> = (0..s.nested.len()).map(|i| (s.nested[i].kind, s.nested_samples(i).len())).collect();
    assert!(nested.iter().all(|(k, n)| match k {
        osu_core::NestedKind::Tail => *n == 0,
        _ => *n >= 1,
    }));
}

#[test]
fn spinner_bonus_sample_follows_the_first_addition() {
    // Sound type 2 (whistle) with sets soft/drum: bonus ticks take the whistle's bank and volume (the drum), not the normal's.
    let m = map("", &["0,500,4,1,0,100,1,0"], &["256,192,1000,12,2,8000,2:3:0:70:"]);
    let HitObjectKind::Spinner(s) = &m.objects[0].kind else { panic!("spinner") };
    assert_eq!((s.bonus_sample.name, s.bonus_sample.bank, s.bonus_sample.volume), (SampleName::SpinnerBonus, Bank::Drum, 70));
    assert_eq!((s.spinning_samples[0].name, s.spinning_samples[0].bank), (SampleName::SpinnerSpin, Bank::Soft));
    assert_eq!(s.bonus_max_sample.name, SampleName::SpinnerBonusMax);
    let bonus = s.ticks.iter().position(|t| t.bonus).expect("a bonus tick");
    assert_eq!(s.tick_samples(bonus).len(), 1);
    assert!(s.tick_samples(0).is_empty());
}
