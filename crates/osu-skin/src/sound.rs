//! Sample lookup names and raw sample bytes. Nothing here decodes audio.

/// The extensions lazer tries after the bare name, in this order.
/// lazer: osu.Framework SampleStore (`wav`, `mp3`) and Skin.RecycleSamples (`ogg` added last, "wav -> mp3 -> ogg").
pub const SAMPLE_EXTENSIONS: [&str; 3] = ["wav", "mp3", "ogg"];

/// A found sample file.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    /// The lookup name that matched (for example `normal-hitnormal`).
    pub lookup: String,
    /// The skin file used, as listed; `None` for a sample lazer silences without any file
    /// (a layered hit sound when the skin sets `LayeredHitSounds: 0`).
    pub file: Option<String>,
    /// The file as stored (wav, mp3 or ogg; not checked).
    pub bytes: Vec<u8>,
    /// Silent on purpose: the sample was found, so lazer stops looking, but it plays nothing.
    /// True for an empty file, a wav whose `data` chunk holds no samples (a 44-byte header-only file),
    /// and the layered-hit-sound case above. STRONG: lazer's `SampleStore.Get` returns a sample for any
    /// non-null byte array and BASS plays a sample that failed to load as nothing.
    pub silent: bool,
}

/// lazer: HitSampleInfo (the parts that decide file names).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HitSample {
    /// `hitnormal`, `hitwhistle`, `hitfinish`, `hitclap`, `sliderslide`, `slidertick`, `sliderwhistle`.
    pub name: String,
    /// `normal`, `soft` or `drum`.
    pub bank: String,
    /// The custom sample set suffix (`2`, `3`, ...), `None` for set 0 and 1. lazer:
    /// `LegacyHitSampleInfo` uses `customSampleBank >= 2 ? customSampleBank.ToString() : null`.
    pub suffix: Option<String>,
    /// lazer: `LegacyHitSampleInfo.IsLayered` (the extra normal sound under an addition).
    pub is_layered: bool,
}

impl HitSample {
    pub fn new(bank: &str, name: &str) -> Self {
        HitSample { name: name.to_string(), bank: bank.to_string(), suffix: None, is_layered: false }
    }

    /// lazer: HitSampleInfo.LookupNames.
    pub fn lookup_names(&self) -> Vec<String> {
        let mut v = Vec::new();
        if let Some(s) = self.suffix.as_deref().filter(|s| !s.is_empty()) {
            v.push(format!("Gameplay/{}-{}{}", self.bank, self.name, s));
        }
        v.push(format!("Gameplay/{}-{}", self.bank, self.name));
        v.push(format!("Gameplay/{}", self.name));
        v
    }

    /// The names to try, in order. lazer: LegacySkin.getLegacyLookupNames.
    ///
    /// `use_custom_sample_banks` is true for a beatmap skin and false for a user skin (and the classic fallback).
    pub fn legacy_lookup_names(&self, use_custom_sample_banks: bool) -> Vec<String> {
        let mut names = fallback_sample_names(&self.lookup_names());
        if let Some(suffix) = self.suffix.as_deref().filter(|s| !s.is_empty()) {
            // lazer: a skin that can use custom banks MUST use the suffix; one that cannot MUST NOT.
            names.retain(|n| n.ends_with(suffix) == use_custom_sample_banks);
        }
        // "universal" sample as the last resort.
        names.push(self.name.clone());
        names
    }
}

/// lazer: LegacySkin.getFallbackSampleNames: the name, then its last `/` piece.
pub fn fallback_sample_names(names: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for n in names {
        out.push(n.clone());
        out.push(n.rsplit('/').next().unwrap_or(n).to_string());
    }
    out
}

/// True when the bytes play nothing: empty, or a RIFF/WAVE file with no sample data.
pub fn is_silent(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return true;
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        let mut pos = 12usize;
        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let size = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
            let body = pos + 8;
            if id == b"data" {
                // An empty chunk, or one cut off right at its start, holds no samples.
                return size == 0 || body >= bytes.len();
            }
            pos = body.saturating_add(size).saturating_add(size & 1);
        }
        return true; // no data chunk at all
    }
    false
}
