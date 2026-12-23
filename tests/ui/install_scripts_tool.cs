// For install_scripts.ps1, a program with no window of its own:
//   tool.exe ctrlc <pid>        Ctrl+C in the console of that process
//   tool.exe dump <pid> <file>  what that console shows: cursor, size, text
//   tool.exe                    stands for the browser: writes opened.txt beside itself
using System; using System.IO; using System.Runtime.InteropServices; using System.Text; using System.Threading;
static class Tool {
  [StructLayout(LayoutKind.Sequential)] struct C { public short X, Y; }
  [StructLayout(LayoutKind.Sequential)] struct R { public short L, T, Rt, B; }
  [StructLayout(LayoutKind.Sequential)] struct Info { public C size, cursor; public short attr; public R win; public C max; }
  [StructLayout(LayoutKind.Sequential)] struct Cur { public int size; public bool visible; }
  [DllImport("kernel32.dll")] static extern bool FreeConsole();
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool AttachConsole(int pid);
  [DllImport("kernel32.dll")] static extern bool SetConsoleCtrlHandler(IntPtr h, bool add);
  [DllImport("kernel32.dll")] static extern bool GenerateConsoleCtrlEvent(int e, int group);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateFileW(string n, uint a, uint s, IntPtr p, uint d, uint f, IntPtr t);
  [DllImport("kernel32.dll")] static extern bool GetConsoleScreenBufferInfo(IntPtr h, out Info i);
  [DllImport("kernel32.dll")] static extern bool GetConsoleCursorInfo(IntPtr h, out Cur c);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool ReadConsoleOutputCharacterW(IntPtr h, [Out] char[] s, int n, C at, out int read);
  static int Main(string[] a) {
    if (a.Length == 0) { File.AppendAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "opened.txt"), "opened\r\n"); return 0; }
    FreeConsole();
    if (!AttachConsole(int.Parse(a[1]))) return 10;
    if (a[0] == "ctrlc") { SetConsoleCtrlHandler(IntPtr.Zero, true); bool ok = GenerateConsoleCtrlEvent(0, 0); Thread.Sleep(200); return ok ? 0 : 11; }
    var h = CreateFileW("CONOUT$", 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
    Info i; Cur c; if (!GetConsoleScreenBufferInfo(h, out i) || !GetConsoleCursorInfo(h, out c)) return 12;
    var sb = new StringBuilder(); int w = i.win.Rt - i.win.L + 1;
    sb.AppendFormat("cursor={0} at {1},{2} window={3}x{4} top={5}\r\n", c.visible ? "visible" : "hidden", i.cursor.X, i.cursor.Y - i.win.T, w, i.win.B - i.win.T + 1, i.win.T);
    for (short y = (short)Math.Max(0, i.cursor.Y - 60); y <= i.win.B; y++) { var line = new char[i.size.X]; int n; ReadConsoleOutputCharacterW(h, line, line.Length, new C { X = 0, Y = y }, out n); sb.AppendLine(new string(line, 0, n).TrimEnd()); }
    File.WriteAllText(a[2], sb.ToString().TrimEnd() + "\r\n", new UTF8Encoding(true));
    return 0;
  }
}
