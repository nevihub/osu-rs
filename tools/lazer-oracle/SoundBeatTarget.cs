using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using osu.Framework.Allocation;
using osu.Framework.Audio.Track;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Framework.Timing;
using osu.Game.Beatmaps;
using osu.Game.Beatmaps.ControlPoints;
using osu.Game.Beatmaps.Timing;
using osu.Game.Graphics.Containers;
using osu.Game.Tests.Visual;

namespace LazerOracle
{
    public static partial class UiTreeCommand
    {
        // The `sound-beat` target's half of UiGame: four recording `BeatSyncedContainer`s under a fixed
        // `IBeatSyncProvider` whose clock follows the host steps (and, in later phases, pauses, changes rate
        // and seeks), so `BeatSyncedContainer.Update` runs exactly as in the game: timing point changes,
        // omit-first-bar-line, beat length below the minimum, early activation scaled by the track rate,
        // the paused-clock idle branch and mistimed firing after a seek. Every `OnNewBeat` is logged with the
        // host time of the frame that fired it. The snapshot extra carries the four logs and each container's
        // own clock time (for the paused branch). Schedule (host t in ms, snapshots every 250):
        //   provider time = t while running; running = t < 6000 or t >= 7000; rate = 2 for 7000 <= t < 8000
        //   else 1; from t = 8000 the provider time jumps ahead by 250 (a seek);
        //   timing points: 1000 (500 ms, 3/4), 3000 (400 ms, 4/4, omit first bar line), 5200 (30 ms, 2/4);
        //   effect points: 0 off, 1500 on, 2600 off, 3400 on, 6000 off; amplitudes left 0.85 / right 0.05.
        // Containers: plain (early 0), early60 (early activation 60 ms), divisor2 (Divisor 2, minimum beat
        // length 200), strict (AllowMistimedEventFiring false). Two fresh runs must agree apart from
        // `wall_ms`/`host_time`.
        private partial class UiGame
        {
            private sealed class ManualBeatClock : IClock
            {
                public double CurrentTime { get; set; }
                public double Rate { get; set; } = 1;
                public bool IsRunning { get; set; } = true;
            }

            private sealed class FixedBeatProvider2 : IBeatSyncProvider
            {
                public IClock Clock { get; }
                public ControlPointInfo ControlPoints { get; }
                public ChannelAmplitudes CurrentAmplitudes { get; } = new ChannelAmplitudes(0.85f, 0.05f);

                public FixedBeatProvider2(ManualBeatClock clock)
                {
                    Clock = clock;
                    var points = new ControlPointInfo();
                    points.Add(1000, new TimingControlPoint { BeatLength = 500, TimeSignature = new TimeSignature(3) });
                    points.Add(3000, new TimingControlPoint { BeatLength = 400, TimeSignature = new TimeSignature(4), OmitFirstBarLine = true });
                    points.Add(5200, new TimingControlPoint { BeatLength = 30, TimeSignature = new TimeSignature(2) });
                    points.Add(0, new EffectControlPoint { KiaiMode = false });
                    points.Add(1500, new EffectControlPoint { KiaiMode = true });
                    points.Add(2600, new EffectControlPoint { KiaiMode = false });
                    points.Add(3400, new EffectControlPoint { KiaiMode = true });
                    points.Add(6000, new EffectControlPoint { KiaiMode = false });
                    ControlPoints = points;
                }
            }

            private sealed class BeatDriver : Drawable
            {
                private readonly Func<double> now;
                private readonly ManualBeatClock clock;

                public BeatDriver(Func<double> now, ManualBeatClock clock)
                {
                    this.now = now;
                    this.clock = clock;
                }

                protected override void Update()
                {
                    base.Update();
                    double t = now();
                    clock.CurrentTime = t >= 8000 ? t + 250 : t;
                    clock.IsRunning = t < 6000 || t >= 7000;
                    clock.Rate = t >= 7000 && t < 8000 ? 2 : 1;
                }
            }

            private sealed class RecordingBeat : BeatSyncedContainer
            {
                public readonly string Label;
                public readonly List<string> Log = new List<string>();
                private readonly Func<double> now;

                public RecordingBeat(string label, Func<double> now, double earlyActivation, int divisor, double minimumBeatLength, bool allowMistimed)
                {
                    Label = label;
                    this.now = now;
                    EarlyActivationMilliseconds = earlyActivation;
                    Divisor = divisor;
                    MinimumBeatLength = minimumBeatLength;
                    AllowMistimedEventFiring = allowMistimed;
                }

                protected override void OnNewBeat(int beatIndex, TimingControlPoint timingPoint, EffectControlPoint effectPoint, ChannelAmplitudes amplitudes)
                {
                    var inv = CultureInfo.InvariantCulture;
                    string F(double v) => v.ToString("R", inv);
                    Log.Add("{\"t\": " + F(now()) + ", \"beat\": " + beatIndex.ToString(inv)
                            + ", \"timing_time\": " + F(timingPoint.Time) + ", \"beat_length\": " + F(timingPoint.BeatLength)
                            + ", \"numerator\": " + timingPoint.TimeSignature.Numerator.ToString(inv)
                            + ", \"omit_first_bar_line\": " + (timingPoint.OmitFirstBarLine ? "true" : "false")
                            + ", \"effect_time\": " + F(effectPoint.Time) + ", \"kiai\": " + (effectPoint.KiaiMode ? "true" : "false")
                            + ", \"since_last\": " + F(TimeSinceLastBeat) + ", \"until_next\": " + F(TimeUntilNextBeat)
                            + ", \"amp_max\": " + F(amplitudes.Maximum) + ", \"amp_left\": " + F(amplitudes.LeftChannel)
                            + ", \"amp_right\": " + F(amplitudes.RightChannel) + "}");
                }
            }

            internal void SetupSoundBeatTarget()
            {
                Func<double> now = () => startHostTime == null ? 0 : Clock.CurrentTime - startHostTime.Value;
                var clock = new ManualBeatClock();
                var provider = new FixedBeatProvider2(clock);
                var driver = new BeatDriver(now, clock);
                var plain = new RecordingBeat("plain", now, 0, 1, 50, true);
                var early = new RecordingBeat("early60", now, 60, 1, 50, true);
                var divisor = new RecordingBeat("divisor2", now, 0, 2, 200, true);
                var strict = new RecordingBeat("strict", now, 0, 1, 50, false);
                var beats = new[] { plain, early, divisor, strict };

                var host = new DependencyProvidingContainer
                {
                    RelativeSizeAxes = Axes.Both,
                    CachedDependencies = new (Type, object)[] { (typeof(IBeatSyncProvider), provider) },
                    Children = new Drawable[] { driver, plain, early, divisor, strict },
                };
                Add(host);
                root = host;
                ready = () => beats.All(b => b.LoadState >= LoadState.Loaded) && settled(host);

                snapshotExtra = () =>
                {
                    var inv = CultureInfo.InvariantCulture;
                    string own = string.Join(", ", beats.Select(b => b.Clock.CurrentTime.ToString("R", inv)));
                    string logs = string.Join(", ", beats.Select(b => "\"" + b.Label + "\": [" + string.Join(", ", b.Log) + "]"));
                    return "\"own_clock\": [" + own + "], \"sound_beats\": {" + logs + "}";
                };

                RootDescription = "Four recording BeatSyncedContainers under a fixed beat provider (clock pauses 6000-7000, rate 2 at 7000-8000, seeks +250 at 8000; timing points at 1000/3000/5200, effect points at 0/1500/2600/3400/6000); extra: own_clock and sound_beats (every OnNewBeat)";
            }
        }
    }
}
