# T3 Code on Discord: downloads the latest release and installs it for you.
#   irm https://raw.githubusercontent.com/kleopasevan/t3-discord/main/install.ps1 | iex

& {
    $ErrorActionPreference = 'Stop'
    # The progress bar makes Windows PowerShell download many times slower.
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $url = 'https://github.com/kleopasevan/t3-discord/releases/latest/download/t3-discord.exe'
    $file = Join-Path ([IO.Path]::GetTempPath()) "t3-discord-$([guid]::NewGuid().ToString('N')).exe"
    try {
        if ($env:T3_DISCORD_PROGRAM) {
            Copy-Item $env:T3_DISCORD_PROGRAM $file
        } else {
            Write-Host 'Downloading T3 Code on Discord...'
            Invoke-WebRequest -UseBasicParsing $url -OutFile $file
        }
        # Not -Wait: that would also wait for the copy that keeps running.
        $p = Start-Process $file 'install' -PassThru
        $null = $p.Handle
        $p.WaitForExit()
        if ($p.ExitCode -ne 0) { throw 'The installation did not finish. The reason is above.' }
    } finally {
        Remove-Item $file -ErrorAction Ignore
    }
}
