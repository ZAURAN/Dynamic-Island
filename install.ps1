<#
.SYNOPSIS
  Собирает Dynamic Island (Rust) и ставит его в %LOCALAPPDATA%\Programs\DynamicIsland.
  Повторный запуск обновляет установку, в том числе прежнюю C#-версию: настройки, хуки и автозапуск остаются.
.DESCRIPTION
  1. проверяет Rust (cargo); 2. останавливает запущенный остров; 3. cargo build --release; 4. копирует DynamicIsland.exe;
  5. ярлык в «Пуске»; 6. автозапуск с Windows; 7. запускает остров.
.PARAMETER Destination   куда ставить (по умолчанию %LOCALAPPDATA%\Programs\DynamicIsland)
.PARAMETER NoAutostart   не включать автозапуск (и записать "autostart": false в настройки — иначе остров включит его сам)
.PARAMETER NoShortcut    не создавать ярлык в «Пуске»
.PARAMETER NoLaunch      не запускать остров после установки
.PARAMETER RunKeyPath    раздел реестра с автозапуском (по умолчанию настоящий Run; нужен только для проверок)
.PARAMETER ShortcutPath  путь ярлыка (по умолчанию «Пуск» → Программы; нужен только для проверок)
.PARAMETER DataDir       папка настроек острова (по умолчанию %APPDATA%\DynamicIsland; нужна только для проверок)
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
    [string]$ShortcutPath = (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Dynamic Island.lnk'),
    [string]$DataDir = (Join-Path $env:APPDATA 'DynamicIsland')
)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$manifest = Join-Path $root 'rust\Cargo.toml'
$Destination = [IO.Path]::GetFullPath($Destination)
$DataDir = [IO.Path]::GetFullPath($DataDir)
$exe = Join-Path $Destination 'DynamicIsland.exe'

function Fail($message) { Write-Host "Ошибка: $message" -ForegroundColor Red; exit 1 }

# 1. Rust
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Fail "не найден Rust (cargo). Установите его отсюда: https://rustup.rs (rustup-init.exe, вариант по умолчанию), откройте новое окно PowerShell и запустите установку ещё раз."
}
if (-not (Test-Path -LiteralPath $manifest)) { Fail "не найден проект $manifest. Запускайте install.ps1 из папки программы." }

# 2. остановить запущенный остров этой установки (C# или Rust — имя то же)
function Stop-Island($folder) {
    $prefix = $folder.TrimEnd('\') + '\'
    $mine = Get-Process -Name DynamicIsland -ErrorAction SilentlyContinue | Where-Object {
        try { $_.Path -and $_.Path.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) } catch { $false }
    }
    foreach ($p in $mine) {
        Write-Host "Останавливаю запущенный остров (pid $($p.Id))..."
        try { $p.CloseMainWindow() | Out-Null } catch { }
        if (-not $p.WaitForExit(2000)) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; $p.WaitForExit(3000) | Out-Null }
    }
}
Stop-Island $Destination

# 3. сборка в свою папку: путь только латиницей (кириллица в пути ломает сборку), папка остаётся — следующее обновление
#    соберётся за секунды. Если сборка упадёт, прежняя установка останется целой.
$tmp = [IO.Path]::GetTempPath()
if ($tmp -match '[^\x00-\x7F]') { $tmp = "$env:SystemDrive\" }
$target = Join-Path $tmp 'DynamicIsland-build'
Write-Host 'Собираю (первый раз это несколько минут)...'
$saved = @($env:TMP, $env:TEMP, $env:RUSTFLAGS)
try {
    $env:TMP = $tmp; $env:TEMP = $tmp
    $env:RUSTFLAGS = '-C target-feature=+crt-static'   # один exe без vcruntime140.dll
    # cargo пишет ход сборки в stderr: при перенаправленном выводе PowerShell 5.1 счёл бы это ошибкой
    $ErrorActionPreference = 'Continue'
    & cargo build --release --manifest-path $manifest --target-dir $target 2>&1 | ForEach-Object { Write-Host $_ }
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { Fail "cargo build завершился с кодом $code. Строки выше — причина." }
}
finally { $env:TMP, $env:TEMP, $env:RUSTFLAGS = $saved }
$built = Join-Path $target 'release\DynamicIsland.exe'
if (-not (Test-Path -LiteralPath $built)) { Fail 'сборка не создала DynamicIsland.exe.' }

# 4. копирование; файлы C#-версии больше не нужны — убираются только они по имени и только если здесь была C#-версия
New-Item -ItemType Directory -Force -Path $Destination | Out-Null
if (Test-Path -LiteralPath (Join-Path $Destination 'DynamicIsland.dll') -PathType Leaf) {
    Get-ChildItem -LiteralPath $Destination -File -Force | Where-Object {
        $_.Name -in 'DynamicIsland.dll', 'DynamicIsland.pdb', 'DynamicIsland.deps.json', 'DynamicIsland.runtimeconfig.json',
            'Microsoft.Windows.SDK.NET.dll', 'WinRT.Runtime.dll' -or $_.Name -like 'NAudio*.dll'
    } | Remove-Item -Force
}
# Windows держит exe ещё какое-то время после остановки острова: до минуты повторяем
for ($i = 0; ; $i++) {
    try { Copy-Item -LiteralPath $built -Destination $exe -Force; break }
    catch [IO.IOException] { if ($i -ge 60) { Fail "файл $exe занят другим процессом. Закройте остров и запустите установку ещё раз." }; Start-Sleep 1 }
}
Write-Host "Установлено: $Destination"

# 5. ярлык в «Пуске»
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

# 6. автозапуск: то же значение, что пишет сама программа (HKCU\...\Run, «DynamicIsland»).
#    Если в настройках автозапуск выключен вручную — повторная установка его не включает.
#    Остров сам приводит Run к "autostart" из settings.json, поэтому -NoAutostart записывает туда false.
$settingsFile = Join-Path $DataDir 'settings.json'
$settings = $null
$broken = $false
if (Test-Path -LiteralPath $settingsFile) {
    try { $settings = [IO.File]::ReadAllText($settingsFile) | ConvertFrom-Json } catch { $broken = $true }
}
if ($NoAutostart -and $broken) {
    Write-Host "Предупреждение: $settingsFile не читается — не трогаю его. Выключите автозапуск в настройках острова." -ForegroundColor Yellow
}
elseif ($NoAutostart) {
    if ($null -eq $settings) { $settings = New-Object PSObject }
    $settings | Add-Member -NotePropertyName autostart -NotePropertyValue $false -Force
    New-Item -ItemType Directory -Force -Path $DataDir | Out-Null
    [IO.File]::WriteAllText($settingsFile, ($settings | ConvertTo-Json -Depth 20), (New-Object Text.UTF8Encoding $false))
    Write-Host 'Автозапуск не включаю (в настройках: выключен).'
}
elseif ($settings -and $settings.autostart -eq $false) { Write-Host 'Автозапуск выключен в настройках — оставляю выключенным.' }
else {
    if (-not (Test-Path -LiteralPath $RunKeyPath)) { New-Item -Path $RunKeyPath -Force | Out-Null }
    Set-ItemProperty -Path $RunKeyPath -Name 'DynamicIsland' -Value ('"{0}" --autostart' -f $exe)
    Write-Host 'Автозапуск с Windows включён.'
}

# 7. запуск
if (-not $NoLaunch) {
    Start-Process -FilePath $exe -WorkingDirectory $Destination
    Write-Host 'Остров запущен: он наверху экрана по центру. Настройки — значок в трее.'
}
Write-Host 'Готово.' -ForegroundColor Green
