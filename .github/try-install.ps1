# Installs a program the way people do and checks what that leaves behind.
param([Parameter(Mandatory)][string]$Program)
$ErrorActionPreference = 'Stop'

function Assert($ok, $what) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok    $what"
}
function Wait-Until($what, [scriptblock]$test) {
    foreach ($i in 1..40) {
        if (& $test) { Write-Host "ok    $what"; return }
        Start-Sleep -Milliseconds 250
    }
    throw "FAILED: $what"
}
$exe = "$env:LOCALAPPDATA\Programs\t3-discord\t3-discord.exe"
$apps = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\t3-discord'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$running = { Get-Process t3-discord -ErrorAction Ignore | Where-Object Path -eq $exe }

$env:T3_DISCORD_PROGRAM = (Resolve-Path $Program).Path
foreach ($round in 'install', 'install again') {
    & ([scriptblock]::Create((Get-Content -Raw "$PSScriptRoot\..\install.ps1")))
    Assert (Test-Path $exe) "$round copies the program"
    Wait-Until "$round starts it" { & $running }
}
Assert ((Get-ItemProperty $run).'t3-discord' -eq "`"$exe`" run") 'it starts at sign-in'
Assert ((Get-ItemProperty $apps).DisplayVersion) 'Settings lists it'
Assert (Test-Path "$env:APPDATA\t3-discord\config.toml") 'there is a settings file'

$p = Start-Process $exe 'uninstall' -PassThru; $null = $p.Handle
Assert ($p.WaitForExit(60000) -and $p.ExitCode -eq 0) 'uninstall succeeds'
Wait-Until 'the program is gone' { -not (Test-Path $exe) }
Assert (-not (Test-Path $apps)) 'Settings no longer lists it'
Assert (-not (& $running)) 'nothing is left running'
