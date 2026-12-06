using System;
using System.Collections.Generic;
using System.Linq;
using osu.Framework.Allocation;
using osu.Framework.Audio;
using osu.Framework.Bindables;
using osu.Framework.Configuration;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Framework.Graphics.Sprites;
using osu.Framework.Input.Handlers.Mouse;
using osu.Framework.Localisation;
using osu.Framework.Platform;
using osu.Game.Configuration;
using osu.Game.Graphics;
using osu.Game.Graphics.UserInterfaceV2;
using osu.Game.Input;
using osu.Game.Localisation;
using osu.Game.Overlays.Mods.Input;
using osu.Game.Overlays;
using osu.Game.Overlays.Settings;
using osu.Game.Overlays.Settings.Sections;
using osu.Game.Overlays.Settings.Sections.Input;
using osu.Game.Rulesets;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Configuration;
using osu.Game.Rulesets.Osu.UI;
using osu.Game.Rulesets.Scoring;
using osu.Game.Rulesets.UI;
using osu.Game.Overlays.Settings.Sections.Gameplay;

namespace LazerOracle
{
    /// <summary>
    /// The sections of <see cref="OracleSettingsPanel"/> after General's Language: lazer's own classes where they run in the headless host,
    /// copies of lazer's item lists where they need a window, an account or a game screen.
    ///
    /// A control that osu-rs has no feature for is shown <c>Disabled</c> (the bindable's own flag): lazer draws every control the same way in that
    /// state, and osu-rs's panel (crates/osu-lazer/src/settings/sections.rs, `unavailable`) draws the same controls disabled. The list of what is
    /// disabled is in this file (calls to <see cref="Off{T}"/> and `Enabled.Value = false`) and in that one; keep them equal.
    /// </summary>
    internal static class Oracle
    {
        private static readonly List<Action> pending = new List<Action>();

        /// <summary>Marks <paramref name="b"/> to be disabled once the sections have loaded: <c>FormSliderBar</c> sets its bindable in <c>LoadComplete</c>, which throws on a disabled one
        /// (lazer disables such bindables later too, MouseSettings does it in its own LoadComplete).</summary>
        public static Bindable<T> Off<T>(Bindable<T> b)
        {
            lock (pending) pending.Add(() => b.Disabled = true);
            return b;
        }

        /// <summary>Runs <paramref name="a"/> with the others of <see cref="ApplyOff"/> (after the sections have loaded).</summary>
        public static void Later(Action a)
        {
            lock (pending) pending.Add(a);
        }

        /// <summary>Disables what <see cref="Off{T}"/> marked (once the panel's sections have loaded).</summary>
        public static void ApplyOff()
        {
            lock (pending)
            {
                foreach (var a in pending) a();
                pending.Clear();
            }
        }
    }

    public partial class OracleInstallationSettings : SettingsSubsection
    {
        protected override LocalisableString Header => GeneralSettingsStrings.InstallationHeader;

        [BackgroundDependencyLoader]
        private void load()
        {
            // lazer: InstallationSettings
            Add(new SettingsButtonV2
            {
                Text = GeneralSettingsStrings.OpenOsuFolder,
                Keywords = new[] { @"logs", @"files", @"access", "directory" },
                Action = () => { },   // osu-rs opens its data folder here; a button with no action is drawn disabled
            });
            Add(new DangerousSettingsButtonV2
            {
                Text = LocalisableString.Interpolate($@"{GeneralSettingsStrings.ChangeFolderLocation}..."),
                Enabled = { Value = false },
            });
            Add(new Container
            {
                RelativeSizeAxes = Axes.X,
                AutoSizeAxes = Axes.Y,
                Padding = SettingsPanel.CONTENT_PADDING,
                Children = new Drawable[]
                {
                    new SettingsNote
                    {
                        RelativeSizeAxes = Axes.X,
                        Margin = new MarginPadding { Top = -SettingsSection.ITEM_SPACING_V2 },
                        Current =
                        {
                            Value = new SettingsNote.Data(GeneralSettingsStrings.ChangeFolderLocationTooltip, SettingsNote.Type.Informational)
                        }
                    }
                }
            });
        }
    }

    // ---- User Interface ----

    public partial class OracleUserInterfaceSection : SettingsSection
    {
        public override LocalisableString Header => UserInterfaceStrings.UserInterfaceSectionHeader;
        public override Drawable CreateIcon() => new SpriteIcon { Icon = OsuIcon.UserInterface };

        public OracleUserInterfaceSection()
        {
            Children = new Drawable[] { new OracleUiGeneral(), new OracleUiMainMenu(), new OracleUiSongSelect() };
        }
    }

