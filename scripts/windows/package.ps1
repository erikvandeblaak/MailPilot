# Builds the Windows release package into dist\:
#   mailpilot-<version>-windows-x86_64.zip   (mailpilot.exe, install.ps1, LICENSE/README.md if present)
#   SHA256SUMS.txt                           (LF line endings, verifiable with `sha256sum -c`)
# Local, UNSIGNED build. Requires Rust (MSVC toolchain). Version = [workspace.package] in Cargo.toml.
#   pwsh scripts/windows/package.ps1 [-OutDir dist]
param([string]$OutDir = 'dist')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Push-Location $root
try {
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    if (-not $version) { throw 'no version found in Cargo.toml' }
    $name = "mailpilot-$version-windows-x86_64"
    Write-Host "MailPilot $version - packaging ($name)" -ForegroundColor Cyan

    cargo build --locked --release -p mailpilot-cli
    if ($LASTEXITCODE -ne 0) { throw 'release build failed' }
    $exe = Join-Path $root 'target\release\mailpilot.exe'
    if (-not (Test-Path $exe)) { throw "not found: $exe" }

    $dist = [IO.Path]::GetFullPath((Join-Path $root $OutDir))
    New-Item -ItemType Directory -Force $dist | Out-Null
    # Only this script's own output is replaced; other files in dist\ are left alone.
    Remove-Item -Force (Join-Path $dist 'mailpilot-*-windows-x86_64.zip'), (Join-Path $dist 'SHA256SUMS.txt') -ErrorAction SilentlyContinue

    $stage = Join-Path ([IO.Path]::GetTempPath()) ("mailpilot-pkg-" + [Guid]::NewGuid().ToString('N'))
    $pkg = Join-Path $stage $name
    New-Item -ItemType Directory -Force $pkg | Out-Null
    try {
        Copy-Item $exe $pkg
        Copy-Item (Join-Path $PSScriptRoot 'install.ps1') $pkg
        foreach ($f in 'LICENSE', 'NOTICE', 'README.md') {
            if (Test-Path (Join-Path $root $f)) { Copy-Item (Join-Path $root $f) $pkg }
        }
        $zip = Join-Path $dist "$name.zip"
        Compress-Archive -Path $pkg -DestinationPath $zip -CompressionLevel Optimal
    } finally {
        Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
    }

    # sha256sum format ("<hash>  <file>"), LF line endings, UTF-8 without BOM.
    $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
    [IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS.txt'), "$hash  $name.zip`n", [Text.UTF8Encoding]::new($false))

    Get-ChildItem $dist | Format-Table Name, Length
    Write-Warning 'This build is NOT code-signed. Verify downloads with SHA256SUMS.txt.'
} finally {
    Pop-Location
}
