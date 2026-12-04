using System;
using System.IO;
using System.Linq;
using System.Reflection.Metadata;
using System.Reflection.PortableExecutable;
using System.Diagnostics;
using System.Threading;

namespace LazerOracle
{
    /// <summary>
    /// One constant of lazer is changed for the judge run, in a copy of osu.Game.dll made in a temp folder and loaded in place of the original:
    /// FrameStabilityContainer.max_catchup_milliseconds, 10 -> 1e9.
    ///
    /// Why: lazer's FrameStabilityContainer.UpdateSubTree repeats its passes until the frame-stable clock has caught up with the gameplay clock,
    /// but gives up after 10 ms of REAL time (a guard against frame drops in the live game). On a busy PC, or when code runs for the first time (JIT),
    /// the cut-off falls on different passes in different runs, so the list of pass times (and with it the time offset of slider tails, spinner ticks and
    /// misses-by-time) differed from run to run. With the guard off, the loop always finishes, as it does on an idle PC, and a run depends on
    /// the replay and the fixed host step only. The game rules are untouched; only when a pass runs changes, never what it does.
    /// </summary>
    public static class LazerPatch
    {
        /// <summary>
        /// Runs this same program again from a copy of the program folder that holds the patched osu.Game.dll, and returns its exit code.
        /// (osu.Game.dll cannot be replaced in the original folder while other runs use it, and a second copy cannot be loaded next to it.)
        /// The copy is made once per build of the tool and kept in the temp folder.
        /// </summary>
        public static int RunPatched(string[] args)
        {
            string baseDir = AppContext.BaseDirectory.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
            var self = new FileInfo(Path.Combine(baseDir, "lazer-oracle.dll"));
            string key = $"{self.LastWriteTimeUtc.Ticks:x}-{self.Length:x}";
            string root = Path.Combine(Path.GetTempPath(), "lazer-oracle-patched");
            string dir = Path.Combine(root, key);

            if (!File.Exists(Path.Combine(dir, "lazer-oracle.dll")))
            {
                using var mutex = new Mutex(false, "lazer-oracle-patch-" + key);
                mutex.WaitOne();

                try
                {
                    if (!File.Exists(Path.Combine(dir, "lazer-oracle.dll")))
                    {
                        Directory.CreateDirectory(root);

                        // older copies of earlier builds
                        foreach (string old in Directory.GetDirectories(root))
                            try { Directory.Delete(old, true); } catch { }

                        string tmp = dir + ".tmp";
                        if (Directory.Exists(tmp)) Directory.Delete(tmp, true);
                        Directory.CreateDirectory(tmp);

                        foreach (string f in Directory.GetFiles(baseDir, "*", SearchOption.AllDirectories))
                        {
                            string target = Path.Combine(tmp, Path.GetRelativePath(baseDir, f));
                            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
                            File.Copy(f, target);
                        }

                        File.WriteAllBytes(Path.Combine(tmp, "osu.Game.dll"), patchedBytes());
                        Directory.Move(tmp, dir);
                    }
                }
                finally
                {
                    mutex.ReleaseMutex();
                }
            }

            // Started as "dotnet lazer-oracle.dll": ProcessPath is dotnet and needs the dll as its first argument.
            // Started as "lazer-oracle.exe" (apphost): run the copy's own apphost, which finds its dll by itself.
            string host = Environment.ProcessPath!;
            bool viaDotnet = Path.GetFileNameWithoutExtension(host).Equals("dotnet", StringComparison.OrdinalIgnoreCase);
            string apphost = Path.Combine(dir, Path.GetFileName(host));
            var psi = new ProcessStartInfo(viaDotnet ? host : apphost) { UseShellExecute = false };
            if (viaDotnet)
                psi.ArgumentList.Add(Path.Combine(dir, "lazer-oracle.dll"));
            foreach (string a in args) psi.ArgumentList.Add(a);
            psi.Environment["ORACLE_PATCHED"] = "1";

            using Process child = Process.Start(psi)!;
            child.WaitForExit();
            return child.ExitCode;
        }

        /// <summary>The patched osu.Game.dll as bytes.</summary>
        private static byte[] patchedBytes()
        {
            string dir = AppContext.BaseDirectory;
            string source = Path.Combine(dir, "osu.Game.dll");
            byte[] bytes = File.ReadAllBytes(source);

            long ilOffset;
            byte[] il;

            using (var pe = new PEReader(new MemoryStream(bytes)))
            {
                var md = pe.GetMetadataReader();
                MethodDefinition method = md.TypeDefinitions
                    .Select(md.GetTypeDefinition)
                    .Where(t => md.GetString(t.Name) == "FrameStabilityContainer")
                    .SelectMany(t => t.GetMethods().Select(md.GetMethodDefinition))
                    .Single(m => md.GetString(m.Name) == "UpdateSubTree");

                var body = pe.GetMethodBody(method.RelativeVirtualAddress);
                il = body.GetILBytes()!;

                // file offset of the IL: map the RVA of the method body, skip the header (tiny 1 byte, fat 12 bytes)
                int rva = method.RelativeVirtualAddress;
                var section = pe.PEHeaders.SectionHeaders.Single(s => rva >= s.VirtualAddress && rva < s.VirtualAddress + Math.Max(s.VirtualSize, s.SizeOfRawData));
                long bodyOffset = rva - section.VirtualAddress + section.PointerToRawData;
                int header = (bytes[bodyOffset] & 3) == 2 ? 1 : 12;
                ilOffset = bodyOffset + header;
            }

            // ldc.r8 10.0
            byte[] ten = { 0x23, 0, 0, 0, 0, 0, 0, 0x24, 0x40 };
            int at = -1;
            for (int i = 0; i + ten.Length <= il.Length; i++)
            {
                if (il.AsSpan(i, ten.Length).SequenceEqual(ten))
                {
                    if (at >= 0) throw new InvalidOperationException("FrameStabilityContainer.UpdateSubTree has more than one 10.0 constant: lazer changed, check the patch");
                    at = i;
                }
            }

            if (at < 0) throw new InvalidOperationException("FrameStabilityContainer.UpdateSubTree has no 10.0 constant: lazer changed, check the patch");
            if (!bytes.AsSpan((int)ilOffset, il.Length).SequenceEqual(il)) throw new InvalidOperationException("LazerPatch: IL not found at the computed file offset");

            BitConverter.GetBytes(1e9).CopyTo(bytes, ilOffset + at + 1);

            return bytes;
        }
    }
}
