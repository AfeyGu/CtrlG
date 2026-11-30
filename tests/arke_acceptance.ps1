# CtrlG × Arke 验收：Arke 当前目录进入列表 + 在 Arke 里换目录后切回对话框自动跳转
# 用法：powershell -NoProfile -ExecutionPolicy Bypass -File tests\arke_acceptance.ps1 [-ExePath <ctrlg.exe>] [-ArkePath <arke.exe>]
# 退出码：0 通过 / 1 失败 / 2 跳过（Arke 未运行）
# 纪律：用 open(new_tab) 开一个测试专属标签，全程只动它，结束时只关掉自己开的那个。
#       不动用户原有标签与位置——Arke 的 run(close_tab) 关的是当前活动标签，绝不能拿来收尾。
param(
    [string]$ExePath = (Join-Path $PSScriptRoot '..\target\release\ctrlg.exe'),
    [string]$ArkePath = ''
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
. (Join-Path $PSScriptRoot 'win32_helpers.ps1')
[void][W]::SetProcessDPIAware()
Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class A {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, StringBuilder sb, int max);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, StringBuilder sb, int max);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, UIntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  public static string Class(IntPtr h){ var sb=new StringBuilder(256); GetClassNameW(h,sb,256); return sb.ToString(); }
  public static string Title(IntPtr h){ var sb=new StringBuilder(512); GetWindowTextW(h,sb,512); return sb.ToString(); }
}
"@

