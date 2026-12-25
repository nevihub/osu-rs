//! The settings panel's Language dropdown and the string lookup behind it: lazer's `Language` enum (its list
//! and its default), and lazers per-string fallback (an untranslated string draws its English text).
//!
//! lazer: osu.Game/Localisation/Language.cs (the enum, its descriptions and order),
//! osu.Game/Localisation/ResourceManagerLocalisationStore.cs Get (the per-string fallback),
//! osu.Game/Extensions/LanguageExtensions.cs ToCultureCode (the culture code of each member).
//!
//! The translations themselves are lazers shipped strings (MIT, ppy Pty Ltd), extracted by the oracle's
//! `language-strings` command into `lang_data.rs` (see that file's header). The lookup is keyed by the
//! English text osu-rs draws (lazers own fallback strings in its `*Strings.cs` files): a string with no
//! translation in the chosen language, and every string built with `format!` (lazers `{0}` formattables are
//! not in the table), keeps its English text. Where two different lazer strings share one English text but
//! translate differently in a language, that language's slot stays empty (see make_language_data.py).
//!
//! shortcut: the current language is one process-wide value (like lazers localisation manager), set by the
//! host from the saved setting and on a change; drawables built before the change keep their text until they
//! are rebuilt (lazers bindables update live). A test or host that changes it must set it back.

use std::sync::atomic::{AtomicUsize, Ordering};

/// One entry of lazer's `Language` enum: its member name (`de`, `pt_br`, ...), its culture code
/// (`LanguageExtensions.ToCultureCode`), and the dropdown text (`DescriptionAttribute`).
pub struct LanguageInfo {
    pub code: &'static str,
    pub culture: &'static str,
    pub description: &'static str,
}

/// Lazer’s language list, in enum order (the dropdown's items; `en` first is the default).
pub fn languages() -> &'static [LanguageInfo] {
    // The generated table holds (code, culture, description); the structs are built once.
    static CACHE: std::sync::OnceLock<Vec<LanguageInfo>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        crate::lang_data::LANGUAGE_INFO
            .iter()
            .map(|(code, culture, description)| LanguageInfo { code, culture, description })
            .collect()
    })
}

/// The index of the default language (lazer's `Bindable<Language>()` default, captured by the oracle).
pub fn default_language() -> usize {
    crate::lang_data::DEFAULT_LANGUAGE
}

/// The dropdown's item texts: every language's description, in enum order.
pub fn descriptions() -> Vec<String> {
    languages().iter().map(|l| l.description.to_string()).collect()
}

/// The language with culture code `culture` (as saved by the host, lazer's `FrameworkSetting.Locale`),
/// or the default when it names none of lazers languages.
pub fn index_of_culture(culture: &str) -> usize {
    // lazer: LanguageExtensions.TryParseCultureCode: "zh-tw" is zh_hant; codes compare case-insensitively
    // through the enum member names ("pt-BR" parses to pt_br).
    languages()
        .iter()
        .position(|l| l.culture.eq_ignore_ascii_case(culture) || l.code.replace('_', "-").eq_ignore_ascii_case(&culture.replace('_', "-")))
        .unwrap_or_else(default_language)
}

/// The culture code of language `index` (what the host saves).
pub fn culture(index: usize) -> &'static str {
    languages().get(index).map(|l| l.culture).unwrap_or("en")
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// The language the drawables built now draw their texts in (index into [`languages`]).
pub fn current() -> usize {
    let i = CURRENT.load(Ordering::Relaxed);
    if i < languages().len() { i } else { default_language() }
}

/// The host sets this from the saved setting at start, and when the player changes the dropdown.
pub fn set_current(index: usize) {
    CURRENT.store(index, Ordering::Relaxed);
}

/// For the start of a play: [`osu_render::rest_font_pages`] for the fonts the language is not written with (its pause menu and
/// notifications would decode their pages mid-play). Torus and Venera draw the play and its overlays; Inter and Noto stand in for
/// the characters Torus lacks.
pub fn rest_font_pages() {
    osu_render::rest_font_pages(resting(culture(current())));
}

fn resting(culture: &str) -> fn(&str) -> bool {
    match culture {
        "ja" | "ko" | "zh" | "zh-tw" => |_| false,
        "be" | "bg" | "el" | "pt" | "ru" | "sr" | "th" | "uk" | "vi" => |f| f.starts_with("Fonts.Noto.Noto-CJK") || f.ends_with("Hangul"),
        _ => |f| f.starts_with("Fonts.Inter.") || f.starts_with("Fonts.Noto."),
    }
}

/// The text `english` draws in language `lang`: lazers translation, or `english` itself when the string
/// has none there (lazers per-string fallback). Language 0 (English) is always the fallback text.
pub fn tr(lang: usize, english: &str) -> &str {
    if lang == 0 || lang >= languages().len() {
        return english;
    }
    match crate::lang_data::ENTRIES.binary_search_by(|(en, _)| (*en).cmp(english)) {
        Ok(i) => {
            let value = crate::lang_data::ENTRIES[i].1[lang];
            if value.is_empty() { english } else { value }
        }
        Err(_) => english,
    }
}

/// [`tr`] in the current language.
pub fn tr_current(english: &str) -> &str {
    tr(current(), english)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No text of any language needs a page that rests while a play runs.
    #[test]
    fn every_language_is_written_with_fonts_that_stay() {
        let dir = crate::manifest_dir().join("../../.assets/lazer");
        if !dir.join("Fonts.Torus.Torus-Regular.bin").exists() {
            return;
        }
        let fonts = crate::main_menu::events::try_load_fonts(&dir).unwrap();
        // (in the order the text falls back)
        let order = ["Torus.Torus-Regular", "Inter.Inter-Regular", "Noto.Noto-Basic", "Noto.Noto-Bopomofo", "Noto.Noto-CJK-Basic", "Noto.Noto-CJK-Compatibility", "Noto.Noto-Hangul", "Noto.Noto-Thai"];
        for (i, language) in languages().iter().enumerate() {
            let rests = resting(language.culture);
            for c in crate::lang_data::ENTRIES.iter().flat_map(|(english, texts)| english.chars().chain(texts[i].chars())).filter(|c| *c != '\n') {
                let font = order.iter().find(|f| fonts.has_glyph(f.split_once('.').unwrap().1, c));
                assert!(font.is_none_or(|f| !rests(&format!("Fonts.{f}"))), "{}: {c:?} is in {font:?}, which rests", language.culture);
            }
        }
        assert!(["Inter.Inter-Bold", "Noto.Noto-Basic", "Noto.Noto-Hangul"].iter().all(|f| resting("en")(&format!("Fonts.{f}"))));
        assert!(!resting("ru")("Fonts.Inter.Inter-Bold") && resting("ru")("Fonts.Noto.Noto-CJK-Basic"));
    }
}
