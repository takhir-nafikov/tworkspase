param(
    [Parameter(Mandatory = $true)]
    [int]$RootProcessId,
    [int]$Samples = 31,
    [int]$IntervalSeconds = 1
)

$ErrorActionPreference = 'Stop'

function Get-ApplicationProcessTree([int]$RootId) {
    $snapshot = @(Get-CimInstance Win32_Process)
    $ids = [System.Collections.Generic.HashSet[int]]::new()
    [void]$ids.Add($RootId)

    do {
        $foundChild = $false
        foreach ($process in $snapshot) {
            if ($ids.Contains([int]$process.ParentProcessId) -and $ids.Add([int]$process.ProcessId)) {
                $foundChild = $true
            }
        }
    } while ($foundChild)

    $processIds = @($ids | Where-Object { $_ -ne $RootId }) + $RootId
    @(Get-Process -Id $processIds -ErrorAction SilentlyContinue | Where-Object ProcessName -ne 'conhost')
}

$measurements = for ($sample = 1; $sample -le $Samples; $sample += 1) {
    $processes = @(Get-ApplicationProcessTree $RootProcessId)
    if ($processes.Count -eq 0) {
        throw "Процесс $RootProcessId завершился во время замера."
    }

    [pscustomobject]@{
        Sample = $sample
        Time = Get-Date -Format 'HH:mm:ss'
        Processes = $processes.Count
        WorkingSetMiB = [math]::Round((($processes | Measure-Object -Property WorkingSet64 -Sum).Sum / 1MB), 1)
        PrivateBytesMiB = [math]::Round((($processes | Measure-Object -Property PrivateMemorySize64 -Sum).Sum / 1MB), 1)
    }

    if ($sample -lt $Samples) {
        Start-Sleep -Seconds $IntervalSeconds
    }
}

$measurements | Format-Table -AutoSize
$workingSets = @($measurements | ForEach-Object WorkingSetMiB | Sort-Object)
$privateBytes = @($measurements | ForEach-Object PrivateBytesMiB | Sort-Object)
$middle = [math]::Floor($Samples / 2)
$workingSetMedian = if ($Samples % 2 -eq 0) { ($workingSets[$middle - 1] + $workingSets[$middle]) / 2 } else { $workingSets[$middle] }
$privateBytesMedian = if ($Samples % 2 -eq 0) { ($privateBytes[$middle - 1] + $privateBytes[$middle]) / 2 } else { $privateBytes[$middle] }

Write-Output "Медиана за $Samples сэмплов: working set $([math]::Round($workingSetMedian, 1)) МиБ; private bytes $([math]::Round($privateBytesMedian, 1)) МиБ."
Write-Output 'Сумма Working Set — приблизительный RSS дерева процессов; она может учитывать общие страницы памяти несколько раз. Private Bytes показывает приватную commit-память, а не только резидентную RAM.'
