// Shared by every test binary that needs reference data, lazer assets, Python or a GPU: `include!` it at the top of the binary's root
// (`include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));`).
//
// A missing prerequisite FAILS the test, so a green run always means the compare ran. Only `OSU_RS_ALLOW_SKIP=1` turns it into a
// printed `SKIPPED:` line; the acceptance run never sets it.
#[allow(unused_macros)]
macro_rules! skipped {
    ($($arg:tt)*) => {{
        let msg = format!($($arg)*);
        if std::env::var_os("OSU_RS_ALLOW_SKIP").is_some_and(|v| v == "1") {
            eprintln!("SKIPPED: {msg}");
        } else {
            panic!("missing prerequisite (OSU_RS_ALLOW_SKIP=1 would skip this check): {msg}");
        }
    }};
}
