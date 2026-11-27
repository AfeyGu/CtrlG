# CtrlG × Total Commander 验收。使用独立的 wincmd.ini、usercmd.ini 和 TEMP。
# 退出码：0 通过 / 1 失败 / 2 未找到 TC。可通过 -TotalCommanderPath 指定便携版程序。
param(
    [string]$ExePath = (Join-Path $PSScriptRoot '..\target\release\ctrlg.exe'),
    [string]$TotalCommanderPath = ''
)
$ErrorActionPreference = 'Stop'
if (-not $TotalCommanderPath) {
    $running = Get-Process -Name totalcmd64,totalcmd -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Path
    $install = (Get-ItemProperty 'HKCU:\Software\Ghisler\Total Commander' -ErrorAction SilentlyContinue).InstallDir
    $install64 = (Get-ItemProperty 'HKLM:\Software\Ghisler\Total Commander' -ErrorAction SilentlyContinue).InstallDir
    $roots = @($install, $install64, "$env:ProgramFiles\totalcmd", "${env:ProgramFiles(x86)}\totalcmd", "$env:SystemDrive\totalcmd")
    $candidates = @($running) + @(foreach ($root in $roots) {
        if ($root) { Join-Path $root 'TOTALCMD64.EXE'; Join-Path $root 'TOTALCMD.EXE' }
    })
    $TotalCommanderPath = $candidates | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
    if (-not $TotalCommanderPath) { Write-Host 'SKIP 未找到 Total Commander'; exit 2 }
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
. (Join-Path $PSScriptRoot 'win32_helpers.ps1')
[void][W]::SetProcessDPIAware()
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class TcTest {
    private delegate bool EnumProc(IntPtr hwnd, IntPtr data);
    [StructLayout(LayoutKind.Sequential)]
    private struct CopyData { public UIntPtr Tag; public int Size; public IntPtr Buffer; }
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc cb, IntPtr data);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int n);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetWindowTextW(IntPtr hwnd, StringBuilder text, int n);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hwnd, uint msg, UIntPtr wp, IntPtr lp);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] private static extern IntPtr SendMessageTimeoutW(IntPtr hwnd, uint msg, UIntPtr wp, IntPtr lp, uint flags, uint ms, out UIntPtr result);
    [DllImport("user32.dll", EntryPoint="SendMessageTimeoutW")] private static extern IntPtr SendCopyData(IntPtr hwnd, uint msg, UIntPtr wp, ref CopyData lp, uint flags, uint ms, out UIntPtr result);
    public static IntPtr FindWindow(uint pid, string cls, string title) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hwnd, data) => {
            uint owner; GetWindowThreadProcessId(hwnd, out owner);
            if (owner != pid || !IsWindowVisible(hwnd)) return true;
            var text = new StringBuilder(256);
            GetClassNameW(hwnd, text, text.Capacity);
            if (text.ToString() != cls) return true;
            GetWindowTextW(hwnd, text, text.Capacity);
            if (title != "" && text.ToString() != title) return true;
            found = hwnd; return false;
        }, IntPtr.Zero);
        return found;
    }
    public static UIntPtr Query(IntPtr hwnd, uint id) {
        UIntPtr result;
        if (SendMessageTimeoutW(hwnd, 1074, (UIntPtr)id, IntPtr.Zero, 3, 500, out result) == IntPtr.Zero)
            throw new InvalidOperationException("TC query failed");
        return result;
    }
    public static string SidePath(IntPtr hwnd, uint id) {
        var text = new StringBuilder(32768);
        GetWindowTextW((IntPtr)(long)Query(hwnd, id).ToUInt64(), text, text.Capacity);
        string value = text.ToString();
        int last = value.LastIndexOf('\\');
        return last < 0 ? "" : value.Substring(0, last).TrimEnd('\\');
    }
    public static void Command(IntPtr hwnd, uint id) {
        UIntPtr result;
        if (SendMessageTimeoutW(hwnd, 1075, (UIntPtr)id, IntPtr.Zero, 3, 500, out result) == IntPtr.Zero)
            throw new InvalidOperationException("TC command failed");
    }
    public static void OpenRight(IntPtr hwnd, string path) {
        byte[] bytes = Encoding.UTF8.GetBytes("\r\uFEFF" + path + "\0\0");
        GCHandle buffer = GCHandle.Alloc(bytes, GCHandleType.Pinned);
        try {
            var data = new CopyData { Tag = (UIntPtr)0x4443, Size = bytes.Length, Buffer = buffer.AddrOfPinnedObject() };
            UIntPtr result;
            if (SendCopyData(hwnd, 0x4a, UIntPtr.Zero, ref data, 3, 500, out result) == IntPtr.Zero)
                throw new InvalidOperationException("TC navigation failed");
        } finally { buffer.Free(); }
    }
}
'@

