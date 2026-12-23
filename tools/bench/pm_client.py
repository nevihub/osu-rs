"""PresentMon for the benchmark harness (Windows, standard library only).

PresentMon's ETW tracing needs administrator rights, so the harness runs from an administrator terminal and starts
`.tools/presentmon/PresentMon.exe` itself, writing the CSV straight to the path it is given. Two modes:
  direct  PresentMon runs as a child of this (elevated) process.
  off     no PresentMon: the automation is tested, no frame numbers are recorded (every result says so).
There is no background task, job queue or privilege boundary. Every wait here has a limit, and a PresentMon that does not end
is ended by a Ctrl+Break and then by a kill of the Popen object this process holds (never a pid looked up by name).
"""
import ctypes
import os
import re
import signal
import subprocess
import time

NOT_ADMIN = "PresentMon needs administrator rights or the Performance Log Users group: run this from an administrator terminal"
EXE_NAME = re.compile(r"^[A-Za-z0-9_][A-Za-z0-9_.! -]*\.exe$")  # a target by name is an exe file name, never an option or a path


class PresentMonError(Exception):
    pass


def is_admin():
    """Whether this process may start an ETW session: administrators, and members of Performance Log Users (S-1-5-32-559), who
    can record every process of their own account."""
    try:
        if ctypes.windll.shell32.IsUserAnAdmin():
            return True
        sid = ctypes.c_void_p()
        if not ctypes.windll.advapi32.ConvertStringSidToSidW("S-1-5-32-559", ctypes.byref(sid)):
            return False
        member = ctypes.c_int()
        ok = ctypes.windll.advapi32.CheckTokenMembership(None, sid, ctypes.byref(member))
        ctypes.windll.kernel32.LocalFree(sid)
        return bool(ok and member.value)
    except (AttributeError, OSError):
        return False


def capture_loss(text):
    """PresentMon 2.6.1 can write a plausible CSV even when its ring drops whole groups of frames."""
    for line in text.splitlines():
        if re.search(r"\b[1-9][0-9]* (?:overflowed present events detected|ETW (?:buffers|events) were lost)", line, re.I):
            return line.strip()
    return None


def presentmon_args(session, csv_path, target, seconds):
    """The command line after the exe. target is ("pid", 1234) or ("name", "osu!.exe")."""
    kind, val = target
    if kind == "pid":
        a = ["--process_id", str(int(val))]
    elif kind == "name":
        if not EXE_NAME.match(str(val)):
            raise ValueError(f"bad process name {val!r}")
        a = ["--process_name", str(val)]
    else:
        raise ValueError(f"bad target kind {kind!r}")
    # The default 2048-event ring overflowed in uncapped fullscreen captures.
    return a + ["--set_circular_buffer_size", "16384", "--output_file", csv_path, "--qpc_time_ms", "--no_console_stats", "--session_name", session,
                "--stop_existing_session", "--terminate_on_proc_exit", "--timed", str(max(1, int(seconds))), "--terminate_after_timed"]


class NullCapture:
    def communicate(self, timeout=None):
        return ("", None)

    def kill(self):
        pass


class DirectCapture:
    """A PresentMon child of this process. communicate() ends it within `timeout` seconds in total."""

    def __init__(self, popen):
        self.popen = popen

    def communicate(self, timeout=30):
        """Wait for PresentMon to end by itself (the client has exited, or --timed ran out). When it does not within half the
        time, ask it to stop with Ctrl+Break (it flushes the CSV), and when that does not work either, kill it. Returns
        (text, None); raises nothing for a hung PresentMon."""
        first = max(1.0, timeout / 2)
        try:
            return self.popen.communicate(timeout=first)
        except subprocess.TimeoutExpired:
            pass
        try:
            self.popen.send_signal(signal.CTRL_BREAK_EVENT)
        except (OSError, ValueError):
            pass
        try:
            out = self.popen.communicate(timeout=max(1.0, timeout - first))
            return ((out[0] or "") + " [PresentMon was stopped with Ctrl+Break]", None)
        except subprocess.TimeoutExpired:
            self.kill()
            return ("PresentMon did not end within the timeout and was killed", None)

    def kill(self):
        try:
            self.popen.kill()  # the Popen object we hold, never a pid that could have been reused
            self.popen.wait(timeout=5)
        except (OSError, subprocess.TimeoutExpired):
            pass


class Service:
    def __init__(self, mode, presentmon, settle=1.5):
        self.mode, self.presentmon, self.settle = mode, presentmon, settle

    def start(self, session, csv_path, target, seconds):
        """Start a capture. The CSV ends up at csv_path when communicate() returns. Waits `settle` seconds (at most) to see
        whether PresentMon refuses to start at all, and raises PresentMonError with its own text when it does."""
        if self.mode == "off":
            return NullCapture()
        if not os.path.isfile(self.presentmon):
            raise PresentMonError(f"PresentMon not found: {self.presentmon}")
        os.makedirs(os.path.dirname(os.path.abspath(csv_path)), exist_ok=True)
        cmd = [self.presentmon] + presentmon_args(session, csv_path, target, seconds)
        popen = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                                 creationflags=subprocess.CREATE_NEW_PROCESS_GROUP)
        try:
            popen.wait(timeout=self.settle)
        except subprocess.TimeoutExpired:
            return DirectCapture(popen)  # still running: tracing
        text = (popen.stdout.read() or "").strip()
        raise PresentMonError(f"PresentMon exited with code {popen.returncode} at start: {text[:300]}")

    def end_session(self, session):
        """Make sure no trace of this session is left (a PresentMon that was killed leaves its ETW session; 64 is the limit)."""
        if self.mode == "direct":
            try:
                subprocess.run([self.presentmon, "--terminate_existing_session", "--session_name", session],
                               stdin=subprocess.DEVNULL, capture_output=True, timeout=15)
            except (subprocess.TimeoutExpired, OSError):
                pass  # a hung terminate call must not stall the next round; --stop_existing_session resets it at the next start


def choose_mode(requested):
    """auto and direct: PresentMon from this process, which must be elevated (else PresentMonError with the instruction).
    off: no PresentMon. Returns the mode name."""
    if requested == "off":
        return "off"
    if not is_admin():
        raise PresentMonError(NOT_ADMIN + " (or --presentmon-mode off to test the automation without frame numbers)")
    return "direct"
