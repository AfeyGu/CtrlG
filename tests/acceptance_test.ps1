# CtrlG 最小原型验收测试（另存为场景为主，含打开场景）
# 流程：起 CtrlG → 开一个 Explorer 窗口指向目标目录 → 弹出对话框（宿主进程）→
#       模拟用户改文件名 → 等浮层 → 真实鼠标点击目标项 → 断言导航成功且文件名保留 →
#       关闭对话框 → 断言宿主收到 Cancel（未被误提交）→ 断言日志记成功。
# 用法：powershell -NoProfile -ExecutionPolicy Bypass -File tests\acceptance_test.ps1 [-Mode save|open] [-ExePath <ctrlg.exe>]
param(
    [ValidateSet('save', 'open', 'savekf')][string]$Mode = 'save',
    [string]$ExePath = (Join-Path $PSScriptRoot '..\target\debug\ctrlg.exe')
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes

$target = Join-Path $env:TEMP 'ctrlg-mvptest\target-dir'
$scratch = Join-Path $env:TEMP 'ctrlg-mvptest\scratch'
New-Item -ItemType Directory -Force -Path $target, $scratch | Out-Null
Set-Content -Path (Join-Path $target 'keep.txt') -Value 'sentinel'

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
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, UIntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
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

[void][W]::SetProcessDPIAware()

# ---------- 结果收集 ----------
$results = New-Object System.Collections.Generic.List[string]
$explorerItem = $null
$ctrlg = $null
$hostProc = $null
$hostProc2 = $null
# auto-dir 常量（8b 自动跳转段用）。Close-ExplorerAt 按 LocationURL 剥前缀后
# 与完整路径精确比对，不会误伤用户自己的同名文件夹窗口
$autoDir = Join-Path $env:TEMP 'ctrlg-mvptest\auto-dir'
function Close-ExplorerAt([string]$Path) {
    if (-not $Path) { return }
    $sh = New-Object -ComObject Shell.Application
    foreach ($w in @($sh.Windows())) {
        $u = "$($w.LocationURL)"
        if ($u -eq '') { continue }
        $p = ($u -replace '^file:///', '') -replace '/', '\'
        if ($p.TrimEnd('\') -ieq $Path.TrimEnd('\')) { try { $w.Quit() } catch { } }
    }
}
function Check([string]$name, [bool]$ok, [string]$detail = '') {
    $verdict = 'FAIL'; if ($ok) { $verdict = 'PASS' }
    $line = "$verdict  $name"
    if ($detail) { $line = "$line  [$detail]" }
    $script:results.Add($line)
    Write-Host $line
}
function Click-At([int]$X, [int]$Y) {
    [void][W]::SetCursorPos($X, $Y)
    Start-Sleep -Milliseconds 120
    [W]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero) # LEFTDOWN
    [W]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero) # LEFTUP
}
function Press-Key([byte]$Key) {
    [W]::keybd_event($Key, 0, 0, [UIntPtr]::Zero)
    [W]::keybd_event($Key, 0, 2, [UIntPtr]::Zero)
}
function Wait-Until([scriptblock]$Condition, [int]$TimeoutMs = 3000) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        if (& $Condition) { return $true }
        Start-Sleep -Milliseconds 100
    } while ($clock.ElapsedMilliseconds -lt $TimeoutMs)
    return $false
}
function Finish([int]$code) {
    try { if ($script:explorerItem) { $script:explorerItem.Quit() } } catch { }
    # 兜底：任何退出路径都不留测试 Explorer 窗口（历史坑：URL 前缀没剥导致每轮遗留）
    Close-ExplorerAt $script:target
    Close-ExplorerAt $script:autoDir
    Close-ExplorerAt $script:scratch
    if ($script:ctrlg) { Get-Process -Id $script:ctrlg.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
    if ($script:hostProc) { Get-Process -Id $script:hostProc.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
    if ($script:hostProc2) { Get-Process -Id $script:hostProc2.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
    $fails = 0; foreach ($r in $script:results) { if ($r -like 'FAIL*') { $fails++ } }
    $summary = "$fails 项失败"; if ($fails -eq 0) { $summary = '全部通过' }
    Write-Host ''
    Write-Host "==== $Mode 模式验收：$summary ===="
    if ($fails -gt 0) { exit 1 } else { exit 0 }
}

# ---------- 0. 环境准备 ----------
if (-not (Test-Path $ExePath)) { Write-Host "FAIL  ctrlg.exe 不存在: $ExePath（先 cargo build）"; exit 1 }
# 清掉上一轮可能遗留的测试 Explorer 窗口（含中断残留），保证从干净状态开始
Close-ExplorerAt $target
Close-ExplorerAt $autoDir
Close-ExplorerAt $scratch
Start-Sleep -Milliseconds 400
$ctrlgLog = Join-Path $env:LOCALAPPDATA 'CtrlG\ctrlg.log'
$logBefore = ''
if (Test-Path $ctrlgLog) { $logBefore = Get-Content $ctrlgLog -Raw -Encoding UTF8 }
Get-Process -Name ctrlg -ErrorAction SilentlyContinue | Stop-Process -Force

# ---------- 1. 启动 CtrlG ----------
$ctrlg = Start-Process -FilePath $ExePath -PassThru
Start-Sleep -Milliseconds 800

# ---------- 2. 打开目标目录的 Explorer 窗口 ----------
Start-Process explorer.exe -ArgumentList "`"$target`""
$targetUrl = 'file:///' + ($target -replace '\\', '/')
$deadline = (Get-Date).AddSeconds(12)
while ((Get-Date) -lt $deadline -and -not $explorerItem) {
    try {
        $sh = New-Object -ComObject Shell.Application
        foreach ($w in $sh.Windows()) {
            if ("$($w.LocationURL)" -ieq $targetUrl) { $explorerItem = $w; break }
        }
    } catch { }
    if (-not $explorerItem) { Start-Sleep -Milliseconds 300 }
}
Check 'Explorer 已打开目标目录' ($null -ne $explorerItem) $target
if (-not $explorerItem) { Finish 1 }
$targetExplorerHwnd = [IntPtr][long]$explorerItem.HWND

# ---------- 3. 弹出对话框（独立 STA 宿主） ----------
$resultFile = Join-Path $env:TEMP 'ctrlg-mvptest\host_result.txt'
Remove-Item $resultFile -ErrorAction SilentlyContinue
$hostProc = Start-Process powershell -ArgumentList '-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'dialog_host.ps1'), '-Mode', $Mode -PassThru -WindowStyle Hidden
$dialogTitle = 'CtrlG-TEST-SAVE'
if ($Mode -eq 'open') { $dialogTitle = 'CtrlG-TEST-OPEN' }
if ($Mode -eq 'savekf') { $dialogTitle = 'CtrlG-TEST-KF' }
$dialog = [IntPtr]::Zero; $edit = [IntPtr]::Zero
$deadline = (Get-Date).AddSeconds(20)
while ((Get-Date) -lt $deadline -and $dialog -eq [IntPtr]::Zero) {
    $found = New-Object System.Collections.Generic.List[IntPtr]
    [void][W]::EnumWindows({ param($h, $l) if ([W]::Class($h) -eq '#32770' -and [W]::IsWindowVisible($h)) { $found.Add($h) }; return $true }, [IntPtr]::Zero)
    foreach ($h in $found) {
        [uint32]$pid2 = 0; [void][W]::GetWindowThreadProcessId($h, [ref]$pid2)
        if ($pid2 -eq $hostProc.Id -and [W]::Title($h) -eq $dialogTitle) {
            $cs = [W]::GetChildren($h)
            $e = [W]::FindFilename($h, $cs)
            if ($e -ne [IntPtr]::Zero) { $dialog = $h; $edit = $e; break }
        }
    }
    if ($dialog -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 200 }
}
Check '对话框已出现且签名识别' ($dialog -ne [IntPtr]::Zero) "pid=$($hostProc.Id)"
if ($dialog -eq [IntPtr]::Zero) { Finish 1 }
# 确保对话框前台（触发 CtrlG 的前台事件；真实使用中对话框天然前台）。
# 脚本自身不是当前输入进程时 SetForegroundWindow 会被系统拒绝，用 AttachThreadInput 接管输入后再拉。
# 非交互运行（无用户输入）时系统拒绝程序化抢前台。先发一次假 Alt 键松开骗过前台锁再切换。
$deadline = (Get-Date).AddSeconds(4)
while ([W]::GetForegroundWindow() -ne $dialog -and (Get-Date) -lt $deadline) {
    [W]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 20
    if (-not [W]::SetForegroundWindow($dialog)) { [void][W]::BringWindowToTop($dialog) }
    Start-Sleep -Milliseconds 150
}
$fg = [W]::GetForegroundWindow()
Check '测试对话框已在前台' ($fg -eq $dialog) ("foreground=" + $fg)
if ($fg -ne $dialog) { Finish 1 }
Start-Sleep -Milliseconds 400

# ---------- 4. 模拟用户把文件名改成 报价-终稿.xlsx ----------
$userFile = '报价-终稿.xlsx'
if ($Mode -ne 'open') {
    # 真实点击文件名框，建立「正在编辑文件名」的键盘焦点。
    $editRect = New-Object RECT
    [void][W]::GetWindowRect($edit, [ref]$editRect)
    Click-At ([int](($editRect.L + $editRect.R) / 2)) ([int](($editRect.T + $editRect.B) / 2))
    $wrote = [W]::WriteText($edit, $userFile)
    [void][W]::NotifyEditChange($edit)
    Check '模拟用户改文件名' $wrote "edit 文本=$([W]::ReadText($edit))"
}

# ---------- 5. 等 CtrlG 浮层 ----------
$popup = [IntPtr]::Zero
$deadline = (Get-Date).AddSeconds(10)
while ((Get-Date) -lt $deadline -and $popup -eq [IntPtr]::Zero) {
    $found = New-Object System.Collections.Generic.List[IntPtr]
    [void][W]::EnumWindows({ param($h, $l) if ([W]::Class($h) -eq 'CtrlGListWnd' -and [W]::IsWindowVisible($h)) { $found.Add($h) }; return $true }, [IntPtr]::Zero)
    if ($found.Count -gt 0) { $popup = $found[0]; break }
    Start-Sleep -Milliseconds 200
}
Check '浮层出现' ($popup -ne [IntPtr]::Zero)
if ($popup -eq [IntPtr]::Zero) { Finish 1 }

# ---------- 6. 解析日志得到列表顺序与行高，按几何坐标点击目标行 ----------
# （本进程 ListView 的 UIA/MSAA 暂不可读——已知缺口见 README；列表内容与行高由 CtrlG 日志输出，
#   行号 → 弹层窗口矩形内的第 i 行中点，点击用真实鼠标事件）
$logNow = Get-Content $ctrlgLog -Raw -Encoding UTF8
$delta2 = if ($logNow.Length -gt $logBefore.Length) { $logNow.Substring($logBefore.Length) } else { $logNew }
$popLine = ($delta2 -split "`n" | Where-Object { $_ -match '\[弹出\]' } | Select-Object -Last 1)
$items = @()
$rowH = 0
if ($popLine -match '\[弹出\]\s*(\d+) 项 \[([^\]]*)\]，行高 (\d+)') {
    $items = ($Matches[2] -split ' \| ')
    $rowH = [int]$Matches[3]
}
$idx = -1
for ($i = 0; $i -lt $items.Count; $i++) {
    if ("$($items[$i])".TrimEnd('\') -ieq $target.TrimEnd('\')) { $idx = $i; break }
}
Check '浮层列表含目标目录（日志解析）' ($idx -ge 0 -and $rowH -gt 0) "[$($popLine -replace '\s+', ' ')]"
if ($idx -lt 0 -or $rowH -le 0) { Finish 1 }
$pr = New-Object RECT
[void][W]::GetWindowRect($popup, [ref]$pr)
$cx = [int](($pr.L + $pr.R) / 2)
$cy = [int]($pr.T + $idx * $rowH + $rowH / 2 + 1)
Click-At $cx $cy

# ---------- 7. 验证跳转结果 ----------
function Read-Address([IntPtr]$hwnd) {
    try {
        $root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
        $cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ClassNameProperty, 'ToolbarWindow32')
        $bars = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $cond)
        foreach ($b in $bars) {
            $nn = $b.Current.Name
            if ($nn -match '^地址[:：]\s*(.+)$') { return $Matches[1] }
            if ($nn -match '^Address[:：]\s*(.+)$') { return $Matches[1] }
        }
        return $null
    } catch { return $null }
}
$navOk = $false; $addrFinal = $null
$deadline = (Get-Date).AddSeconds(8)
while ((Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 250
    $addrFinal = Read-Address $dialog
    if ($addrFinal -and "$addrFinal".TrimEnd('\') -ieq $target.TrimEnd('\')) { $navOk = $true; break }
}
Check '地址栏到达目标目录' $navOk "读到: $addrFinal"

$dlgAlive = [W]::IsWindow($dialog) -and [W]::IsWindowVisible($dialog) -and (-not [W]::IsIconic($dialog))
Check '对话框仍开着' $dlgAlive

if ($Mode -ne 'open') {
    # 恢复是点击后的异步收尾（最长约 0.6s）：轮询等它落定，而不是点击后立即读
    $nameKept = $false; $boxFinal = $null
    $deadline3 = (Get-Date).AddSeconds(3)
    while ((Get-Date) -lt $deadline3) {
        Start-Sleep -Milliseconds 150
        $boxFinal = [W]::ReadText($edit)
        if ("$boxFinal" -eq $userFile) { $nameKept = $true; break }
    }
    Check '用户文件名保留' $nameKept "框内: '$boxFinal'"
}

# 跳转后浮层保留（用户语义：对话框活着，列表就一直显示）
Start-Sleep -Milliseconds 400
Check '跳转后浮层保留' ([W]::IsWindowVisible($popup))
# 点击浮层会把激活沿 owner 链转移走（历史坑）：jump 尾部拉回，点完可直接继续打字
$fgH = [W]::GetForegroundWindow()
Check '跳转后对话框保持前台' ($fgH -eq $dialog) "前台类名: $([W]::Class($fgH))"
if ($Mode -ne 'open') {
    $typed = $false
    if ($fgH -eq $dialog -and $nameKept) {
        Press-Key 0x24 # Home
        Press-Key 0x37 # 7
        $typed = Wait-Until { [W]::ReadText($edit) -ceq "7$userFile" }
    }
    Check '点选目录后可直接输入文件名' $typed "框内: '$([W]::ReadText($edit))'"
    if ($typed) { $userFile = "7$userFile" }
}

# 原地再点当前目录项（回归「不去重当前目录 + 原地短路」：零写入零副作用）
Start-Sleep -Milliseconds 300
$logNow3 = Get-Content $ctrlgLog -Raw -Encoding UTF8
$delta3 = if ($logNow3.Length -gt $logBefore.Length) { $logNow3.Substring($logBefore.Length) } else { $logNow3 }
$popLine3 = ($delta3 -split "`n" | Where-Object { $_ -match '\[弹出\]' } | Select-Object -Last 1)
$items3 = @(); $rowH3 = 0
if ($popLine3 -match '\[弹出\]\s*(\d+) 项 \[([^\]]*)\]，行高 (\d+)') {
    $items3 = ($Matches[2] -split ' \| ')
    $rowH3 = [int]$Matches[3]
}
$idx3 = -1
for ($i = 0; $i -lt $items3.Count; $i++) {
    if ("$($items3[$i])".TrimEnd('\') -ieq $target.TrimEnd('\')) { $idx3 = $i; break }
}
if ($idx3 -ge 0 -and $rowH3 -gt 0 -and [W]::IsWindowVisible($popup)) {
    $pr3 = New-Object RECT
    [void][W]::GetWindowRect($popup, [ref]$pr3)
    $cx3 = [int](($pr3.L + $pr3.R) / 2)
    $cy3 = [int]($pr3.T + $idx3 * $rowH3 + $rowH3 / 2 + 1)
    Click-At $cx3 $cy3
    Start-Sleep -Milliseconds 800
    $addrStill = Read-Address $dialog
    $boxStill = if ($Mode -ne 'open') { [W]::ReadText($edit) } else { '' }
    $nameStillOk = ($Mode -eq 'open') -or ("$boxStill" -eq $userFile)
    $addrStillOk = "$addrStill".TrimEnd('\') -ieq $target.TrimEnd('\')
    Check '原地再点：地址不变、文件名未被路径污染' ($addrStillOk -and $nameStillOk) "addr='$addrStill' box='$boxStill'"
} else {
    Write-Host 'NOTE  原地再点跳过（刷新列表未含当前目录项）'
}

# ---------- 8. 误提交哨兵 ----------
$after = Get-ChildItem $target -ErrorAction SilentlyContinue | ForEach-Object Name
$noSubmit = (($after -join '|') -eq 'keep.txt')
Check '目标目录无新文件（未被误提交）' $noSubmit ($after -join '|')

# ---------- 8a. 切到已打开的 Explorer，在同一个窗口换目录 ----------
if ($Mode -ne 'open') {
    [void][W]::SetForegroundWindow($targetExplorerHwnd)
    $foregroundReached = Wait-Until { [W]::GetForegroundWindow() -eq $targetExplorerHwnd }
    Check '已打开的资源管理器窗口切到前台' $foregroundReached "窗口=$targetExplorerHwnd，前台=$([W]::GetForegroundWindow())"
    $existingUrl = "$($explorerItem.LocationURL)"
    $atOriginalPath = $existingUrl -ieq $targetUrl
    Check '已打开的资源管理器窗口仍在原目录' $atOriginalPath $existingUrl
    if (-not ($foregroundReached -and $atOriginalPath)) { Finish 1 }
    Check '切到已打开的资源管理器时浮层收起' (Wait-Until { -not [W]::IsWindowVisible($popup) })

    $scratchUrl = 'file:///' + ($scratch -replace '\\', '/')
    try {
        $explorerItem.Navigate($scratch)
        $sameWindow = Wait-Until {
            [IntPtr][long]$explorerItem.HWND -eq $targetExplorerHwnd -and
            [W]::GetForegroundWindow() -eq $targetExplorerHwnd -and
            "$($explorerItem.LocationURL)" -ieq $scratchUrl
        } 5000
    } catch {
        Check '资源管理器在同一窗口到达新目录' $false $_.Exception.Message
        Finish 1
    }
    Check '资源管理器在同一窗口到达新目录' $sameWindow
    if (-not $sameWindow) { Finish 1 }

    [void][W]::SetForegroundWindow($dialog)
    $arrived = Wait-Until { "$(Read-Address $dialog)".TrimEnd('\') -ieq $scratch.TrimEnd('\') } 4000
    Check '切回另存为后自动到达同一窗口的新目录' $arrived "读到: '$(Read-Address $dialog)'"
    $keptName = Wait-Until { [W]::ReadText($edit) -ceq $userFile }
    Check '同窗导航自动跳转后文件名保留' $keptName "框内: '$([W]::ReadText($edit))'"
    $resumed = Wait-Until {
        [W]::GetForegroundWindow() -eq $dialog -and [W]::IsWindowVisible($dialog) -and [W]::IsWindowVisible($popup)
    }
    Check '同窗导航自动跳转后对话框仍打开，浮层重显' $resumed
}

# ---------- 8b. 重聚焦自动跳转（用户决策）----------
# 切走到 Explorer 并打开另一目录，切回对话框 → 应自动跳到该位置，无需点列表
New-Item -ItemType Directory -Force -Path $autoDir | Out-Null
$autoExplorer = Start-Process explorer.exe -ArgumentList "`"$autoDir`"" -PassThru
$expHwnd = [IntPtr]::Zero
$deadline = (Get-Date).AddSeconds(10)
while ((Get-Date) -lt $deadline -and $expHwnd -eq [IntPtr]::Zero) {
    $founds = New-Object System.Collections.Generic.List[IntPtr]
    [void][W]::EnumWindows({ param($h, $l) if ([W]::Class($h) -eq 'CabinetWClass' -and [W]::IsWindowVisible($h) -and [W]::Title($h) -like '*auto-dir*') { $founds.Add($h) }; return $true }, [IntPtr]::Zero)
    if ($founds.Count -gt 0) { $expHwnd = $founds[0]; break }
    Start-Sleep -Milliseconds 200
}
if ($expHwnd -eq [IntPtr]::Zero) {
    Write-Host 'NOTE  自动跳转断言跳过（auto-dir Explorer 窗口未找到）'
    Close-ExplorerAt $autoDir
} else {
    # 切到 Explorer（此刻 CtrlG 收浮层），再切回对话框 → 触发自动跳转
    [void][W]::SetForegroundWindow($expHwnd)
    $hiddenOnSwitch = Wait-Until {
        [W]::GetForegroundWindow() -eq $expHwnd -and -not [W]::IsWindowVisible($popup)
    }
    Check '切到资源管理器时浮层收起' $hiddenOnSwitch
    [void][W]::SetForegroundWindow($dialog)
    $autoArrived = $false; $addrAuto = ''
    $deadline = (Get-Date).AddSeconds(4)
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 200
        $addrAuto = Read-Address $dialog
        if ("$addrAuto".TrimEnd('\') -ieq $autoDir.TrimEnd('\')) { $autoArrived = $true; break }
    }
    Check '切回后自动跳转到 Explorer 最新位置' $autoArrived "读到: '$addrAuto'"
    # jump 收尾（恢复文件名、重显浮层）在地址到位之后异步落定：分别轮询等待
    if ($Mode -ne 'open') {
        $nameAutoOk = $false; $boxAuto = ''
        $deadline = (Get-Date).AddSeconds(3)
        while ((Get-Date) -lt $deadline) {
            Start-Sleep -Milliseconds 150
            $boxAuto = [W]::ReadText($edit)
            if ("$boxAuto" -eq $userFile) { $nameAutoOk = $true; break }
        }
        Check '自动跳后文件名保留' $nameAutoOk "框内: '$boxAuto'"
    }
    $autoPopup = $false
    $deadline = (Get-Date).AddSeconds(3)
    while ((Get-Date) -lt $deadline) {
        $autoPopup = $false
        [void][W]::EnumWindows({ param($h, $l) if ([W]::Class($h) -eq 'CtrlGListWnd' -and [W]::IsWindowVisible($h)) { $script:autoPopup = $true }; return $true }, [IntPtr]::Zero)
        if ($autoPopup) { break }
        Start-Sleep -Milliseconds 150
    }
    Check '自动跳后浮层重显' $autoPopup
    $logNowA = Get-Content $ctrlgLog -Raw -Encoding UTF8
    $deltaA = if ($logNowA.Length -gt $logBefore.Length) { $logNowA.Substring($logBefore.Length) } else { $logNowA }
    Check '日志记录自动成功' ($deltaA -match '\[自动成功\]')
    # 本段窗口用完即关，不拖到收尾（历史坑：清理匹配坏导致每轮遗留 auto-dir 窗口）
    Close-ExplorerAt $autoDir
    Start-Sleep -Milliseconds 400
}

# ---------- 9. 关闭对话框并核对宿主结果 ----------
if ([W]::IsWindow($dialog)) {
    [void][W]::PostMessageW($dialog, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
}
if (-not $hostProc.WaitForExit(10000)) {
    if ([W]::IsWindow($dialog)) {
        $btnCancel = [W]::GetDlgItem($dialog, 2)
        [void][W]::SendMsg($dialog, 0x0111, [UIntPtr]2, $btnCancel) # WM_COMMAND IDCANCEL
    }
    $hostProc.WaitForExit(5000) | Out-Null
}
$hostLine = ''
if (Test-Path $resultFile) { $hostLine = Get-Content $resultFile -Raw }
$hostCancel = $hostLine -match 'ShowDialog=Cancel'
Check '宿主收到 Cancel（未触发保存）' $hostCancel ($hostLine.Trim())

# ---------- 10. 空态：关掉测试开的 Explorer 窗口，再弹一次对话框 ----------
try { $explorerItem.Quit() } catch { }
Close-ExplorerAt $target
Close-ExplorerAt $autoDir
Close-ExplorerAt $scratch
$testWindowsClosed = Wait-Until {
    -not [W]::IsWindow($targetExplorerHwnd) -and -not [W]::IsWindow($expHwnd)
}
Check '本轮打开的资源管理器窗口已关闭' $testWindowsClosed
$hostProc2 = Start-Process powershell -ArgumentList '-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'dialog_host.ps1'), '-Mode', $Mode -PassThru -WindowStyle Hidden
$dialog2 = [IntPtr]::Zero
$deadline = (Get-Date).AddSeconds(15)
while ((Get-Date) -lt $deadline -and $dialog2 -eq [IntPtr]::Zero) {
    $founds = New-Object System.Collections.Generic.List[IntPtr]
    [void][W]::EnumWindows({ param($h, $l) if ([W]::Class($h) -eq '#32770' -and [W]::IsWindowVisible($h)) { $founds.Add($h) }; return $true }, [IntPtr]::Zero)
    foreach ($h in $founds) {
        [uint32]$pid2 = 0; [void][W]::GetWindowThreadProcessId($h, [ref]$pid2)
        if ($pid2 -eq $hostProc2.Id -and [W]::Title($h) -eq $dialogTitle) {
            $cs2 = [W]::GetChildren($h)
            if ([W]::FindFilename($h, $cs2) -ne [IntPtr]::Zero) { $dialog2 = $h; break }
        }
    }
    if ($dialog2 -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 200 }
}
if ($dialog2 -ne [IntPtr]::Zero) {
    if ([W]::GetForegroundWindow() -ne $dialog2) { [void][W]::SetForegroundWindow($dialog2) }
    Start-Sleep -Seconds 3
    $emptyVisible = $false
    [void][W]::EnumWindows({ param($h, $l) if ([W]::Class($h) -eq 'CtrlGListWnd' -and [W]::IsWindowVisible($h)) { $script:emptyVisible = $true }; return $true }, [IntPtr]::Zero)
    Check '二弹浮层照常出现' $emptyVisible
    # 本机无其他 Explorer 窗口时应为空态（一行提示，点击无操作）
    $logNow2 = Get-Content $ctrlgLog -Raw -Encoding UTF8
    $delta2 = if ($logNow2.Length -gt $logBefore.Length) { $logNow2.Substring($logBefore.Length) } else { $logNow2 }
    $lastPopup = ($delta2 -split "`n" | Where-Object { $_ -match '\[弹出\]' } | Select-Object -Last 1)
    if ($lastPopup -match '\[弹出\]\s*0 项') {
        Check '空态一行显示（无目录时浮层不消失）' $emptyVisible '日志: 弹出 0 项'
    } else {
        Write-Host 'NOTE  空态判据跳过（本机还开着其他 Explorer 窗口，列表非空）'
    }
    # Esc 取消回归（历史坑：低级钩子重复安装导致 Esc 静默失效）：
    # Esc#1 只收浮层、对话框无恙；Esc#2 才到达对话框并关闭它
    [W]::keybd_event(0x1B, 0, 0, [UIntPtr]::Zero)
    [W]::keybd_event(0x1B, 0, 2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 600
    $popupAfterEsc = $false
    [void][W]::EnumWindows({ param($h, $l) if ([W]::Class($h) -eq 'CtrlGListWnd' -and [W]::IsWindowVisible($h)) { $script:popupAfterEsc = $true }; return $true }, [IntPtr]::Zero)
    $dlg2Alive = [W]::IsWindow($dialog2)
    Check 'Esc#1 只收浮层，对话框无恙' ((-not $popupAfterEsc) -and $dlg2Alive)
    [W]::keybd_event(0x1B, 0, 0, [UIntPtr]::Zero)
    [W]::keybd_event(0x1B, 0, 2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 1200
    $dlg2Closed = (-not [W]::IsWindow($dialog2))
    Check 'Esc#2 关闭对话框' $dlg2Closed
    if (-not $dlg2Closed) {
        [void][W]::PostMessageW($dialog2, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero)
    }
    $hostProc2.WaitForExit(8000) | Out-Null
} else {
    Get-Process -Id $hostProc2.Id -ErrorAction SilentlyContinue | Stop-Process -Force
    Write-Host 'NOTE  二弹对话框未找到（跳过空态断言）'
}

# ---------- 11. CtrlG 日志 ----------
$logNew = ''
if (Test-Path $ctrlgLog) { $logNew = Get-Content $ctrlgLog -Raw -Encoding UTF8 }
$delta = ''
if ($logNew.Length -gt $logBefore.Length) { $delta = $logNew.Substring($logBefore.Length) }
$logOk = ($delta -match '成功') -and ($delta -match [regex]::Escape($target.TrimEnd('\')))
$hits = ($delta -split "`n" | Where-Object { $_ -match '成功|失败|降级' } | Select-Object -First 3) -join '; '
Check 'CtrlG 日志记录成功' $logOk $hits

Finish 0
