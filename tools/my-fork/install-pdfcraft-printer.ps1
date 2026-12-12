# PdfCraft JA: 「PdfCraftに出力」プリンターを追加します（docs/my-fork/print-to-pdfcraft.md）。
#
# Windows 標準の「Microsoft Print To PDF」ドライバーを使い、出力先（ポート）を
# <フォルダ>\incoming.pdf にしたプリンターを作ります。印刷すると PDF がそのファイルに書かれ、
# 起動中の PdfCraft JA がそれを「出力」フォルダに移して開きます。
#
# 管理者として 1 回だけ実行します。例（管理者の PowerShell で）:
#   powershell -ExecutionPolicy Bypass -File .\tools\my-fork\install-pdfcraft-printer.ps1
# もう一度実行しても問題ありません（あるものはそのまま使い、設定を直します）。

param(
    # 印刷した PDF を受け取るフォルダ。PdfCraft JA の環境設定のフォルダと同じにします。
    [string]$Folder = 'C:\PdfCraftPrint',
    # プリンターの名前
    [string]$PrinterName = 'PdfCraftに出力'
)

$ErrorActionPreference = 'Stop'
$Driver = 'Microsoft Print To PDF'

# 管理者として実行されているか
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
if (-not ([Security.Principal.WindowsPrincipal]$identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Host 'このスクリプトは管理者として実行してください。' -ForegroundColor Red
    Write-Host '（スタートメニューで PowerShell を右クリック →「管理者として実行」）'
    exit 1
}

# ドライバーがあるか（Windows の機能「Microsoft Print to PDF」）
if (-not (Get-PrinterDriver -Name $Driver -ErrorAction SilentlyContinue)) {
    Write-Host "ドライバー「$Driver」が見つかりません。" -ForegroundColor Red
    Write-Host '「Windows の機能の有効化または無効化」で「Microsoft Print to PDF」をオンにしてから、もう一度実行してください。'
    exit 1
}

# 受け取り用のフォルダと、開いた PDF を置く「出力」フォルダ
$output = Join-Path $Folder '出力'
New-Item -ItemType Directory -Force -Path $Folder | Out-Null
New-Item -ItemType Directory -Force -Path $output | Out-Null
Write-Host "フォルダ: $Folder"

# 印刷の処理（スプーラー）と PdfCraft JA が書き込み・移動できるよう、Users に変更の権限を付けます。
# Users はどの言語の Windows でも同じ SID（S-1-5-32-545）で指定します。
& icacls.exe $Folder /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null
if ($LASTEXITCODE -ne 0) {
    Write-Host 'フォルダの権限を設定できませんでした。' -ForegroundColor Red
    exit 1
}

# 出力先（ポート）: incoming.pdf というファイル
$port = Join-Path $Folder 'incoming.pdf'
if (-not (Get-PrinterPort -Name $port -ErrorAction SilentlyContinue)) {
    Add-PrinterPort -Name $port
    Write-Host "ポートを追加しました: $port"
} else {
    Write-Host "ポートはすでにあります: $port"
}

# プリンター
$printer = Get-Printer -Name $PrinterName -ErrorAction SilentlyContinue
if ($printer) {
    Set-Printer -Name $PrinterName -DriverName $Driver -PortName $port
    Write-Host "プリンター「$PrinterName」の設定を直しました。"
} else {
    Add-Printer -Name $PrinterName -DriverName $Driver -PortName $port
    Write-Host "プリンター「$PrinterName」を追加しました。"
}

Write-Host ''
Write-Host '完了しました。印刷のときにプリンター「' -NoNewline
Write-Host $PrinterName -NoNewline -ForegroundColor Green
Write-Host '」を選ぶと、PdfCraft JA で開きます。'
Write-Host "開いた PDF は $output に保存されます。"
