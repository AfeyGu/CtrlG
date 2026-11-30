# CtrlG × Directory Opus 验收：Opus 当前目录进入列表 + 在 Opus 里换目录后切回对话框自动跳转
# 用法：powershell -NoProfile -ExecutionPolicy Bypass -File tests\opus_acceptance.ps1 [-ExePath <ctrlg.exe>]
# 退出码：0 通过 / 1 失败 / 2 跳过（Opus 未运行）
# 纪律：只改本脚本自己记下的那个 Opus 源标签，结束时 Go 回原路径；只杀自己启动的进程。
param([string]$ExePath = (Join-Path $PSScriptRoot '..\target\release\ctrlg.exe'))
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class O {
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
    while ([O]::GetForegroundWindow() -ne $h -and (Get-Date) -lt $deadline) {
        [O]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 20
        [void][O]::SetForegroundWindow($h)
        Start-Sleep -Milliseconds 150
    }
    return ([O]::GetForegroundWindow() -eq $h)
}
function Find-Window([string]$Class, [string]$Title = '', [uint32]$OwnerPid = 0) {
    $script:found = [IntPtr]::Zero
    [void][O]::EnumWindows({ param($h, $l)
        if (-not [O]::IsWindowVisible($h)) { return $true }
        if ([O]::Class($h) -ne $Class) { return $true }
        if ($Title -ne '' -and [O]::Title($h) -ne $Title) { return $true }
        if ($OwnerPid -ne 0) { [uint32]$owner = 0; [void][O]::GetWindowThreadProcessId($h, [ref]$owner); if ($owner -ne $OwnerPid) { return $true } }
        $script:found = $h; return $false }, [IntPtr]::Zero)
    return $script:found
}

$script:fails = 0
$key = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\dopus.exe'
if (-not (Test-Path $key)) { Write-Host 'SKIP 本机未安装 Directory Opus'; exit 2 }
$dopusRt = Join-Path (Split-Path (Get-ItemProperty $key).'(default)') 'dopusrt.exe'
$lister = Find-Window 'dopus.lister'
if ($lister -eq [IntPtr]::Zero -or -not (Test-Path $dopusRt)) { Write-Host 'SKIP Directory Opus 未运行'; exit 2 }

