# Checks that the program reaches T3 Code's data inside a real WSL distro.
param([Parameter(Mandatory)][string]$Program)
$ErrorActionPreference = 'Stop'

# T3 Code as the program sees it: an open app that is set to use WSL.
$env:T3CODE_HOME = Join-Path $env:RUNNER_TEMP 't3'
$data = New-Item -ItemType Directory -Force "$env:T3CODE_HOME\userdata"
Set-Content "$data\desktop-settings.json" '{"wslBackendEnabled":true,"wslDistro":"Ubuntu-24.04","wslOnly":true}'
$app = Join-Path $env:RUNNER_TEMP 'T3 Code (Nightly).exe'
Copy-Item "$env:SystemRoot\System32\PING.EXE" $app
$t3 = Start-Process $app '-n 300 127.0.0.1' -PassThru -WindowStyle Hidden

try {
    # There is no T3 Code in that distro. Being told so, with its Linux path,
    # takes the whole way there and back.
    $said = cmd /c "`"$Program`" doctor 2>&1" | Out-String
    Write-Host $said
    if ($said -notmatch 'T3 Code data not found in /\S+/\.t3/userdata') { throw 'FAILED: no answer from WSL' }
    Write-Host 'ok    the reader answers from inside WSL'

    Start-Sleep -Seconds 5
    $left = wsl.exe -d Ubuntu-24.04 --exec sh -c 'cd; ls -A .cache; ps -e 2>/dev/null' | Out-String
    if ($left -match 't3-discord') { throw "FAILED: left behind in WSL: $left" }
    Write-Host 'ok    nothing is left behind in WSL'
} finally {
    Stop-Process $t3 -ErrorAction Ignore
}
exit 0
