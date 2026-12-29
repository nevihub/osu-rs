"""Process ownership for the benchmark: which processes belong to a client we started (Windows, standard library only).

Why this exists: `taskkill /PID <pid> /T` walks the parent links that exist at the moment it runs. A client that spawns
a helper or re-launches itself and then exits (osu! stable does this: its updater starts the game and exits) leaves a child
whose parent is gone, so the tree kill misses it, and the next round refuses to start because "another osu process is running".

Every client we start lives in its own Windows Job Object. The process is created suspended, put into the job, and only then
resumed, so it cannot start a child before the job holds it; every child, grandchild and updater hand-off then joins the job
by itself and nothing is guessed from parent links or pids. Killing the job ends exactly those processes and nothing else
(a reused pid is not a member and is never touched). The job is also set to kill its members when the last handle to it closes,
so a driver that dies takes its clients with it. Nothing is ever matched by name. The registry file is a diagnostic record only.
"""
import ctypes
import json
import os
import threading
import time
from ctypes import wintypes

k32 = ctypes.WinDLL("kernel32", use_last_error=True)

TH32CS_SNAPPROCESS = 0x2
PROCESS_QUERY_LIMITED = 0x1000
PROCESS_TERMINATE = 0x1
CREATE_SUSPENDED = 0x4
JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x2000
JobObjectBasicProcessIdList = 3
JobObjectExtendedLimitInformation = 9
MAX_JOB_PIDS = 1024
SYNCHRONIZE = 0x100000
INVALID_HANDLE = ctypes.c_void_p(-1).value


class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [("dwSize", wintypes.DWORD), ("cntUsage", wintypes.DWORD), ("th32ProcessID", wintypes.DWORD),
                ("th32DefaultHeapID", ctypes.c_size_t), ("th32ModuleID", wintypes.DWORD), ("cntThreads", wintypes.DWORD),
                ("th32ParentProcessID", wintypes.DWORD), ("pcPriClassBase", wintypes.LONG), ("dwFlags", wintypes.DWORD),
                ("szExeFile", wintypes.WCHAR * 260)]


k32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
k32.CreateToolhelp32Snapshot.argtypes = [wintypes.DWORD, wintypes.DWORD]
k32.Process32FirstW.argtypes = [wintypes.HANDLE, ctypes.POINTER(PROCESSENTRY32W)]
k32.Process32NextW.argtypes = [wintypes.HANDLE, ctypes.POINTER(PROCESSENTRY32W)]
k32.OpenProcess.restype = wintypes.HANDLE
k32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
k32.CloseHandle.argtypes = [wintypes.HANDLE]
k32.TerminateProcess.argtypes = [wintypes.HANDLE, wintypes.UINT]
k32.GetProcessTimes.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4
k32.GetExitCodeProcess.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)]
STILL_ACTIVE = 259


def snapshot():
    """The process table: {pid: (parent_pid, exe_name)}."""
    h = k32.CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
    if not h or h == INVALID_HANDLE:
        return {}
    table = {}
    try:
        e = PROCESSENTRY32W()
        e.dwSize = ctypes.sizeof(PROCESSENTRY32W)
        ok = k32.Process32FirstW(h, ctypes.byref(e))
        while ok:
            table[e.th32ProcessID] = (e.th32ParentProcessID, e.szExeFile)
            ok = k32.Process32NextW(h, ctypes.byref(e))
    finally:
        k32.CloseHandle(h)
    return table


def creation_time(pid):
    """FILETIME ticks of the process creation, or None when it cannot be opened (gone, or not ours to see)."""
    h = k32.OpenProcess(PROCESS_QUERY_LIMITED, False, pid)
    if not h:
        return None
    try:
        c, e, k, u = (wintypes.FILETIME() for _ in range(4))
        if not k32.GetProcessTimes(h, ctypes.byref(c), ctypes.byref(e), ctypes.byref(k), ctypes.byref(u)):
            return None
        return (c.dwHighDateTime << 32) | c.dwLowDateTime
    finally:
        k32.CloseHandle(h)


def is_running(pid, created=None):
    """True while the process exists (and, when `created` is given, is still the same process, not a reused PID)."""
    h = k32.OpenProcess(PROCESS_QUERY_LIMITED, False, pid)
    if not h:
        return False
    try:
        code = wintypes.DWORD()
        if not k32.GetExitCodeProcess(h, ctypes.byref(code)) or code.value != STILL_ACTIVE:
            return False
    finally:
        k32.CloseHandle(h)
    return created is None or creation_time(pid) == created


