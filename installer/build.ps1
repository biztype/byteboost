$ErrorActionPreference = 'Stop'

$repositoryRoot = Split-Path -Parent $PSScriptRoot
$manifestPath = Join-Path $repositoryRoot 'native\Cargo.toml'
$manifest = Get-Content $manifestPath -Raw
if ($manifest -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
    throw "Could not read the app version from $manifestPath"
}
$version = $Matches[1]

$requiredFiles = @(
    (Join-Path $repositoryRoot 'Build\ByteBoost.exe'),
    (Join-Path $repositoryRoot 'Build\extension\manifest.json'),
    (Join-Path $repositoryRoot 'Build\release\SHA256SUMS.txt')
)
foreach ($file in $requiredFiles) {
    if (-not (Test-Path $file -PathType Leaf)) {
        throw "Required release build file is missing: $file. Run node build.cjs first."
    }
}

$compilerCommand = Get-Command ISCC.exe -ErrorAction SilentlyContinue
$compiler = if ($compilerCommand) { $compilerCommand.Source } else {
    # Installed for everyone, or just for this Windows account.
    @(
        [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
        (Join-Path $env:LOCALAPPDATA 'Programs')
    ) | Where-Object { $_ } |
        ForEach-Object { Join-Path $_ 'Inno Setup 6\ISCC.exe' } |
        Where-Object { Test-Path $_ -PathType Leaf } |
        Select-Object -First 1
}
if (-not $compiler -or -not (Test-Path $compiler -PathType Leaf)) {
    throw 'Inno Setup 6 is required. Install it, then rerun installer\build.ps1.'
}

$scriptPath = Join-Path $PSScriptRoot 'ByteBoost.iss'
& $compiler "/DAppVersion=$version" '/Qp' $scriptPath
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$installerName = "ByteBoost-$version-Setup.exe"
$installerPath = Join-Path $repositoryRoot "Build\release\$installerName"
if (-not (Test-Path $installerPath -PathType Leaf)) {
    throw "Inno Setup completed without producing $installerPath"
}

$checksumPath = Join-Path $repositoryRoot 'Build\release\SHA256SUMS.txt'
$checksum = (Get-FileHash $installerPath -Algorithm SHA256).Hash.ToLowerInvariant()
$lines = @(Get-Content $checksumPath | Where-Object { $_ -notmatch '\sByteBoost-[\d.]+-Setup\.exe$' })
$lines += "$checksum  $installerName"
[System.IO.File]::WriteAllLines(
    $checksumPath,
    [string[]]$lines,
    [System.Text.UTF8Encoding]::new($false)
)

Write-Host "Created Build\release\$installerName"
