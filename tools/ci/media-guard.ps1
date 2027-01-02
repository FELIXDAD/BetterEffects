# Ops launches this once, on an idle hidden desktop. No GUI or plugins.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$clock = [Diagnostics.Stopwatch]::StartNew()
$root = 'D:\AITEMP\isolated-check'
if ((Resolve-Path -LiteralPath $PSScriptRoot).Path.TrimEnd('\') -ne $root) { throw 'Wrong task directory' }
Set-Location -LiteralPath $root
if (Test-Path -LiteralPath '.\proof') { throw 'This run was already attempted' }
foreach ($key in @('proof','cache','isolated','profile','profile\AppData\Roaming','profile\AppData\Local','profile\AppData\LocalLow','temp')) {
    $null = [IO.Directory]::CreateDirectory((Join-Path $root $key))
}
$env:BAE_HOME = Join-Path $root 'isolated'
$env:USERPROFILE = Join-Path $root 'profile'
$env:HOME = $env:USERPROFILE
$env:APPDATA = Join-Path $env:USERPROFILE 'AppData\Roaming'
$env:LOCALAPPDATA = Join-Path $env:USERPROFILE 'AppData\Local'
$env:TEMP = Join-Path $root 'temp'
$env:TMP = $env:TEMP
$env:BAE_GPU_VALIDATION = '0'
$env:BAE_REQUIRE_GPU = '1'
$exe = Join-Path $root 'bae-frame-check.exe'
$log = Join-Path $root 'proof\guard.log'
function Write-CheckRecord([string]$message) {
    $line = "$(Get-Date -Format o) $message"
    Add-Content -LiteralPath $log -Value $line -Encoding utf8
    Write-Output $line
}
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class BaeProbeHealth {
  [StructLayout(LayoutKind.Sequential)] struct Input { public uint Size, Tick; }
  [StructLayout(LayoutKind.Sequential)] struct Memory {
      public uint Length, Load;
      public ulong Total, Free, Commit, Remaining, Address, FreeAddress, Extended;
  }
  [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref Input value);
  [DllImport("kernel32.dll")] static extern bool GlobalMemoryStatusEx(ref Memory value);
  public static uint LastInput(){
      Input v=new Input(); v.Size=(uint)Marshal.SizeOf(typeof(Input));
      if(!GetLastInputInfo(ref v)) throw new InvalidOperationException("input check");
      return v.Tick;
  }
  public static ulong AvailableCommit(){
      Memory v=new Memory(); v.Length=(uint)Marshal.SizeOf(typeof(Memory));
      if(!GlobalMemoryStatusEx(ref v)) throw new InvalidOperationException("commit check");
      return v.Remaining;
  }
}
'@
$last = [BaeProbeHealth]::LastInput()
$gpuTool = (Get-Command nvidia-smi.exe -CommandType Application -ErrorAction Stop).Source
function Test-TaskHealth([int]$owned) {
    if ($clock.Elapsed.TotalSeconds -ge 525) { throw 'time limit' }
    if ([BaeProbeHealth]::LastInput() -ne $last) { throw 'keyboard or pointer activity' }
    $commit = [BaeProbeHealth]::AvailableCommit()
    if ($commit -lt 30GB) { throw 'low commit headroom' }
    $other = Get-Process | Where-Object {
        $_.Id -ne $owned -and $_.ProcessName -match '^(bae($|[-_.])|BetterEffects|afterfx|aerender|Adobe Media Encoder|blender|ffmpeg|render($|[_.-])|redshift|octane|houdini|husk|CINEMA 4D|unrealeditor|resolve($|[_.-])|nuke|vray|maya|3dsmax)'
    }
    if ($other) { throw 'another application or renderer is running' }
    $video = & $gpuTool '--query-gpu=memory.free,utilization.gpu' '--format=csv,noheader,nounits'
    if ($LASTEXITCODE -ne 0 -or @($video).Count -ne 1 -or $video -notmatch '^\s*(\d+)\s*,\s*(\d+)\s*$') { throw 'GPU telemetry unavailable' }
    $free = [int]$Matches[1]
    $busy = [int]$Matches[2]
    if ($free -lt 6144) { throw 'low GPU memory' }
    if ($owned -eq 0 -and $busy -gt 25) { throw 'GPU active before test' }
    $filter = "*[System[(Provider[@Name='Display'] or Provider[@Name='nvlddmkm'] or Provider[@Name='Microsoft-Windows-DxgKrnl']) and (Level=1 or Level=2 or Level=3 or EventID=4101) and TimeCreated[timediff(@SystemTime) <= $([int]$clock.Elapsed.TotalMilliseconds + 1000)]]]"
    $query = [Diagnostics.Eventing.Reader.EventLogQuery]::new('System',[Diagnostics.Eventing.Reader.PathType]::LogName,$filter)
    $reader = [Diagnostics.Eventing.Reader.EventLogReader]::new($query)
    try { if ($reader.ReadEvent()) { throw 'driver event' } } finally { $reader.Dispose() }
    if ([BaeProbeHealth]::LastInput() -ne $last) { throw 'keyboard or pointer activity' }
    Write-CheckRecord ("commit_free_mib={0} gpu_free_mib={1} busy={2} own_pid={3}" -f [int]($commit / 1MB),$free,$busy,$owned)
}
$child = $null
try {
    $inputsChecked = @{}
    foreach ($row in Get-Content -LiteralPath '.\sha256.txt') {
        if ($row -notmatch '^([a-fA-F0-9]{64})  (bae-frame-check\.exe|open\.mp4|other\.mp4)$') { throw 'unexpected hash entry' }
        $wanted = $Matches[1]
        $path = Join-Path $root $Matches[2]
        $inputsChecked[$Matches[2]] = $true
        if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $wanted) { throw 'input digest mismatch' }
    }
    if ($inputsChecked.Count -ne 3) { throw 'incomplete input list' }
    Test-TaskHealth 0
    $child = Start-Process -FilePath $exe -WorkingDirectory $root -ArgumentList 'video' -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $root 'proof\pixels.log') -RedirectStandardError (Join-Path $root 'proof\decoder.log')
    $null = $child.Handle
    while (-not $child.WaitForExit(700)) { Test-TaskHealth $child.Id }
    $child.WaitForExit()
    Test-TaskHealth $child.Id
    Write-CheckRecord "finished exit=$($child.ExitCode)"
    if ($child.ExitCode -ne 0) { throw 'probe failed, inspect proof' }
} catch {
    if ($null -ne $child -and -not $child.HasExited) { $child.Kill(); $null=$child.WaitForExit(3000) }
    Write-CheckRecord "STOP $($_.Exception.Message)"
    throw
}
