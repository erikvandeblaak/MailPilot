# Adds or removes one directory in the *user* PATH (never the system PATH).
# Called by the MailPilot installer/uninstaller:
#   path-update.ps1 -Action Add    -Dir <installdir>
#   path-update.ps1 -Action Remove -Dir <installdir>
# Idempotent: Add never creates a duplicate; Remove only removes exact matches (case-insensitive,
# trailing backslash ignored). [Environment]::SetEnvironmentVariable notifies running programs.
param(
    [Parameter(Mandatory)][ValidateSet('Add', 'Remove')][string]$Action,
    [Parameter(Mandatory)][string]$Dir
)
$ErrorActionPreference = 'Stop'
$norm = { param($p) [Environment]::ExpandEnvironmentVariables($p).TrimEnd('\') }
$target = & $norm $Dir
$current = [Environment]::GetEnvironmentVariable('Path', 'User')
$parts = @()
if ($current) { $parts = @($current.Split(';') | Where-Object { $_ -ne '' }) }
$present = @($parts | Where-Object { (& $norm $_) -ieq $target }).Count -gt 0

switch ($Action) {
    'Add' {
        if ($present) { Write-Output "Al in PATH: $Dir"; exit 0 }
        [Environment]::SetEnvironmentVariable('Path', (@($parts + $Dir) -join ';'), 'User')
        Write-Output "Toegevoegd aan PATH: $Dir"
    }
    'Remove' {
        if (-not $present) { Write-Output "Niet in PATH: $Dir"; exit 0 }
        $keep = @($parts | Where-Object { (& $norm $_) -ine $target })
        [Environment]::SetEnvironmentVariable('Path', ($keep -join ';'), 'User')
        Write-Output "Verwijderd uit PATH: $Dir"
    }
}
