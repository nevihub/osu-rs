using System;
using System.IO;
using System.Text;
using System.Text.Json;
using ManagedBass;
using ManagedBass.Fx;

namespace LazerOracle
{
    /// <summary>
    /// <c>decode-head</c>: decodes frames of an audio file through BASS the way osu-framework's <c>TrackBass</c> sets up a track
    /// (<c>osu.Framework/Audio/Track/TrackBass.cs</c>, <c>prepareStream</c>): flags <c>Decode | Prescan</c> (16-bit, no float flag),
    /// then <c>BassFx.TempoCreate(stream, Decode | FxFreeSource)</c> with the same tempo attributes, then
    /// <c>BassFx.ReverseCreate(tempo, 5, Default | FxFreeSource | Decode)</c>. <c>--chain raw</c> reads the plain stream, <c>--chain full</c> (default)
    /// reads the reverse stream on top of the tempo stream, which is the handle TrackBass plays.
    /// The "no sound" device is used (Bass.Init(0)): nothing is played. The file is only read.
    /// </summary>
    public static class DecodeHeadCommand
    {
        public static void Run(string audioPath, int frames, string chain, double? seekMs, string outPath)
        {
            if (frames <= 0)
                throw new ArgumentException("--frames must be positive.");

            if (chain is not ("raw" or "full"))
                throw new ArgumentException("--chain must be raw or full.");

            byte[] file = File.ReadAllBytes(audioPath);

            if (!Bass.Init(0, 44100))
                throw new InvalidOperationException($"Bass.Init(no sound) failed: {Bass.LastError}");

            try
            {
                const BassFlags flags = BassFlags.Decode | BassFlags.Prescan;
                int source = Bass.CreateStream(file, 0, file.Length, flags);

                if (source == 0)
                    throw new InvalidOperationException($"Bass.CreateStream failed: {Bass.LastError}");

                int bitrate = (int)Math.Round(Bass.ChannelGetAttribute(source, ChannelAttribute.Bitrate));
                int handle = source;
                int tempo = 0;

                if (chain == "full")
                {
                    tempo = BassFx.TempoCreate(source, BassFlags.Decode | BassFlags.FxFreeSource);

                    if (tempo == 0)
                        throw new InvalidOperationException($"BassFx.TempoCreate failed: {Bass.LastError}");

                    handle = BassFx.ReverseCreate(tempo, 5f, BassFlags.Default | BassFlags.FxFreeSource | BassFlags.Decode);

                    if (handle == 0)
                        throw new InvalidOperationException($"BassFx.ReverseCreate failed: {Bass.LastError}");

                    Bass.ChannelSetAttribute(tempo, ChannelAttribute.TempoUseQuickAlgorithm, 1);
                    Bass.ChannelSetAttribute(tempo, ChannelAttribute.TempoOverlapMilliseconds, 4);
                    Bass.ChannelSetAttribute(tempo, ChannelAttribute.TempoSequenceMilliseconds, 30);
                    Bass.ChannelSetAttribute(tempo, (ChannelAttribute)0x10017, 1);
                    // TrackBass.OnStateChanged -> setDirection(AggregateFrequency < 0): forward = 1 (the stream's default direction is reverse).
                    Bass.ChannelSetAttribute(handle, ChannelAttribute.ReverseDirection, 1);
                }

                Bass.ChannelGetInfo(handle, out ChannelInfo info);
                long byteLength = Bass.ChannelGetLength(handle);
                int channels = info.Channels;
                int rate = info.Frequency;
                int bytesPerFrame = channels * 2; // 16-bit, no Float flag
                long totalFrames = byteLength / bytesPerFrame;

                long seekFrame = 0;

                if (seekMs.HasValue)
                {
                    // TrackBass.SeekAsync: ChannelSeconds2Bytes(clamped / 1000), then ChannelSetPosition.
                    long pos = Bass.ChannelSeconds2Bytes(handle, seekMs.Value / 1000d);

                    if (!Bass.ChannelSetPosition(handle, pos))
                        throw new InvalidOperationException($"ChannelSetPosition failed: {Bass.LastError}");

                    seekFrame = Bass.ChannelGetPosition(handle) / bytesPerFrame;
                }

                var buffer = new byte[frames * bytesPerFrame];
                int filled = 0;

                var scratch = new byte[Math.Min(buffer.Length, 65536)];

                while (filled < buffer.Length)
                {
                    int want = Math.Min(scratch.Length, buffer.Length - filled);
                    int got = Bass.ChannelGetData(handle, scratch, want);

                    if (got <= 0)
                        break;

                    Buffer.BlockCopy(scratch, 0, buffer, filled, got);
                    filled += got;
                }

                int gotFrames = filled / bytesPerFrame;
                var samples = new short[gotFrames * channels];
                Buffer.BlockCopy(buffer, 0, samples, 0, samples.Length * 2);

                int firstNonZero = -1;

                for (int i = 0; i < gotFrames && firstNonZero < 0; i++)
                    for (int c = 0; c < channels; c++)
                        if (samples[i * channels + c] != 0) { firstNonZero = i; break; }

                using var json = new MemoryStream();

                using (var w = new Utf8JsonWriter(json, new JsonWriterOptions { Indented = false }))
                {
                    w.WriteStartObject();
                    w.WriteNumber("schema", 1);
                    w.WriteString("file", Path.GetFileName(audioPath));
                    w.WriteString("bass_version", new Version(Bass.Version.Major, Bass.Version.Minor, Bass.Version.Build, Bass.Version.Revision).ToString());
                    w.WriteString("flags", "Decode|Prescan" + (chain == "full" ? " + TempoCreate(Decode|FxFreeSource) + ReverseCreate(5, Default|FxFreeSource|Decode)" : ""));
                    w.WriteString("chain", chain);
                    w.WriteNumber("sample_rate", rate);
                    w.WriteNumber("channels", channels);
                    w.WriteNumber("bitrate_kbps", bitrate);
                    w.WriteNumber("length_bytes", byteLength);
                    w.WriteNumber("length_frames", totalFrames);
                    w.WriteNumber("length_ms", Bass.ChannelBytes2Seconds(handle, byteLength) * 1000);

                    if (seekMs.HasValue)
                    {
                        w.WriteNumber("seek_ms", seekMs.Value);
                        w.WriteNumber("seek_frame", seekFrame);
                    }

                    w.WriteNumber("frames", gotFrames);
                    w.WriteNumber("first_nonzero_frame", firstNonZero);
                    w.WriteStartArray("samples");

                    foreach (short s in samples)
                        w.WriteNumberValue(s);

                    w.WriteEndArray();
                    w.WriteEndObject();
                }

                string? dir = Path.GetDirectoryName(Path.GetFullPath(outPath));
                if (!string.IsNullOrEmpty(dir))
                    Directory.CreateDirectory(dir);

                File.WriteAllBytes(outPath, json.ToArray());
                Console.WriteLine($"decode-head: {Path.GetFileName(audioPath)} {rate} Hz x{channels} chain={chain} length {totalFrames} frames, got {gotFrames}, first non-zero frame {firstNonZero}{(seekMs.HasValue ? $", seek {seekMs} ms -> frame {seekFrame}" : "")} -> {outPath}");

                if (tempo != 0)
                    Bass.StreamFree(handle);
                else
                    Bass.StreamFree(source);
            }
            finally
            {
                Bass.Free();
            }
        }
    }
}
