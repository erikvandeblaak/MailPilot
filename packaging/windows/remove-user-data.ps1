# Removes MailPilot's own user data on Windows. Called by the uninstaller ONLY when the user
# selected "Ook mijn MailPilot-gegevens ... verwijderen". Mail at the provider is untouched.
#
# Removes:
#   %APPDATA%\vandeblaak\MailPilot        (configuration)
#   %LOCALAPPDATA%\vandeblaak\MailPilot   (database, logs, backups)
#   (the parent folder "vandeblaak" only when it is empty afterwards)
#   Windows Credential Manager entries created by MailPilot (targets "<account>/<kind>.MailPilot",
#   also isolated development profiles "...MailPilot-isolated-<hex>")
#
# Parameters exist for testing; the defaults are the real locations.
#   -Confirm is required (safety: running the script by accident does nothing).
# Exit code: 0 = everything removed, 1 = something could not be removed (see output).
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
$failed = 0

foreach ($d in $ConfigDir, $DataDir) {
    try {
        # Safety: only folders that end in "MailPilot".
        if ((Split-Path -Leaf $d) -ne 'MailPilot') { throw 'onverwachte mapnaam' }
        if (Test-Path -LiteralPath $d) {
            Remove-Item -LiteralPath $d -Recurse -Force
            Write-Output "Verwijderd: $d"
        }
        # The publisher folder only when nothing else is in it (RemoveDirectory fails otherwise).
        $parent = Split-Path -Parent $d
        if ((Split-Path -Leaf $parent) -eq 'vandeblaak' -and (Test-Path -LiteralPath $parent)) {
            try { [IO.Directory]::Delete($parent, $false) } catch { }
        }
    } catch {
        $failed++
        Write-Output "FOUT: niet (volledig) verwijderd: $d ($($_.Exception.Message))"
    }
}

# cmdkey prints "Target: LegacyGeneric:target=<name>"; the label before it is translated on a
# localised Windows ("Doel:"), so only the language-independent part is matched.
$targets = @()
try {
    foreach ($line in (cmdkey /list)) {
        if ($line -match 'LegacyGeneric:target=(.+?)\s*$') {
            $t = $Matches[1]
            if ($t -cmatch $CredentialPattern) { $targets += $t }
        }
    }
} catch {
    $failed++
    Write-Output "FOUT: Referentiebeheer kon niet worden gelezen ($($_.Exception.Message))"
}
$removed = 0
foreach ($t in $targets) {
    cmdkey "/delete:$t" | Out-Null
    if ($LASTEXITCODE -eq 0) {
        $removed++
        Write-Output "Wachtwoord verwijderd uit Referentiebeheer: $t"
    } else {
        $failed++
        Write-Output "FOUT: wachtwoord niet verwijderd uit Referentiebeheer: $t"
    }
}
Write-Output "Klaar. $removed opgeslagen wachtwoord(en) verwijderd."
if ($failed -gt 0) { exit 1 }
exit 0
