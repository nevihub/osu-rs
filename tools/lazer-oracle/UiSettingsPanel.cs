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
using osu.Game.Graphics.Cursor;
using osu.Game.Graphics.UserInterfaceV2;
using osu.Game.Localisation;
using osu.Game.Overlays;
using osu.Game.Overlays.Settings;
using osu.Game.Overlays.Settings.Sections;
using osu.Game.Overlays.Settings.Sections.Input;

namespace LazerOracle
{
    /// <summary>
    /// <c>ui-tree settings</c>: lazer's <see cref="SettingsPanel"/> (the base of <see cref="SettingsOverlay"/>: header, search box, sections container, sidebar,
    /// footer) with the sections and controls that mean something in osu-rs, built from lazer's own classes
    /// (SettingsSection, SettingsSubsection, SettingsItemV2, FormSliderBar, FormCheckBox, FormDropdown, BindingSettings).
    /// What osu-rs has no setting for is left out (see crates/osu-lazer/src/settings/mod.rs for the list).
    /// </summary>
    public partial class OracleSettingsPanel : SettingsPanel
    {
        public static readonly string[] SKIN_NAMES = { "Argon", "Argon Pro", "Triangles", "Classic", "Retro" };

        public OracleSettingsPanel()
            : base(false)
        {
            var keyConfig = new KeyBindingPanel { Depth = 1, Anchor = Anchor.TopRight };

            AddSection(new OracleGeneralSection());
            AddSection(new OracleSkinSection());
            AddSection(new OracleInputSection(keyConfig));
            AddSection(new OracleGameplaySection());
            AddSection(new OracleAudioSection());
            AddSection(new OracleGraphicsSection());

            SubPanel = keyConfig;
        }

        public readonly KeyBindingPanel SubPanel;

        protected override Drawable CreateHeader() => new SettingsHeader(SettingsStrings.HeaderTitle, SettingsStrings.HeaderDescription);

        protected override Drawable CreateFooter() => new OsuContextMenuContainer
        {
            RelativeSizeAxes = Axes.X,
            AutoSizeAxes = Axes.Y,
            Child = new SettingsFooter()
        };

        [BackgroundDependencyLoader]
        private void load()
        {
            ContentContainer.Add(SubPanel);
        }

        /// <summary>SettingsPanel.loadSections is private and runs 200 ms after Show on the game clock; the oracle loads the sections before the clock starts.</summary>
        public void LoadSectionsNow()
        {
            typeof(SettingsPanel).GetMethod("loadSections", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.Invoke(this, null);
        }

        public bool SectionsLoaded => SectionsContainer.Any();

        /// <summary>The search box takes the focus when the panel opens (PopIn: TakeFocus, HoldFocus); its caret blinks on a clock the stepped host does not drive,
        /// so the dump is taken without focus (the caret is then not shown).</summary>
        public void Defocus()
        {
            SearchTextBox.HoldFocus = false;
            if (SearchTextBox.HasFocus) GetContainingFocusManager()!.ChangeFocus(null);
            if (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null) Console.Error.WriteLine($"[settings] focus={SearchTextBox.HasFocus} hold={SearchTextBox.HoldFocus} caretAlpha={SearchTextBox.Alpha}");
        }
    }

    public abstract partial class OracleSection : SettingsSection
    {
    }

    public partial class OracleGeneralSection : OracleSection
    {
        public override LocalisableString Header => CommonStrings.General;
        public override Drawable CreateIcon() => new SpriteIcon { Icon = OsuIcon.Settings };

        public OracleGeneralSection()
        {
            Children = new Drawable[] { new OracleLanguageSettings() };
        }
    }

    public partial class OracleLanguageSettings : SettingsSubsection
    {
        protected override LocalisableString Header => GeneralSettingsStrings.LanguageHeader;

        [BackgroundDependencyLoader]
        private void load()
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormEnumDropdown<Language>
                {
                    Caption = GeneralSettingsStrings.LanguageDropdown,
                    Current = new Bindable<Language>(Language.en) { Disabled = true },
                    AlwaysShowSearchBar = true,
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
            Children = new Drawable[] { new OracleGameplayGeneral(), new OracleGameplayBackground(), new OracleGameplayInput() };
        }
    }

    public partial class OracleGameplayGeneral : SettingsSubsection
    {
        protected override LocalisableString Header => CommonStrings.General;

        [BackgroundDependencyLoader]
        private void load(OsuConfigManager config)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GraphicsSettingsStrings.HitLighting,
                    Current = config.GetBindable<bool>(OsuSetting.HitLighting)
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
                new SettingsItemV2(new FormCheckBox
                {
                    Caption = GameplaySettingsStrings.LightenDuringBreaks,
                    Current = config.GetBindable<bool>(OsuSetting.LightenDuringBreaks),
                })
                {
                    Keywords = new[] { "dim", "level" }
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
            Children = new Drawable[] { new OracleVolumeSettings(), new OracleOffsetSettings() };
        }
    }

    public partial class OracleVolumeSettings : SettingsSubsection
    {
        protected override LocalisableString Header => AudioSettingsStrings.VolumeHeader;

        [BackgroundDependencyLoader]
        private void load(AudioManager audio)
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
            };
        }
    }

    public partial class OracleGraphicsSection : OracleSection
    {
        public override LocalisableString Header => GraphicsSettingsStrings.GraphicsSectionHeader;
        public override Drawable CreateIcon() => new SpriteIcon { Icon = OsuIcon.Graphics };

        public OracleGraphicsSection()
        {
            Children = new Drawable[] { new OracleLayoutSettings(), new OracleRendererSettings() };
        }
    }

    public partial class OracleLayoutSettings : SettingsSubsection
    {
        protected override LocalisableString Header => GraphicsSettingsStrings.LayoutHeader;

        [BackgroundDependencyLoader]
        private void load(FrameworkConfigManager config)
        {
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormDropdown<WindowMode>
                {
                    Caption = GraphicsSettingsStrings.ScreenMode,
                    Items = new[] { WindowMode.Windowed, WindowMode.Borderless, WindowMode.Fullscreen },
                    Current = config.GetBindable<WindowMode>(FrameworkSetting.WindowMode),
                }),
            };
        }
    }

    public partial class OracleRendererSettings : SettingsSubsection
    {
        protected override LocalisableString Header => GraphicsSettingsStrings.RendererHeader;

        [BackgroundDependencyLoader]
        private void load(FrameworkConfigManager config)
        {
            var frameSync = config.GetBindable<FrameSync>(FrameworkSetting.FrameSync);
            frameSync.Value = FrameSync.Unlimited;   // osu-rs's default frame limit
            Children = new Drawable[]
            {
                new SettingsItemV2(new FormEnumDropdown<FrameSync>
                {
                    Caption = GraphicsSettingsStrings.FrameLimiter,
                    Current = config.GetBindable<FrameSync>(FrameworkSetting.FrameSync),
                })
                {
                    Keywords = new[] { @"fps", @"framerate" },
                },
            };
        }
    }
}
