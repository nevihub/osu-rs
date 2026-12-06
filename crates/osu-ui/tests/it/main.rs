include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));

mod common;
mod framework_fixtures;
mod invalidation_fuzz;
mod invalidation_units;
mod path_and_lifetime;
mod proxy;
mod snapshot;
mod text_input_units;
mod units;
