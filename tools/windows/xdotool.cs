// Answers the xdotool, xprop and xwininfo commands the checks in tools/e2e use, on Windows. A test
// tool, compiled on GitHub's runner by e2e.ps1 with the C# compiler Windows has (C# 5); it never
// ships. The pointer and the keys go through SendInput, as from a person. Windows are those of
// rimba.exe, child windows included, named by their handle.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

static class XDoTool {
  [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] struct MOUSEINPUT { public int dx, dy, data; public uint flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort vk, scan; public uint flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Explicit)] struct INPUT {
    [FieldOffset(0)] public int type;
    [FieldOffset(8)] public MOUSEINPUT mouse;
    [FieldOffset(8)] public KEYBDINPUT key;
  }
  [StructLayout(LayoutKind.Sequential)] struct GUITHREADINFO {
    public int size, flags; public IntPtr active, focus, capture, menu, move, caret; public RECT rect;
  }
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct DEVMODE {
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string name;
    public short spec, driver, size, extra; public int fields, x, y, orientation, output;
    public short color, duplex, yres, tt, collate;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string form;
    public short logPixels; public int bits, width, height, flags, frequency, a, b, c, d, e, f, g, h;
  }
  [StructLayout(LayoutKind.Sequential)] struct MONITORINFO { public int size; public RECT monitor, work; public uint flags; }
  delegate bool EnumProc(IntPtr w, IntPtr p);

  [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr w, uint c);
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr w, uint c);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr w, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr w, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int InternalGetWindowText(IntPtr w, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
  [DllImport("user32.dll")] static extern bool IsIconic(IntPtr w);
  [DllImport("user32.dll")] static extern bool IsZoomed(IntPtr w);
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr w, out RECT r);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr w, out RECT r);
  [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr w, ref POINT p);
  [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr w, ref POINT p);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr w, IntPtr after, int x, int y, int cx, int cy, uint f);
  [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr w, int c);
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr w);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint t, ref GUITHREADINFO i);
  [DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr w, int i);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] static extern bool SystemParametersInfoW(uint a, uint b, int[] v, uint f);
  [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr w, uint m, IntPtr a, IntPtr b, uint f, uint ms, out IntPtr r);
  [DllImport("user32.dll")] static extern IntPtr GetClassLongPtrW(IntPtr w, int i);
  [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern uint ExtractIconExW(string f, int i, IntPtr[] big, IntPtr[] small, uint n);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr w, uint m, IntPtr a, IntPtr b);
  [DllImport("user32.dll")] static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
  [DllImport("user32.dll", SetLastError = true)] static extern uint SendInput(uint n, INPUT[] i, int size);
  [DllImport("user32.dll")] static extern short VkKeyScanW(char c);
  [DllImport("user32.dll")] static extern uint MapVirtualKeyW(uint c, uint t);
  [DllImport("user32.dll")] static extern bool SystemParametersInfoW(uint a, uint b, IntPtr p, uint f);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettingsW(string d, int m, ref DEVMODE o);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ChangeDisplaySettingsW(ref DEVMODE o, uint f);
  [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr w, uint f);
  [DllImport("user32.dll")] static extern bool GetMonitorInfoW(IntPtr m, ref MONITORINFO i);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr LoadKeyboardLayoutW(string id, uint f);
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr w);
  [DllImport("gdi32.dll")] static extern uint GetPixel(IntPtr dc, int x, int y);
  [DllImport("ntdll.dll")] static extern int NtSuspendProcess(IntPtr p);
  [DllImport("ntdll.dll")] static extern int NtResumeProcess(IntPtr p);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr w, int a, out int v, int n);

  static readonly HashSet<uint> Ours = new HashSet<uint>();

  static bool Mine(IntPtr w) { uint pid; GetWindowThreadProcessId(w, out pid); return Ours.Contains(pid); }
  static uint Pid(IntPtr w) { uint pid; GetWindowThreadProcessId(w, out pid); return pid; }

  static List<IntPtr> Tops() {
    var l = new List<IntPtr>();
    EnumWindows(delegate(IntPtr w, IntPtr p) { if (Mine(w)) l.Add(w); return true; }, IntPtr.Zero);
    return l;
  }

  // Children bottom to top, as X lists them.
  static List<IntPtr> Children(IntPtr w) {
    var l = new List<IntPtr>();
    for (IntPtr c = GetWindow(w, 5); c != IntPtr.Zero && l.Count < 5000; c = GetWindow(c, 2)) l.Add(c);
    l.Reverse();
    return l;
  }

  static void Walk(IntPtr w, List<IntPtr> l) { l.Add(w); foreach (var c in Children(w)) Walk(c, l); }

  static List<IntPtr> All() { var l = new List<IntPtr>(); foreach (var w in Tops()) Walk(w, l); return l; }

  static string Name(IntPtr w) { var s = new StringBuilder(1024); InternalGetWindowText(w, s, 1024); return s.ToString(); }
  static string Class(IntPtr w) { var s = new StringBuilder(256); GetClassNameW(w, s, 256); return s.ToString(); }
  static long Style(IntPtr w) { return GetWindowLongPtrW(w, -16).ToInt64(); }
  static long ExStyle(IntPtr w) { return GetWindowLongPtrW(w, -20).ToInt64(); }
  static bool Visible(IntPtr w) { return IsWindowVisible(w) && !IsIconic(GetAncestor(w, 2)); }
  static bool Child(IntPtr w) { return (Style(w) & 0x40000000) != 0; }

  static RECT Client(IntPtr w) {
    RECT r; GetClientRect(w, out r);
    var p = new POINT(); ClientToScreen(w, ref p);
    r.L = p.X; r.T = p.Y; r.R += p.X; r.B += p.Y;
    return r;
  }

  static IntPtr Id(string s) {
    return new IntPtr(s.StartsWith("0x") ? Convert.ToInt64(s.Substring(2), 16) : long.Parse(s));
  }

  static IntPtr Focus() {
    var w = RawFocus();
    // What takes the keyboard for a panel says which.
    return Class(w) == "RimbaKeys" ? GetWindowLongPtrW(w, -21) : w;
  }

  static IntPtr RawFocus() {
    uint pid; var fg = GetForegroundWindow();
    uint t = GetWindowThreadProcessId(fg, out pid);
    var i = new GUITHREADINFO(); i.size = Marshal.SizeOf(typeof(GUITHREADINFO));
    if (t != 0 && GetGUIThreadInfo(t, ref i) && i.focus != IntPtr.Zero) return i.focus;
    return fg;
  }

  static void Send(INPUT i) {
    if (SendInput(1, new[] { i }, Marshal.SizeOf(typeof(INPUT))) != 1)
      throw new Exception("SendInput refused: " + Marshal.GetLastWin32Error());
  }

  static void Mouse(uint flags, int x, int y, int data) {
    var i = new INPUT(); i.type = 0;
    i.mouse.flags = flags; i.mouse.dx = x; i.mouse.dy = y; i.mouse.data = data;
    Send(i);
  }

  static void MoveTo(int x, int y) {
    int l = GetSystemMetrics(76), t = GetSystemMetrics(77), w = GetSystemMetrics(78), h = GetSystemMetrics(79);
    Mouse(0x8000 | 0x4000 | 1, (int)(((x - l) * 65536L + w / 2) / w), (int)(((y - t) * 65536L + h / 2) / h), 0);
    POINT p; GetCursorPos(out p);
    if (p.X != x || p.Y != y) SetCursorPos(x, y);
  }

  static void Button(int b, bool down) {
    switch (b) {
      case 1: Mouse(down ? 2u : 4u, 0, 0, 0); break;
      case 2: Mouse(down ? 0x20u : 0x40u, 0, 0, 0); break;
      case 3: Mouse(down ? 8u : 0x10u, 0, 0, 0); break;
      case 4: if (down) Mouse(0x800, 0, 0, 120); break;
      case 5: if (down) Mouse(0x800, 0, 0, -120); break;
      case 6: if (down) Mouse(0x1000, 0, 0, -120); break;
      case 7: if (down) Mouse(0x1000, 0, 0, 120); break;
    }
  }

  static readonly Dictionary<string, ushort> Keys = new Dictionary<string, ushort>(StringComparer.OrdinalIgnoreCase) {
    {"ctrl",0x11},{"control",0x11},{"Control_L",0x11},{"Control_R",0xA3},{"shift",0x10},{"Shift_L",0x10},{"Shift_R",0xA1},{"alt",0x12},{"Alt_L",0x12},
    {"AltGr",0xA5},{"super",0x5B},{"Super_L",0x5B},{"Return",0x0D},{"Enter",0x0D},{"KP_Enter",0x0D},{"Escape",0x1B},{"Tab",9},{"BackSpace",8},{"Delete",0x2E},
    {"Insert",0x2D},{"Home",0x24},{"End",0x23},{"Prior",0x21},{"Page_Up",0x21},{"Next",0x22},{"Page_Down",0x22},{"Left",0x25},{"Up",0x26},{"Right",0x27},
    {"Down",0x28},{"space",0x20},{"comma",0xBC},{"period",0xBE},{"slash",0xBF},{"minus",0xBD},{"equal",0xBB},{"plus",0xBB},{"semicolon",0xBA},
    {"bracketleft",0xDB},{"bracketright",0xDD},{"backslash",0xDC},{"apostrophe",0xDE},{"grave",0xC0},{"Menu",0x5D}
  };

  static ushort Vk(string k) {
    ushort v;
    if (Keys.TryGetValue(k, out v)) return v;
    var f = Regex.Match(k, "^F(\\d+)$");
    if (f.Success) return (ushort)(0x6F + int.Parse(f.Groups[1].Value));
    if (k.Length == 1) return (ushort)(VkKeyScanW(k[0]) & 0xFF);
    throw new Exception("no key named " + k);
  }

  static void Key(ushort vk, bool down) {
    var i = new INPUT(); i.type = 1;
    i.key.vk = vk; i.key.scan = (ushort)MapVirtualKeyW(vk, 0);
    bool extended = (vk >= 0x21 && vk <= 0x28) || vk == 0x2D || vk == 0x2E || vk == 0x5B || vk == 0x5D || vk == 0xA3 || vk == 0xA5;
    i.key.flags = (extended ? 1u : 0u) | (down ? 0u : 2u);
    Send(i);
  }

  static void Chord(string s, bool down, bool up) {
    var ks = s == "+" ? new[] { "+" } : s.Split('+');
    if (down) foreach (var k in ks) { Key(Vk(k), true); Thread.Sleep(4); }
    if (up) for (int i = ks.Length - 1; i >= 0; i--) { Key(Vk(ks[i]), false); Thread.Sleep(4); }
  }

  static void Type(string text, int delay) {
    foreach (char c in text) {
      short s = VkKeyScanW(c);
      if (c == '\n') Chord("Return", true, true);
      else if (s == -1) {
        // Not on this keyboard: as a character, the way an on-screen keyboard sends it.
        foreach (var up in new[] { false, true }) {
          var i = new INPUT(); i.type = 1; i.key.scan = c; i.key.flags = 4u | (up ? 2u : 0u); Send(i);
        }
      } else {
        var mods = new List<ushort>();
        if ((s >> 8 & 1) != 0) mods.Add(0x10);
        if ((s >> 8 & 2) != 0) mods.Add(0x11);
        if ((s >> 8 & 4) != 0) mods.Add(0x12);
        foreach (var m in mods) Key(m, true);
        Key((ushort)(s & 0xFF), true); Key((ushort)(s & 0xFF), false);
        mods.Reverse();
        foreach (var m in mods) Key(m, false);
      }
      Thread.Sleep(delay);
    }
  }

  // A program may only take the front when Windows thinks the person was in it last: a key press
  // of ours makes it so.
  static bool Front(IntPtr w) {
    w = GetAncestor(w, 2);
    for (int n = 0; n < 20 && GetForegroundWindow() != w; n++) {
      SystemParametersInfoW(0x2001, 0, IntPtr.Zero, 0);
      Key(0x87, true); Key(0x87, false); // F24
      SetForegroundWindow(w);
      Thread.Sleep(50);
    }
    return GetForegroundWindow() == w;
  }

  // Rimba's tab window has its resize edges.
  static bool HasEdges(IntPtr w) {
    foreach (var e in Tops()) if (GetWindow(e, 4) == w && Name(e) == "Rimba resize edge") return true;
    return false;
  }

  static IntPtr MainOf(uint pid) {
    foreach (var w in Tops())
      if (Pid(w) == pid && IsWindowVisible(w) && (ExStyle(w) & 0x80) == 0 && GetWindow(w, 4) == IntPtr.Zero) {
        var r = Client(w);
        if (IsIconic(w) || (r.R - r.L > 300 && r.B - r.T > 200)) return w;
      }
    return IntPtr.Zero;
  }

  static void Shot(string path) {
    int l = GetSystemMetrics(76), t = GetSystemMetrics(77), w = GetSystemMetrics(78), h = GetSystemMetrics(79);
    using (var b = new Bitmap(w, h, PixelFormat.Format24bppRgb)) {
      using (var g = Graphics.FromImage(b)) g.CopyFromScreen(l, t, 0, 0, new Size(w, h), CopyPixelOperation.SourceCopy);
      b.Save(path, ImageFormat.Png);
    }
  }

  // The runner's own messages about its paging file come late, over what is looked at.
  static void Tidy() {
    foreach (var title in new[] { "System Properties", "Performance Options" }) {
      var w = FindWindowW("#32770", title);
      if (w != IntPtr.Zero) { PostMessageW(w, 0x10, IntPtr.Zero, IntPtr.Zero); Thread.Sleep(300); }
    }
  }

  static void SaveIcon(IntPtr icon, string path) {
    if (icon == IntPtr.Zero) throw new Exception("no icon");
    using (var i = Icon.FromHandle(icon)) using (var b = i.ToBitmap()) { b.Save(path, ImageFormat.Png); Console.WriteLine(b.Width + "x" + b.Height); }
  }

  static string State(IntPtr w) {
    var s = new List<string>();
    if (Child(w) || (ExStyle(w) & 0x80) != 0) { s.Add("_NET_WM_STATE_SKIP_TASKBAR"); s.Add("_NET_WM_STATE_SKIP_PAGER"); }
    if (IsZoomed(w)) { s.Add("_NET_WM_STATE_MAXIMIZED_HORZ"); s.Add("_NET_WM_STATE_MAXIMIZED_VERT"); }
    if (IsIconic(w)) s.Add("_NET_WM_STATE_HIDDEN");
    var i = new MONITORINFO(); i.size = Marshal.SizeOf(typeof(MONITORINFO));
    GetMonitorInfoW(MonitorFromWindow(w, 2), ref i);
    var r = Client(w); var m = i.monitor;
    if (!Child(w) && r.L == m.L && r.T == m.T && r.R == m.R && r.B == m.B) s.Add("_NET_WM_STATE_FULLSCREEN");
    return string.Join(", ", s);
  }

  static int XProp(string[] a) {
    if (a[0] == "-root") {
      var ids = new List<string>();
      foreach (var w in Tops())
        if (IsWindowVisible(w) && (ExStyle(w) & 0x80) == 0 && GetWindow(w, 4) == IntPtr.Zero)
          // The tab window first, as X lists the oldest first (DevTools is another).
          ids.Insert(HasEdges(w) ? 0 : ids.Count, "0x" + w.ToInt64().ToString("x"));
      Console.WriteLine("_NET_CLIENT_LIST(WINDOW): window id # " + string.Join(", ", ids));
      return 0;
    }
    var id = Id(a[1]);
    for (int k = 2; k < a.Length; k++) {
      switch (a[k]) {
        case "_NET_WM_NAME": case "WM_NAME": Console.WriteLine("_NET_WM_NAME(UTF8_STRING) = \"" + Name(id) + "\""); break;
        case "_NET_WM_STATE": Console.WriteLine("_NET_WM_STATE(ATOM) = " + State(id)); break;
        case "WM_STATE": Console.WriteLine(!Child(id) && IsWindowVisible(id) && ExStyle(id) != 0 && Name(id) != "Rimba resize edge" ? "WM_STATE(WM_STATE): window state: Normal" : "WM_STATE:  not found."); break;
        case "_NET_WM_PID": Console.WriteLine("_NET_WM_PID(CARDINAL) = " + Pid(id)); break;
        case "WM_TRANSIENT_FOR": {
          var o = GetWindow(id, 4);
          Console.WriteLine(o == IntPtr.Zero ? "WM_TRANSIENT_FOR:  not found." : "WM_TRANSIENT_FOR(WINDOW): window id # 0x" + o.ToInt64().ToString("x"));
          break;
        }
        default: Console.WriteLine(a[k] + ":  not found."); break;
      }
    }
    return 0;
  }

  static int XWinInfo(string[] a) {
    if (a[0] == "-root") {
      foreach (var x in All()) Console.WriteLine("     0x" + x.ToInt64().ToString("x") + (Name(x) == "" ? " (has no name)" : " \"" + Name(x) + "\": ()"));
      return 0;
    }
    var w = Id(a[1]); var r = Client(w);
    Console.WriteLine("  Absolute upper-left X:  " + r.L);
    Console.WriteLine("  Absolute upper-left Y:  " + r.T);
    Console.WriteLine("  Width: " + (r.R - r.L));
    Console.WriteLine("  Height: " + (r.B - r.T));
    // 32 is a panel with room for its shadow round it, as on X (panel-lib.mjs).
    Console.WriteLine("  Depth: " + (Regex.IsMatch(Name(w), "^Rimba (toast|hint|drop zone|flyer)$") ? 32 : 24));
    Console.WriteLine("  Map State: " + (Visible(w) ? "IsViewable" : "IsUnMapped"));
    return 0;
  }

  static int Run(string[] a) {
    int k = 0; IntPtr found = IntPtr.Zero;
    Func<string> next = delegate() { return a[k++]; };
    while (k < a.Length) {
      string cmd = next();
      int delay = cmd == "type" ? 12 : 12, repeat = 1; uint pid = 0; string name = null; bool visible = false;
      while (k < a.Length && a[k].StartsWith("--")) {
        string o = next();
        if (o == "--") break;
        if (o == "--delay") delay = int.Parse(next());
        else if (o == "--repeat") repeat = int.Parse(next());
        else if (o == "--pid") pid = uint.Parse(next());
        else if (o == "--name" || o == "--class") name = next();
        else if (o == "--onlyvisible") visible = true;
      }
      switch (cmd) {
        case "search": {
          var re = new Regex(name ?? (k < a.Length ? next() : "."), RegexOptions.IgnoreCase); bool any = false;
          foreach (var w in All())
            if (re.IsMatch(Name(w)) && Name(w) != "" && (!visible || Visible(w)) && (pid == 0 || Pid(w) == pid)) { Console.WriteLine(w.ToInt64()); any = true; if (found == IntPtr.Zero) found = w; }
          if (!any) return 1;
          break;
        }
        case "getwindowname": Console.WriteLine(Name(k < a.Length ? Id(next()) : found)); break;
        case "getwindowfocus": if (k < a.Length && a[k] == "-f") k++; found = Focus(); if (k >= a.Length) Console.WriteLine(found.ToInt64()); break;
        case "getactivewindow": found = GetForegroundWindow(); if (k >= a.Length) Console.WriteLine(found.ToInt64()); break;
        case "getwindowgeometry": {
          var w = Id(next()); var r = Client(w);
          Console.WriteLine("Window " + w.ToInt64() + "\n  Position: " + r.L + "," + r.T + " (screen: 0)\n  Geometry: " + (r.R - r.L) + "x" + (r.B - r.T));
          break;
        }
        case "getdisplaygeometry": Console.WriteLine(GetSystemMetrics(0) + " " + GetSystemMetrics(1)); break;
        case "getmouselocation": { POINT p; GetCursorPos(out p); Console.WriteLine("x:" + p.X + " y:" + p.Y + " screen:0 window:0"); break; }
        case "mousemove": { int x = int.Parse(next()), y = int.Parse(next()); MoveTo(x, y); break; }
        case "click": { int b = int.Parse(next()); for (int n = 0; n < repeat; n++) { Button(b, true); Thread.Sleep(10); Button(b, false); Thread.Sleep(delay); } break; }
        case "mousedown": Button(int.Parse(next()), true); break;
        case "mouseup": Button(int.Parse(next()), false); break;
        case "key": case "keydown": case "keyup":
          while (k < a.Length && !Commands.Contains(a[k])) { Chord(next(), cmd != "keyup", cmd != "keydown"); Thread.Sleep(delay); }
          break;
        case "type": Type(next(), delay); break;
        // Position and size are the client area's, which is the whole of Rimba's window.
        case "windowmove": { var w = Id(next()); int x = int.Parse(next()), y = int.Parse(next()); Place(w, x, y, -1, -1); break; }
        case "windowsize": { var w = Id(next()); int x = int.Parse(next()), y = int.Parse(next()); Place(w, int.MinValue, 0, x, y); break; }
        case "windowactivate": case "windowfocus": case "windowraise": if (!Front(Id(next()))) Console.Error.WriteLine("not in front"); break;
        case "windowminimize": ShowWindow(Id(next()), 6); break;
        // ---- not xdotool's: what the checks do another way on X
        case "close": PostMessageW(Id(next()), 0x112, new IntPtr(0xF060), IntPtr.Zero); break;
        case "zoom": { var w = Id(next()); PostMessageW(w, 0x112, new IntPtr(IsZoomed(w) ? 0xF120 : 0xF030), IntPtr.Zero); break; }
        case "restore": PostMessageW(Id(next()), 0x112, new IntPtr(0xF120), IntPtr.Zero); break;
        case "animations": { // on|off: windows shrink and grow as they are minimised, as on a person's computer
          var v = new int[] { 8, next() == "on" ? 1 : 0 }; SystemParametersInfoW(0x49, 8, v, 2); SystemParametersInfoW(0x48, 8, v, 0);
          Console.WriteLine("animations " + v[1]); break;
        }
        case "shot": Tidy(); Shot(next()); break;
        case "shotnow": Shot(next()); break; // while something moves
        case "pixels": // pixels <picture> x,y x,y ... : a line rrggbb for each
          using (var b = new Bitmap(next()))
            while (k < a.Length) {
              var at = next().Split(','); int x = int.Parse(at[0]), y = int.Parse(at[1]);
              Console.WriteLine(x < 0 || y < 0 || x >= b.Width || y >= b.Height ? "outside" : (b.GetPixel(x, y).ToArgb() & 0xffffff).ToString("x6"));
            }
          break;
        case "front": { // wait for the main window of process <pid> and bring it to the front
          uint p = uint.Parse(next());
          for (int n = 0; n < 200; n++) { Load(); found = MainOf(p); if (found != IntPtr.Zero) break; Thread.Sleep(50); }
          if (found == IntPtr.Zero || !Front(found)) { Console.Error.WriteLine("no window came to the front"); return 1; }
          Console.WriteLine(found.ToInt64());
          break;
        }
        case "mainof": { var w = MainOf(uint.Parse(next())); if (w == IntPtr.Zero) return 1; Console.WriteLine(w.ToInt64()); break; }
        case "pixelwatch": { // pixelwatch.py: every change of colour of one pixel, with its time in ms
          int x = int.Parse(next()), y = int.Parse(next()), ms = int.Parse(next());
          var t = Stopwatch.StartNew(); var dc = GetDC(IntPtr.Zero); uint last = 0xffffffff;
          while (t.ElapsedMilliseconds < ms) {
            uint c = GetPixel(dc, x, y);
            if (c != last) Console.WriteLine(t.Elapsed.TotalMilliseconds.ToString("0.0", System.Globalization.CultureInfo.InvariantCulture) + " " + ((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff)).ToString("x6"));
            last = c;
          }
          break;
        }
        case "menutime": { // menutime.py: ms from a right press at x, y to the page menu on screen, or -1
          next(); int x = int.Parse(next()), y = int.Parse(next());
          MoveTo(x, y); Thread.Sleep(150);
          var t = Stopwatch.StartNew(); bool up = false; double ms = -1;
          Button(3, true);
          while (t.ElapsedMilliseconds < 2000 && ms < 0) {
            if (!up && t.ElapsedMilliseconds > 30) { Button(3, false); up = true; }
            foreach (var w in Tops()) if (IsWindowVisible(w) && Name(w) == "Rimba menu") ms = t.Elapsed.TotalMilliseconds;
            Thread.Sleep(1);
          }
          if (!up) { Thread.Sleep(30); Button(3, false); }
          Console.WriteLine(ms.ToString("0.0", System.Globalization.CultureInfo.InvariantCulture));
          break;
        }
        case "filesource": { // a small window at x, y that drags a file out, as Explorer does, for <seconds>
          string file = next(); int x = int.Parse(next()), y = int.Parse(next()), s = int.Parse(next());
          var f = new System.Windows.Forms.Form();
          f.FormBorderStyle = System.Windows.Forms.FormBorderStyle.None; f.StartPosition = System.Windows.Forms.FormStartPosition.Manual;
          f.Bounds = new Rectangle(x, y, 80, 60); f.BackColor = Color.Orange; f.TopMost = true; f.ShowInTaskbar = false;
          f.MouseDown += delegate {
            var d = new System.Windows.Forms.DataObject(System.Windows.Forms.DataFormats.FileDrop, new[] { file });
            Console.WriteLine("dropped: " + f.DoDragDrop(d, System.Windows.Forms.DragDropEffects.Copy));
          };
          var stop = new System.Windows.Forms.Timer(); stop.Interval = s * 1000; stop.Tick += delegate { f.Close(); }; stop.Start();
          System.Windows.Forms.Application.Run(f);
          break;
        }
        // ask the window with the keyboard to use another keyboard layout, e.g. 00020409 (US-International)
        case "layout": { var l = LoadKeyboardLayoutW(next(), 0x81); PostMessageW(RawFocus(), 0x50, IntPtr.Zero, l); Console.WriteLine("layout " + l.ToInt64().ToString("x")); break; }
        case "away": { // wait up to <ms> for another program's window to come to the front
          var t = Stopwatch.StartNew(); int ms = int.Parse(next()); bool gone = false;
          while (!gone && t.ElapsedMilliseconds < ms) { Thread.Sleep(50); gone = !Ours.Contains(Pid(GetForegroundWindow())); }
          Console.WriteLine(gone ? "away" : "still in front"); break;
        }
        case "clip": Console.WriteLine(System.Windows.Forms.Clipboard.GetText()); break;
        // hold a process still, and let it go on (SIGSTOP and SIGCONT)
        case "suspend": NtSuspendProcess(Process.GetProcessById(int.Parse(next())).Handle); break;
        case "resume": NtResumeProcess(Process.GetProcessById(int.Parse(next())).Handle); break;
        case "resolution": {
          var m = new DEVMODE(); m.size = (short)Marshal.SizeOf(typeof(DEVMODE)); EnumDisplaySettingsW(null, -1, ref m);
          m.width = int.Parse(next()); m.height = int.Parse(next()); m.fields = 0x180000;
          Console.WriteLine("resolution: " + ChangeDisplaySettingsW(ref m, 0) + ", now " + GetSystemMetrics(0) + "x" + GetSystemMetrics(1));
          break;
        }
        case "info": { // one line of what a check may ask of a window
          var w = Id(next()); RECT o; GetWindowRect(w, out o); var r = Client(w);
          var i = new MONITORINFO(); i.size = Marshal.SizeOf(typeof(MONITORINFO)); GetMonitorInfoW(MonitorFromWindow(w, 2), ref i);
          int corner; int hr = DwmGetWindowAttribute(w, 33, out corner, 4);
          Console.WriteLine(string.Format("{{\"window\":[{0},{1},{2},{3}],\"client\":[{4},{5},{6},{7}],\"work\":[{8},{9},{10},{11}],\"zoomed\":{12},\"iconic\":{13},\"style\":{14},\"ex\":{15},\"corner\":{16},\"class\":\"{17}\"}}",
            o.L, o.T, o.R - o.L, o.B - o.T, r.L, r.T, r.R - r.L, r.B - r.T, i.work.L, i.work.T, i.work.R - i.work.L, i.work.B - i.work.T,
            IsZoomed(w) ? "true" : "false", IsIconic(w) ? "true" : "false", Style(w), ExStyle(w), hr == 0 ? corner : -1, Class(w)));
          break;
        }
        case "icon": { // icon <window> small|big <picture>: the icon Windows shows for it
          var w = Id(next()); bool big = next() == "big"; IntPtr r;
          SendMessageTimeoutW(w, 0x7F, new IntPtr(big ? 1 : 2), IntPtr.Zero, 2, 2000, out r);
          if (r == IntPtr.Zero) r = GetClassLongPtrW(w, big ? -14 : -34);
          SaveIcon(r, next()); break;
        }
        case "exeicon": { var r = new IntPtr[1]; ExtractIconExW(next(), 0, r, null, 1); SaveIcon(r[0], next()); break; }
        case "version": { var v = FileVersionInfo.GetVersionInfo(next()); Console.WriteLine(v.ProductName + " | " + v.FileDescription + " | " + v.CompanyName + " | " + v.ProductVersion); break; }
        case "strangers": // Chromium's own windows over the page: seen, not the main one, and without a name of Rimba's
          foreach (var w in Tops())
            if (IsWindowVisible(w) && w != MainOf(Pid(w)) && Class(w).StartsWith("Chrome_WidgetWin") && !Name(w).StartsWith("Rimba")) { var r = Client(w); Console.WriteLine(Class(w) + " '" + Name(w) + "' " + (r.R - r.L) + "x" + (r.B - r.T)); }
          break;
        case "children": foreach (var c in Children(Id(next()))) { var r = Client(c); Console.WriteLine(c.ToInt64() + " " + (IsWindowVisible(c) ? "shown" : "hidden") + " " + r.L + "," + r.T + " " + (r.R - r.L) + "x" + (r.B - r.T) + " " + Class(c) + " " + Name(c)); } break;
        default: throw new Exception("unknown command " + cmd);
      }
    }
    return 0;
  }

  static readonly HashSet<string> Commands = new HashSet<string> { "key", "keydown", "keyup", "click", "mousedown", "mouseup", "mousemove", "type", "windowsize", "windowmove", "search" };

  static void Place(IntPtr w, int x, int y, int cx, int cy) {
    RECT o; GetWindowRect(w, out o); var r = Client(w);
    uint f = 0x14; // no z-order, no activation
    if (x == int.MinValue) { f |= 2; x = 0; } else { x += o.L - r.L; y += o.T - r.T; }
    if (cx < 0) f |= 1; else { cx += (o.R - o.L) - (r.R - r.L); cy += (o.B - o.T) - (r.B - r.T); }
    if (Child(w)) { var p = new POINT(); p.X = x; p.Y = y; ScreenToClient(GetAncestor(w, 1), ref p); x = p.X; y = p.Y; }
    SetWindowPos(w, IntPtr.Zero, x, y, cx, cy, f);
  }

  static void Load() { Ours.Clear(); foreach (var p in Process.GetProcessesByName("rimba")) Ours.Add((uint)p.Id); }

  [STAThread] static int Main(string[] a) {
    SetProcessDpiAwarenessContext(new IntPtr(-4));
    Load();
    var o = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false)); o.NewLine = "\n"; o.AutoFlush = true; Console.SetOut(o);
    try {
      switch (Path.GetFileNameWithoutExtension(Process.GetCurrentProcess().MainModule.FileName).ToLowerInvariant()) {
        case "xprop": return XProp(a);
        case "xwininfo": return XWinInfo(a);
        default: return Run(a);
      }
    } catch (Exception e) { Console.Error.WriteLine("xdotool: " + e.Message); return 1; }
  }
}
