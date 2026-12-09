using System;
using osu.Framework.Graphics;
using osu.Framework.Screens;
using osu.Game.Overlays;
using osu.Game.Screens;
using osu.Game.Screens.Menu;
using osu.Game.Tests.Visual;

namespace LazerOracle
{
    public static partial class UiTreeCommand
    {
        // The `main-menu-bg` target's half of UiGame (the rest is in UiTreeCommand.cs): lazer's MainMenu screen in its
        // OsuScreenStack as the `main-menu` target hosts it, but dumped from the stack, so the background screen the
        // stack shows behind the menu (BackgroundScreenDefault, dimmed by the menu's state) is in the tree.
        private partial class UiGame
        {
            internal void SetupMainMenuBackgroundTarget()
            {
                var logo = new OsuLogo { Alpha = 0 };
                var notifications = new NotificationOverlay();
                var music = new MusicController();
                stack = new OsuScreenStack { RelativeSizeAxes = Axes.Both };
                var logoContainer = new osu.Framework.Graphics.Containers.Container { RelativeSizeAxes = Axes.Both };
                logo.SetupDefaultContainer(logoContainer);

                Add(new DependencyProvidingContainer
                {
                    RelativeSizeAxes = Axes.Both,
                    CachedDependencies = new (Type, object)[]
                    {
                        (typeof(OsuLogo), logo),
                        (typeof(INotificationOverlay), notifications),
                        (typeof(MusicController), music),
                    },
                    Children = new Drawable[] { notifications, music, stack, logoContainer },
                });

                var screen = new MainMenu();
                root = stack;
                dumpRoot = () => stack;
                ready = () => screen.LoadState >= LoadState.Loaded && screen.IsCurrentScreen() && settled(screen);
                RootDescription = "OsuScreenStack with the MainMenu screen (dumped from the stack, background included: BackgroundScreenDefault behind the menu)";
                deferredPush = () => stack.Push(screen);
            }
        }
    }
}