function Check([string]$name, [bool]$ok, [string]$detail = '') {
    $verdict = 'FAIL'; if ($ok) { $verdict = 'PASS' }
    $line = "$verdict  $name"
    if ($detail) { $line = "$line  [$detail]" }
    Write-Host $line
    if (-not $ok) { $script:fails++ }
}
# 假 Alt 松开骗过前台锁：非交互运行时系统默认拒绝程序化抢前台
function Activate([IntPtr]$h) {
    $deadline = (Get-Date).AddSeconds(4)
    while ([A]::GetForegroundWindow() -ne $h -and (Get-Date) -lt $deadline) {
        [A]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 20
        [void][A]::SetForegroundWindow($h)
        Start-Sleep -Milliseconds 150
    }
    return ([A]::GetForegroundWindow() -eq $h)
}
function Find-Window([string]$Class, [string]$Title = '', [uint32]$OwnerPid = 0) {
    $script:found = [IntPtr]::Zero
    [void][A]::EnumWindows({ param($h, $l)
        if (-not [A]::IsWindowVisible($h)) { return $true }
        if ([A]::Class($h) -ne $Class) { return $true }
        if ($Title -ne '' -and [A]::Title($h) -ne $Title) { return $true }
        if ($OwnerPid -ne 0) { [uint32]$owner = 0; [void][A]::GetWindowThreadProcessId($h, [ref]$owner); if ($owner -ne $OwnerPid) { return $true } }
        $script:found = $h; return $false }, [IntPtr]::Zero)
    return $script:found
}
function Send-Arke([string]$Request) {
    # 走文件重定向而不是 PS 管道：Windows PowerShell 5.1 传给程序的参数会掉引号，
    # 管道编码也不是 UTF-8（$OutputEncoding 默认 ASCII），直接管道会得到空应答或改坏的路径。
    $work = Join-Path $env:TEMP ('ctrlg-arke-api-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $work | Out-Null
    try {
        $inFile = Join-Path $work 'request.json'
        $outFile = Join-Path $work 'reply.json'
        [IO.File]::WriteAllText($inFile, $Request, (New-Object Text.UTF8Encoding $false))
        Start-Process -FilePath $script:arke -ArgumentList '--api', '-' -NoNewWindow -Wait -RedirectStandardInput $inFile -RedirectStandardOutput $outFile | Out-Null
        return [IO.File]::ReadAllText($outFile, [Text.Encoding]::UTF8).Trim()
    } finally {
        Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    }
}
function Get-ArkeState {
    return (Send-Arke '{"v":1,"cmd":"state","selection":false}') | ConvertFrom-Json
}
# Arke 原样保留传入路径的分隔符（以正斜杠传入，state 里回来的就是正斜杠），比较前一律归一。
function Normalize-Path([string]$Path) {
    if ($null -eq $Path) { return '' }
    $Path.Replace('/', '\').TrimEnd('\')
}
# 最近使用的那个窗口里，激活标签的活动窗格位置（切回自动跳转取的就是这一条）
function Get-ArkeActiveLocation {
    $state = Get-ArkeState
    foreach ($w in $state.windows) {
        if (-not $w.active) { continue }
        foreach ($t in $w.tabs) {
            if (-not $t.active) { continue }
            foreach ($p in $t.panes) { if ($p.active) { return $p.location } }
        }
    }
    return $null
}
# 每个标签一个键（窗口 + 该标签各窗格目录），用来识别「脚本自己开的那个标签」
function Get-ArkeTabKeys {
    $state = Get-ArkeState
    foreach ($w in $state.windows) {
        foreach ($t in $w.tabs) {
            $paths = @($t.panes | Where-Object { $_.location.kind -eq 'folder' } | ForEach-Object { Normalize-Path $_.location.path })
            $key = ($paths -join ';')
            if ($key) { "$($w.hwnd)|$key" }
        }
    }
}
function Wait-ArkeActive([string]$Path, [int]$Seconds) {
    $want = Normalize-Path $Path
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        $location = Get-ArkeActiveLocation
        if ($location -and $location.kind -eq 'folder' -and (Normalize-Path $location.path) -ieq $want) { return $true }
        Start-Sleep -Milliseconds 150
    }
    return $false
}
function Open-Arke([string]$Path, [bool]$NewTab = $false) {
    # ConvertTo-Json 会把反斜杠转义好，正是 Arke 要的 JSON 文本。
    $request = @{ v = 1; cmd = 'open'; path = $Path; new_tab = $NewTab } | ConvertTo-Json -Compress
    $reply = Send-Arke $request | ConvertFrom-Json
    if (-not $reply.ok) { throw "Arke 拒绝打开 $Path：$($reply | ConvertTo-Json -Compress)" }
    return (Wait-ArkeActive $Path 8)
}
# 关掉指向 $Path 的那个标签。close_tab 只作用于当前活动标签，所以先确认前台那个就是它。
function Close-ArkeTab([string]$Path) {
    $want = Normalize-Path $Path
    if (-not (Wait-ArkeActive $Path 5)) { return $false }
    if (-not (Activate $script:arkeWindow)) { return $false }
    $reply = (Send-Arke '{"v":1,"cmd":"run","id":"close_tab"}') | ConvertFrom-Json
    if (-not $reply.ok) { throw "Arke 拒绝关闭标签：$($reply | ConvertTo-Json -Compress)" }
    $deadline = (Get-Date).AddSeconds(5)
    while ((Get-Date) -lt $deadline) {
        if (-not (@(Get-ArkeTabKeys) | Where-Object { $_ -like "*|$want" })) { return $true }
        Start-Sleep -Milliseconds 150
    }
    return $false
}
function Read-Address([IntPtr]$Hwnd) {
    try {
        $root = [System.Windows.Automation.AutomationElement]::FromHandle($Hwnd)
        $cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ClassNameProperty, 'ToolbarWindow32')
        foreach ($b in $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $cond)) {
            $name = $b.Current.Name
            if ($name -match '^地址[:：]\s*(.+)$') { return $Matches[1] }
            if ($name -match '^Address[:：]\s*(.+)$') { return $Matches[1] }
        }
        return $null
    } catch { return $null }
}
function Wait-Address([IntPtr]$Hwnd, [string]$Path, [int]$Seconds) {
    $want = Normalize-Path $Path
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        $address = Read-Address $Hwnd
        if ($address -and (Normalize-Path $address) -ieq $want) { return $true }
        Start-Sleep -Milliseconds 200
    }
    return $false
}
# 文件名框：用 win32_helpers 里按控件链定位的那套规则（Edit 0x480 / ComboBox 0x47c /
# Edit 1001 在 ComboBox 下），不要用「随便找一个非空 Edit」——对话框里的搜索框也会命中。
function Read-Filename([IntPtr]$Dialog) {
    $edit = [W]::FindFilename($Dialog, [W]::GetChildren($Dialog))
    if ($edit -ne [IntPtr]::Zero) { return [W]::ReadText($edit) }
    return $null
}
function Log-Lines {
    $p = Join-Path $appData 'CtrlG\ctrlg.log'
    if (-not (Test-Path $p)) { return @() }
    return @(Get-Content $p -Encoding UTF8 -ErrorAction SilentlyContinue)
}
function Wait-Log([string]$Pattern, [int]$Seconds) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        $hit = @(Log-Lines | Where-Object { $_ -match $Pattern })
        if ($hit.Count -gt 0) { return $hit[-1] }
        Start-Sleep -Milliseconds 200
    }
    return ''
}

$script:fails = 0
$arkeWindow = Find-Window 'ArkeWindow'
if ($arkeWindow -eq [IntPtr]::Zero) { Write-Host 'SKIP Arke 未运行'; exit 2 }
$script:arkeWindow = $arkeWindow
[uint32]$arkePid = 0
[void][A]::GetWindowThreadProcessId($arkeWindow, [ref]$arkePid)
if (-not $ArkePath) { $ArkePath = (Get-Process -Id $arkePid -ErrorAction SilentlyContinue).Path }
if (-not $ArkePath -or -not (Test-Path -LiteralPath $ArkePath -PathType Leaf)) { Write-Host 'SKIP 读不到 Arke 程序路径'; exit 2 }
$script:arke = $ArkePath

