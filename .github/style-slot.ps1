# Run inside the approved operations window only, after validating the archive digest separately.
param(
    [Parameter(Mandatory=$true)][string]$Root,
    [Parameter(Mandatory=$true)][DateTimeOffset]$Begin,
    [Parameter(Mandatory=$true)][DateTimeOffset]$End,
    [Parameter(Mandatory=$true)][string]$Approval,
    [Parameter(Mandatory=$true)][ValidateSet('old1','new1','new2','old2','old3','new3')][string]$Run
)
$ErrorActionPreference = 'Stop'
if ((Split-Path -Leaf $Root) -ne 'bae-style-3599') {throw 'Use the dedicated test folder'}
$Version=$Run.Substring(0,3)
$Directory=Join-Path $Root 'style-speed'
$Program=Join-Path $Directory "$Version.exe"
$Log=Join-Path $Root "$Run.log"
$Failures=Join-Path $Root "$Run.err"
$started=Get-Date
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SlotInput {
    [StructLayout(LayoutKind.Sequential)] struct Info { public uint Size, Last; }
    [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref Info data);
    public static uint IdleMs() {
        var i = new Info {Size=8};
        if (!GetLastInputInfo(ref i)) throw new InvalidOperationException();
        return unchecked((uint)Environment.TickCount - i.Last);
    }
}
'@
function Assert-ApprovedSlot {
    if ([SlotInput]::IdleMs() -lt 180000) {throw 'Input detected'}
    if ((Get-PSDrive D).Free -le 12GB) {throw 'Disk space limit'}
    if ((Get-ChildItem -LiteralPath $Root -File -Recurse | Measure-Object Length -Sum).Sum -ge 8GB) {throw 'Folder limit'}
    $time=[DateTimeOffset]::Now
    if ([string]::IsNullOrWhiteSpace($Approval) -or $time -lt $Begin -or $time -ge $End -or (Test-Path -LiteralPath "$Root\STOP")) {throw 'Outside the approved window or stopped'}
    $busy=Get-Process -Name 'AfterFX','aerender','blender','ffmpeg','bae','Resolve','Adobe Premiere Pro','Adobe Media Encoder','UnrealEditor','cargo','rustc' -ErrorAction SilentlyContinue
    if ($busy) {throw 'Other workloads running'}
}
function Read-FreeCommit {
    $state=Get-CimInstance -ClassName Win32_PerfRawData_PerfOS_Memory -Property CommitLimit,CommittedBytes
    return ([long]$state.CommitLimit-[long]$state.CommittedBytes)
}
function Read-Card {
    $sample = @(nvidia-smi.exe --query-gpu=name,memory.used,utilization.gpu --format=csv,noheader,nounits)
    if ($LASTEXITCODE -ne 0 -or $sample.Count -ne 1) {throw 'GPU status unavailable'}
    $cols=$sample[0] -split ','
    if ($cols[0] -notmatch '5090' -or $cols.Length -ne 3) {throw 'Unexpected card'}
    return @{Used=[int]$cols[1]; Util=[int]$cols[2]}
}
function Assert-DriverHealthy {
    $errors=Get-WinEvent -FilterHashtable @{LogName='System';StartTime=$started;Level=1,2,3} -ErrorAction SilentlyContinue |
        Where-Object { $_.ProviderName -in @('nvlddmkm','Display') }
    if ($errors) {throw 'Driver event during test'}
}
Assert-ApprovedSlot
if ((Test-Path -LiteralPath $Log) -or (Test-Path -LiteralPath $Failures)) { throw 'Existing attempt; do not overwrite' }
if (Get-Process -Name 'old','new' -ErrorAction SilentlyContinue) {throw 'Another probe may be running'}
$expected = @(Get-Content -LiteralPath "$Directory\checksums.txt" | Where-Object {$_ -match "^[0-9a-f]{64}\s+($Version)\.exe$"})
if ($expected.Count -ne 1 -or (Get-FileHash -LiteralPath $Program -Algorithm SHA256).Hash -ne $expected[0].Substring(0,64)) {throw 'Checksum mismatch'}
$env:BAE_HOME=Join-Path $Root 'home'
$env:BAE_AEX_RUNNERS='1'
$env:HOME=$env:BAE_HOME
$env:CARGO_TARGET_DIR=Join-Path $Root 'local-target'
$env:TEMP=Join-Path $Root 'temp'
$env:TMP=$env:TEMP
$null=New-Item -ItemType Directory -Force -Path $env:TEMP,$env:BAE_HOME
$env:BAE_GPU_ADAPTER='5090'
$env:BAE_GPU_BACKEND='dx12'
$env:BAE_GPU_VALIDATION='0'
$env:WGPU_DX12_COMPILER='fxc'
$env:BAE_REQUIRE_GPU='1'
$env:STYLE_SMOKE=$null
$card=Read-Card
$free=Read-FreeCommit
"BEFORE $Run commit_free=$free gpu_mib=$($card.Used) load=$($card.Util)"
if ($free -lt 20GB -or $card.Util -ge 20 -or $card.Used -ge 8192) {throw 'Not idle or insufficient memory'}
Assert-ApprovedSlot
$process=Start-Process -FilePath $Program -WorkingDirectory $Directory -ArgumentList '--nocapture','--test-threads=1' -WindowStyle Hidden -RedirectStandardOutput $Log -RedirectStandardError $Failures -PassThru
try {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    while (!$process.WaitForExit(600)) {
        Assert-ApprovedSlot
        $process.Refresh()
        if ($clock.Elapsed.TotalSeconds -gt 65 -or $process.PrivateMemorySize64 -gt 5GB -or (Read-FreeCommit) -lt 10GB) {throw 'Process or system memory/time limit'}
        if (((Read-Card).Used - $card.Used) -gt 6144) {throw 'VRAM limit'}
        Assert-DriverHealthy
    }
    $process.WaitForExit()
    if ($process.ExitCode -ne 0) {throw 'Benchmark failed'}
    Assert-DriverHealthy
    Get-Content -LiteralPath $Log
} finally {
    if (!$process.HasExited) { $process.Kill(); $process.WaitForExit() }
    $endCard=Read-Card
    "AFTER $Run commit_free=$(Read-FreeCommit) gpu_mib=$($endCard.Used) load=$($endCard.Util)"
}
