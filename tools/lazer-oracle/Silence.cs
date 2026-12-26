using System;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using HarmonyLib;
using ManagedBass;
using osu.Framework.Audio;
using osu.Framework.Threading;

namespace LazerOracle
{
    internal static class Silence
    {
        // AudioManager.initCurrentDevice tries the default output before BASS device zero,
        // even when the host requested "No sound". Reject real devices on every selection,
        // including retries after a device change. Keep the silent mixer for audio traces.
        public static void RequireSilentAudio()
        {
            muteWindowsSession();
            var harmony = new Harmony("lazer-oracle.silent-audio");
            guard(harmony, typeof(AudioManager), "InitBass", [typeof(int)], nameof(allowSilentDevice));
            guard(harmony, typeof(AudioThread), "InitDevice", [typeof(int), typeof(bool)], nameof(allowSilentBackend));
        }

        private static void guard(Harmony harmony, Type type, string name, Type[] args, string prefix)
        {
            var method = type.GetMethod(name, BindingFlags.Instance | BindingFlags.NonPublic, null, args, null);
            if (method?.ReturnType != typeof(bool) ||
                harmony.Patch(method, prefix: new HarmonyMethod(typeof(Silence), prefix)) == null)
                throw new InvalidOperationException($"Cannot enforce silent audio at {type.Name}.{name}. Refusing to run.");
        }

        // A skipped bool method returns false, so the framework continues to its silent fallback.
        private static bool allowSilentDevice(int __0) => __0 == Bass.NoSoundDevice;

        private static bool allowSilentBackend(int __0, bool __1) => allowSilentDevice(__0) && !__1;

        // Exercise the same prefixes on stand-ins. Never ask an actual driver to open a device.
        public static void CheckGuard()
        {
            var harmony = new Harmony("lazer-oracle.silent-audio-test");
            guard(harmony, typeof(Probe), "select", [typeof(int)], nameof(allowSilentDevice));
            guard(harmony, typeof(Probe), "open", [typeof(int), typeof(bool)], nameof(allowSilentBackend));
            new Probe().Check();
            Console.WriteLine("Silent audio guard passed (simulated devices only).");
        }

        private sealed class Probe
        {
            private int calls;

            [MethodImpl(MethodImplOptions.NoInlining)]
            private bool select(int device) { calls++; return true; }

            [MethodImpl(MethodImplOptions.NoInlining)]
            private bool open(int device, bool wasapi) { calls++; return true; }

            public void Check()
            {
                foreach (int device in new[] { -1, 1, 2, 0, 3, 1, 0 })
                {
                    int before = calls;
                    if (select(device) != (device == 0) || open(device, false) != (device == 0) ||
                        open(device, true) || calls != before + (device == 0 ? 2 : 0))
                        throw new InvalidOperationException($"Silent audio guard failed for device {device}.");
                }
            }
        }

        // Additional Windows-only protection. Never change the system volume.
        private static void muteWindowsSession()
        {
            if (!OperatingSystem.IsWindows()) return;
            try
            {
                var enumerator = (IMMDeviceEnumerator)new MMDeviceEnumerator();
                // eRender, eConsole and eMultimedia: BASS and WASAPI open the default device of either role
                for (int role = 0; role <= 1; role++)
                {
                    if (enumerator.GetDefaultAudioEndpoint(0, role, out IMMDevice device) != 0) continue;
                    Guid iid = typeof(IAudioSessionManager).GUID;
                    if (device.Activate(ref iid, 23, IntPtr.Zero, out object managerObject) != 0) continue;
                    var manager = (IAudioSessionManager)managerObject;
                    Guid session = Guid.Empty;
                    if (manager.GetSimpleAudioVolume(ref session, 0, out ISimpleAudioVolume volume) != 0) continue;
                    Guid context = Guid.Empty;
                    volume.SetMute(true, ref context);
                }
            }
            catch (Exception e)
            {
                Console.Error.WriteLine($"lazer-oracle: could not mute its audio session ({e.Message}); the device guard is still required");
            }
        }

        [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
        private class MMDeviceEnumerator { }

        [Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        private interface IMMDeviceEnumerator
        {
            int EnumAudioEndpoints();
            [PreserveSig] int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice device);
        }

        [Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        private interface IMMDevice
        {
            [PreserveSig] int Activate(ref Guid iid, int clsCtx, IntPtr activationParams, [MarshalAs(UnmanagedType.IUnknown)] out object instance);
        }

        [Guid("BFA971F1-4D5E-40BB-935E-967039BFBEE4"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        private interface IAudioSessionManager
        {
            int GetAudioSessionControl();
            [PreserveSig] int GetSimpleAudioVolume(ref Guid sessionGuid, uint crossProcess, out ISimpleAudioVolume volume);
        }

        [Guid("87CE5498-68D6-44E5-9215-6DA47EF883D8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        private interface ISimpleAudioVolume
        {
            int SetMasterVolume(float level, ref Guid context);
            int GetMasterVolume(out float level);
            [PreserveSig] int SetMute([MarshalAs(UnmanagedType.Bool)] bool mute, ref Guid context);
        }
    }
}
