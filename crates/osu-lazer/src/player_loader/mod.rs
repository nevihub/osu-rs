//! The player loader, ported from lazer's `Screens/Play/PlayerLoader.cs` and its parts, on `osu-ui`.
//!
//! lazer: osu.Game/Screens/Play/PlayerLoader.cs, BeatmapMetadataDisplay.cs, PlayerLoaderDisclaimer.cs, PlayerSettings/*
//!
//! See [`screen`] for the frame order and the app's part. `slice` runs it on a stepped clock in the oracle's dump shape.

pub mod autosize;
pub mod disclaimer;
pub mod events;
pub mod metadata;
pub mod screen;
pub mod settings;
pub mod slice;
pub mod widgets;

pub use events::{BackgroundRequest, BeatmapStatus, FilterRequest, LoaderBeatmap, LoaderConfig, LoaderSettings, Outbox, PlayerLoaderEvent};
pub use screen::{LoaderAssets, LoaderInput, PlayerLoaderScreen};