function Require([bool]$Ok, [string]$Name) {
    if (-not $Ok) { throw $Name }
    Write-Host "PASS  $Name"
}
function Wait-For([scriptblock]$Probe, [string]$Name, [int]$Seconds = 8) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    do {
        $value = & $Probe
        if ($value -and ($value -isnot [IntPtr] -or $value -ne [IntPtr]::Zero)) { return $value }
        Start-Sleep -Milliseconds 80
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "等待超时：$Name"
}
function Activate([IntPtr]$Window) {
    [void](Wait-For {
        if ([TcTest]::GetForegroundWindow() -ne $Window) {
            [TcTest]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
            [void][TcTest]::SetForegroundWindow($Window)
        }
        [TcTest]::GetForegroundWindow() -eq $Window
    } '切换前台' 4)
    Start-Sleep -Milliseconds 250 # 留出一次前台核对周期，避免两次切换挤在同一轮。
    $actual = [TcTest]::GetForegroundWindow()
    if ($actual -ne $Window) { throw "前台切换后未保持目标窗口 $Window（前台 $actual）" }
}
function Folder-List([int]$After) {
    $line = Wait-For { @(Read-Log | Select-Object -Skip $After | Where-Object { $_ -match '\[弹出\]' }) | Select-Object -Last 1 } '目录浮层'
    if ($line -notmatch '\[弹出\] \d+ 项 \[(.*)\]，行高') { throw "目录列表格式异常：$line" }
    return @($Matches[1] -split ' \| ' | ForEach-Object { $_.TrimEnd('\') })
}
function Read-Filename([IntPtr]$Window) {
    $edit = [W]::FindFilename($Window, [W]::GetChildren($Window))
    if ($edit -ne [IntPtr]::Zero) { [W]::ReadText($edit) }
}
function Read-Log {
    if (Test-Path $logPath) { Get-Content -LiteralPath $logPath -Encoding UTF8 }
}
function Require-ExportTargets([int]$After, [string]$Action) {
    $exports = @(Read-Log | Select-Object -Skip $After | ForEach-Object {
        if ($_ -match '\[TC 标签导出\] hwnd=(0x[0-9A-F]+)$') { $Matches[1] }
    })
    $registered = '0x{0:X}' -f $tcWindow.ToInt64()
    $unregistered = '0x{0:X}' -f $otherWindow.ToInt64()
    Require (($exports -contains $registered) -and ($exports -notcontains $unregistered)) "$Action 只向已登记的测试窗口发送导出命令"
}
function Start-WithTestEnv([string]$Program, [string[]]$Arguments) {
    $savedTemp = $env:TEMP; $savedTmp = $env:TMP; $savedAppData = $env:LOCALAPPDATA
    try {
        $env:TEMP = $testTemp; $env:TMP = $testTemp; $env:LOCALAPPDATA = $appData
        if ($Program -eq 'powershell.exe') {
            Start-Process -FilePath $Program -ArgumentList $Arguments -WorkingDirectory $work -WindowStyle Hidden -PassThru
        } elseif ($Arguments) { Start-Process -FilePath $Program -ArgumentList $Arguments -WorkingDirectory $work -PassThru }
        else { Start-Process -FilePath $Program -WorkingDirectory $work -PassThru }
    } finally { $env:TEMP = $savedTemp; $env:TMP = $savedTmp; $env:LOCALAPPDATA = $savedAppData }
}
function Start-Tc([string]$Profile, [string[]]$Left, [string[]]$Right, [bool]$ExportTabs) {
    New-Item -ItemType Directory -Path $Profile | Out-Null
    $ini = Join-Path $Profile 'wincmd.ini'
    $ftp = Join-Path $Profile 'wcx_ftp.ini'
    $lines = @('[Configuration]', 'FirstTime=0', 'FirstTimeIconLib=0', 'Savepath=0', 'ActiveRight=0')
    foreach ($side in 'left','right') {
        $paths = $Left; if ($side -eq 'right') { $paths = $Right }
        $lines += "[$side]", "path=$($paths[0])\", "[${side}tabs]"
        # 第一个目录由 [left] / [right] 给出，额外标签从 tabs 节载入。
        for ($i = 1; $i -lt $paths.Count; $i++) {
            $lines += "$($i-1)_path=$($paths[$i])\", "$($i-1)_options=1|0|0|0|0|0|0|"
        }
        $lines += 'activetab=0'
    }
    Set-Content -LiteralPath $ini -Value $lines -Encoding Unicode
    if ($ExportTabs) {
        Set-Content -LiteralPath (Join-Path $Profile 'usercmd.ini') -Encoding Unicode -Value @(
            '[em_CtrlG_ExportTabs]', 'cmd=SAVETABS2', 'param="%|TEMP|\%A"'
        )
    }
    Start-WithTestEnv $TotalCommanderPath @('/N', "/I=`"$ini`"", "/F=`"$ftp`"")
}

$initialFg = [TcTest]::GetForegroundWindow()
$work = Join-Path $env:TEMP ('ctrlg-tc-test-' + [guid]::NewGuid().ToString('N'))
$testTemp = Join-Path $work 'temp'
$appData = Join-Path $work 'appdata'
$logPath = Join-Path $appData 'CtrlG\ctrlg.log'
$left = Join-Path $work 'left-active'
$right = Join-Path $work 'right-active'
$shared = Join-Path $work 'shared'
$rightTab = Join-Path $work '右栏 🐉'
$fallback = Join-Path $work 'fallback-active'
$fallbackTab = Join-Path $work 'fallback-tab'
$extraTabs = @(1..10 | ForEach-Object { Join-Path $work ('归档资料\目录 {0:D2}' -f $_) })
$archive = Join-Path $work 'virtual.zip'
$hostProc = $null; $ctrlg = $null; $tc = $null; $other = $null
$dialog = [IntPtr]::Zero; $tcWindow = [IntPtr]::Zero; $otherWindow = [IntPtr]::Zero
$exitCode = 0
try {
    New-Item -ItemType Directory -Path (@($testTemp,$appData,$left,$right,$shared,$rightTab,$fallback,$fallbackTab) + $extraTabs) | Out-Null
    Set-Content -LiteralPath (Join-Path $shared 'example.txt') -Value 'example'
    [IO.Compression.ZipFile]::CreateFromDirectory($shared, $archive)
    $docs = [Environment]::GetFolderPath('MyDocuments')
    $tc = Start-Tc (Join-Path $work 'export') (@($left,$shared,$docs) + $extraTabs) @($right,$shared,$rightTab) $true
    $tcWindow = Wait-For { [TcTest]::FindWindow($tc.Id, 'TTOTAL_CMD', '') } 'TC 导出测试窗口'
    $other = Start-Tc (Join-Path $work 'fallback') @($fallback,$fallbackTab) @($right) $false
    $otherWindow = Wait-For { [TcTest]::FindWindow($other.Id, 'TTOTAL_CMD', '') } 'TC 回退测试窗口'
    Require (([TcTest]::SidePath($tcWindow, 9) -ieq $left) -and ([TcTest]::Query($tcWindow, 1000).ToUInt32() -eq 1)) 'TC 左栏活动目录就绪'

    Activate $tcWindow
    $ctrlg = Start-WithTestEnv (Resolve-Path -LiteralPath $ExePath).Path @()
    [void](Wait-For { Read-Log | Where-Object { $_ -match '\[启动\]' } | Select-Object -First 1 } 'CtrlG 启动')
    Start-Sleep -Milliseconds 250 # 启动日志在前台钩子装好之前写入。
    $result = Join-Path $work 'dialog-result.txt'
    $hostProc = Start-WithTestEnv 'powershell.exe' @('-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', ('"' + (Join-Path $PSScriptRoot 'dialog_host.ps1') + '"'), '-Mode', 'save', '-Out', ('"' + $result + '"'))
    $dialog = Wait-For { [TcTest]::FindWindow($hostProc.Id, '#32770', 'CtrlG-TEST-SAVE') } '另存为对话框'
    Activate $dialog
    $items = @(Folder-List 0)
    Require ($items[0] -ieq $left) '最近获焦 TC 窗口的左栏活动目录置顶'
    Require (($items -icontains $docs.TrimEnd('\')) -and ($items -icontains $rightTab) -and ($items -icontains $right)) '列表显示两栏标签和 Unicode 后台目录，包含系统文档目录'
    Require (@($items -ieq $shared).Count -eq 1) '两栏重复目录只显示一次'
    Require (($items -icontains $fallback) -and ($items -inotcontains $fallbackTab)) '另一窗口缺少导出命令时提供当前栏目录'
    Require ((Read-Filename $dialog) -eq '报价.xlsx') '首次打开保留预填文件名'
    Require-ExportTargets 0 '首次打开时'

    $popup = Wait-For { [TcTest]::FindWindow($ctrlg.Id, 'CtrlGListWnd', '') } '目录浮层窗口'
    $popupLog = Read-Log | Where-Object { $_ -match '\[弹出\]' } | Select-Object -Last 1
    if ($popupLog -notmatch '，行高 (\d+)') { throw '读取浮层行高失败' }
    $rowHeight = [int]$Matches[1]
    $list = Get-DirectoryList $popup
    $pageSize = [W]::ListViewValue($list, 0x1028, 0) # LVM_GETCOUNTPERPAGE
    $topIndex = [W]::ListViewValue($list, 0x1027, 0) # LVM_GETTOPINDEX
    $chineseTabs = @($extraTabs | Where-Object { $items -icontains $_ })
    Require ($chineseTabs.Count -eq $extraTabs.Count) "TC 按系统代码页写出的中文目录全部进入候选（$($chineseTabs.Count)/$($extraTabs.Count)）"
    Require (($items.Count -gt 10) -and ([W]::ListViewValue($list, 0x1004, 0) -eq $items.Count) -and ($topIndex -eq 0) -and ($pageSize -ge 1) -and ($pageSize -le 10)) '长列表保留全部目录，首屏最多显示 10 项'
    $viewport = New-Object RECT
    Require (([W]::GetClientRect($list, [ref]$viewport)) -and ($viewport.B -eq $pageSize * $rowHeight)) '列表视口正好容纳完整行，无横向滚动条'

    $pointer = New-Object POINT
    $pointer.X = $rowHeight
    $pointer.Y = [int]($rowHeight / 2)
    if (-not [W]::ClientToScreen($list, [ref]$pointer)) { throw '读取列表位置失败' }
    [void][W]::SetCursorPos($pointer.X, $pointer.Y)
    $targetIndex = 10
    [void](Wait-For {
        $script:topIndex = [W]::ListViewValue($list, 0x1027, 0)
        if ($topIndex -gt 0 -and $targetIndex -ge $topIndex -and $targetIndex -lt ($topIndex + $pageSize)) { return $true }
        $wheel = if ($topIndex -gt $targetIndex) { 120 } else { -120 }
        [W]::mouse_event(0x0800, 0, 0, $wheel, [UIntPtr]::Zero)
    } '滚轮把第 11 项滚入视口' 4)
    Require ([W]::GetForegroundWindow() -eq $dialog) '滚动列表时对话框保持前台'

    $jumpTarget = $items[$targetIndex]
    $after = @(Read-Log).Count
    Click-DirectoryRow $list $targetIndex $rowHeight
    $items = @(Folder-List $after)
    $manual = Read-Log | Select-Object -Skip $after | Where-Object { $_ -match '\[成功\]' } | Select-Object -Last 1
    Require ($manual -and $manual.TrimEnd('\').EndsWith($jumpTarget, [StringComparison]::OrdinalIgnoreCase)) '点选第 11 项成功跳转并刷新列表'
    Require (([W]::GetForegroundWindow() -eq $dialog) -and ([W]::IsWindowVisible($dialog)) -and ((Read-Filename $dialog) -eq '报价.xlsx')) '滚动点选后对话框仍打开并保留文件名'
    Require ([W]::ListViewValue($list, 0x1027, 0) -eq $topIndex) '同一目录列表刷新后保留滚动位置'
    Require-ExportTargets $after '点选刷新时'

    $after = @(Read-Log).Count
    Activate $otherWindow
    Activate $dialog
    $items = @(Folder-List $after)
    $jump = @(Read-Log | Select-Object -Skip $after | Where-Object { $_ -match '\[自动成功\]' }) | Select-Object -Last 1
    Require (($items[0] -ieq $fallback) -and ($jump -and $jump.TrimEnd('\').EndsWith($fallback, [StringComparison]::OrdinalIgnoreCase))) '切到另一 TC 窗口后，当前目录置顶并成为切回时的跳转目标'

    $after = @(Read-Log).Count
    Activate $tcWindow
    [TcTest]::Command($tcWindow, 5303) # cm_RightActivateTab3
    [TcTest]::Command($tcWindow, 4002) # cm_FocusRight
    Require (([TcTest]::SidePath($tcWindow, 10) -ieq $rightTab) -and ([TcTest]::Query($tcWindow, 1000).ToUInt32() -eq 2)) 'TC 已切到右栏第三个标签'
    Activate $dialog
    $items = @(Folder-List $after)
    $jump = @(Read-Log | Select-Object -Skip $after | Where-Object { $_ -match '\[自动成功\]' }) | Select-Object -Last 1
    Require ($jump -and $jump.TrimEnd('\').EndsWith($rightTab, [StringComparison]::OrdinalIgnoreCase)) '切回另存为后自动跳到右栏活动标签'
    Require ($items[0] -ieq $rightTab) '右栏活动标签刷新后置顶'
    Require (([TcTest]::IsWindowVisible($dialog)) -and ((Read-Filename $dialog) -eq '报价.xlsx')) '自动跳转后对话框仍打开，文件名保留'

    $after = @(Read-Log).Count
    Activate $tcWindow
    [TcTest]::OpenRight($tcWindow, $archive)
    Require (([TcTest]::SidePath($tcWindow, 10) -ieq $archive) -and ([TcTest]::Query($tcWindow, 1000).ToUInt32() -eq 2)) 'TC 活动栏停在压缩包'
    Activate $dialog
    $items = @(Folder-List $after)
    $jumps = @(Read-Log | Select-Object -Skip $after | Where-Object { $_ -match '\[自动成功\]' })
    Require ($jumps.Count -eq 0) '虚拟活动位置没有触发自动跳转'
    Require (($items -inotcontains $archive) -and ($items -icontains $left) -and ($items -icontains $fallback)) '压缩包过滤，其他可用窗口与面板仍可选'
    Require ([TcTest]::IsWindowEnabled($tcWindow)) 'TC 查询没有触发压缩包错误对话框'
} catch {
    Write-Host "FAIL  $($_.Exception.Message)"
    Read-Log | Select-Object -Last 8 | Write-Host
    $exitCode = 1
} finally {
    foreach ($window in $dialog,$tcWindow,$otherWindow) {
        if ($window -ne [IntPtr]::Zero) { [void][TcTest]::PostMessageW($window, 0x10, [UIntPtr]::Zero, [IntPtr]::Zero) }
    }
    foreach ($proc in $hostProc,$tc,$other,$ctrlg) {
        if ($proc -and -not $proc.HasExited) {
            if ($proc -eq $ctrlg -or -not $proc.WaitForExit(2000)) { $proc.Kill(); $proc.WaitForExit() }
        }
    }
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
    if ([TcTest]::IsWindowVisible($initialFg)) { try { Activate $initialFg } catch { } }
}
if ($exitCode -eq 0) { Write-Host '==== Total Commander 验收：全部通过 ====' }
exit $exitCode
