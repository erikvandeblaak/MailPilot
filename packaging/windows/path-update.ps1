# Adds or removes one directory in the *user* PATH (never the system PATH).
# Called by the MailPilot installer/uninstaller:
#   path-update.ps1 -Action Add    -Dir <installdir>
#   path-update.ps1 -Action Remove -Dir <installdir>
#
# The value is read and written RAW in HKCU\Environment: entries such as %USERPROFILE%\bin are
# never expanded, the registry type (REG_SZ / REG_EXPAND_SZ) is kept, and every other entry is
# left byte-for-byte as it was, so Remove exactly reverses Add. ([Environment]::Get/Set-
# EnvironmentVariable would expand %VAR% entries and rewrite the value as REG_SZ.)
# Idempotent: Add never creates a duplicate; Remove only removes exact matches (case-insensitive,
# trailing backslash ignored).
#
# Exit codes: 0 = PATH changed (Add) / done (Remove), 10 = Add: already present, nothing changed
# (the installer then does not claim the entry), 1 = error, nothing changed.
# -Name exists for testing only (another value under HKCU\Environment).
param(
    [Parameter(Mandatory)][ValidateSet('Add', 'Remove')][string]$Action,
    [Parameter(Mandatory)][string]$Dir,
    [string]$Name = 'Path'
)
$ErrorActionPreference = 'Stop'
try {
    $Dir = $Dir.Trim().Trim('"')
    if ($Dir -eq '' -or $Dir.Contains(';')) { throw "Ongeldige map voor PATH: '$Dir'" }
    $norm = { param($p) [Environment]::ExpandEnvironmentVariables($p.Trim().Trim('"')).TrimEnd('\') }
    $target = & $norm $Dir

    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
    if ($null -eq $key) { throw 'HKCU\Environment niet gevonden.' }
    $kind = [Microsoft.Win32.RegistryValueKind]::ExpandString
    $raw = ''
    if ($key.GetValueNames() -contains $Name) {
        $kind = $key.GetValueKind($Name)
        if ($kind -ne 'String' -and $kind -ne 'ExpandString') { throw "Onverwacht registertype voor ${Name}: $kind" }
        $raw = [string]$key.GetValue($Name, '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    }
    $parts = @()
    if ($raw -ne '') { $parts = @($raw.Split(';')) }
    $isTarget = { param($p) ($p.Trim() -ne '') -and ((& $norm $p) -ieq $target) }
    $present = @($parts | Where-Object { & $isTarget $_ }).Count -gt 0

    $new = $null
    if ($Action -eq 'Add') {
        if ($present) { Write-Output "Al in PATH: $Dir"; exit 10 }
        # Keep a trailing ';' at the end, so Remove restores the original text exactly.
        if ($raw -eq '') { $new = $Dir }
        elseif ($raw.EndsWith(';')) { $new = $raw + $Dir + ';' }
        else { $new = $raw + ';' + $Dir }
        if ($new.Length -gt 32000) { throw 'Het gebruikers-PATH wordt te lang; niet gewijzigd.' }
    } else {
        if (-not $present) { Write-Output "Niet in PATH: $Dir"; exit 0 }
        $new = @($parts | Where-Object { -not (& $isTarget $_) }) -join ';'
    }

    if ($new -eq '') { $key.DeleteValue($Name, $false) } else { $key.SetValue($Name, $new, $kind) }
    $key.Close()
    # Broadcast WM_SETTINGCHANGE so new terminals see the change (setting a user variable does that).
    try {
        [Environment]::SetEnvironmentVariable('MAILPILOT_PATH_REFRESH', '1', 'User')
        [Environment]::SetEnvironmentVariable('MAILPILOT_PATH_REFRESH', $null, 'User')
    } catch { }
    if ($Action -eq 'Add') { Write-Output "Toegevoegd aan PATH: $Dir" } else { Write-Output "Verwijderd uit PATH: $Dir" }
    exit 0
} catch {
    Write-Output "FOUT: $($_.Exception.Message)"
    exit 1
}
