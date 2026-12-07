using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Reflection.Emit;
using System.Text;
using HarmonyLib;
using ManagedBass;
using ManagedBass.Mix;
using osu.Framework.Audio;
using osu.Framework.Audio.Track;
using osu.Framework.IO.Stores;
using osu.Framework.Platform;

namespace LazerOracle
{
    /// <summary>
    /// <c>ui-tree player --audio-wav out.wav</c>: lazer's own mixed output of a stepped play, written as a WAV with no sound device involved.
    /// <para>
    /// osu-framework's <c>BassAudioMixer</c> (one per mixer: the track mixer, the sample mixer, the gameplay mixer) makes its BASS mixer stream
    /// with <c>BassMix.CreateMixerStream</c> and lets BASS play it on the device. Here that one call is swapped (Harmony transpiler on
    /// <c>BassAudioMixer.createMixer</c>) for a call that adds the <c>Decode</c> flag and remembers the handle: a decoding stream plays nothing and
    /// moves only when somebody reads it. The tap is one more decoding BASS mixer (44.1 kHz stereo float, the rate lazer's own mixers run at)
    /// that has every one of those mixers as a source, and the host's step hook reads it by exactly the host time that went by since the last
    /// step. So the music and every hit sound are mixed by lazer's own BASS code at lazer's own volumes and adjustments, on the host's stepped
    /// clock: the same inputs give the same samples, whatever the PC is doing. Needs the single-thread execution mode (the audio thread's frame
    /// runs in the host loop, in the same order every time), which <see cref="UiTreeCommand"/> sets for the headless host when the tap is on.
    /// </para>
    /// <para>
    /// Sample <c>k</c> of the WAV is host time <c>k / 44.1</c> ms. The sidecar JSON lists, for every read, its first frame and the gameplay time
    /// the update frame before it saw (the clock is read before the next update runs): the sounds that update starts are heard from the first
    /// frame of the read that follows it, so a reader can cut the WAV at any gameplay time.
    /// </para>
    /// </summary>
    public static class UiAudioTap
    {
        public static bool Enabled;
        public static string? WavPath;
        /// <summary>The map's music file; with it the play uses a real BASS track (lazer's <c>TrackBass</c>) instead of the stepped silent one.</summary>
        public static string? AudioFile;
        /// <summary>Set: the game's music volume (<c>AudioManager.VolumeTrack</c>) for the run; 0 gives the hit sounds alone on the same clock.</summary>
        public static double? MusicVolume;
        /// <summary>--audio-until: the run ends once the gameplay clock reaches this (ms); --times is then only an upper bound.</summary>
        public static double? UntilGameplay;

        public const int SampleRate = 44100;

        private static readonly object gate = new object();
        private static readonly List<int> mixers = new List<int>();
        private static readonly HashSet<int> added = new HashSet<int>();
        private static int tap;
        private static long framesRead;
        private static readonly List<float[]> chunks = new List<float[]>();
        private static readonly List<long> startLog = new List<long>();
        private static readonly List<double> gameplayLog = new List<double>();
        public static string? Failure;
        /// <summary>The game's volumes as JSON, taken while the game is alive (set by the target).</summary>
        public static string? Volumes;

        public static void Install()
        {
            var harmony = new Harmony("lazer-oracle.audio-tap");
            var type = typeof(AudioManager).Assembly.GetType("osu.Framework.Audio.Mixing.Bass.BassAudioMixer")
                       ?? throw new InvalidOperationException("osu-framework has no BassAudioMixer");
            var create = type.GetMethod("createMixer", BindingFlags.NonPublic | BindingFlags.Instance)
                         ?? throw new InvalidOperationException("BassAudioMixer.createMixer not found");
            harmony.Patch(create, transpiler: new HarmonyMethod(typeof(UiAudioTap), nameof(transpile)));
        }

        private static IEnumerable<CodeInstruction> transpile(IEnumerable<CodeInstruction> code)
        {
            var original = typeof(BassMix).GetMethod(nameof(BassMix.CreateMixerStream), new[] { typeof(int), typeof(int), typeof(BassFlags) })
                           ?? throw new InvalidOperationException("BassMix.CreateMixerStream not found");
            var wrapper = typeof(UiAudioTap).GetMethod(nameof(createMixer), BindingFlags.NonPublic | BindingFlags.Static)!;
            int replaced = 0;

            foreach (var ins in code)
            {
                if ((ins.opcode == OpCodes.Call || ins.opcode == OpCodes.Callvirt) && ins.operand is MethodInfo m && m == original)
                {
                    replaced++;
                    yield return new CodeInstruction(OpCodes.Call, wrapper);
                }
                else
                    yield return ins;
            }

            if (replaced == 0) throw new InvalidOperationException("BassAudioMixer.createMixer does not call BassMix.CreateMixerStream any more");
        }

