using System;
using System.Runtime.InteropServices;

namespace LazerOracle
{
    /// <summary>
    /// Mutes this process's own Windows audio session (the default session every shared-mode stream of the process joins).
    /// osu-framework's AudioManager.initCurrentDevice does not find "No sound" (the headless host's default) among the device
    /// names and falls back to the system's default device, so a headless run would play the map out loud. Muting the
    /// session silences the speakers and changes nothing lazer computes or the oracle records.
    /// </summary>
    internal static class Silence
    {
        public static void MuteThisProcess()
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
                Console.Error.WriteLine($"lazer-oracle: could not mute its audio session ({e.Message}); the run may be audible");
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
