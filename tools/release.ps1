<#
.SYNOPSIS
  Собирает релиз: release\DynamicIsland-win-x64.zip с одним DynamicIsland.exe (Rust, без .NET и vcruntime),
  версия вшита в свойства файла. Ничего не публикует: zip выкладывается в GitHub Releases вручную.
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File tools\release.ps1 -Version 2.0.0
#>
param([Parameter(Mandatory = $true)][string]$Version)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

function Fail($message) { Write-Host "Ошибка: $message" -ForegroundColor Red; exit 1 }

if ($Version -notmatch '^(\d+)\.(\d+)\.(\d+)(?:\.(\d+))?$') { Fail "версия вида 2.0.0, а не «$Version»." }
$numbers = (1..4 | ForEach-Object { if ($Matches[$_]) { [int]$Matches[$_] } else { 0 } }) -join ','
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { Fail 'не найден Rust (cargo): https://rustup.rs' }

# сборка из копии крейта: в её app.rc дописывается VERSIONINFO, репозиторий не меняется. Пути — только латиницей.
$tmp = [IO.Path]::GetTempPath()
if ($tmp -match '[^\x00-\x7F]') { $tmp = "$env:SystemDrive\" }
$work = Join-Path $tmp 'DynamicIsland-release'
$crate = Join-Path $work 'rust'
$target = Join-Path $tmp 'DynamicIsland-release-target'   # остаётся: следующий релиз соберётся быстрее
if (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force }
New-Item -ItemType Directory -Force -Path $crate, (Join-Path $work 'src\DynamicIsland\Assets') | Out-Null
foreach ($f in 'Cargo.toml', 'Cargo.lock', 'build.rs', 'app.rc', 'app.manifest', 'src') {
    Copy-Item -LiteralPath (Join-Path $root "rust\$f") -Destination $crate -Recurse
}
Copy-Item -LiteralPath (Join-Path $root 'src\DynamicIsland\Assets\app.ico') -Destination (Join-Path $work 'src\DynamicIsland\Assets')
Add-Content -LiteralPath (Join-Path $crate 'app.rc') -Encoding Ascii -Value @"

1 VERSIONINFO
FILEVERSION $numbers
PRODUCTVERSION $numbers
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "Dynamic Island"
      VALUE "FileVersion", "$Version"
      VALUE "OriginalFilename", "DynamicIsland.exe"
      VALUE "ProductName", "Dynamic Island"
      VALUE "ProductVersion", "$Version"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"@

Write-Host "Собираю $Version..."
$saved = @($env:TMP, $env:TEMP, $env:RUSTFLAGS)
try {
    $env:TMP = $tmp; $env:TEMP = $tmp
    $env:RUSTFLAGS = '-C target-feature=+crt-static'
    $ErrorActionPreference = 'Continue'
    & cargo build --release --manifest-path (Join-Path $crate 'Cargo.toml') --target-dir $target 2>&1 | ForEach-Object { Write-Host $_ }
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { Fail "cargo build завершился с кодом $code." }
}
finally { $env:TMP, $env:TEMP, $env:RUSTFLAGS = $saved }

$exe = Join-Path $target 'release\DynamicIsland.exe'
$shown = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
if ($shown -ne $Version) { Fail "в exe версия «$shown», ждали «$Version»." }

$out = Join-Path $root 'release'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$zip = Join-Path $out 'DynamicIsland-win-x64.zip'
if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -LiteralPath $exe -DestinationPath $zip
Remove-Item -LiteralPath $work -Recurse -Force
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
Write-Host ("Готово: {0} ({1:N0} КБ), SHA256 {2}" -f $zip, ((Get-Item -LiteralPath $zip).Length / 1KB), $hash) -ForegroundColor Green
