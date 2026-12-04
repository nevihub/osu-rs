//! Which skin supplies which element, and the lazer line the rule comes from.
//!
//! This module holds no code. Every row is STRONG (read in the source under `reference/upstream/osu/osu.Game`);
//! none is PROVEN yet, because the oracle does not print skin lookups. Paths are relative to
//! `Skinning/` unless they start with `Screens/`, `Rulesets/` or `Skinning/` explicitly.
//! `Osu` = `Rulesets/Osu/Skinning/Legacy`. Line numbers are those of the vendored copy named in `upstream.lock`.
//!
//! "Layer" = one skin of the stack: 0 is the user's skin, 1 the optional fallback (lazer: `DefaultClassicSkin`).
//! "Per layer" = lazer asks each layer's transformer alone and takes the first one that has the thing;
//! "chain" = lazer asks all layers one after another for each piece.
//!
//! | Element | Rule | lazer source |
//! |---|---|---|
//! | Sources | user skin, then classic default (only when the user skin is a legacy skin), then Triangles | `SkinManager.cs` 332-347 |
//! | File lookup | name lowercased, `\` to `/`; of two names that differ in case the last listed wins | `LegacySkin.cs` 658-694 |
//! | Image | try `<name>@2x` (scale 2) then `<name>`; candidates exact, `.png`, `.jpg`; first existing file only | `LegacySkin.cs` 658-694 |
//! | 1x1 image | counts as found and hides the element | `LegacySkin.cs` 658-694 |
//! | Animation | frames `<name><sep>0..n` until the first gap, all from the first layer that has `<name><sep>0` or `<name>` | `LegacySkinExtensions.cs` 22-110 |
//! | Frame length | `AnimationFramerate` > 0 gives 1000/rate, else 1000/count, only where the element applies the config; else 1000/60 | `LegacySkinExtensions.cs` 224-236 |
//! | Max size | centred crop of the image, in display units | `LegacySkinExtensions.cs` 112-130 |
//! | skin.ini | BOM dropped, lines before a header go to `[General]`, unknown section stays in `[General]`, comments cut at `//` except `[Metadata]` | `LegacyDecoder.cs` 41-80, 120-155 |
//! | skin.ini version | no file 2.7; file without `Version` 1.0; `latest` 2.7; number parsed without sign | `LegacySkinDecoder.cs` |
//! | Config lookup | bool: `bool.TryParse` else non-zero int; float: Float+AllowThousands; int: `int.Parse` | `LegacySkin.cs` 337-381 |
//! | Combo colours | `Combo1..8` append in file order; none set gives the four defaults | `SkinConfiguration.cs` 46-76 |
//! | Hit circle gate | the first layer with `hitcircle` provides circle, slider head/tail, body, reverse arrow | `OsuLegacySkinTransformer.cs` 44, 57 |
//! | Circle pieces | provider layer picks `sliderstartcircle`/`sliderendcircle` or `hitcircle`; overlay is `<name>overlay` through the chain, capped 256x256 | `LegacyMainCirclePiece.cs` 78-102 |
//! | Overlay above number | `HitCircleOverlayAboveNumber`, or the typo `...Numer`, default true | `LegacyMainCirclePiece.cs` 123; `OsuLegacySkinTransformer.cs` 311-321 |
//! | Hit circle number | gated per layer by its own `<prefix>-0`; glyphs resolve through the chain; scale 0.8, glyph max 320 | `OsuLegacySkinTransformer.cs` 264-274; `LegacySpriteText.cs` 84-130 |
//! | Fonts | hitcircle `default` overlap -2; score and combo `score` overlap 0; scoreentry `scoreentry` overlap 1; `,` `.` `%` are `comma` `dot` `percent` | `LegacySkinExtensions.cs` 136-182; `LegacySkin.cs` |
//! | Approach circle | chain lookup `approachcircle`; none in the classic spinner when `spinner-top` comes from classic | `OsuLegacySkinTransformer.cs` 286-290; `LegacyApproachCircle.cs` 25-27 |
//! | Reverse arrow | chain; black on light combo colours when the image is the classic one; version <= 1 rotates | `LegacyReverseArrow.cs` 39-56 |
//! | Follow point | per layer, `followpoint` frames, capped 128x64, config frame rate | `OsuLegacySkinTransformer.cs` 168-170 |
//! | Slider score point | per layer, `sliderscorepoint` | `OsuLegacySkinTransformer.cs` 172-173 |
//! | Follow circle | per layer, `sliderfollowcircle` frames, capped 384 | `OsuLegacySkinTransformer.cs` 175-180 |
//! | Slider ball | per layer: frames `sliderb0..`, `sliderb-nd`, `sliderb-spec` from the one layer; colour `SliderBall`; tint from combo only when `AllowSliderBallTint` is true; classic gives (2,170,255) and tint | `OsuLegacySkinTransformer.cs` 182-186; `LegacySliderBall.cs` 45-69, 91; `DefaultLegacySkin.cs` 30-45 |
//! | Cursor | per layer: `cursor`, `cursormiddle` of the same layer; 1.6 factor on `cursor`, `cursormiddle`, `cursortrail`, `star2` | `OsuLegacySkinTransformer.cs` 218-228, 252-256; `LegacyCursor.cs` 34-47 |
//! | Cursor trail | per layer; separate stamps when the cursor layer has no `cursormiddle`, else additive smooth trail | `LegacyCursorTrail.cs` 37-59 |
//! | Cursor flags | `CursorExpand`, `CursorRotate`, `CursorCentre` through the chain | `OsuCursor.cs` 118 |
//! | Spinner | per layer: `spinner-top` gives the new style unless `spinner-background` exists (old style) | `OsuLegacySkinTransformer.cs` 276-284; `LegacyNewStyleSpinner.cs` 50-93; `LegacyOldStyleSpinner.cs` 35-76 |
//! | Spinner config | `SpinnerFrequencyModulate`, `SpinnerNoBlink`, `SpinnerBackground` colour | `LegacySpinner.cs` 77, 93, 102 |
//! | Hit results | per layer: `hit0` `hit50` `hit100` `hit300` frames and `particle*`; skin without the hit image gets nothing from this layer | `LegacySkin.cs` 588-625, 627-651 |
//! | Slider ticks | version below 2.0: `sliderpoint30`/`sliderpoint10`; a missing miss image draws nothing and stops the search | `OsuLegacySkinTransformer.cs` 132-163 |
//! | Health bar | layer with `scorebar-bg`; new style when `scorebar-marker` is present | `LegacyHealthDisplay.cs` 39-45, 91, 165-175 |
//! | Lighting | `lighting` through the chain | `SkinnableLighting.cs`; `Skin.cs` 240-241 |
//! | Samples | names `Gameplay/{bank}-{name}`, `Gameplay/{name}`, `{name}`; each also by its last `/` piece; extensions bare, `.wav`, `.mp3`, `.ogg` | `LegacySkin.cs` 696-753 |
//! | Sample sets | a user skin ignores the suffix; a beatmap skin requires it (`UseCustomSampleBanks`) | `LegacySkin.cs` 696-753 |
//! | Silent sample | a found file with no sound data stops the search and plays nothing | `LegacySkin.cs` 696-753 |
//! | Layered hit sounds | `LayeredHitSounds: 0` turns each layered sample into silence | `LegacySkin.cs` 696-753 |
//! | Providing resources | a layer takes part only when it provides legacy resources | `OsuLegacySkinTransformer.cs` 20; `RulesetSkinProvidingContainer.cs` 79-112 |
//!
//! Config keys lazer ignores (STRONG): `SliderBallFlip` and `SliderStyle` are set only by `RetroSkin` and never read.
