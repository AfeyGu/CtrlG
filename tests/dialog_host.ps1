# CtrlG 验收测试 — 对话框宿主（独立 STA 进程）
# 弹出真实 WinForms Save/OpenFileDialog（新式 IFileDialog），阻塞至用户/脚本关闭，
# 结果写入 host_result.txt：Mode=<open|save>;ShowDialog=<DialogResult>;FileName=<最终文件名>
param(
    [ValidateSet('open', 'save', 'savekf')][string]$Mode = 'save',
    [string]$Out = ''
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
if ($Out -eq '') { $Out = Join-Path $env:TEMP 'ctrlg-mvptest\host_result.txt' }
$scratch = Join-Path $env:TEMP 'ctrlg-mvptest\scratch'
New-Item -ItemType Directory -Force -Path $scratch | Out-Null

if ($Mode -eq 'savekf') {
    # 已知文件夹场景：对话框初始停在「文档」，地址栏只显示本地化名（Win11 行为）
    $d = New-Object System.Windows.Forms.SaveFileDialog
    $d.Title = 'CtrlG-TEST-KF'
    $d.FileName = '报价.xlsx'
    $d.InitialDirectory = [Environment]::GetFolderPath('MyDocuments')
} elseif ($Mode -eq 'save') {
    $d = New-Object System.Windows.Forms.SaveFileDialog
    $d.Title = 'CtrlG-TEST-SAVE'
    $d.FileName = '报价.xlsx'
    $d.InitialDirectory = $scratch
} else {
    $d = New-Object System.Windows.Forms.OpenFileDialog
    $d.Title = 'CtrlG-TEST-OPEN'
    $d.InitialDirectory = $scratch
}
$r = $d.ShowDialog()
Set-Content -Path $Out -Value ("Mode=$Mode;ShowDialog=$r;FileName=$($d.FileName)") -Encoding UTF8
