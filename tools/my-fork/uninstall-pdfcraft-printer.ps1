# PdfCraft JA: 「PdfCraftに出力」プリンターを削除します（docs/my-fork/print-to-pdfcraft.md）。
#
# プリンターと出力先（ポート）と、印刷したときに PdfCraft JA を起動する予約タスクを削除します。
# フォルダと、その中の印刷した PDF は消しません。Windows の印刷の記録はオンのまま残します。
#
# 管理者として実行します。例（管理者の PowerShell で）:
#   powershell -ExecutionPolicy Bypass -File .\tools\my-fork\uninstall-pdfcraft-printer.ps1

param(
    # install-pdfcraft-printer.ps1 で指定したフォルダ
    [string]$Folder = 'C:\PdfCraftPrint',
    # プリンターの名前
    [string]$PrinterName = 'PdfCraftに出力'
)

$ErrorActionPreference = 'Stop'

$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
if (-not ([Security.Principal.WindowsPrincipal]$identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Host 'このスクリプトは管理者として実行してください。' -ForegroundColor Red
    exit 1
}

if (Get-Printer -Name $PrinterName -ErrorAction SilentlyContinue) {
    Remove-Printer -Name $PrinterName
    Write-Host "プリンター「$PrinterName」を削除しました。"
} else {
    Write-Host "プリンター「$PrinterName」はありません。"
}

$port = Join-Path $Folder 'incoming.pdf'
if (Get-PrinterPort -Name $port -ErrorAction SilentlyContinue) {
    try {
        Remove-PrinterPort -Name $port
    } catch {
        # 削除したばかりのプリンターがまだポートを使っていることがあるので、印刷の処理を再起動して、もう一度試します。
        Restart-Service -Name Spooler -Force
        Start-Sleep -Seconds 2
        Remove-PrinterPort -Name $port
    }
    Write-Host "ポートを削除しました: $port"
} else {
    Write-Host "ポートはありません: $port"
}

$TaskName = 'PdfCraftJA 印刷出力で起動'
if (Get-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue) {
    Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false
    Write-Host "予約タスク「$TaskName」を削除しました。"
} else {
    Write-Host "予約タスク「$TaskName」はありません。"
}

Write-Host ''
Write-Host "完了しました。フォルダ $Folder と、その中の PDF はそのまま残っています。不要なら手で削除してください。"
