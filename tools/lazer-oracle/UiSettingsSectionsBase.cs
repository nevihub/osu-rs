using System;
using System.Collections.Generic;
using System.Linq;
using osu.Framework.Allocation;
using osu.Framework.Audio;
using osu.Framework.Bindables;
using osu.Framework.Configuration;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Framework.Extensions.ObjectExtensions;
using osu.Framework.Extensions.IEnumerableExtensions;
using osu.Framework.Testing;
using osu.Framework.Graphics.Sprites;
using osu.Framework.Input.Handlers.Mouse;
using osu.Framework.Localisation;
using osu.Framework.Platform;
using osu.Game.Configuration;
using osu.Game.Graphics;
using osu.Game.Graphics.UserInterfaceV2;
using osu.Game.Input;
using osu.Game.Localisation;
using osu.Game.Overlays;
using osu.Game.Overlays.Settings;
using osu.Game.Overlays.Settings.Sections;
using osu.Game.Overlays.Settings.Sections.Input;

namespace LazerOracle
{
    public abstract partial class OracleSection : SettingsSection
    {
    }

    public partial class OracleGeneralSection : OracleSection
    {
        public override LocalisableString Header => CommonStrings.General;
        public override Drawable CreateIcon() => new SpriteIcon { Icon = OsuIcon.Settings };

        public OracleGeneralSection()
        {
            // lazer: GeneralSection = QuickActionSettings (a setup wizard, wiki and forum links: online), LanguageSettings, UpdateSettings (needs an update manager), InstallationSettings
            // QuickActionSettings is lazer's own class; its buttons lead to online pages, the setup wizard and a log export, which osu-rs does not have: disabled.
            // UpdateSettings is left out (lazer adds it only for an installed build with an update manager).
            Children = new Drawable[] { new osu.Game.Overlays.Settings.Sections.General.QuickActionSettings(), new OracleLanguageSettings(), new OracleInstallationSettings() };
        }

        protected override void LoadComplete()
        {
            base.LoadComplete();
            Oracle.Later(() =>
            {
                foreach (var b in this.ChildrenOfType<SettingsButtonV2>().Where(b => b.FindClosestParent<osu.Game.Overlays.Settings.Sections.General.QuickActionSettings>() != null))
                    b.Enabled.Value = false;
            });
        }
    }