class IO_COUNTERS(ctypes.Structure):
    _fields_ = [(n, ctypes.c_ulonglong) for n in ("ReadOperationCount", "WriteOperationCount", "OtherOperationCount",
                                                  "ReadTransferCount", "WriteTransferCount", "OtherTransferCount")]


class JOBOBJECT_BASIC_LIMIT_INFORMATION(ctypes.Structure):
    _fields_ = [("PerProcessUserTimeLimit", ctypes.c_longlong), ("PerJobUserTimeLimit", ctypes.c_longlong),
                ("LimitFlags", wintypes.DWORD), ("MinimumWorkingSetSize", ctypes.c_size_t),
                ("MaximumWorkingSetSize", ctypes.c_size_t), ("ActiveProcessLimit", wintypes.DWORD),
                ("Affinity", ctypes.c_size_t), ("PriorityClass", wintypes.DWORD), ("SchedulingClass", wintypes.DWORD)]


class JOBOBJECT_EXTENDED_LIMIT_INFORMATION(ctypes.Structure):
    _fields_ = [("BasicLimitInformation", JOBOBJECT_BASIC_LIMIT_INFORMATION), ("IoInfo", IO_COUNTERS),
                ("ProcessMemoryLimit", ctypes.c_size_t), ("JobMemoryLimit", ctypes.c_size_t),
                ("PeakProcessMemoryUsed", ctypes.c_size_t), ("PeakJobMemoryUsed", ctypes.c_size_t)]


class JOBOBJECT_BASIC_PROCESS_ID_LIST(ctypes.Structure):
    _fields_ = [("NumberOfAssignedProcesses", wintypes.DWORD), ("NumberOfProcessIdsInList", wintypes.DWORD),
                ("ProcessIdList", ctypes.c_size_t * MAX_JOB_PIDS)]


k32.CreateJobObjectW.restype = wintypes.HANDLE
k32.CreateJobObjectW.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR]
k32.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD]
k32.QueryInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD, ctypes.c_void_p]
k32.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
k32.TerminateJobObject.argtypes = [wintypes.HANDLE, wintypes.UINT]
ntdll = ctypes.WinDLL("ntdll")
ntdll.NtResumeProcess.argtypes = [wintypes.HANDLE]


class Job:
    """One Windows Job Object holding one client and everything it ever starts."""

    def __init__(self):
        self.h = k32.CreateJobObjectW(None, None)
        if not self.h:
            raise OSError(ctypes.get_last_error(), "CreateJobObject failed")
        info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION()
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        if not k32.SetInformationJobObject(self.h, JobObjectExtendedLimitInformation, ctypes.byref(info), ctypes.sizeof(info)):
            err = ctypes.get_last_error()
            k32.CloseHandle(self.h)
            self.h = None
            raise OSError(err, "SetInformationJobObject failed")

    def spawn(self, popen_fn, *args, resume=True, **kw):
        """Start a process suspended, put it into the job, then (resume=True) let it run. `popen_fn` is subprocess.Popen or a
        wrapper that passes its keyword arguments on to it (bench_ab.CpuLimit.spawn). With resume=False the process stays
        suspended until `resume(p)`, so the caller can arm its monitors first. Returns the Popen object."""
        kw["creationflags"] = kw.get("creationflags", 0) | CREATE_SUSPENDED
        p = popen_fn(*args, **kw)
        handle = int(p._handle)
        if not k32.AssignProcessToJobObject(self.h, handle):
            err = ctypes.get_last_error()
            p.kill()
            raise OSError(err, "AssignProcessToJobObject failed (is this process inside a job that forbids nesting?)")
        if resume:
            self.resume(p)
        return p

    @staticmethod
    def resume(p):
        """Let a process that spawn(resume=False) left suspended run."""
        ntdll.NtResumeProcess(int(p._handle))

    def pids(self):
        """Pids of the processes in the job that are still running."""
        buf = JOBOBJECT_BASIC_PROCESS_ID_LIST()
        if not self.h or not k32.QueryInformationJobObject(self.h, JobObjectBasicProcessIdList, ctypes.byref(buf), ctypes.sizeof(buf), None):
            return []
        return [int(buf.ProcessIdList[i]) for i in range(min(buf.NumberOfProcessIdsInList, MAX_JOB_PIDS))]

    def kill(self, timeout=10.0):
        """End every process of the job (and anything that joins it meanwhile). Returns the pids that were running."""
        before = self.pids()
        if self.h:
            k32.TerminateJobObject(self.h, 1)
        deadline = time.time() + timeout
        while self.pids() and time.time() < deadline:
            time.sleep(0.05)
        return before

    def close(self):
        if self.h:
            k32.CloseHandle(self.h)  # KILL_ON_JOB_CLOSE ends anything still in it
            self.h = None


