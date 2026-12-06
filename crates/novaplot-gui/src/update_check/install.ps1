param([int]$ParentId, [string]$Target, [string]$Archive, [string]$Old, [string]$Platform, [string]$Action)
$ErrorActionPreference = 'Stop'
if ($ParentId -ne 0 -and (Get-Process -Id $ParentId -ErrorAction SilentlyContinue)) {
    Wait-Process -Id $ParentId -ErrorAction SilentlyContinue
}
$backup = "$Target.previous"
$stage = Join-Path (Split-Path -LiteralPath $Target) ('.novaplot-update-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $stage | Out-Null
try {
    $restart = @{ FilePath = $Target }
    if ($Action -eq 'restore') {
        if (!(Test-Path -LiteralPath $backup)) { throw 'Previous installation is missing.' }
        $replaced = Join-Path $stage 'replaced.exe'
        [IO.File]::Move($Target, $replaced)
        try { [IO.File]::Move($backup, $Target) }
        catch { [IO.File]::Move($replaced, $Target); throw }
        Remove-Item -LiteralPath $replaced
    } else {
        if (Test-Path -LiteralPath $backup) { throw 'Previous installation still exists.' }
        # .NET directly, not Expand-Archive: on some Windows PowerShell 5.1 installations
        # Expand-Archive fails with "Cannot find an overload for ExtractToDirectory".
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = (Resolve-Path -LiteralPath $Archive).ProviderPath
        [IO.Compression.ZipFile]::ExtractToDirectory($zip, $stage)
        $new = @(Get-ChildItem -LiteralPath $stage -Filter novaplot.exe -File -Recurse)
        if ($new.Count -ne 1) { throw 'Expected one novaplot.exe in the update.' }
        # Stage a complete file before renaming: Explorer never sees a partial executable.
        [IO.File]::Move($Target, $backup)
        try { [IO.File]::Move($new[0].FullName, $Target) }
        catch { [IO.File]::Move($backup, $Target); throw }
        $restart.ArgumentList = @('--updated-from', $Old)
    }
    if ($ParentId -eq 0) {
        Write-Output 'Start-Process'
        Write-Output $restart.FilePath
        Write-Output $restart.ArgumentList
    } else {
        Start-Process @restart
    }
} finally {
    if (!(Test-Path -LiteralPath (Join-Path $stage 'replaced.exe'))) {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
}
