<#
.SYNOPSIS
  Launches DynamicIsland.exe --demo <scenario> (Rust debug build), waits, captures the top-center region of the
  primary monitor to PNG, then kills the process. -OffScreen renders the scene without the screen instead
  (--shot: 2x, backdrop #5B6B8C; tour and shape-tour give every step, stacked).
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File tools\shot.ps1 -Scenario idle -Out shots\idle.png
  powershell -ExecutionPolicy Bypass -File tools\shot.ps1 -Scenario shape-tour -Out shots\tour.png -DelayMs 2300 -Count 8 -IntervalMs 60
  powershell -ExecutionPolicy Bypass -File tools\shot.ps1 -Scenario media-expanded -OffScreen
#>
param(
    [Parameter(Mandatory = $true)][string]$Scenario,
    [string]$Out = "",
    [int]$DelayMs = 1800,          # wait before the first capture
    [int]$Count = 1,               # captures in a burst (files get -01, -02 ... suffixes)
    [int]$IntervalMs = 100,
    [int]$WidthDip = 800,          # captured region, DIP (x monitor scale)
    [int]$HeightDip = 470,
    [string]$Exe = "",
    [switch]$OffScreen
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Exe) { $Exe = Join-Path $root 'rust\target\debug\DynamicIsland.exe' }
if (-not (Test-Path -LiteralPath $Exe)) { throw "Not built: $Exe (run: cargo build --manifest-path rust/Cargo.toml)" }
if (-not $Out) { $Out = Join-Path $root "shots\$Scenario.png" }
if (-not [IO.Path]::IsPathRooted($Out)) { $Out = Join-Path $root $Out }
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Out) | Out-Null

if ($OffScreen) {
    # a GUI exe: PowerShell's & does not wait for it, Start-Process -Wait does
    $p = Start-Process -FilePath $Exe -ArgumentList @('--shot', "`"$Out`"", $Scenario) -Wait -PassThru
    if ($p.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $Out)) { throw "--shot $Scenario failed (code $($p.ExitCode))" }
    Write-Output $Out
    return
}

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type -Namespace DiShot -Name Native -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
[DllImport("user32.dll")] public static extern uint GetDpiForSystem();
'@
# physical pixels everywhere (PER_MONITOR_AWARE_V2 = -4)
[void][DiShot.Native]::SetProcessDpiAwarenessContext([IntPtr]-4)

$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$scale = [DiShot.Native]::GetDpiForSystem() / 96.0
$w = [Math]::Min($screen.Width, [int]($WidthDip * $scale))
$h = [Math]::Min($screen.Height, [int]($HeightDip * $scale))
$x = $screen.X + [int](($screen.Width - $w) / 2)
$y = $screen.Y

$p = Start-Process -FilePath $Exe -ArgumentList @('--demo', $Scenario) -PassThru
try {
    Start-Sleep -Milliseconds $DelayMs
    if ($p.HasExited) { throw "DynamicIsland exited early (code $($p.ExitCode))" }
    for ($i = 1; $i -le $Count; $i++) {
        $bmp = New-Object System.Drawing.Bitmap $w, $h
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        $g.CopyFromScreen($x, $y, 0, 0, (New-Object System.Drawing.Size $w, $h))
        $g.Dispose()
        $file = if ($Count -eq 1) { $Out } else { [IO.Path]::ChangeExtension($Out, $null).TrimEnd('.') + ('-{0:D2}.png' -f $i) }
        $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
        Write-Output $file
        if ($i -lt $Count) { Start-Sleep -Milliseconds $IntervalMs }
    }
}
finally {
    if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force; $p.WaitForExit(3000) | Out-Null }
}
