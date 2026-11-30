# CtrlG 一键验证：编译、单测、三模式对话框与文件管理器验收
# 用法：powershell -NoProfile -ExecutionPolicy Bypass -File tools\verify.ps1 [-Exe <ctrlg.exe>]
# 踩坑问题全部固化为用例（对照表见 .agents/notes/2026-11-27-mvp开发踩坑与裁决.md 第 12 节）：
#   单测：CLSID 激活 / Shell 项 QI IWebBrowserApp / 已知文件夹显示名反查 / 地址解析
#   验收：save(另存为主链路) / open(控件树重建) / savekf(已知文件夹) +
#         浮层保留·对话框前台·原地再点·Esc 两段（全模式附加断言）+
#         Opus（源目录与切回跳转）和 Total Commander（双栏标签、排序、回退）和 Arke（标签目录、切回跳转）
param([string]$Exe = '')
# 不用 $ErrorActionPreference='Stop'：cargo 的编译进度走 stderr，会被 PS 包装成 ErrorRecord
# 导致脚本静默终止；一律以 $LASTEXITCODE 判定成败。
$ErrorActionPreference = 'Continue'
Set-Location (Join-Path $PSScriptRoot '..')

Write-Host '==== 1/3 cargo build --release ====' -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { Write-Host 'BUILD FAIL' -ForegroundColor Red; exit 1 }

Write-Host '==== 2/3 cargo test --release（单测）====' -ForegroundColor Cyan
cargo test --release 2>&1 | Select-String -Pattern 'running|test result|skip|FAILED'
if ($LASTEXITCODE -ne 0) { Write-Host 'UNIT TEST FAIL' -ForegroundColor Red; exit 1 }

Write-Host '==== 3/3 对话框与文件管理器验收（期间会短暂弹出窗口）====' -ForegroundColor Cyan
if (-not $Exe) { $Exe = (Resolve-Path 'target\release\ctrlg.exe').Path }
$fails = 0
foreach ($m in 'save', 'open', 'savekf') {
    Write-Host "-- acceptance -Mode $m"
    powershell -NoProfile -ExecutionPolicy Bypass -File tests\acceptance_test.ps1 -Mode $m -ExePath $Exe
    if ($LASTEXITCODE -ne 0) { $fails++ }
}
Write-Host '-- acceptance Opus（Directory Opus 源）'
powershell -NoProfile -ExecutionPolicy Bypass -File tests\opus_acceptance.ps1 -ExePath $Exe
if ($LASTEXITCODE -eq 2) { Write-Host 'NOTE  Opus 验收跳过（未安装或未运行）' -ForegroundColor Yellow }
elseif ($LASTEXITCODE -ne 0) { $fails++ }
Write-Host '-- acceptance Total Commander'
powershell -NoProfile -ExecutionPolicy Bypass -File tests\total_commander_acceptance.ps1 -ExePath $Exe
if ($LASTEXITCODE -eq 2) { Write-Host 'NOTE  Total Commander 验收跳过（未找到程序）' -ForegroundColor Yellow }
elseif ($LASTEXITCODE -ne 0) { $fails++ }
Write-Host '-- acceptance Arke（Arke 源）'
powershell -NoProfile -ExecutionPolicy Bypass -File tests\arke_acceptance.ps1 -ExePath $Exe
if ($LASTEXITCODE -eq 2) { Write-Host 'NOTE  Arke 验收跳过（未运行）' -ForegroundColor Yellow }
elseif ($LASTEXITCODE -ne 0) { $fails++ }
if ($fails -gt 0) {
    Write-Host "==== 验证失败：$fails 个模式未通过 ====" -ForegroundColor Red
    exit 1
}
Write-Host '==== 编译、单测和已运行的验收全部通过 ====' -ForegroundColor Green
exit 0