    public partial class OracleLanguageSettings : SettingsSubsection
    {
        protected override LocalisableString Header => GeneralSettingsStrings.LanguageHeader;

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config, FrameworkConfigManager frameworkConfig)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormEnumDropdown<Language>
                {
                    Caption = GeneralSettingsStrings.LanguageDropdown,
                    Current = new Bindable<Language>(Language.en) { Disabled = true },
                    AlwaysShowSearchBar = true,
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GeneralSettingsStrings.PreferOriginalMetadataLanguage,
                    Current = frameworkConfig.GetBindable<bool>(FrameworkSetting.ShowUnicode)
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GeneralSettingsStrings.Prefer24HourTimeDisplay,
                    Current = config.GetBindable<bool>(OsuSetting.Prefer24HourTime)
                }),
            };
        }
    }

    public partial class OracleSkinSection : OracleSection
    {
        public override LocalisableString Header => SkinSettingsStrings.SkinSectionHeader;
        public override Drawable CreateIcon() => new SpriteIcon { Icon = OsuIcon.SkinB };
        public override IEnumerable<LocalisableString> FilterTerms => base.FilterTerms.Concat(new LocalisableString[] { "skins" });

        public readonly Bindable<string> SkinName = new Bindable<string>("Argon");

        public OracleSkinSection()
        {
            Children = new Drawable[]
            {
                new SettingsFilterableGroup
                {
                    RelativeSizeAxes = Axes.X,
                    AutoSizeAxes = Axes.Y,
                    Direction = FillDirection.Vertical,
                    Spacing = new osuTK.Vector2(ITEM_SPACING_V2),
                    Children = new Drawable[]
                    {
                        new SettingsItemV2(new FormDropdown<string>
                        {
                            AlwaysShowSearchBar = true,
                            AllowNonContiguousMatching = true,
                            Caption = SkinSettingsStrings.CurrentSkin,
                            Current = SkinName,
                            Items = OracleSettingsPanel.SKIN_NAMES,
                        }),
                        // lazer's own buttons: the current skin of the oracle's host is a protected one, so they are disabled, as osu-rs's are (its skins are read-only)
                        new FillFlowContainer
                        {
                            RelativeSizeAxes = Axes.X,
                            AutoSizeAxes = Axes.Y,
                            Direction = FillDirection.Horizontal,
                            Padding = SettingsPanel.CONTENT_PADDING,
                            Children = new Drawable[]
                            {
                                new SkinSection.RenameSkinButton { RelativeSizeAxes = Axes.X, Width = 1 / 3f, Padding = new MarginPadding { Right = 2.5f } },
                                new SkinSection.ExportSkinButton { RelativeSizeAxes = Axes.X, Width = 1 / 3f, Padding = new MarginPadding { Horizontal = 2.5f } },
                                new SkinSection.DeleteSkinButton { RelativeSizeAxes = Axes.X, Width = 1 / 3f, Padding = new MarginPadding { Left = 2.5f } },
                            }
                        },
                    }
                },
            };
        }
    }

    public partial class OracleInputSection : OracleSection
    {
        public override LocalisableString Header => InputSettingsStrings.InputSectionHeader;
        public override Drawable CreateIcon() => new SpriteIcon { Icon = OsuIcon.Input };

        public OracleInputSection(KeyBindingPanel keyConfig)
        {
            Children = new Drawable[] { new BindingSettings(keyConfig), new OracleMouseSettings() };
        }
    }

    public partial class OracleMouseSettings : InputSubsection
    {
        protected override bool IsToggleable => false;
        protected override LocalisableString Header => MouseSettingsStrings.Mouse;

        public OracleMouseSettings()
            : base(new MouseHandler())
        {
        }

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager osuConfig)
        {
            // lazer: MouseSettings (the notes and hint texts are left out)
            var sensitivity = new BindableDouble(1) { MinValue = 0.1, MaxValue = 10, Precision = 0.01 };
            AddRange(new Drawable[]
            {
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = MouseSettingsStrings.HighPrecisionMouse,
                    Current = new Bindable<bool>(true),
                })
                {
                    Keywords = new[] { @"raw", @"input", @"relative", @"cursor", "sensitivity", "speed", "velocity" },
                },
                new SettingsItemV2(new FormSliderBar<double>
                {
                    Caption = MouseSettingsStrings.CursorSensitivity,
                    Current = sensitivity,
                    KeyboardStep = 0.01f,
                    TransferValueOnCommit = true,
                    LabelFormat = v => $@"{v:0.##}x",
                })
                {
                    Keywords = new[] { "speed", "velocity" },
                },
                new SettingsItemV2(new FormEnumDropdown<OsuConfineMouseMode>
                {
                    Caption = MouseSettingsStrings.ConfineMouseMode,
                    Current = Oracle.Off(osuConfig.GetBindable<OsuConfineMouseMode>(OsuSetting.ConfineMouseMode))
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = MouseSettingsStrings.DisableMouseWheelVolumeAdjust,
                    Current = Oracle.Off(osuConfig.GetBindable<bool>(OsuSetting.MouseDisableWheel))
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = MouseSettingsStrings.DisableClicksDuringGameplay,
                    Current = osuConfig.GetBindable<bool>(OsuSetting.MouseDisableButtons)
                }),
            });
        }
    }

    public partial class OracleGameplaySection : OracleSection
    {
        public override LocalisableString Header => GameplaySettingsStrings.GameplaySectionHeader;
        public override Drawable CreateIcon() => new SpriteIcon { Icon = OsuIcon.GameplayC };

        public OracleGameplaySection()
        {
            Children = new Drawable[]
            {
                new OracleGameplayGeneral(),
                new OracleGameplayAudio(),
                new OracleGameplayBackground(),
                new OracleGameplayBeatmap(),
                new OracleGameplayHud(),
                new OracleGameplayInput(),
                new OracleGameplayMods(),
            };
        }
    }

    public partial class OracleAudioSection : OracleSection
    {
        public override LocalisableString Header => AudioSettingsStrings.AudioSectionHeader;
        public override Drawable CreateIcon() => new SpriteIcon { Icon = OsuIcon.Audio };
        public override IEnumerable<LocalisableString> FilterTerms => base.FilterTerms.Concat(new LocalisableString[] { "sound" });

        public OracleAudioSection()
        {
            Children = new Drawable[] { new OracleAudioDevices(), new OracleVolumeSettings(), new OracleOffsetSettings() };
        }
    }

    public partial class OracleVolumeSettings : SettingsSubsection
    {
        protected override LocalisableString Header => AudioSettingsStrings.VolumeHeader;

        [BackgroundDependencyLoader]
        private void load(AudioManager audio, OsuConfigManager config)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormSliderBar<double>
                {
                    Caption = AudioSettingsStrings.MasterVolume,
                    Current = audio.Volume,
                    KeyboardStep = 0.01f,
                    DisplayAsPercentage = true,
                    PlaySamplesOnAdjust = false,
                }),
                new SettingsItemV2(new FormSliderBar<double>
                {
                    Caption = AudioSettingsStrings.MasterVolumeInactive,
                    Current = config.GetBindable<double>(OsuSetting.VolumeInactive),
                    KeyboardStep = 0.01f,
                    DisplayAsPercentage = true,
                }),
                new SettingsItemV2(new FormSliderBar<double>
                {
                    Caption = AudioSettingsStrings.MusicVolume,
                    Current = audio.VolumeTrack,
                    KeyboardStep = 0.01f,
                    DisplayAsPercentage = true,
                    PlaySamplesOnAdjust = false,
                }),
                new SettingsItemV2(new FormSliderBar<double>
                {
                    Caption = AudioSettingsStrings.EffectVolume,
                    Current = audio.VolumeSample,
                    KeyboardStep = 0.01f,
                    DisplayAsPercentage = true,
                    PlaySamplesOnAdjust = false,
                }),
                new SettingsItemV2(new FormSliderBar<double>
                {
                    Caption = AudioSettingsStrings.HitsoundVolume,
                    Current = config.GetBindable<double>(OsuSetting.HitsoundVolume),
                    KeyboardStep = 0.01f,
                    DisplayAsPercentage = true,
                    PlaySamplesOnAdjust = false,
                }),
            };
        }
    }

    public partial class OracleOffsetSettings : SettingsSubsection
    {
        protected override LocalisableString Header => AudioSettingsStrings.OffsetHeader;

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormSliderBar<double>
                {
                    Caption = AudioSettingsStrings.AudioOffset,
                    RelativeSizeAxes = Axes.X,
                    Current = config.GetBindable<double>(OsuSetting.AudioOffset),
                    KeyboardStep = 1,
                    LabelFormat = v => $"{v:N0} ms",
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = AudioSettingsStrings.AdjustBeatmapOffsetAutomatically,
                    Current = Oracle.Off(config.GetBindable<bool>(OsuSetting.AutomaticallyAdjustBeatmapOffset)),
                })
            };
        }
    }

    public partial class OracleGraphicsSection : OracleSection
    {
        public override LocalisableString Header => GraphicsSettingsStrings.GraphicsSectionHeader;
        public override Drawable CreateIcon() => new SpriteIcon { Icon = OsuIcon.Graphics };

        public OracleGraphicsSection()
        {
            Children = new Drawable[] { new OracleLayoutSettings(), new OracleRendererSettings(), new OracleVideoSettings(), new OracleScreenshotSettings() };
        }
    }

    public partial class OracleLayoutSettings : SettingsSubsection
    {
        protected override LocalisableString Header => GraphicsSettingsStrings.LayoutHeader;

        [BackgroundDependencyLoader]
        private void load(FrameworkConfigManager config, OsuConfigManager osuConfig)
        {
            // lazer: LayoutSettings. The display, resolution, minimise-on-focus-loss and safe-area items are shown only when the window has several displays,
            // is fullscreen, or has a notch; the position and size sliders only with a screen scaling mode other than Off.
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormDropdown<WindowMode>
                {
                    Caption = GraphicsSettingsStrings.ScreenMode,
                    Items = new[] { WindowMode.Windowed, WindowMode.Borderless, WindowMode.Fullscreen },
                    Current = config.GetBindable<WindowMode>(FrameworkSetting.WindowMode),
                }),
                new SettingsItemV2(new FormSliderBar<float>
                {
                    Caption = GraphicsSettingsStrings.UIScaling,
                    TransferValueOnCommit = true,
                    Current = osuConfig.GetBindable<float>(OsuSetting.UIScale),
                    KeyboardStep = 0.01f,
                    LabelFormat = v => $@"{v:0.##}x",
                })
                {
                    Keywords = new[] { "scale", "letterbox" },
                },
                new SettingsItemV2(new FormEnumDropdown<ScalingMode>
                {
                    Caption = GraphicsSettingsStrings.ScreenScaling,
                    Current = osuConfig.GetBindable<ScalingMode>(OsuSetting.Scaling),
                })
                {
                    Keywords = new[] { "scale", "letterbox" },
                },
            };
        }
    }

    public partial class OracleRendererSettings : SettingsSubsection
    {
        protected override LocalisableString Header => GraphicsSettingsStrings.RendererHeader;

        [BackgroundDependencyLoader]
        private void load(FrameworkConfigManager config, OsuConfigManager osuConfig)
        {
            var frameSync = config.GetBindable<FrameSync>(FrameworkSetting.FrameSync);
            frameSync.Value = FrameSync.Unlimited;   // osu-rs's default frame limit
            Children = new Drawable[]
            {
                // lazer: RendererSettings also has the renderer dropdown (the host's list of renderers: osu-rs draws with wgpu and has no choice)
                new SettingsItemV2(new FormEnumDropdown<FrameSync>
                {
                    Caption = GraphicsSettingsStrings.FrameLimiter,
                    Current = config.GetBindable<FrameSync>(FrameworkSetting.FrameSync),
                })
                {
                    Keywords = new[] { @"fps", @"framerate" },
                },
                new SettingsItemV2(new FormEnumDropdown<ExecutionMode>
                {
                    Caption = GraphicsSettingsStrings.ThreadingMode,
                    Current = Oracle.Off(config.GetBindable<ExecutionMode>(FrameworkSetting.ExecutionMode))
                }),
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GraphicsSettingsStrings.ShowFPS,
                    Current = Oracle.Off(osuConfig.GetBindable<bool>(OsuSetting.ShowFpsDisplay)),
                })
                {
                    Keywords = new[] { @"framerate", @"counter" },
                },
            };
        }
    }
}
