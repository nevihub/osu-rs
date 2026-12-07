"""Run one command and print its peak working set, peak private bytes and the last sampled values (MB), Windows only.

    python tools/bench/memrun.py [--json] -- <exe> <args...>

Peak values come from the OS (`PeakWorkingSetSize`, `PeakPagefileUsage`) read on the finished process; "end" is the
last sample taken before it exited (every 10 ms). The process runs with no console window and its output is dropped.
"""
import ctypes
import json
import subprocess
import sys
import time
from ctypes import wintypes


class PMC(ctypes.Structure):
    _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD), ("PeakWorkingSetSize", ctypes.c_size_t),
                ("WorkingSetSize", ctypes.c_size_t), ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPagedPoolUsage", ctypes.c_size_t), ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
                ("QuotaNonPagedPoolUsage", ctypes.c_size_t), ("PagefileUsage", ctypes.c_size_t),
                ("PeakPagefileUsage", ctypes.c_size_t)]


_p = ctypes.WinDLL("psapi", use_last_error=True)
_p.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(PMC), wintypes.DWORD]


def info(handle):
    m = PMC()
    m.cb = ctypes.sizeof(m)
    if not _p.GetProcessMemoryInfo(int(handle), ctypes.byref(m), m.cb):
        return None
    return m


def run(cmd, env=None):
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env,
                         creationflags=0x08000000)
    h = int(p._handle)
    last = None
    t0 = time.time()
    while p.poll() is None:
        m = info(h)
        if m:
            last = (m.WorkingSetSize, m.PagefileUsage)
        time.sleep(0.01)
    m = info(h)
    mb = 1048576.0
    r = {"exit": p.returncode, "secs": round(time.time() - t0, 2)}
    if m:
        r.update(peak_ws=m.PeakWorkingSetSize / mb, peak_private=m.PeakPagefileUsage / mb)
    if last:
        r.update(end_ws=last[0] / mb, end_private=last[1] / mb)
    return r


if __name__ == "__main__":
    a = sys.argv[1:]
    js = bool(a) and a[0] == "--json"
    if js:
        a = a[1:]
    if a and a[0] == "--":
        a = a[1:]
    r = run(a)
    print(json.dumps(r) if js else " ".join(f"{k}={v:.1f}" if isinstance(v, float) else f"{k}={v}" for k, v in r.items()))