        private static int createMixer(int frequency, int channels, BassFlags flags)
        {
            int h = BassMix.CreateMixerStream(frequency, channels, flags | BassFlags.Decode);
            if (h != 0) lock (gate) mixers.Add(h);
            return h;
        }

        /// <summary>The real track of the play: lazer's <c>TrackBass</c> over the music file, on the game's track mixer.</summary>
        public static Track MakeTrack(AudioManager audio, string file)
        {
            string full = Path.GetFullPath(file);
            var store = new StorageBackedResourceStore(new NativeStorage(Path.GetDirectoryName(full)!));
            var track = audio.GetTrackStore(store).Get(Path.GetFileName(full));
            return track ?? throw new InvalidOperationException($"the audio manager could not open {full}");
        }

        /// <summary>Once per host step (after the clock moved, before the update frame): reads the tap by the host time that went by.</summary>
        public static void Step(double hostMs, double? gameplayMs)
        {
            if (Failure != null) return;

            try
            {
                lock (gate)
                {
                    if (tap == 0)
                    {
                        tap = BassMix.CreateMixerStream(SampleRate, 2, BassFlags.Decode | BassFlags.Float | BassFlags.MixerNonStop);
                        if (tap == 0) throw new InvalidOperationException("tap mixer: " + Bass.LastError);
                    }

                    foreach (int h in mixers)
                    {
                        // a mixer stream that BASS has freed (a rebuilt mixer) is skipped; the new handle is in the list too
                        if (added.Contains(h)) continue;
                        if (!Bass.ChannelGetInfo(h, out _)) continue;
                        if (BassMix.MixerAddChannel(tap, h, BassFlags.MixerChanBuffer | BassFlags.MixerChanNoRampin)) added.Add(h);
                    }
                }

                long want = (long)Math.Round(hostMs * SampleRate / 1000.0);
                long n = want - framesRead;
                if (n <= 0) return;

                startLog.Add(framesRead);
                gameplayLog.Add(gameplayMs ?? double.NaN);

                var buf = new float[n * 2];
                int got = Bass.ChannelGetData(tap, buf, (int)(n * 2 * sizeof(float)));
                if (got < 0) throw new InvalidOperationException("tap read: " + Bass.LastError);

                int floats = got / sizeof(float);
                if (floats < buf.Length) Array.Clear(buf, floats, buf.Length - floats);
                chunks.Add(buf);
                framesRead = want;
            }
            catch (Exception e)
            {
                Failure = e.ToString();
            }
        }

        public static void Write(string path, string? extraJson)
        {
            if (Failure != null) throw new InvalidOperationException("audio tap failed: " + Failure);

            string? dir = Path.GetDirectoryName(Path.GetFullPath(path));
            if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);

            long frames = chunks.Sum(c => (long)c.Length / 2);
            using (var f = new FileStream(path, FileMode.Create))
            using (var w = new BinaryWriter(f))
            {
                w.Write(Encoding.ASCII.GetBytes("RIFF"));
                w.Write((int)(36 + frames * 8));
                w.Write(Encoding.ASCII.GetBytes("WAVEfmt "));
                w.Write(16);
                w.Write((short)3); // IEEE float
                w.Write((short)2);
                w.Write(SampleRate);
                w.Write(SampleRate * 8);
                w.Write((short)8);
                w.Write((short)32);
                w.Write(Encoding.ASCII.GetBytes("data"));
                w.Write((int)(frames * 8));
                foreach (var c in chunks)
                {
                    var bytes = new byte[c.Length * 4];
                    Buffer.BlockCopy(c, 0, bytes, 0, bytes.Length);
                    w.Write(bytes);
                }
            }

            var inv = System.Globalization.CultureInfo.InvariantCulture;
            var sb = new StringBuilder();
            sb.Append("{\n  \"kind\": \"lazer-audio-tap\",\n  \"sample_rate\": ").Append(SampleRate).Append(",\n  \"frames\": ").Append(frames);
            sb.Append(",\n  \"mixers_tapped\": ").Append(added.Count);
            if (Volumes != null) sb.Append(",\n  \"volumes\": ").Append(Volumes);
            if (extraJson != null) sb.Append(",\n  ").Append(extraJson);
            sb.Append(",\n  \"start_frame\": [").Append(string.Join(",", startLog)).Append("]");
            sb.Append(",\n  \"gameplay_ms\": [").Append(string.Join(",", gameplayLog.Select(x => double.IsNaN(x) ? "null" : x.ToString("R", inv)))).Append("]\n}\n");
            File.WriteAllText(Path.ChangeExtension(path, ".json"), sb.ToString(), new UTF8Encoding(false));
        }
    }
}
