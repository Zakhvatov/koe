param([Parameter(Mandatory)][string]$Directory, [switch]$Remove)
$ErrorActionPreference = 'Stop'
$key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
try {
    $raw = $key.GetValue('Path', $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $kind = if ($null -eq $raw) { [Microsoft.Win32.RegistryValueKind]::ExpandString } else { $key.GetValueKind('Path') }
    $entries = @(([string]$raw).Split(';') | Where-Object { $_.Trim().Trim('"').TrimEnd('\') -ne $Directory.TrimEnd('\') })
    if ($Remove) {
        if ($entries.Count -eq ([string]$raw).Split(';').Count) { return }
        if (!$entries.Count) { $key.DeleteValue('Path'); return }
    } else {
        if (!$raw) { $entries = @() }
        $entries += $Directory
    }
    $key.SetValue('Path', ($entries -join ';'), $kind)
} finally {
    $key.Dispose()
}
