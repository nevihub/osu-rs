using System;
using System.Linq;
using osu.Framework.Audio;
using osu.Framework.Bindables;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Framework.Graphics.Shapes;
using osu.Framework.Input.StateChanges;
using osu.Framework.Timing;
using osu.Game.Configuration;
using osu.Game.Graphics.Containers;
using osu.Game.Overlays;
using osu.Game.Overlays.Volume;
using osu.Game.Screens.Play;
using osu.Game.Tests.Visual;
using osuTK;
using osuTK.Input;

namespace LazerOracle
{
    public static partial class OverlaysCommand
    {
        // Only the pause state is consumed by GameplayScrollWheelHandling.
        private sealed class WheelClock : ManualFramedClock, IGameplayClock
        {
            public double StartTime => 0;
            public double GameplayStartTime => 0;
            public bool IsRewinding => false;
            public readonly BindableBool Paused = new BindableBool();
            public IBindable<bool> IsPaused => Paused;
            public IAdjustableAudioComponent AdjustmentsFromMods => throw new InvalidOperationException("Unexpected audio access from scroll handler.");
        }

        private sealed record WheelCase(int time, bool disabled, bool paused, float dy, bool alt = false,
                                       bool ctrl = false, bool shift = false, bool super = false, bool precise = false, float dx = 0);

        private sealed partial class OverlayGame
        {
            private readonly WheelClock wheelClock = new WheelClock();
            private static readonly WheelCase[] wheelCases =
            {
                new(100, true, false, 1),
                new(200, false, false, 1),
                new(300, false, false, 1),
                new(400, true, false, -1),
                new(500, true, true, -1),
                new(600, true, true, 1, alt: true),
                new(700, true, false, 1, alt: true),
                new(800, true, false, -1, alt: true, ctrl: true),
                new(900, true, false, -1, alt: true, shift: true),
                new(1000, true, false, -1, alt: true, super: true),
                new(1100, true, false, 0.5f, precise: true),
                new(1200, true, true, 0.5f, precise: true),
                new(1300, false, false, 0.5f, precise: true),
                new(1400, false, false, 0, dx: 1),
                new(1500, false, false, -1, alt: true),
                new(1600, false, false, 1, alt: true, shift: true),
                new(1700, true, false, 1),
                new(1800, false, false, 1, shift: true, precise: true),
                new(1900, false, false, -1, shift: true, dx: 1),
                new(2000, true, false, 1, alt: true, precise: true),
            };

            private void buildGameplayWheel()
            {
                // Use the actual internal Player child, with the global Alt handler in front of it.
                Type type = typeof(IGameplayClock).Assembly.GetType("osu.Game.Screens.Play.GameplayScrollWheelHandling", true)!;
                var player = (ScrollAdjustsVolume)Activator.CreateInstance(type)!;
                player.Child = new Box { RelativeSizeAxes = Axes.Both };
                volume = new VolumeOverlay();
                inputManager = new ScriptInputManager { RelativeSizeAxes = Axes.Both };
                inputManager.Add(new DependencyProvidingContainer
                {
                    RelativeSizeAxes = Axes.Both,
                    CachedDependencies = new (Type, object)[] { (typeof(VolumeOverlay), volume), (typeof(IGameplayClock), wheelClock) },
                    Children = new Drawable[] { volume, player, new ScrollAdjustsVolume(requireAltPressed: true) }
                });
                rig = inputManager;
                dumpRoot = volume;
                Samples = new double[] { 0 }.Concat(wheelCases.Select(w => (double)w.time)).Append(3100).ToArray();
                RootDescription = "GameplayScrollWheelHandling and the global Alt handler over VolumeOverlay";
            }

            private void feedGameplayWheel()
            {
                var sample = wheelCases.FirstOrDefault(w => w.time == time);
                if (sample == null) return;
                LocalConfig.SetValue(OsuSetting.MouseDisableWheel, sample.disabled);
                wheelClock.Paused.Value = sample.paused;
                var h = inputManager!.Handler;
                h.Enqueue(new KeyboardKeyInput(Key.LAlt, sample.alt));
                h.Enqueue(new KeyboardKeyInput(Key.LControl, sample.ctrl));
                h.Enqueue(new KeyboardKeyInput(Key.LShift, sample.shift));
                h.Enqueue(new KeyboardKeyInput(Key.LWin, sample.super));
                h.Enqueue(new MouseScrollRelativeInput { Delta = new Vector2(sample.dx, sample.dy), IsPrecise = sample.precise });
            }
        }
    }
}
