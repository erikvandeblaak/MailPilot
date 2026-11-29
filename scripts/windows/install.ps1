# Installs or removes MailPilot for the current user. No administrator rights, no services.
#
#   pwsh install.ps1                 copy mailpilot.exe to %LOCALAPPDATA%\Programs\MailPilot;
#                                    asks before adding that folder to your user PATH
#   pwsh install.ps1 -Source <exe>   install a specific mailpilot.exe
#   pwsh install.ps1 -Uninstall      remove the program and its PATH entry; asks SEPARATELY
#                                    (type VERWIJDER) before deleting configuration, data and
#                                    the saved passwords in Windows Credential Manager
#
# Install and upgrade never touch user data (configuration, database, logs, saved passwords).
# Without -Source the script takes mailpilot.exe next to itself (release zip) or, in a checkout,
# target\release\mailpilot.exe (build first: cargo build --release).
[CmdletBinding()]
param(
    [string]$Source,
    [switch]$Uninstall
)
$ErrorActionPreference = 'Stop'

$installDir = Join-Path $env:LOCALAPPDATA 'Programs\MailPilot'
$target = Join-Path $installDir 'mailpilot.exe'
# User data, see crates/mailpilot-app/src/paths.rs (ProjectDirs "nl" / "vandeblaak" / "MailPilot").
$dataDirs = @(
    (Join-Path $env:APPDATA 'vandeblaak\MailPilot'),
    (Join-Path $env:LOCALAPPDATA 'vandeblaak\MailPilot')
)

function Confirm-Step([string]$Question) {
    $answer = Read-Host "$Question [j/N]"
    return $answer -match '^(j|ja|y|yes)$'
}

# The user PATH is read and written unexpanded (registry type kept), so entries such as
# %USERPROFILE%\bin survive. The machine PATH is never touched.
function Get-UserPathEntries {
    $key = Get-Item 'HKCU:\Environment'
    $raw = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    return @($raw -split ';' | Where-Object { $_ -ne '' })
}

function Set-UserPathEntries([string[]]$Entries) {
    # Keep the existing registry type (REG_SZ stays REG_SZ); a new value becomes REG_EXPAND_SZ.
    $key = Get-Item 'HKCU:\Environment'
    $kind = 'ExpandString'
    if (($key.GetValueNames() -contains 'Path') -and $key.GetValueKind('Path') -eq 'String') { $kind = 'String' }
    Set-ItemProperty -Path 'HKCU:\Environment' -Name 'Path' -Value ($Entries -join ';') -Type $kind
    # Broadcast WM_SETTINGCHANGE so new terminals see the change (setting a user variable does that).
    [Environment]::SetEnvironmentVariable('MAILPILOT_INSTALL_REFRESH', '1', 'User')
    [Environment]::SetEnvironmentVariable('MAILPILOT_INSTALL_REFRESH', $null, 'User')
}