class Lineage:
    """The record of one job: every process that was ever in it.

    `members` maps pid -> {"created": ticks, "name": exe, "parent": ppid, "seen_s": seconds since start}. Membership is the
    job's own list (not parent links, not names), so a pid that is reused after a member ended cannot be mistaken for one:
    the creation time is compared. `registry` is a jsonl file that gets every member appended, for diagnostics only; nothing is
    ever ended because of what it says."""

    def __init__(self, job, root_pid, interval=0.05, registry=None):
        self.job = job
        self.root = root_pid
        self.registry = registry
        self.interval = interval
        self.t0 = time.time()
        self.members = {}
        self._lock = threading.Lock()
        self._stop = threading.Event()
        self._add(root_pid, 0, "(root)")
        self._thread = threading.Thread(target=self._run, daemon=True)
        self._thread.start()

    def _add(self, pid, parent, name):
        created = creation_time(pid)
        if created is None:
            return False
        with self._lock:
            self.members[pid] = {"created": created, "name": name, "parent": parent, "seen_s": round(time.time() - self.t0, 3)}
        self._record(pid)
        return True

    def _record(self, pid):
        if not self.registry:
            return
        try:
            with open(self.registry, "a", encoding="utf-8") as f:
                f.write(json.dumps({"pid": pid, "created": self.members[pid]["created"], "name": self.members[pid]["name"]}) + chr(10))
        except (OSError, KeyError):
            pass

    def scan(self):
        """Add the processes the job holds that are not recorded yet."""
        live = self.job.pids()
        with self._lock:
            known = {p: m["created"] for p, m in self.members.items()}
        table = None
        for pid in live:
            created = creation_time(pid)
            if created is None or known.get(pid) == created:
                continue
            if table is None:
                table = snapshot()
            ppid, name = table.get(pid, (0, "?"))
            with self._lock:
                self.members[pid] = {"created": created, "name": name, "parent": ppid, "seen_s": round(time.time() - self.t0, 3)}
            self._record(pid)

    def _run(self):
        while not self._stop.is_set():
            try:
                self.scan()
            except Exception:  # a failed query must not end the watch
                pass
            self._stop.wait(self.interval)

    def alive(self):
        """Members still running now: [(pid, info)]."""
        self.scan()
        live = set(self.job.pids())
        with self._lock:
            return [(pid, dict(info)) for pid, info in self.members.items() if pid in live]

    def stop(self, timeout=10.0):
        """End the watch and every process in the job. Returns [(pid, name)] of what was still running."""
        self.scan()
        live = self.alive()
        self.job.kill(timeout)
        self._stop.set()
        self._thread.join(2)
        return [(pid, info["name"]) for pid, info in live]

    def leftovers(self):
        return self.alive()

    def report(self):
        with self._lock:
            return {str(p): dict(i) for p, i in self.members.items()}


def registry_leftovers(registry):
    """Diagnostics only: the processes an earlier run recorded that are still alive (same pid AND creation time). Nothing is
    ended: the job object ends a driver's clients when the driver dies, and a record in a file somebody else can write is no
    reason to kill anything. Returns [(pid, name)]."""
    found = []
    try:
        with open(registry, "r", encoding="utf-8") as f:
            rows = [json.loads(line) for line in f if line.strip()]
    except (OSError, ValueError):
        return found
    for row in rows:
        pid, created = row.get("pid"), row.get("created")
        if isinstance(pid, int) and isinstance(created, int) and is_running(pid, created):
            found.append((pid, row.get("name", "?")))
    return found


OSU_EXES = ("osu!.exe", "osu-rs.exe", "osu-app.exe", "osu-pure.exe")


def foreign_osu_processes(table=None):
    """osu processes alive now: [(pid, exe_name)]. Called before this script has started anything, so every one is somebody
    else's and none of it is ended (an unfamiliar process is only reported)."""
    table = snapshot() if table is None else table
    return sorted((pid, name) for pid, (ppid, name) in table.items() if name.lower() in OSU_EXES)
