using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text.Json;
using ManagedBass;

namespace LazerOracle
{
    /// <summary>
    /// <c>decode-sample</c>: loads each file the way osu-framework's sample path does and writes what BASS holds.
    /// <c>SampleStore.Get</c> reads the file's bytes and <c>SampleBassFactory.loadSample</c> (<c>osu.Framework/Audio/Sample/SampleBassFactory.cs</c>)
    /// pins them and calls <c>Bass.SampleLoad(address, 0, length, PlaybackConcurrency (Sample.DEFAULT_CONCURRENCY = 2),
    /// BassFlags.Default | BassFlags.SampleOverrideLongestPlaying)</c>. No <c>Float</c>, <c>Mono</c> or <c>8Bits</c> flag, so BASS keeps the file's
    /// rate and channel count and stores integer data: 16-bit, or 8-bit where the file is 8-bit (written as (b - 128) * 256), read back with
    /// <c>Bass.SampleGetData</c>. 24-bit and float files are stored as 16-bit (`original_resolution` says what the file had).
    /// Where the file has no usable header BASS returns 0 and lazer's sample is not loaded (silent): the output then has
    /// <c>"loaded": false</c> and the BASS error name.
    /// The "no sound" device is used (Bass.Init(0)): nothing is played. A sample's data does not depend on the device.
    /// One output file per input: <c>&lt;out dir&gt;/&lt;input name without extension&gt;.sample.json</c>.
    /// </summary>
    public static class DecodeSampleCommand
    {
        public static void Run(string[] inputs, string outDir)
        {
            if (inputs.Length == 0)
                throw new ArgumentException("decode-sample takes at least one audio file.");

            if (!Bass.Init(0, 44100))
                throw new InvalidOperationException($"Bass.Init(no sound) failed: {Bass.LastError}");

            try
            {
                Directory.CreateDirectory(outDir);

                foreach (string input in inputs)
                    runOne(input, outDir);
            }
            finally
            {
                Bass.Free();
            }
        }

        private static void runOne(string input, string outDir)
        {
            byte[] data = File.ReadAllBytes(input);
            const BassFlags flags = BassFlags.Default | BassFlags.SampleOverrideLongestPlaying;

            int sampleId;
            Errors error;

            // lazer pins the byte[] and passes the address (ObjectHandle<byte[]>(data, GCHandleType.Pinned)).
            var pin = GCHandle.Alloc(data, GCHandleType.Pinned);

            try
            {
                sampleId = Bass.SampleLoad(pin.AddrOfPinnedObject(), 0, data.Length, 2, flags);
                error = sampleId == 0 ? Bass.LastError : Errors.OK;
            }
            finally
            {
                pin.Free();
            }

            int rate = 0, channels = 0, origRes = 0, maxPlaybacks = 0, bits = 16;
            long lengthBytes = 0;
            BassFlags sampleFlags = 0;
            short[] samples = Array.Empty<short>();
            double lengthMs = 0;

            if (sampleId != 0)
            {
                SampleInfo info = Bass.SampleGetInfo(sampleId);
                rate = info.Frequency;
                channels = info.Channels;
                origRes = info.OriginalResolution;
                maxPlaybacks = info.Max;
                sampleFlags = info.Flags;
                lengthBytes = info.Length;
                // SampleBassFactory.Length: ChannelBytes2Seconds(SampleId, ChannelGetLength(SampleId)) * 1000
                lengthMs = Bass.ChannelBytes2Seconds(sampleId, Bass.ChannelGetLength(sampleId)) * 1000;

                // BASS_SAMPLE_FLOAT = 256, BASS_SAMPLE_8BITS = 1 (the enum aliases print as other names, so test the numbers).
                bool isFloat = ((int)sampleFlags & 256) != 0;
                bool is8Bit = ((int)sampleFlags & 1) != 0;

                if (isFloat)
                    throw new InvalidOperationException($"{input}: sample is stored as float (flags {sampleFlags}); the output format would need a change.");

                var raw = new byte[lengthBytes];

                if (!Bass.SampleGetData(sampleId, raw))
                    throw new InvalidOperationException($"{input}: SampleGetData failed: {Bass.LastError}");

                if (is8Bit)
                {
                    // 8-bit samples are unsigned; written as 16-bit values (x - 128) * 256, which is the value they play as.
                    bits = 8;
                    samples = new short[lengthBytes];

                    for (int i = 0; i < raw.Length; i++)
                        samples[i] = (short)((raw[i] - 128) * 256);
                }
                else
                {
                    samples = new short[lengthBytes / 2];
                    Buffer.BlockCopy(raw, 0, samples, 0, samples.Length * 2);
                }

                Bass.SampleFree(sampleId);
            }

            long frames = channels > 0 ? samples.Length / channels : 0;
            string name = Path.GetFileNameWithoutExtension(input);
            string outPath = Path.Combine(outDir, name + ".sample.json");

            using var json = new MemoryStream();

            using (var w = new Utf8JsonWriter(json, new JsonWriterOptions { Indented = false }))
            {
                w.WriteStartObject();
                w.WriteNumber("schema", 1);
                w.WriteString("lazer_version", LoadedMap.LazerVersion);
                w.WriteString("file", Path.GetFileName(input));
                w.WriteNumber("input_bytes", data.Length);
                w.WriteString("input_sha256", Convert.ToHexString(SHA256.HashData(data)).ToLowerInvariant());
                w.WriteString("bass_version", new Version(Bass.Version.Major, Bass.Version.Minor, Bass.Version.Build, Bass.Version.Revision).ToString());
                w.WriteString("call", "Bass.SampleLoad(pinned bytes, 0, length, 2, Default|SampleOverrideLongestPlaying), data read with Bass.SampleGetData");
                w.WriteBoolean("loaded", sampleId != 0);
                w.WriteString("error", error.ToString());
                w.WriteNumber("sample_rate", rate);
                w.WriteNumber("channels", channels);
                w.WriteNumber("original_resolution", origRes);
                w.WriteNumber("stored_bits", bits);
                w.WriteNumber("max_playbacks", maxPlaybacks);
                w.WriteString("sample_flags", sampleFlags.ToString());
                w.WriteNumber("length_bytes", lengthBytes);
                w.WriteNumber("length_ms", lengthMs);
                w.WriteNumber("frames", frames);
                w.WriteStartArray("samples");

                foreach (short s in samples)
                    w.WriteNumberValue(s);

                w.WriteEndArray();
                w.WriteEndObject();
            }

            File.WriteAllBytes(outPath, json.ToArray());
            Console.WriteLine($"decode-sample: {Path.GetFileName(input)} loaded={sampleId != 0} error={error} {rate} Hz x{channels} frames {frames} (res {origRes}, flags {sampleFlags}) -> {outPath}");
        }
    }
}
