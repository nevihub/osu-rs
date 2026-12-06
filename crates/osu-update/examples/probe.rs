//! One real request, by hand: `cargo run -p osu-update --example probe`. Prints what the update check would see right now (a 404 while the
//! repository is private). Not run by the tests, which never touch the network.

use osu_update::http::Http;
use osu_update::updater::RELEASES_URL;

fn main() {
    let http = osu_update::UreqHttp::new("osu-rs/probe");
    match http.get_text(RELEASES_URL, 4 << 20) {
        Ok(body) => println!("ok, {} bytes: {}", body.len(), body.chars().take(200).collect::<String>()),
        Err(e) => println!("error: {e}"),
    }
}