$work = Join-Path $env:TEMP ('ctrlg-arke-test-' + [guid]::NewGuid().ToString('N'))
$dirA = Join-Path $work 'a'; $dirB = Join-Path $work 'b'; $appData = Join-Path $work 'appdata'
New-Item -ItemType Directory -Force -Path $dirA, $dirB, $appData | Out-Null
$resultFile = Join-Path $work 'host_result.txt'
$initialFg = [A]::GetForegroundWindow()
$before = @(Get-ArkeTabKeys)
$ctrlg = $null; $hostProc = $null; $dialog = [IntPtr]::Zero
try {
    Check '已开测试专属标签并切到 A' (Open-Arke $dirA $true) "A=$dirA"
    # Arke 报告的每个文件夹窗格都应进列表：这条覆盖「每个标签的两个窗格都收」。
    $panePaths = @(Get-ArkeState | ForEach-Object { $_.windows } | ForEach-Object { $_.tabs } |
        ForEach-Object { $_.panes } | Where-Object { $_.location.kind -eq 'folder' } |
        ForEach-Object { Normalize-Path $_.location.path } | Select-Object -Unique)

    $savedAppData = $env:LOCALAPPDATA
    $env:LOCALAPPDATA = $appData
    try { $ctrlg = Start-Process -FilePath $ExePath -PassThru }
    finally { $env:LOCALAPPDATA = $savedAppData }
    Start-Sleep -Milliseconds 800

    $hostProc = Start-Process powershell -ArgumentList '-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'dialog_host.ps1'), '-Mode', 'save', '-Out', $resultFile -PassThru -WindowStyle Hidden
    $deadline = (Get-Date).AddSeconds(15)
    while ((Get-Date) -lt $deadline -and $dialog -eq [IntPtr]::Zero) {
        $dialog = Find-Window '#32770' 'CtrlG-TEST-SAVE' ([uint32]$hostProc.Id)
        if ($dialog -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 200 }
    }
    Check '另存为对话框已出现' ($dialog -ne [IntPtr]::Zero) "pid=$($hostProc.Id)"
    if ($dialog -eq [IntPtr]::Zero) { throw '对话框未出现，后续断言跳过' }

    Check '对话框已在前台' (Activate $dialog)
    Check '对话框预填文件名是 报价.xlsx' ((Read-Filename $dialog) -eq '报价.xlsx') (Read-Filename $dialog)
    $line = Wait-Log '\[弹出\]' 8
    Check 'Arke 当前目录进入候选列表' ($line -match [regex]::Escape($dirA)) $line
    Check '列表首项就是 Arke 当前目录' ($line -match ('\[弹出\] \d+ 项 \[' + [regex]::Escape($dirA))) $line
    $missing = @($panePaths | Where-Object { $line -notmatch [regex]::Escape($_) })
    Check 'Arke 报告的每个文件夹窗格都进入列表' ($missing.Count -eq 0 -and $panePaths.Count -gt 0) (($missing -join ' | ') + " 共 $($panePaths.Count) 个窗格")

    # 在 Arke 里换到 B，再切回对话框：应自动跳到 B
    Check '切到 Arke 窗口' (Activate $arkeWindow)
    Check 'Arke 测试标签已切到 B' (Open-Arke $dirB) "B=$dirB"
    Check '切回对话框' (Activate $dialog)
    $line = Wait-Log '\[自动成功\].*' 8
    Check '自动跳转到 Arke 新目录' ($line -match [regex]::Escape($dirB)) $line
    Check '跳转后对话框仍打开' ([A]::IsWindow($dialog) -and [A]::IsWindowVisible($dialog))
    Check '跳转后地址栏落在 B' (Wait-Address $dialog $dirB 6) (Read-Address $dialog)
    Check '跳转后预填文件名保留' ((Read-Filename $dialog) -eq '报价.xlsx') (Read-Filename $dialog)
} catch {
    Check "脚本异常：$($_.Exception.Message)" $false
} finally {
    if ($dialog -ne [IntPtr]::Zero -and [A]::IsWindow($dialog)) { [void][A]::PostMessageW($dialog, 0x10, [UIntPtr]::Zero, [IntPtr]::Zero) }
    if ($hostProc) { try { $hostProc.WaitForExit(3000) | Out-Null } catch { }; if (-not $hostProc.HasExited) { $hostProc.Kill() } }
    if ($ctrlg) { try { $ctrlg.Kill() } catch { } }
    # 只关本轮自己开的那个标签，且必须在它确实是活动标签时才动手。
    $opened = @(Get-ArkeTabKeys | Where-Object { $before -notcontains $_ })
    if ($opened.Count -gt 0) {
        try {
            if (-not (Close-ArkeTab $dirB) -and -not (Close-ArkeTab $dirA)) {
                Write-Host "NOTE  测试标签未能关闭，请手工关掉指向 $dirA 或 $dirB 的标签"
            }
        } catch { Write-Host "NOTE  关闭测试标签失败：$($_.Exception.Message)" }
    }
    $left = @(Get-ArkeTabKeys | Where-Object { $before -notcontains $_ })
    if ($left.Count -gt 0) { Write-Host "NOTE  仍留有测试标签：$($left -join ' | ')" }
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    if ($initialFg -ne [IntPtr]::Zero -and [A]::IsWindow($initialFg)) { [void](Activate $initialFg) }
}
if ($script:fails -gt 0) { Write-Host "==== Arke 验收：$($script:fails) 项失败 ===="; exit 1 }
Write-Host '==== Arke 验收：全部通过 ===='
exit 0