# 每轮独立目录：Opus 发现自己所在的目录被删会退回父目录，不能删了再建同名目录。
$work = Join-Path $env:TEMP ('ctrlg-opus-test-' + [guid]::NewGuid().ToString('N'))
$dirA = Join-Path $work 'a'; $dirB = Join-Path $work 'b'; $appData = Join-Path $work 'appdata'
New-Item -ItemType Directory -Force -Path $dirA, $dirB, $appData | Out-Null
$outXml = Join-Path $work 'paths.xml'
$resultFile = Join-Path $work 'host_result.txt'
function Read-OpusPaths {
    Remove-Item $outXml -ErrorAction SilentlyContinue
    & $dopusRt /info "`"$outXml`",paths" | Out-Null
    if (-not (Test-Path $outXml)) { return @() }
    $root = [xml](Get-Content $outXml -Raw -Encoding UTF8)
    foreach ($el in $root.results.path) {
        # 路径是元素文本（不是 path 属性），必须显式取 #text
        [pscustomobject]@{ lister = $el.lister; side = $el.side; tab_state = $el.tab_state; active_tab = $el.active_tab; path = $el.'#text' }
    }
}
function Opus-Go([string]$Path) { & $dopusRt /acmd Go "`"$Path`"" | Out-Null; Start-Sleep -Milliseconds 250 }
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

$source = @(Read-OpusPaths | Where-Object { $_.tab_state -eq '1' })[0]
if ($null -eq $source) { Write-Host 'SKIP 未读到 Opus 当前源目录'; exit 2 }
$original = $source.path
$listerHwnd = [IntPtr][long][Convert]::ToInt64($source.lister.Substring(2), 16)
$initialFg = [O]::GetForegroundWindow()
$ctrlg = $null; $hostProc = $null
try {
    Opus-Go $dirA
    $now = @(Read-OpusPaths | Where-Object { $_.tab_state -eq '1' })
    Check 'Opus 源标签已切到 A' ($now.Count -eq 1 -and $now[0].path -ieq $dirA) ("now=" + ($now | ForEach-Object { $_.path }))
    # 列表首项按「最近获焦的文件管理器窗口」定。本机同时开着 Arke 等其他源时，
    # 不把 Opus 切到前台就断言首项是 Opus 会偶发失败——先切过去，让 MRU 指向它。
    Check '切到 Opus 窗口（决定列表首项）' (Activate $listerHwnd)
    $savedAppData = $env:LOCALAPPDATA
    $env:LOCALAPPDATA = $appData
    try { $ctrlg = Start-Process -FilePath $ExePath -PassThru }
    finally { $env:LOCALAPPDATA = $savedAppData }
    Start-Sleep -Milliseconds 800

    $hostProc = Start-Process powershell -ArgumentList '-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'dialog_host.ps1'), '-Mode', 'save', '-Out', $resultFile -PassThru -WindowStyle Hidden
    $dialog = [IntPtr]::Zero
    $deadline = (Get-Date).AddSeconds(15)
    while ((Get-Date) -lt $deadline -and $dialog -eq [IntPtr]::Zero) {
        $dialog = Find-Window '#32770' 'CtrlG-TEST-SAVE' ([uint32]$hostProc.Id)
        if ($dialog -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 200 }
    }
    Check '另存为对话框已出现' ($dialog -ne [IntPtr]::Zero) "pid=$($hostProc.Id)"
    if ($dialog -eq [IntPtr]::Zero) { throw '对话框未出现，后续断言跳过' }

    Check '对话框已在前台' (Activate $dialog)
    $line = Wait-Log '\[弹出\]' 8
    Check 'Opus 当前目录进入候选列表' ($line -match [regex]::Escape($dirA)) $line
    Check '列表首项就是 Opus 当前目录' ($line -match ('\[弹出\] \d+ 项 \[' + [regex]::Escape($dirA))) $line

    # 在 Opus 里把同一个源标签换到 B，再切回对话框：应自动跳到 B
    Check '切到 Opus 窗口' (Activate $listerHwnd)
    Opus-Go $dirB
    $now = @(Read-OpusPaths | Where-Object { $_.tab_state -eq '1' })
    Check 'Opus 源标签已切到 B' ($now.Count -eq 1 -and $now[0].path -ieq $dirB) ("now=" + ($now | ForEach-Object { $_.path }))
    Check '切回对话框' (Activate $dialog)
    $line = Wait-Log '\[自动成功\].*' 8
    Check '自动跳转到 Opus 新目录' ($line -match [regex]::Escape($dirB)) $line
    Check '跳转后对话框仍打开' ([O]::IsWindow($dialog) -and [O]::IsWindowVisible($dialog))
} catch {
    Check "脚本异常：$($_.Exception.Message)" $false
} finally {
    if ($dialog -ne $null -and $dialog -ne [IntPtr]::Zero -and [O]::IsWindow($dialog)) { [void][O]::PostMessageW($dialog, 0x10, [UIntPtr]::Zero, [IntPtr]::Zero) }
    if ($hostProc) { try { $hostProc.WaitForExit(3000) | Out-Null } catch { }; if (-not $hostProc.HasExited) { $hostProc.Kill() } }
    if ($ctrlg) { try { $ctrlg.Kill() } catch { } }
    Opus-Go $original
    # 先离开本轮目录再清理（同目录被删会让 Opus 退回父目录）
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    if ($initialFg -ne [IntPtr]::Zero -and [O]::IsWindow($initialFg)) { [void](Activate $initialFg) }
}
if ($script:fails -gt 0) { Write-Host "==== Opus 验收：$($script:fails) 项失败 ===="; exit 1 }
Write-Host '==== Opus 验收：全部通过 ===='
exit 0
