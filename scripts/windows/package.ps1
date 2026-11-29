# Builds the Windows release packages into dist\:
#   mailpilot-<version>-windows-x86_64.zip   (mailpilot.exe, mailpilot-gui.exe, install.ps1, LICENSE, README.md)
#   mailpilot-<version>-setup.exe            (NSIS installer, per user; only when NSIS 3 is installed)
#   SHA256SUMS.txt                           (LF line endings, verifiable with `sha256sum -c`)
# Local, UNSIGNED build. Requires Rust (MSVC toolchain). Version = [workspace.package] in Cargo.toml.
#   pwsh scripts/windows/package.ps1 [-OutDir dist] [-SkipBuild]
param([string]$OutDir = 'dist', [switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Push-Location $root
try {
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    if (-not $version) { throw 'no version found in Cargo.toml' }
    $name = "mailpilot-$version-windows-x86_64"
    Write-Host "MailPilot $version - packaging ($name)" -ForegroundColor Cyan

    if (-not $SkipBuild) {
        cargo build --locked --release -p mailpilot-cli -p mailpilot-gui
        if ($LASTEXITCODE -ne 0) { throw 'release build failed' }
    }
    $exe = Join-Path $root 'target\release\mailpilot.exe'
    if (-not (Test-Path $exe)) { throw "not found: $exe" }
    $gui = Join-Path $root 'target\release\mailpilot-gui.exe'
    if (-not (Test-Path $gui)) { throw "not found: $gui" }

    $dist = [IO.Path]::GetFullPath((Join-Path $root $OutDir))
    New-Item -ItemType Directory -Force $dist | Out-Null
    # Only this script's own output is replaced; other files in dist\ are left alone.
    Remove-Item -Force (Join-Path $dist 'mailpilot-*-windows-x86_64.zip'), (Join-Path $dist 'mailpilot-*-setup.exe'), (Join-Path $dist 'SHA256SUMS.txt') -ErrorAction SilentlyContinue

    # --- zip
    $stage = Join-Path ([IO.Path]::GetTempPath()) ("mailpilot-pkg-" + [Guid]::NewGuid().ToString('N'))
    $pkg = Join-Path $stage $name
    New-Item -ItemType Directory -Force $pkg | Out-Null
    try {
        Copy-Item $exe, $gui $pkg
        Copy-Item (Join-Path $PSScriptRoot 'install.ps1') $pkg
        foreach ($f in 'LICENSE', 'README.md') { Copy-Item (Join-Path $root $f) $pkg }
        $zip = Join-Path $dist "$name.zip"
        Compress-Archive -Path $pkg -DestinationPath $zip -CompressionLevel Optimal
    } finally {
        Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
    }

    # --- installer (NSIS). The staged files are exactly what packaging\windows\mailpilot.nsi installs.
    $makensis = @(
        (Get-Command makensis -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source),
        (Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'),
        (Join-Path $env:ProgramFiles 'NSIS\makensis.exe')
    ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    if ($makensis) {
        $nst = Join-Path ([IO.Path]::GetTempPath()) ("mailpilot-nsis-" + [Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Force (Join-Path $nst 'docs') | Out-Null
        try {
            $pw = Join-Path $root 'packaging\windows'
            Copy-Item $exe, $gui $nst
            Copy-Item (Join-Path $pw 'mailpilot.ico'), (Join-Path $pw 'remove-user-data.ps1'), (Join-Path $pw 'path-update.ps1') $nst
            Copy-Item (Join-Path $root 'README.md'), (Join-Path $root 'LICENSE') $nst
            foreach ($d in 'USER_GUIDE.md', 'TROUBLESHOOTING.md', 'GMAIL_SETUP.md', 'PROTAGONIST_SETUP.md') {
                Copy-Item (Join-Path $root "docs\$d") (Join-Path $nst 'docs')
            }
            $setup = Join-Path $dist "mailpilot-$version-setup.exe"
            & $makensis /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" "/DSTAGE=$nst" "/DICON=$(Join-Path $pw 'mailpilot.ico')" `
                "/DSIDEBAR=$(Join-Path $pw 'installer-sidebar.bmp')" "/DOUTFILE=$setup" (Join-Path $pw 'mailpilot.nsi')
            if ($LASTEXITCODE -ne 0) { throw 'makensis failed' }
        } finally {
            Remove-Item -Recurse -Force $nst -ErrorAction SilentlyContinue
        }
    } else {
        Write-Warning 'NSIS (makensis) not found: no setup.exe built (zip only).'
    }

    # --- checksums: sha256sum format ("<hash>  <file>"), LF line endings, UTF-8 without BOM.
    $lines = foreach ($f in (Get-ChildItem $dist -File | Where-Object { $_.Name -like "mailpilot-$version-*" } | Sort-Object Name)) {
        "$((Get-FileHash $f.FullName -Algorithm SHA256).Hash.ToLower())  $($f.Name)"
    }
    [IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS.txt'), (($lines -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))

    Get-ChildItem $dist | Format-Table Name, Length
    Write-Warning 'This build is NOT code-signed. Verify downloads with SHA256SUMS.txt.'
} finally {
    Pop-Location
}
