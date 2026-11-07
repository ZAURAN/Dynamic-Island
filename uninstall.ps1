<#
.SYNOPSIS
  Удаляет Dynamic Island: останавливает остров, убирает хуки Claude Code и Codex, автозапуск, ярлык и папку программы.
.DESCRIPTION
  Настройки (%APPDATA%\DynamicIsland) и логи (%LOCALAPPDATA%\DynamicIsland) остаются, пока не указан -Purge.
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

# 1. остановить остров
Get-Process -Name DynamicIsland -ErrorAction SilentlyContinue | Where-Object {
    try { $_.Path -and $_.Path.StartsWith($Destination, [StringComparison]::OrdinalIgnoreCase) } catch { $false }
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

# 4. папка программы
if (Test-Path -LiteralPath $Destination) { Remove-Item -LiteralPath $Destination -Recurse -Force; Write-Host "Папка программы удалена: $Destination" }

# 5. настройки и логи — только с -Purge
if ($Purge) {
    $dirs = if ($DataDir) { @($DataDir) } else { @((Join-Path $env:APPDATA 'DynamicIsland'), (Join-Path $env:LOCALAPPDATA 'DynamicIsland')) }
    foreach ($d in $dirs) {
        if (Test-Path -LiteralPath $d) { Remove-Item -LiteralPath $d -Recurse -Force; Write-Host "Удалено: $d" }
    }
}
else { Write-Host 'Настройки остались (чтобы стереть и их — запустите с -Purge).' }
Write-Host 'Готово.' -ForegroundColor Green
