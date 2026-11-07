<#
.SYNOPSIS
  Собирает Dynamic Island и ставит его в %LOCALAPPDATA%\Programs\DynamicIsland.
  Повторный запуск обновляет установку.
.DESCRIPTION
  1. проверяет .NET 8 SDK; 2. останавливает запущенный остров; 3. dotnet publish (Release, win-x64);
  4. ярлык в «Пуске»; 5. автозапуск с Windows; 6. запускает остров.
.PARAMETER Destination   куда ставить (по умолчанию %LOCALAPPDATA%\Programs\DynamicIsland)
.PARAMETER NoAutostart   не включать автозапуск
.PARAMETER NoShortcut    не создавать ярлык в «Пуске»
.PARAMETER NoLaunch      не запускать остров после установки
.PARAMETER RunKeyPath    раздел реестра с автозапуском (по умолчанию настоящий Run; нужен только для проверок)
.PARAMETER ShortcutPath  путь ярлыка (по умолчанию «Пуск» → Программы; нужен только для проверок)
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File .\install.ps1
#>
[CmdletBinding()]
param(
    [string]$Destination = (Join-Path $env:LOCALAPPDATA 'Programs\DynamicIsland'),
    [switch]$NoAutostart,
    [switch]$NoShortcut,
    [switch]$NoLaunch,
    [string]$RunKeyPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run',
    [string]$ShortcutPath = (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Dynamic Island.lnk')
)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$project = Join-Path $root 'src\DynamicIsland\DynamicIsland.csproj'
$Destination = [IO.Path]::GetFullPath($Destination)
$exe = Join-Path $Destination 'DynamicIsland.exe'

function Fail($message) { Write-Host "Ошибка: $message" -ForegroundColor Red; exit 1 }

# 1. .NET 8 SDK
$sdk = $null
if (Get-Command dotnet -ErrorAction SilentlyContinue) { $sdk = & dotnet --list-sdks 2>$null | Where-Object { $_ -match '^8\.' } | Select-Object -First 1 }
if (-not $sdk) {
    Fail "не найден .NET 8 SDK. Скачайте и установите его отсюда: https://dotnet.microsoft.com/download/dotnet/8.0 (раздел SDK), затем запустите установку ещё раз."
}
if (-not (Test-Path -LiteralPath $project)) { Fail "не найден проект $project. Запускайте install.ps1 из папки программы." }

# 2. остановить запущенный остров этой установки
function Stop-Island($folder) {
    $mine = Get-Process -Name DynamicIsland -ErrorAction SilentlyContinue | Where-Object {
        try { $_.Path -and $_.Path.StartsWith($folder, [StringComparison]::OrdinalIgnoreCase) } catch { $false }
    }
    foreach ($p in $mine) {
        Write-Host "Останавливаю запущенный остров (pid $($p.Id))..."
        try { $p.CloseMainWindow() | Out-Null } catch { }
        if (-not $p.WaitForExit(2000)) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; $p.WaitForExit(3000) | Out-Null }
    }
}
Stop-Island $Destination

# 3. сборка во временную папку — если она упадёт, прежняя установка останется целой
$stage = Join-Path ([IO.Path]::GetTempPath()) ('DynamicIsland-publish-' + [Guid]::NewGuid().ToString('N'))
Write-Host 'Собираю (первый раз это пара минут)...'
try {
    & dotnet publish $project -c Release -r win-x64 --self-contained false -o $stage --nologo -v quiet
    if ($LASTEXITCODE -ne 0) { Fail "dotnet publish завершился с кодом $LASTEXITCODE. Строки выше — причина." }
    if (-not (Test-Path -LiteralPath (Join-Path $stage 'DynamicIsland.exe'))) { Fail 'сборка не создала DynamicIsland.exe.' }

    New-Item -ItemType Directory -Force -Path $Destination | Out-Null
    Copy-Item -Path (Join-Path $stage '*') -Destination $Destination -Recurse -Force
}
finally {
    Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Host "Установлено: $Destination"

# 4. ярлык в «Пуске»
if (-not $NoShortcut) {
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $ShortcutPath) | Out-Null
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($ShortcutPath)
    $link.TargetPath = $exe
    $link.WorkingDirectory = $Destination
    $link.Description = 'Dynamic Island'
    $link.Save()
    Write-Host 'Ярлык «Dynamic Island» добавлен в «Пуск».'
}

# 5. автозапуск: то же значение, что пишет сама программа (HKCU\...\Run, «DynamicIsland»).
#    Если в настройках автозапуск выключен вручную — повторная установка его не включает.
if (-not $NoAutostart) {
    $off = $false
    $settingsFile = Join-Path $env:APPDATA 'DynamicIsland\settings.json'
    if (Test-Path -LiteralPath $settingsFile) {
        try { $off = ((Get-Content -LiteralPath $settingsFile -Raw -Encoding UTF8 | ConvertFrom-Json).autostart -eq $false) } catch { }
    }
    if ($off) { Write-Host 'Автозапуск выключен в настройках — оставляю выключенным.' }
    else {
        if (-not (Test-Path -LiteralPath $RunKeyPath)) { New-Item -Path $RunKeyPath -Force | Out-Null }
        Set-ItemProperty -Path $RunKeyPath -Name 'DynamicIsland' -Value ('"{0}" --autostart' -f $exe)
        Write-Host 'Автозапуск с Windows включён.'
    }
}

# 6. запуск
if (-not $NoLaunch) {
    Start-Process -FilePath $exe -WorkingDirectory $Destination
    Write-Host 'Остров запущен: он наверху экрана по центру. Настройки — значок в трее.'
}
Write-Host 'Готово.' -ForegroundColor Green