    public partial class OracleUiGeneral : SettingsSubsection
    {
        protected override LocalisableString Header => CommonStrings.General;

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = UserInterfaceStrings.CursorRotation,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.CursorRotation))
                })
                {
                    Keywords = [@"spin"],
                },
                new SettingsItemV2(new FormSliderBar<float>
                {
                    Caption = UserInterfaceStrings.MenuCursorSize,
                    Current = config.GetBindable<float>(OsuSetting.MenuCursorSize),
                    KeyboardStep = 0.01f,
                    LabelFormat = v => $"{v:0.##}x"
                }),
                new SettingsItemV2(new FormSliderBar<float>
                {
                    Caption = UserInterfaceStrings.Parallax,
                    Current = Oracle.Off(config.GetBindable<float>(OsuSetting.MenuParallaxScale)),
                    DisplayAsPercentage = true,
                    LabelFormat = v => v == 0 ? CommonStrings.Disabled : FormSliderBar<float>.DefaultLabelFormat(v, true),
                }),
                new SettingsItemV2(new FormSliderBar<double>
                {
                    Caption = UserInterfaceStrings.HoldToConfirmActivationTime,
                    Current = config.GetBindable<double>(OsuSetting.UIHoldActivationDelay),
                    KeyboardStep = 50,
                    LabelFormat = v => $"{v:N0} ms",
                })
                {
                    Keywords = [@"delay"],
                },
            };
        }
    }

    public partial class OracleUiMainMenu : SettingsSubsection
    {
        protected override LocalisableString Header => UserInterfaceStrings.MainMenuHeader;

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            // lazer: MainMenuSettings (its note about supporters needs an account and is left out)
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = UserInterfaceStrings.ShowMenuTips,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.MenuTips))
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = UserInterfaceStrings.InterfaceVoices,
                    Current = config.GetBindable<bool>(OsuSetting.MenuVoice)
                })
                {
                    Keywords = new[] { "intro", "welcome" },
                },
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = UserInterfaceStrings.OsuMusicTheme,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.MenuMusic))
                })
                {
                    Keywords = new[] { "intro", "welcome" },
                },
                new SettingsItemV2(new FormEnumDropdown<IntroSequence>
                {
                    Caption = UserInterfaceStrings.IntroSequence,
                    Current = Oracle.Off(config.GetBindable<IntroSequence>(OsuSetting.IntroSequence)),
                }),
                new SettingsItemV2(new FormEnumDropdown<BackgroundSource>
                {
                    Caption = UserInterfaceStrings.BackgroundSource,
                    Current = Oracle.Off(config.GetBindable<BackgroundSource>(OsuSetting.MenuBackgroundSource)),
                }),
                new SettingsItemV2(new FormEnumDropdown<SeasonalBackgroundMode>
                {
                    Caption = UserInterfaceStrings.SeasonalBackgrounds,
                    Current = Oracle.Off(config.GetBindable<SeasonalBackgroundMode>(OsuSetting.SeasonalBackgroundMode)),
                })
            };
        }
    }

    public partial class OracleUiSongSelect : SettingsSubsection
    {
        protected override LocalisableString Header => UserInterfaceStrings.SongSelectHeader;

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = UserInterfaceStrings.ShowConvertedBeatmaps,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.ShowConvertedBeatmaps)),
                })
                {
                    Keywords = new[] { "converts", "converted" }
                },
                new SettingsItemV2(new FormEnumDropdown<RandomSelectAlgorithm>
                {
                    Caption = UserInterfaceStrings.RandomSelectionAlgorithm,
                    Current = config.GetBindable<RandomSelectAlgorithm>(OsuSetting.RandomSelectAlgorithm),
                }),
                new SettingsItemV2(new FormEnumDropdown<ModSelectHotkeyStyle>
                {
                    Caption = UserInterfaceStrings.ModSelectHotkeyStyle,
                    Current = Oracle.Off(config.GetBindable<ModSelectHotkeyStyle>(OsuSetting.ModSelectHotkeyStyle)),
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = UserInterfaceStrings.ModSelectTextSearchStartsActive,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.ModSelectTextSearchStartsActive)),
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.BackgroundBlur,
                    Current = config.GetBindable<bool>(OsuSetting.SongSelectBackgroundBlur),
                }),
            };
        }
    }

    // ---- Gameplay ----

    public partial class OracleGameplayGeneral : SettingsSubsection
    {
        protected override LocalisableString Header => CommonStrings.General;

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormEnumDropdown<ScoringMode>
                {
                    Caption = GameplaySettingsStrings.ScoreDisplayMode,
                    Current = config.GetBindable<ScoringMode>(OsuSetting.ScoreDisplayMode),
                })
                {
                    Keywords = new[] { "scoring" },
                },
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GraphicsSettingsStrings.HitLighting,
                    Current = config.GetBindable<bool>(OsuSetting.HitLighting)
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.StarFountains,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.StarFountains))
                }),
            };
        }
    }

    public partial class OracleGameplayAudio : SettingsSubsection
    {
        protected override LocalisableString Header => GameplaySettingsStrings.AudioHeader;

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormSliderBar<float>
                {
                    Caption = AudioSettingsStrings.PositionalLevel,
                    Current = config.GetBindable<float>(OsuSetting.PositionalHitsoundsLevel),
                    KeyboardStep = 0.01f,
                    DisplayAsPercentage = true,
                    LabelFormat = v => v == 0 ? CommonStrings.Disabled : FormSliderBar<float>.DefaultLabelFormat(v, true),
                })
                {
                    Keywords = new[] { @"positional", @"balance" },
                },
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.AlwaysPlayFirstComboBreak,
                    Current = config.GetBindable<bool>(OsuSetting.AlwaysPlayFirstComboBreak)
                }),
            };
        }
    }

    public partial class OracleGameplayBackground : SettingsSubsection
    {
        protected override LocalisableString Header => GameplaySettingsStrings.BackgroundHeader;

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormSliderBar<double>
                {
                    Caption = GameplaySettingsStrings.BackgroundDim,
                    Current = config.GetBindable<double>(OsuSetting.DimLevel),
                    KeyboardStep = 0.01f,
                    DisplayAsPercentage = true
                }),
                new SettingsItemV2(new FormSliderBar<double>
                {
                    Caption = GameplaySettingsStrings.BackgroundBlur,
                    Current = Oracle.Off(config.GetBindable<double>(OsuSetting.BlurLevel)),
                    KeyboardStep = 0.01f,
                    DisplayAsPercentage = true
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.LightenDuringBreaks,
                    Current = config.GetBindable<bool>(OsuSetting.LightenDuringBreaks),
                })
                {
                    Keywords = new[] { "dim", "level" }
                },
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.FadePlayfieldWhenHealthLow,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.FadePlayfieldWhenHealthLow)),
                }),
            };
        }
    }

    public partial class OracleGameplayBeatmap : SettingsSubsection
    {
        protected override LocalisableString Header => GameplaySettingsStrings.BeatmapHeader;

        private readonly BindableFloat comboColourNormalisation = new BindableFloat();

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            config.BindWith(OsuSetting.ComboColourNormalisationAmount, comboColourNormalisation);

            Children = new Drawable[]
            {
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = SkinSettingsStrings.BeatmapSkins,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.BeatmapSkins))
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = SkinSettingsStrings.BeatmapColours,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.BeatmapColours))
                })
                {
                    Keywords = new[] { "combo", "override", "color" },
                },
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = SkinSettingsStrings.BeatmapHitsounds,
                    Current = config.GetBindable<bool>(OsuSetting.BeatmapHitsounds)
                })
                {
                    Keywords = new[] { "samples", "override" },
                },
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GraphicsSettingsStrings.StoryboardVideo,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.ShowStoryboard))
                }),
                new SettingsItemV2(new FormSliderBar<float>
                {
                    Caption = GraphicsSettingsStrings.ComboColourNormalisation,
                    Current = Oracle.Off(comboColourNormalisation),
                    DisplayAsPercentage = true,
                })
                {
                    Keywords = new[] { "color" },
                },
            };
        }
    }

    public partial class OracleGameplayHud : SettingsSubsection
    {
        protected override LocalisableString Header => GameplaySettingsStrings.HUDHeader;

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormEnumDropdown<HUDVisibilityMode>
                {
                    Caption = GameplaySettingsStrings.HUDVisibilityMode,
                    Current = Oracle.Off(config.GetBindable<HUDVisibilityMode>(OsuSetting.HUDVisibilityMode))
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.ShowReplaySettingsOverlay,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.ReplaySettingsOverlay)),
                })
                {
                    Keywords = new[] { "hide" },
                },
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.AlwaysShowKeyOverlay,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.KeyOverlay)),
                })
                {
                    Keywords = new[] { "counter" },
                },
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.AlwaysShowGameplayLeaderboard,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.GameplayLeaderboard)),
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.AlwaysRequireHoldForMenu,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.AlwaysRequireHoldingForPause)),
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.AlwaysShowHoldForMenuButton,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.AlwaysShowHoldForMenuButton)),
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.ShowHealthDisplayWhenCantFail,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.ShowHealthDisplayWhenCantFail)),
                })
                {
                    Keywords = new[] { "hp", "bar" },
                },
            };
        }
    }

    public partial class OracleGameplayInput : SettingsSubsection
    {
        protected override LocalisableString Header => GameplaySettingsStrings.InputHeader;

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormSliderBar<float>
                {
                    Caption = SkinSettingsStrings.GameplayCursorSize,
                    Current = config.GetBindable<float>(OsuSetting.GameplayCursorSize),
                    KeyboardStep = 0.01f,
                    LabelFormat = v => $"{v:0.##}x"
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = SkinSettingsStrings.AutoCursorSize,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.AutoCursorSize)),
                })
                {
                    Keywords = new[] { @"cs" },
                },
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = SkinSettingsStrings.GameplayCursorDuringTouch,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.GameplayCursorDuringTouch))
                })
                {
                    Keywords = new[] { @"touchscreen" },
                },
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.DisableWinKey,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.GameplayDisableWinKey))
                }),
            };
        }
    }

    public partial class OracleGameplayMods : SettingsSubsection
    {
        protected override LocalisableString Header => GameplaySettingsStrings.ModsHeader;
        public override IEnumerable<LocalisableString> FilterTerms => base.FilterTerms.Concat(new LocalisableString[] { "mod" });

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            Children = new[]
            {
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.IncreaseFirstObjectVisibility,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.IncreaseFirstObjectVisibility)),
                })
                {
                    Keywords = new[] { @"approach", @"circle", @"hidden" },
                },
            };
        }
    }

    // ---- the osu! ruleset ----

    /// <summary>lazer's RulesetSection for osu! (its own class and its own OsuSettingsSubsection); the controls are disabled before the sections load.</summary>
    public partial class OracleRulesetSection : RulesetSection
    {
        public OracleRulesetSection()
            : base(new OsuRuleset(), new OsuSettingsSubsection(new OsuRuleset()))
        {
        }

        [BackgroundDependencyLoader]
        private void load(IRulesetConfigCache cache)
        {
            var config = (OsuRulesetConfigManager)cache.GetConfigFor(new OsuRuleset())!;
            Oracle.Off(config.GetBindable<bool>(OsuRulesetSetting.SnakingInSliders));
            Oracle.Off(config.GetBindable<bool>(OsuRulesetSetting.SnakingOutSliders));
            Oracle.Off(config.GetBindable<bool>(OsuRulesetSetting.HitAnimations));
            Oracle.Off(config.GetBindable<bool>(OsuRulesetSetting.ShowCursorTrail));
            Oracle.Off(config.GetBindable<bool>(OsuRulesetSetting.ShowCursorRipples));
            Oracle.Off(config.GetBindable<PlayfieldBorderStyle>(OsuRulesetSetting.PlayfieldBorderStyle));
        }
    }

    // ---- Audio ----

    public partial class OracleAudioDevices : SettingsSubsection
    {
        protected override LocalisableString Header => AudioSettingsStrings.AudioDevicesHeader;

        private partial class DeviceDropdown : FormDropdown<string>
        {
            protected override LocalisableString GenerateItemText(string item)
                => string.IsNullOrEmpty(item) ? CommonStrings.Default : base.GenerateItemText(item);
        }

        [BackgroundDependencyLoader]
        private void load()
        {
            // lazer: AudioDevicesSettings; the list of devices is the host's, so the oracle has the default entry only
            Children = new Drawable[]
            {
                new SettingsItemV2(new DeviceDropdown
                {
                    Caption = AudioSettingsStrings.OutputDevice,
                    Items = new[] { string.Empty },
                    Current = Oracle.Off(new Bindable<string>(string.Empty)),
                })
                {
                    Keywords = new[] { "speaker", "headphone", "output" }
                },
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = AudioSettingsStrings.LegacyAudioLabel,
                    Current = Oracle.Off(new Bindable<bool>(false)),
                })
                {
                    Keywords = new[] { "wasapi", "latency", "exclusive", "legacy", "experimental" },
                },
            };
        }
    }

    // ---- Graphics ----

    public partial class OracleVideoSettings : SettingsSubsection
    {
        protected override LocalisableString Header => GraphicsSettingsStrings.VideoHeader;

        [BackgroundDependencyLoader]
        private void load()
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GraphicsSettingsStrings.UseHardwareAcceleration,
                    Current = Oracle.Off(new Bindable<bool>(true)),
                }),
            };
        }
    }

    public partial class OracleScreenshotSettings : SettingsSubsection
    {
        protected override LocalisableString Header => GraphicsSettingsStrings.Screenshots;

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormEnumDropdown<ScreenshotFormat>
                {
                    Caption = GraphicsSettingsStrings.ScreenshotFormat,
                    Current = Oracle.Off(config.GetBindable<ScreenshotFormat>(OsuSetting.ScreenshotFormat))
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GraphicsSettingsStrings.ShowCursorInScreenshots,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.ScreenshotCaptureMenuCursor))
                })
            };
        }
    }

    // ---- Maintenance ----

    public partial class OracleMaintenanceSection : SettingsSection
    {
        public override LocalisableString Header => MaintenanceSettingsStrings.MaintenanceSectionHeader;
        public override Drawable CreateIcon() => new SpriteIcon { Icon = OsuIcon.Maintenance };

        public OracleMaintenanceSection()
        {
            Children = new Drawable[]
            {
                new OracleMaintenanceGeneral(),
                new OracleMaintenanceBeatmaps(),
                new OracleMaintenanceSkins(),
                new OracleMaintenanceCollections(),
                new OracleMaintenanceScores(),
                new OracleMaintenanceModPresets(),
            };
        }
    }

    public partial class OracleMaintenanceGeneral : SettingsSubsection
    {
        protected override LocalisableString Header => CommonStrings.General;

        [BackgroundDependencyLoader]
        private void load()
        {
            AddRange(new Drawable[]
            {
                new SettingsButtonV2
                {
                    Text = LocalisableString.Interpolate($@"{DebugSettingsStrings.ImportFiles}..."),
                    Enabled = { Value = false },
                },
            });
        }
    }

    public partial class OracleMaintenanceBeatmaps : SettingsSubsection
    {
        protected override LocalisableString Header => CommonStrings.Beatmaps;

        [BackgroundDependencyLoader]
        private void load()
        {
            Add(new DangerousSettingsButtonV2 { Text = MaintenanceSettingsStrings.DeleteAllBeatmaps, Enabled = { Value = false } });
            Add(new DangerousSettingsButtonV2 { Text = MaintenanceSettingsStrings.DeleteAllBeatmapVideos, Enabled = { Value = false } });
            Add(new DangerousSettingsButtonV2 { Text = MaintenanceSettingsStrings.ResetAllOffsets, Enabled = { Value = false } });
            AddRange(new Drawable[]
            {
                new SettingsButtonV2 { Text = MaintenanceSettingsStrings.RestoreAllHiddenDifficulties, Enabled = { Value = false } },
                new SettingsButtonV2 { Text = MaintenanceSettingsStrings.RestoreAllRecentlyDeletedBeatmaps, Enabled = { Value = false } },
            });
        }
    }

    public partial class OracleMaintenanceSkins : SettingsSubsection
    {
        protected override LocalisableString Header => CommonStrings.Skins;

        [BackgroundDependencyLoader]
        private void load()
        {
            Add(new DangerousSettingsButtonV2 { Text = MaintenanceSettingsStrings.DeleteAllSkins, Enabled = { Value = false } });
        }
    }

    public partial class OracleMaintenanceCollections : SettingsSubsection
    {
        protected override LocalisableString Header => CommonStrings.Collections;

        [BackgroundDependencyLoader]
        private void load()
        {
            Add(new DangerousSettingsButtonV2 { Text = MaintenanceSettingsStrings.DeleteAllCollections, Enabled = { Value = false } });
        }
    }

    public partial class OracleMaintenanceScores : SettingsSubsection
    {
        protected override LocalisableString Header => CommonStrings.Scores;

        [BackgroundDependencyLoader]
        private void load()
        {
            Add(new DangerousSettingsButtonV2 { Text = MaintenanceSettingsStrings.DeleteAllScores, Enabled = { Value = false } });
        }
    }

    public partial class OracleMaintenanceModPresets : SettingsSubsection
    {
        protected override LocalisableString Header => CommonStrings.ModPresets;

        [BackgroundDependencyLoader]
        private void load()
        {
            AddRange(new Drawable[]
            {
                new DangerousSettingsButtonV2 { Text = MaintenanceSettingsStrings.DeleteAllModPresets, Enabled = { Value = false } },
                new SettingsButtonV2 { Text = MaintenanceSettingsStrings.RestoreAllRecentlyDeletedModPresets, Enabled = { Value = false } },
            });
        }
    }
}
