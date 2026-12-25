// For scripts/ui-gate.ps1 and station.ps1: starts a script on a hidden desktop of its own, inside a
// job object, so that nothing of it shows and nothing of it stays.
using System; using System.Collections; using System.ComponentModel; using System.IO; using System.Runtime.InteropServices; using System.Text;

public sealed class GateJob : IDisposable {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct SI { public int cb; public string r, desktop, title; public int x, y, cx, cy, ccx, ccy, fill, flags; public short show, r2; public IntPtr r3, i, o, e; }
  [StructLayout(LayoutKind.Sequential)] struct PI { public IntPtr hp, ht; public int pid, tid; }
  [StructLayout(LayoutKind.Sequential)] struct SA { public int n; public IntPtr sd; public int inherit; }
  [StructLayout(LayoutKind.Sequential)]
  struct Limits { public long pt, jt; public uint flags; public UIntPtr min, max; public uint active; public UIntPtr affinity; public uint priority, sched; public ulong r, w, o, rb, wb, ob; public UIntPtr pm, jm, pp, pj; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateDesktopW(string n, IntPtr d, IntPtr m, int f, uint a, IntPtr s);
  [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr d);
  [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateWindowStationW(string n, uint f, uint a, IntPtr s);
  [DllImport("user32.dll")] static extern bool CloseWindowStation(IntPtr s);
  [DllImport("user32.dll")] static extern IntPtr GetProcessWindowStation();
  [DllImport("user32.dll", SetLastError = true)] static extern bool SetProcessWindowStation(IntPtr s);
  [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool GetUserObjectInformationW(IntPtr h, int i, StringBuilder s, int n, out int need);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CreateProcessW(string app, StringBuilder cl, IntPtr a, IntPtr b, bool inherit, uint f, IntPtr env, string dir, ref SI si, out PI pi);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateFileW(string n, uint a, uint s, ref SA sa, uint d, uint f, IntPtr t);
  [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr CreateJobObjectW(IntPtr a, IntPtr n);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetInformationJobObject(IntPtr j, int c, ref Limits l, int n);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool AssignProcessToJobObject(IntPtr j, IntPtr p);
  [DllImport("kernel32.dll")] static extern bool TerminateJobObject(IntPtr j, uint code);
  [DllImport("kernel32.dll")] static extern uint ResumeThread(IntPtr t);
  [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr h, uint ms);
  [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr p, out uint code);
  [DllImport("kernel32.dll")] static extern bool TerminateProcess(IntPtr p, uint code);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);

  [DllImport("dwmapi.dll")] static extern int DwmFlush();
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h, IntPtr dc);
  [DllImport("gdi32.dll")] static extern int GetDeviceCaps(IntPtr dc, int i);
  /// The frames that the desktop shows in a second, measured over 12 frames.
  public static double FrameRate() { DwmFlush(); var t = System.Diagnostics.Stopwatch.StartNew(); for (int i = 0; i < 12; i++) DwmFlush(); return 12 / t.Elapsed.TotalSeconds; }
  [DllImport("kernel32.dll")] static extern uint SetThreadExecutionState(uint f);
  /// Keep a display that is on from going off (CONTINUOUS | DISPLAY | SYSTEM), or give that
  /// back. It is no setting: it ends with this process too. Call both on the same thread.
  public static void Awake(bool on) { SetThreadExecutionState(on ? 0x80000003u : 0x80000000u); }
  /// The refresh rate that the display is set to.
  public static int RefreshRate() { IntPtr dc = GetDC(IntPtr.Zero); int r = GetDeviceCaps(dc, 116); ReleaseDC(IntPtr.Zero, dc); return r; }

  IntPtr station, desktop, job, process;

  /// ownStation: for station.ps1. Without low the priority is the one of the caller.
  public GateJob(string name, bool ownStation, string commandLine, string dir, IDictionary env, string errors, bool low) {
    string where = "WinSta0";
    if (ownStation) {
      station = CreateWindowStationW(null, 0, 0x37F, IntPtr.Zero); int need; var s = new StringBuilder(256);
      if (station == IntPtr.Zero || !GetUserObjectInformationW(station, 2, s, 512, out need)) throw new Win32Exception();
      where = s.ToString();
      IntPtr old = GetProcessWindowStation();
      if (!SetProcessWindowStation(station)) throw new Win32Exception();
      try { desktop = CreateDesktopW(name, IntPtr.Zero, IntPtr.Zero, 0, 0x1FF, IntPtr.Zero); } finally { SetProcessWindowStation(old); }
    } else desktop = CreateDesktopW(name, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero);
    if (desktop == IntPtr.Zero) throw new Win32Exception();
    job = CreateJobObjectW(IntPtr.Zero, IntPtr.Zero);
    var l = new Limits { flags = 0x2000 }; // KILL_ON_JOB_CLOSE: also when the runner itself is killed
    if (!SetInformationJobObject(job, 9, ref l, Marshal.SizeOf(typeof(Limits)))) throw new Win32Exception();
    var sorted = new SortedDictionaryOfEnv(env); IntPtr block = Marshal.StringToHGlobalUni(sorted.Block);
    var sa = new SA { inherit = 1 }; sa.n = Marshal.SizeOf(typeof(SA));
    IntPtr file = CreateFileW(errors, 0x4, 7, ref sa, 2, 0x80, IntPtr.Zero); // FILE_APPEND_DATA
    var si = new SI { desktop = where + "\\" + name, flags = 0x100, o = file, e = file }; si.cb = Marshal.SizeOf(typeof(SI)); PI pi;
    // SUSPENDED | UNICODE_ENVIRONMENT | NO_WINDOW, and BELOW_NORMAL, which the children take over
    bool ok = CreateProcessW(null, new StringBuilder(commandLine), IntPtr.Zero, IntPtr.Zero, true, 0x4u | 0x400u | 0x08000000u | (low ? 0x4000u : 0u), block, dir, ref si, out pi);
    int error = Marshal.GetLastWin32Error(); CloseHandle(file); Marshal.FreeHGlobal(block);
    if (!ok) throw new Win32Exception(error);
    process = pi.hp;
    if (!AssignProcessToJobObject(job, process)) { error = Marshal.GetLastWin32Error(); TerminateProcess(process, 1); throw new Win32Exception(error); }
    ResumeThread(pi.ht); CloseHandle(pi.ht);
  }
  public bool Done { get { return WaitForSingleObject(process, 0) == 0; } }
  public int ExitCode { get { uint c; GetExitCodeProcess(process, out c); return (int)c; } }
  /// Ends each process that is left of this script, and only those.
  public void Dispose() {
    if (job == IntPtr.Zero) return;
    TerminateJobObject(job, 1); WaitForSingleObject(process, 5000);
    CloseHandle(process); CloseHandle(job); CloseDesktop(desktop); if (station != IntPtr.Zero) CloseWindowStation(station);
    job = IntPtr.Zero;
  }
  sealed class SortedDictionaryOfEnv {
    public readonly string Block;
    public SortedDictionaryOfEnv(IDictionary env) {
      var d = new System.Collections.Generic.SortedDictionary<string, string>(StringComparer.OrdinalIgnoreCase);
      foreach (DictionaryEntry e in env) d[e.Key.ToString()] = "" + e.Value;
      var b = new StringBuilder(); foreach (var e in d) b.Append(e.Key).Append('=').Append(e.Value).Append('\0');
      Block = b.Append('\0').ToString();
    }
  }
}
