param(
    [string]$Exe = "target\release\t-workspace-prototype.exe",
    [int]$WaitSeconds = 6,
    [int]$Samples = 3
)

$ErrorActionPreference = 'Stop'
$path = (Resolve-Path $Exe).Path
$process = Start-Process -FilePath $path -PassThru
try {
    Start-Sleep -Seconds $WaitSeconds
    $process.Refresh()
    if ($process.HasExited) {
        throw "Release process exited before the smoke check."
    }
    Write-Output "Release process $($process.Id) is running."
    & "$PSScriptRoot\measure-stage0-memory.ps1" -RootProcessId $process.Id -Samples $Samples -IntervalSeconds 1
}
finally {
    if (-not $process.HasExited) {
        Stop-Process -Id $process.Id -Force
    }
}