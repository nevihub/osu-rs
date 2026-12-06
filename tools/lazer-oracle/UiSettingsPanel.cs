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
            AddSection(new OracleUserInterfaceSection());
            AddSection(new OracleGameplaySection());
            AddSection(new OracleRulesetSection());
            AddSection(new OracleAudioSection());
            AddSection(new OracleGraphicsSection());
            AddSection(new OracleMaintenanceSection());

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

        /// <summary>The sections added in the constructor.</summary>
        public const int SECTION_COUNT = 9;

        /// <summary>Every section has been added (SettingsPanel loads them one after the other).</summary>
        public bool SectionsLoaded => SectionsContainer.Count() == SECTION_COUNT;

        /// <summary>The search box takes the focus when the panel opens (PopIn: TakeFocus, HoldFocus); its caret blinks on a clock the stepped host does not drive,
        /// so the dump is taken without focus (the caret is then not shown).</summary>
        public void Defocus()
        {
            SearchTextBox.HoldFocus = false;
            if (SearchTextBox.HasFocus) GetContainingFocusManager()!.ChangeFocus(null);
            if (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null) Console.Error.WriteLine($"[settings] focus={SearchTextBox.HasFocus} hold={SearchTextBox.HoldFocus} caretAlpha={SearchTextBox.Alpha}");
        }
    }
}
