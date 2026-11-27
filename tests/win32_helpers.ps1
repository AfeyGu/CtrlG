# Win32 控件定位和消息辅助函数，供对话框验收使用。
Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;
using System.Collections.Generic;

public struct POINT { public int X, Y; }

[StructLayout(LayoutKind.Sequential)]
public struct RECT { public int L, T, R, B; }

public class Ctrl { public IntPtr h; public IntPtr parent; public string cls; public int id; public bool vis;
  public Ctrl(IntPtr h, IntPtr parent, string cls, int id, bool vis){ this.h=h; this.parent=parent; this.cls=cls; this.id=id; this.vis=vis; } }

public class W {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr h, EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, StringBuilder sb, int max);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, StringBuilder sb, int max);
  [DllImport("user32.dll")] public static extern int GetDlgCtrlID(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetParent(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr hDlg, int id);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint cmd);
  [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool fAttach);
  [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageTimeoutW(IntPtr h, uint msg, UIntPtr w, IntPtr l, uint flags, uint timeout, out UIntPtr result);
  [DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SendMessageTimeoutW")] public static extern IntPtr SendMsgText(IntPtr h, uint msg, UIntPtr w, string l, uint flags, uint timeout, out UIntPtr result);
  [DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SendMessageTimeoutW")] public static extern IntPtr SendMsgSB(IntPtr h, uint msg, UIntPtr w, StringBuilder l, uint flags, uint timeout, out UIntPtr result);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, UIntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, int data, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);

  public static string Class(IntPtr h){ var sb=new StringBuilder(256); GetClassNameW(h,sb,256); return sb.ToString(); }
  public static string Title(IntPtr h){ var sb=new StringBuilder(512); GetWindowTextW(h,sb,512); return sb.ToString(); }
  public static List<Ctrl> GetChildren(IntPtr hwnd){
    var list = new List<Ctrl>();
    EnumChildWindows(hwnd, (h,l)=>{ list.Add(new Ctrl(h, GetParent(h), Class(h), GetDlgCtrlID(h), IsWindowVisible(h))); return true; }, IntPtr.Zero);
    return list;
  }
  // Pane FolderJumpPolicy.h 三条文件名框规则
  public static IntPtr FindFilename(IntPtr dialog, List<Ctrl> cs){
    bool shell=false, accept=false;
    foreach(var c in cs){ if(c.vis&&c.cls=="SHELLDLL_DefView")shell=true; if(c.vis&&c.cls=="Button"&&c.id==1)accept=true; }
    if(!shell||!accept) return IntPtr.Zero;
    foreach(var c in cs) if(c.vis&&c.cls=="Edit"&&c.id==0x480) return c.h;
    foreach(var c in cs) if(c.vis&&c.cls=="Edit")
      foreach(var p in cs) if(p.vis&&p.h==c.parent&&p.cls=="ComboBox"&&p.id==0x47c) return c.h;
    IntPtr cand=IntPtr.Zero;
    foreach(var c in cs) if(c.vis&&c.cls=="Edit"&&c.id==1001)
      foreach(var p in cs) if(p.vis&&p.h==c.parent&&p.cls=="ComboBox"&&p.id==0)
        foreach(var s in cs) if(s.vis&&s.h==p.parent&&s.cls=="FloatNotifySink"){ if(cand!=IntPtr.Zero)return IntPtr.Zero; cand=c.h; }
    return cand;
  }
  public static string ReadText(IntPtr h){
    UIntPtr r; var sb=new StringBuilder(32768);
    var ok = SendMsgSB(h, 0x000D, (UIntPtr)32768, sb, 0x9, 1500, out r);
    return ok!=IntPtr.Zero ? sb.ToString() : null;
  }
  public static bool WriteText(IntPtr h, string text){
    UIntPtr r; var ok = SendMsgText(h, 0x000C, UIntPtr.Zero, text, 0x9, 1500, out r);
    return ok!=IntPtr.Zero && r!=UIntPtr.Zero;
  }
  public static IntPtr SendMsg(IntPtr h, uint msg, UIntPtr w, IntPtr l){
    UIntPtr r; return SendMessageTimeoutW(h, msg, w, l, 0x9, 1500, out r);
  }
  public static int ListViewValue(IntPtr h, uint msg, int index){
    UIntPtr result;
    if (SendMessageTimeoutW(h, msg, (UIntPtr)index, IntPtr.Zero, 3, 500, out result)==IntPtr.Zero)
      throw new InvalidOperationException("ListView message failed");
    return checked((int)result.ToUInt64());
  }
  // WM_SETTEXT 后补 CBN_EDITCHANGE：发给 ComboBox 的父窗口（Pane WriteFilename 语义）
  public static bool NotifyEditChange(IntPtr edit){
    var combo = GetParent(edit);
    if(Class(combo)!="ComboBox") return true;
    var cid = GetDlgCtrlID(combo) & 0xFFFF;
    UIntPtr w = (UIntPtr)((uint)cid + (5u<<16)); // CBN_EDITCHANGE=5
    return SendMsg(GetParent(combo), 0x0111, w, combo)!=IntPtr.Zero;
  }
}
"@

function Click-At([int]$X, [int]$Y) {
    [void][W]::SetCursorPos($X, $Y)
    Start-Sleep -Milliseconds 120
    [W]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero) # LEFTDOWN
    [W]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero) # LEFTUP
}

function Get-DirectoryList([IntPtr]$Popup) {
    $list = [W]::GetDlgItem($Popup, 1)
    if ($list -eq [IntPtr]::Zero -or [W]::Class($list) -ne 'SysListView32') { throw '找不到目录列表控件' }
    return $list
}

function Click-DirectoryRow([IntPtr]$List, [int]$Index, [int]$RowHeight, [int]$Top) {
    $bounds = New-Object RECT
    if (-not [W]::GetClientRect($List, [ref]$bounds)) { throw '读取列表客户区失败' }
    $row = $Index - $Top
    if ($row -lt 0 -or ($row + 1) * $RowHeight -gt $bounds.B) { throw "目标行不在列表窗口内（第 $Index 项，顶部 $Top）" }
    $point = New-Object POINT
    $point.X = [int]($bounds.R / 2)
    $point.Y = [int](($row + 0.5) * $RowHeight)
    if (-not [W]::ClientToScreen($List, [ref]$point)) { throw '读取列表位置失败' }
    Click-At $point.X $point.Y
}

function Scroll-DirectoryRow([IntPtr]$List, [int]$Index, [int]$RowHeight, [scriptblock]$Top) {
    for ($attempt = 0; $attempt -lt 24; $attempt++) {
        $current = [int](& $Top)
        $rows = [W]::ListViewValue($List, 0x1028, 0) # LVM_GETCOUNTPERPAGE
        if ($Index -ge $current -and $Index -lt ($current + $rows)) { return $current }
        $bounds = New-Object RECT
        if (-not [W]::GetClientRect($List, [ref]$bounds)) { throw '读取列表客户区失败' }
        $point = New-Object POINT
        $point.X = [int]($bounds.R / 2)
        $point.Y = [int]($bounds.B / 2)
        if (-not [W]::ClientToScreen($List, [ref]$point)) { throw '读取列表位置失败' }
        [void][W]::SetCursorPos($point.X, $point.Y)
        $notch = if ($Index -lt $current) { 120 } else { -120 }
        [W]::mouse_event(0x0800, 0, 0, $notch, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 120
    }
    throw "无法把第 $Index 项滚入列表窗口（顶部 $current，窗口 $rows 行）"
}
