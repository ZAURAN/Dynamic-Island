<#
.SYNOPSIS
  Удаляет Dynamic Island: останавливает остров, убирает хуки Claude Code и Codex, автозапуск, ярлык и папку программы.
.DESCRIPTION
  Настройки (%APPDATA%\DynamicIsland) и логи (%LOCALAPPDATA%\DynamicIsland) остаются, пока не указан -Purge.
  Удаляет только своё: папку, где лежит DynamicIsland.exe, и папку данных с settings.json острова. Иначе ничего не трогает.
.PARAMETER Destination   откуда удалять (по умолчанию %LOCALAPPDATA%\Programs\DynamicIsland)
.PARAMETER Purge         удалить ещё и настройки, полку и логи
.PARAMETER RunKeyPath    раздел реестра с автозапуском (по умолчанию настоящий Run; нужен только для проверок)
.PARAMETER ShortcutPath  путь ярлыка (по умолчанию «Пуск» → Программы; нужен только для проверок)
.PARAMETER ClaudeSettings  settings.json Claude Code (по умолчанию ~\.claude\settings.json; передаётся как --claude-settings)
.PARAMETER CodexHome       папка Codex (по умолчанию ~\.codex; передаётся как --codex-home)
.PARAMETER DataDir         папка данных программы (по умолчанию %APPDATA%\DynamicIsland; передаётся как --data-dir, нужна только для проверок)
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File .\uninstall.ps1
#>
[CmdletBinding()]
param(
    [string]$Destination = (Join-Path $env:LOCALAPPDATA 'Programs\DynamicIsland'),
    [switch]$Purge,
    [string]$RunKeyPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run',
    [string]$ShortcutPath = (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Dynamic Island.lnk'),
    [string]$ClaudeSettings,
    [string]$CodexHome,
    [string]$DataDir
)
$ErrorActionPreference = 'Stop'
$Destination = [IO.Path]::GetFullPath($Destination)
$exe = Join-Path $Destination 'DynamicIsland.exe'

# 0. удалять только своё — до любого действия (--disconnect-all сам создаёт settings.json в -DataDir)
function Test-IslandData($dir) {
    $f = Join-Path $dir 'settings.json'
    (Test-Path -LiteralPath $f -PathType Leaf) -and ((Get-Content -LiteralPath $f -Raw -Encoding UTF8) -match '"hookToken"')
}
function Stop-NotOurs($message) { Write-Host "$message Ничего не тронуто." -ForegroundColor Red; exit 1 }
if ((Test-Path -LiteralPath $Destination) -and -not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    Stop-NotOurs "В $Destination нет DynamicIsland.exe — это не папка программы."
}
if ($DataDir) {
    $DataDir = [IO.Path]::GetFullPath($DataDir)
    if ((Test-Path -LiteralPath $DataDir) -and -not (Test-IslandData $DataDir)) {
        Stop-NotOurs "В $DataDir нет settings.json острова — это не папка данных программы."
    }
}

# 1. остановить остров
Get-Process -Name DynamicIsland -ErrorAction SilentlyContinue | Where-Object {
    try { $_.Path -and $_.Path.StartsWith($Destination.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase) } catch { $false }
} | ForEach-Object {
    Write-Host "Останавливаю остров (pid $($_.Id))..."
    try { $_.CloseMainWindow() | Out-Null } catch { }
    if (-not $_.WaitForExit(2000)) { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue; $_.WaitForExit(3000) | Out-Null }
}

# 2. убрать хуки Claude Code и Codex (только свои записи; чужие остаются)
if (Test-Path -LiteralPath $exe) {
    $cliArgs = @('--disconnect-all')
    if ($ClaudeSettings) { $cliArgs += @('--claude-settings', $ClaudeSettings) }
    if ($CodexHome) { $cliArgs += @('--codex-home', $CodexHome) }
    if ($DataDir) { $cliArgs += @('--data-dir', $DataDir) }
    $p = Start-Process -FilePath $exe -ArgumentList $cliArgs -Wait -PassThru -WindowStyle Hidden
    if ($p.ExitCode -eq 0) { Write-Host 'Хуки Claude Code и Codex убраны.' }
    else { Write-Host "Предупреждение: --disconnect-all завершился с кодом $($p.ExitCode); хуки могли остаться (см. логи)." -ForegroundColor Yellow }
}
else { Write-Host "Программа не найдена в $Destination — хуки не трогаю." -ForegroundColor Yellow }

# 3. автозапуск и ярлык
if ((Test-Path -LiteralPath $RunKeyPath) -and ($null -ne (Get-ItemProperty -Path $RunKeyPath -Name 'DynamicIsland' -ErrorAction SilentlyContinue))) {
    Remove-ItemProperty -Path $RunKeyPath -Name 'DynamicIsland'
    Write-Host 'Автозапуск убран.'
}
if (Test-Path -LiteralPath $ShortcutPath) { Remove-Item -LiteralPath $ShortcutPath -Force; Write-Host 'Ярлык убран.' }

# 4. папка программы — целиком, только если в ней лишь файлы острова (exe и остатки C#-версии, как в install.ps1);
#    иначе только DynamicIsland.exe (только что остановленный процесс может ещё держать exe — несколько попыток)
if (Test-Path -LiteralPath $exe -PathType Leaf) {
    $ours = 'DynamicIsland.exe', 'DynamicIsland.dll', 'DynamicIsland.pdb', 'DynamicIsland.deps.json', 'DynamicIsland.runtimeconfig.json',
        'Microsoft.Windows.SDK.NET.dll', 'WinRT.Runtime.dll'
    $foreign = @(Get-ChildItem -LiteralPath $Destination -Force | Where-Object { $_.PSIsContainer -or -not ($_.Name -in $ours -or $_.Name -like 'NAudio*.dll') })
    $target = if ($foreign.Count -eq 0) { $Destination } else { $exe }
    for ($i = 1; ; $i++) {
        try { Remove-Item -LiteralPath $target -Recurse -Force; break }
        catch { if ($i -ge 5) { throw }; Start-Sleep -Milliseconds 500 }
    }
    if ($foreign.Count -eq 0) { Write-Host "Папка программы удалена: $Destination" }
    else { Write-Host "DynamicIsland.exe удалён. Папка оставлена — в ней чужие файлы: $Destination" -ForegroundColor Yellow }
}

# 5. настройки и логи — только с -Purge
if ($Purge) {
    $dirs = if ($DataDir) { @($DataDir) } else { @((Join-Path $env:APPDATA 'DynamicIsland'), (Join-Path $env:LOCALAPPDATA 'DynamicIsland')) }
    foreach ($d in $dirs) {
        if (-not (Test-Path -LiteralPath $d)) { continue }
        if ($DataDir -and -not (Test-IslandData $d)) { Write-Host "В $d нет settings.json острова — это не папка данных программы, оставляю." -ForegroundColor Yellow; continue }
        Remove-Item -LiteralPath $d -Recurse -Force; Write-Host "Удалено: $d"
    }
}
else { Write-Host 'Настройки остались (чтобы стереть и их — запустите с -Purge).' }
Write-Host 'Готово.' -ForegroundColor Green