function Test-SamePath([string]$A, [string]$B) {
    $ea = [Environment]::ExpandEnvironmentVariables($A).TrimEnd('\')
    $eb = [Environment]::ExpandEnvironmentVariables($B).TrimEnd('\')
    return [string]::Equals($ea, $eb, [StringComparison]::OrdinalIgnoreCase)
}

# Saved passwords: the keyring service name is "MailPilot" (isolated development profiles:
# "MailPilot-isolated-<hex>"). Windows Credential Manager shows them as "<account>/<kind>.MailPilot".
# Only exactly that form is matched (same pattern as packaging\windows\remove-user-data.ps1), so
# entries of other programs are never offered for deletion.
function Get-MailPilotCredentialTargets {
    $targets = @()
    foreach ($line in (cmdkey /list)) {
        if ($line -match 'LegacyGeneric:target=(.+)$') {
            $t = $Matches[1].Trim()
            if ($t -cmatch '^[a-z][a-z0-9_-]{0,31}/(imap-password|smtp-password|gmail-refresh-token)\.MailPilot(-isolated-[0-9a-f]{8})?$') { $targets += $t }
        }
    }
    return $targets
}

if ($Uninstall) {
    if (Test-Path $target) {
        try { Remove-Item -Force $target }
        catch { throw "Kan $target niet verwijderen (draait MailPilot nog?): $($_.Exception.Message)" }
        Write-Host "Verwijderd: $target"
    } else {
        Write-Host "Niet geinstalleerd: $target"
    }
    if ((Test-Path $installDir) -and -not (Get-ChildItem -Force $installDir)) { Remove-Item -Force $installDir }

    $entries = Get-UserPathEntries
    $kept = @($entries | Where-Object { -not (Test-SamePath $_ $installDir) })
    if ($kept.Count -ne $entries.Count) {
        Set-UserPathEntries $kept
        Write-Host "Uit het gebruikers-PATH gehaald: $installDir"
    }

    # --- User data: only after a separate, explicit confirmation ---------------------------
    $existing = @($dataDirs | Where-Object { Test-Path $_ })
    $creds = @(Get-MailPilotCredentialTargets)
    if ($existing.Count -eq 0 -and $creds.Count -eq 0) {
        Write-Host 'Geen configuratie, gegevens of opgeslagen wachtwoorden gevonden.'
        return
    }
    Write-Host ''
    Write-Host 'Je configuratie, gegevens en opgeslagen wachtwoorden staan er nog:' -ForegroundColor Yellow
    $existing | ForEach-Object { Write-Host "  map         $_" }
    $creds | ForEach-Object { Write-Host "  wachtwoord  $_  (Windows Referentiebeheer)" }
    Write-Host 'Dit zijn accounts, concepten, het auditlogboek en de wachtwoorden van je mailaccounts.'
    Write-Host 'Verwijderen kan niet ongedaan worden gemaakt. Je e-mail op de server blijft staan.'
    $answer = Read-Host 'Typ VERWIJDER om dit alles definitief te wissen (iets anders = bewaren)'
    if ($answer -cne 'VERWIJDER') {
        Write-Host 'Gegevens en wachtwoorden zijn bewaard.'
        return
    }
    foreach ($d in $existing) {
        Remove-Item -Recurse -Force $d
        Write-Host "Gewist: $d"
    }
    foreach ($c in $creds) {
        cmdkey "/delete:$c" | Out-Null
        if ($LASTEXITCODE -eq 0) { Write-Host "Gewist: $c" } else { Write-Warning "Kon niet wissen: $c" }
    }
    return
}

# --- Install / upgrade ---------------------------------------------------------------------
if (-not $Source) {
    $candidates = @(
        (Join-Path $PSScriptRoot 'mailpilot.exe'),
        (Join-Path $PSScriptRoot '..\..\target\release\mailpilot.exe')
    )
    $Source = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $Source) {
        throw 'mailpilot.exe niet gevonden. Bouw eerst (cargo build --release) of geef -Source <pad naar mailpilot.exe>.'
    }
}
$Source = (Resolve-Path $Source).Path
if ((Split-Path -Leaf $Source) -ne 'mailpilot.exe') { throw "-Source moet naar mailpilot.exe wijzen: $Source" }

New-Item -ItemType Directory -Force $installDir | Out-Null
try { Copy-Item -Force $Source $target }
catch { throw "Kan $target niet overschrijven (draait MailPilot nog?): $($_.Exception.Message)" }
Write-Host "Geinstalleerd: $target"
& $target --version

$entries = Get-UserPathEntries
if ($entries | Where-Object { Test-SamePath $_ $installDir }) {
    Write-Host 'Staat al in je gebruikers-PATH.'
} elseif (Confirm-Step "Mag $installDir aan je gebruikers-PATH worden toegevoegd?") {
    Set-UserPathEntries ($entries + $installDir)
    Write-Host "Toegevoegd aan het gebruikers-PATH. Open een nieuwe terminal en start 'mailpilot setup'."
} else {
    Write-Host "PATH niet gewijzigd. Start MailPilot met: $target"
}
