# PdfCraft JA: 「PdfCraftに出力」プリンターを追加します（docs/my-fork/print-to-pdfcraft.md）。
#
# Windows 標準の「Microsoft Print To PDF」ドライバーを使い、出力先（ポート）を
# <フォルダ>\incoming.pdf にしたプリンターを作ります。印刷すると PDF がそのファイルに書かれ、
# PdfCraft JA がそれを新しいタブで開きます（保存はせずに開くのが標準。環境設定で「出力」フォルダに
# 保存してから開くようにもできます）。
#
# あわせて、印刷が終わったときに PdfCraft JA が起動していなければ起動する予約タスクを登録します
# （Windows の印刷の記録をオンにし、その記録をきっかけに動きます）。要らなければ -NoAutoStart を付けます。
#
# 管理者として 1 回だけ実行します。例（管理者の PowerShell で）:
#   powershell -ExecutionPolicy Bypass -File .\install-pdfcraft-printer.ps1 -AppPath 'C:\…\pdfcraftJA.exe'
# -AppPath を省くと、このスクリプトと同じフォルダの pdfcraftJA.exe を使います（なければ聞きます）。
# もう一度実行しても問題ありません（あるものはそのまま使い、設定を直します）。

param(
    # 印刷した PDF を受け取るフォルダ。PdfCraft JA の環境設定のフォルダと同じにします。
    [string]$Folder = 'C:\PdfCraftPrint',
    # プリンターの名前
    [string]$PrinterName = 'PdfCraftに出力',
    # 自動で起動する PdfCraft JA（pdfcraftJA.exe）の場所
    [string]$AppPath = '',
    # 印刷したときに PdfCraft JA を自動で起動しない
    [switch]$NoAutoStart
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

# 受け取り用のフォルダと、保存してから開くときに PDF を置く「出力」フォルダ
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

# 印刷が終わったときに PdfCraft JA を起動する予約タスク
$TaskName = 'PdfCraftJA 印刷出力で起動'
if ($NoAutoStart) {
    Write-Host '自動起動は設定しませんでした（-NoAutoStart）。'
} else {
    if (-not $AppPath) {
        $AppPath = Join-Path $PSScriptRoot 'pdfcraftJA.exe'
        if (-not (Test-Path -LiteralPath $AppPath -PathType Leaf)) {
            $AppPath = (Read-Host 'pdfcraftJA.exe の場所を入力してください（例 C:\Tools\pdfcraftJA.exe）').Trim('"', ' ')
        }
    }
    if (-not (Test-Path -LiteralPath $AppPath -PathType Leaf)) {
        Write-Host "pdfcraftJA.exe が見つかりません: $AppPath" -ForegroundColor Red
        Write-Host 'プリンターは追加できています。自動起動は、-AppPath に場所を指定してもう一度実行すると設定できます。'
        exit 1
    }
    $AppPath = (Resolve-Path -LiteralPath $AppPath).Path
    $appDir = Split-Path -Parent $AppPath
    $appName = [IO.Path]::GetFileNameWithoutExtension($AppPath)

    # Windows の印刷の記録（PrintService/Operational）をオンにします。印刷が終わると記録 307 が書かれます。
    & wevtutil.exe sl 'Microsoft-Windows-PrintService/Operational' /e:true
    if ($LASTEXITCODE -ne 0) {
        Write-Host '印刷の記録をオンにできませんでした。' -ForegroundColor Red
        exit 1
    }

    # 記録 307 のたびに動き、受け取り用ファイルがあって PdfCraft JA が起動していなければ起動します。
    # ほかのプリンターの印刷でも動きますが、そのときは受け取り用ファイルがないので何もしません。
    $q = { param($s) "'" + $s.Replace("'", "''") + "'" }
    $check = "if ((Test-Path -LiteralPath $(& $q $port)) -and -not (Get-Process -Name $(& $q $appName) -ErrorAction SilentlyContinue)) " +
        "{ Start-Process -FilePath $(& $q $AppPath) -WorkingDirectory $(& $q $appDir) }"
    $action = New-ScheduledTaskAction -Execute 'powershell.exe' `
        -Argument "-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -Command `"$check`""
    $class = Get-CimClass -ClassName MSFT_TaskEventTrigger -Namespace 'Root/Microsoft/Windows/TaskScheduler'
    $trigger = New-CimInstance -CimClass $class -ClientOnly
    $trigger.Enabled = $true
    $trigger.Subscription = '<QueryList><Query Id="0" Path="Microsoft-Windows-PrintService/Operational">' +
        '<Select Path="Microsoft-Windows-PrintService/Operational">*[System[(EventID=307)]]</Select></Query></QueryList>'
    # 印刷した人の画面で、管理者の権限なしで起動します。
    $user = if ($env:USERDOMAIN) { "$env:USERDOMAIN\$env:USERNAME" } else { $env:USERNAME }
    $principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew
    Register-ScheduledTask -TaskName $TaskName -Action $action -Trigger $trigger -Principal $principal -Settings $settings `
        -Description 'PdfCraft JA: 「PdfCraftに出力」で印刷したとき、PdfCraft JA が起動していなければ起動します。' -Force | Out-Null
    Write-Host "予約タスク「$TaskName」を登録しました（$user として $AppPath を起動します）。"
}

Write-Host ''
Write-Host '完了しました。印刷のときにプリンター「' -NoNewline
Write-Host $PrinterName -NoNewline -ForegroundColor Green
Write-Host '」を選ぶと、PdfCraft JA で開きます。'
Write-Host '開いた PDF はどこにも保存されていません。確かめてから保存（Ctrl+S）で保存先を選んでください。'
Write-Host "（環境設定で「出力フォルダに保存してから開く」をオンにすると、$output に保存してから開きます）"
