#[cfg(unix)]
#[test]
fn the_play_date_uses_the_offset_at_that_instant() {
    use osu_app::lazer_flow::local_date;
    use osu_lazer::results::data::LocalDateTime;
    // Exercise both time changes without changing the running test process's timezone.
    const ZONE: &str = "EST5EDT,M3.2.0/2,M11.1.0/2";
    if std::env::var("TZ").as_deref() != Ok(ZONE) {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "local_time::the_play_date_uses_the_offset_at_that_instant"])
            .env("TZ", ZONE)
            .output()
            .unwrap();
        assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"), "{out:?}");
        return;
    }
    for (millis, year, month, day, hour, minute) in [
        (0, 1969, 12, 31, 19, 0),
        (951_868_800_000, 2000, 2, 29, 19, 0),
        (1_710_053_999_999, 2024, 3, 10, 1, 59),
        (1_710_054_000_000, 2024, 3, 10, 3, 0),
        (1_730_613_599_999, 2024, 11, 3, 1, 59),
        (1_730_613_600_000, 2024, 11, 3, 1, 0),
    ] {
        assert_eq!(local_date(millis), Some(LocalDateTime { year, month, day, hour, minute }));
    }
}
