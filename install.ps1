# scant installer for Windows 10, Windows 11 and Windows Server.
#   irm https://sheduxdevworks.github.io/scant/install.ps1 | iex
# Options (environment variables):
#   SCANT_VERSION      version without the v, default is the latest release
#   SCANT_INSTALL_DIR  where to put scant.exe, default %LOCALAPPDATA%\Programs\scant
#   SCANT_SKILL=1      also install the agent skill for Claude Code
#   SCANT_HOOK=1       also install the Claude Code hook (grep and rg go to scant)
$ErrorActionPreference = 'Stop'
# Windows PowerShell 5.1 (the default on Server 2016 to 2022) needs TLS 1.2 forced on.
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
$ProgressPreference = 'SilentlyContinue'

$Repo = 'sheduxdevworks/scant'
$Version = if ($env:SCANT_VERSION) { $env:SCANT_VERSION } else { 'latest' }
$Dest = if ($env:SCANT_INSTALL_DIR) { $env:SCANT_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\scant' }

$arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
$target = switch ($arch) {
    'AMD64' { 'x86_64-pc-windows-msvc' }
    'ARM64' { 'aarch64-pc-windows-msvc' }
    default { throw "unsupported CPU $arch" }
}
$asset = "scant-$target.zip"
$base = if ($Version -eq 'latest') { "https://github.com/$Repo/releases/latest/download" } else { "https://github.com/$Repo/releases/download/v$Version" }

function Step($label, $text) { Write-Host ("{0,-9} {1}" -f $label, $text) -ForegroundColor DarkGray }

Write-Host 'scant installer' -ForegroundColor White
Step 'target' $target
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("scant-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    Step 'download' $asset
    Invoke-WebRequest "$base/$asset" -OutFile (Join-Path $tmp $asset) -UseBasicParsing
    Invoke-WebRequest "$base/SHA256SUMS" -OutFile (Join-Path $tmp 'SHA256SUMS') -UseBasicParsing

    Step 'verify' 'sha256'
    $line = Get-Content (Join-Path $tmp 'SHA256SUMS') | Where-Object { $_ -match [Regex]::Escape($asset) + '$' } | Select-Object -First 1
    if (-not $line) { throw "no checksum for $asset" }
    $want = ($line -split '\s+')[0].ToLower()
    $have = (Get-FileHash (Join-Path $tmp $asset) -Algorithm SHA256).Hash.ToLower()
    if ($want -ne $have) { throw 'checksum mismatch, refusing to install' }

    Step 'install' (Join-Path $Dest 'scant.exe')
    Expand-Archive (Join-Path $tmp $asset) -DestinationPath $tmp -Force
    New-Item -ItemType Directory -Path $Dest -Force | Out-Null
    Copy-Item (Join-Path $tmp "scant-$target\scant.exe") (Join-Path $Dest 'scant.exe') -Force
}
finally {
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}

$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if (($userPath -split ';') -notcontains $Dest) {
    [Environment]::SetEnvironmentVariable('Path', ($userPath.TrimEnd(';') + ';' + $Dest), 'User')
    $env:Path += ';' + $Dest
    Step 'path' 'added to your user PATH, open a new terminal to use it everywhere'
}
if ($env:SCANT_SKILL -eq '1') {
    Step 'skill' 'installing agent skill'
    & (Join-Path $Dest 'scant.exe') --install-skill
}
if ($env:SCANT_HOOK -eq '1') {
    Step 'hook' 'installing Claude Code hook'
    & (Join-Path $Dest 'scant.exe') --install-hook
}
Write-Host ('installed ' + (& (Join-Path $Dest 'scant.exe') --version)) -ForegroundColor Green
Write-Host 'next: scant --help        agent skill: scant --install-skill' -ForegroundColor DarkGray
