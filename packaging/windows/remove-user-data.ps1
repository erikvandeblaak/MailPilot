# Removes MailPilot's own user data on Windows. Called by the uninstaller ONLY when the user
# selected "Ook mijn MailPilot-gegevens ... verwijderen". Mail at the provider is untouched.
#
# Removes:
#   %APPDATA%\vandeblaak\MailPilot        (configuration)
#   %LOCALAPPDATA%\vandeblaak\MailPilot   (database, logs, backups)
#   Windows Credential Manager entries created by MailPilot (targets "<account>/<kind>.MailPilot",
#   also isolated development profiles "...MailPilot-isolated-<hex>")
#
# Parameters exist for testing; the defaults are the real locations.
#   -Confirm is required (safety: running the script by accident does nothing).
param(
    [switch]$Confirm,
    [string]$ConfigDir = (Join-Path $env:APPDATA 'vandeblaak\MailPilot'),
    [string]$DataDir = (Join-Path $env:LOCALAPPDATA 'vandeblaak\MailPilot'),
    [string]$CredentialPattern = '^[a-z][a-z0-9_-]{0,31}/(imap-password|smtp-password|gmail-refresh-token)\.MailPilot(-isolated-[0-9a-f]{8})?$'
)
$ErrorActionPreference = 'Stop'
if (-not $Confirm) {
    Write-Output 'Niets verwijderd: -Confirm ontbreekt.'
    exit 0
}

foreach ($d in $ConfigDir, $DataDir) {
    # Safety: only folders that end in "MailPilot".
    if ((Split-Path -Leaf $d) -ne 'MailPilot') { throw "Onverwachte map, niet verwijderd: $d" }
    if (Test-Path -LiteralPath $d) {
        Remove-Item -LiteralPath $d -Recurse -Force
        Write-Output "Verwijderd: $d"
    }
}

$targets = @()
foreach ($line in (cmdkey /list)) {
    if ($line -match 'Target:\s*(?:LegacyGeneric:target=)?(.+?)\s*$') {
        $t = $Matches[1]
        if ($t -match $CredentialPattern) { $targets += $t }
    }
}
foreach ($t in $targets) {
    cmdkey "/delete:$t" | Out-Null
    Write-Output "Wachtwoord verwijderd uit Referentiebeheer: $t"
}
Write-Output "Klaar. $($targets.Count) opgeslagen wachtwoord(en) verwijderd."
