// For install_scripts.ps1: a desktop of its own, and a local release server.
using System; using System.Collections.Generic; using System.IO; using System.Net; using System.Net.Sockets;
using System.Net.Security; using System.Runtime.InteropServices; using System.Security.Cryptography.X509Certificates; using System.Text; using System.Threading;

/// Starts a program on a hidden desktop: its windows, and those of its children,
/// never show and never take the focus.
public static class Desk {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct SI { public int cb; public string r, desktop, title; public int x, y, cx, cy, ccx, ccy, fill, flags; public short show, r2; public IntPtr r3, i, o, e; }
  [StructLayout(LayoutKind.Sequential)] struct PI { public IntPtr hp, ht; public int pid, tid; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateDesktopW(string n, IntPtr d, IntPtr m, int f, uint a, IntPtr s);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CreateProcessW(string app, StringBuilder cl, IntPtr a, IntPtr b, bool inherit, uint f, IntPtr env, string dir, ref SI si, out PI pi);
  [DllImport("kernel32.dll")] static extern bool SetConsoleCtrlHandler(IntPtr h, bool add);
  /// A process that a service or a job runner started can ignore Ctrl+C, and its children too.
  public static void AllowCtrlC() { SetConsoleCtrlHandler(IntPtr.Zero, false); }
  public static int Start(string desktop, string commandLine) {
    IntPtr d = CreateDesktopW(desktop, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero); // GENERIC_ALL; open until this process ends
    if (d == IntPtr.Zero) throw new Exception("CreateDesktop error " + Marshal.GetLastWin32Error());
    var si = new SI(); si.cb = Marshal.SizeOf(typeof(SI)); si.desktop = "WinSta0\\" + desktop;
    PI pi;
    if (!CreateProcessW(null, new StringBuilder(commandLine), IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, null, ref si, out pi)) // CREATE_NO_WINDOW
      throw new Exception("CreateProcess error " + Marshal.GetLastWin32Error());
    return pi.pid;
  }
}

/// The addresses of a GitHub release. The first folder of the path is the case:
///   /<case>/nikkoxgonzales/RENotepad/releases/latest            302 to the tag
///   /<case>/nikkoxgonzales/RENotepad/releases/download/<tag>/<file>  302 to /<case>/blob/<tag>/<file>
///   /<case>/install.ps1                                         the text in Script
/// Cases: badsum, nosums, noasset, drop (the connection ends in the middle of the
/// asset), stall (it stays open and silent), slow (the asset takes about 4 s), any other: ok.
/// Without a case folder it stands for https://github.com and
/// https://raw.githubusercontent.com themselves, with a certificate (clean_windows.ps1).
public class ReleaseServer {
  public string Root, Latest; public byte[] Script = new byte[0];
  public readonly List<string> Log = new List<string>();
  TcpListener l; volatile bool stop; X509Certificate2 cert;
  public int Port { get { return ((IPEndPoint)l.LocalEndpoint).Port; } }
  public ReleaseServer(string root, string latest) : this(root, latest, 0, null) { }
  public ReleaseServer(string root, string latest, int port, X509Certificate2 certificate) {
    Root = root; Latest = latest; cert = certificate; l = new TcpListener(IPAddress.Loopback, port); l.Start();
    var t = new Thread(() => { while (!stop) { TcpClient c; try { c = l.AcceptTcpClient(); } catch { return; } var w = new Thread(() => { try { Serve(c); } catch { } finally { try { c.Close(); } catch { } } }); w.IsBackground = true; w.Start(); } });
    t.IsBackground = true; t.Start();
  }
  public void Stop() { stop = true; l.Stop(); }
  static void Send(Stream s, string status, string head, byte[] body, bool bodyToo) {
    var h = Encoding.ASCII.GetBytes("HTTP/1.1 " + status + "\r\n" + head + "Content-Length: " + body.Length + "\r\nConnection: close\r\n\r\n");
    s.Write(h, 0, h.Length); if (bodyToo) s.Write(body, 0, body.Length); s.Flush();
  }
  void Serve(TcpClient c) {
    Stream s = c.GetStream(); if (cert != null) { var tls = new SslStream(s); tls.AuthenticateAsServer(cert); s = tls; }
    var sb = new StringBuilder(); int b;
    while ((b = s.ReadByte()) >= 0) { sb.Append((char)b); if (sb.Length > 3 && sb.ToString(sb.Length - 4, 4) == "\r\n\r\n") break; }
    if (sb.Length == 0) return;
    var first = sb.ToString().Split('\n')[0].Trim().Split(' '); string method = first[0], path = Uri.UnescapeDataString(first[1]);
    lock (Log) Log.Add(method + " " + path);
    bool get = method == "GET";
    var parts = path.Trim('/').Split('/'); string how = parts[0]; bool real = cert != null;
    string me = real ? "https://github.com" : "http://127.0.0.1:" + Port + "/" + parts[0], rest = real ? path : path.Substring(1 + parts[0].Length);
    const string repo = "/nikkoxgonzales/RENotepad/releases/";
    if (rest == "/install.ps1" || rest == "/nikkoxgonzales/RENotepad/main/install.ps1") { Send(s, "200 OK", "Content-Type: text/plain; charset=utf-8\r\n", Script, get); return; }
    if (rest == repo + "latest") { Send(s, "302 Found", "Location: " + me + repo + "tag/" + Latest + "\r\n", new byte[0], get); return; }
    if (rest.StartsWith(repo + "download/")) { Send(s, "302 Found", "Location: " + me + "/blob/" + rest.Substring((repo + "download/").Length) + "\r\n", new byte[0], get); return; }
    if (rest.StartsWith("/blob/")) {
      var file = Path.Combine(Root, rest.Substring(6).Replace('/', '\\')); bool sums = file.EndsWith("SHA256SUMS.txt");
      if (File.Exists(file) && !(how == "nosums" && sums) && !(how == "noasset" && !sums)) {
        var data = File.ReadAllBytes(file);
        if (how == "badsum" && sums) { var t = Encoding.ASCII.GetString(data).ToCharArray(); for (int i = 0; i < t.Length; i++) if (i == 0 || t[i - 1] == '\n') t[i] = t[i] == '0' ? '1' : '0'; data = Encoding.ASCII.GetBytes(t); }
        if (sums || !get || (how != "drop" && how != "stall" && how != "slow")) { Send(s, "200 OK", "Content-Type: application/octet-stream\r\n", data, get); return; }
        var h = Encoding.ASCII.GetBytes("HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: " + data.Length + "\r\nConnection: close\r\n\r\n");
        s.Write(h, 0, h.Length);
        int end = how == "slow" ? data.Length : data.Length * 2 / 5;
        for (int at = 0; at < end; ) { int n = Math.Min(data.Length / 80, end - at); s.Write(data, at, n); s.Flush(); at += n; Thread.Sleep(50); }
        if (how == "drop") c.Client.LingerState = new LingerOption(true, 0); // a reset, as a lost connection
        if (how == "stall") while (!stop) { Thread.Sleep(200); if (c.Client.Poll(0, SelectMode.SelectRead)) return; }
        return;
      }
    }
    Send(s, "404 Not Found", "", Encoding.ASCII.GetBytes("Not Found"), get);
  }
}
