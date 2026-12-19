# Global variables justified: profile file maintains session state
[Diagnostics.CodeAnalysis.SuppressMessageAttribute("PSAvoidGlobalVars", "")]
param()

function Add-PathEntry
{
    param (
        [string]$Directory,
        [switch]$Prepend,
        [bool]$WindowsPlatform = ([IO.Path]::DirectorySeparatorChar -eq '\')
    )

    if (-not (Test-Path -LiteralPath $Directory -PathType Container))
    {
        return
    }

    $comparison = [System.StringComparison]::Ordinal
    if ($WindowsPlatform)
    {
        $comparison = [System.StringComparison]::OrdinalIgnoreCase
    }

    $trimChars = [char[]]@(
        [System.IO.Path]::DirectorySeparatorChar,
        [System.IO.Path]::AltDirectorySeparatorChar
    )
    $normalizedDirectory = $Directory.Replace(
        [IO.Path]::AltDirectorySeparatorChar, [IO.Path]::DirectorySeparatorChar
    ).TrimEnd($trimChars)

    $entries = @($env:PATH -split [System.IO.Path]::PathSeparator | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
    $remaining = [System.Collections.Generic.List[string]]::new()
    $found = $false
    $firstMatches = $false
    for ($i = 0; $i -lt $entries.Count; $i++)
    {
        $entry = $entries[$i]
        $normalizedEntry = $entry.Replace(
            [IO.Path]::AltDirectorySeparatorChar, [IO.Path]::DirectorySeparatorChar
        ).TrimEnd($trimChars)
        if ([string]::Equals($normalizedEntry, $normalizedDirectory, $comparison))
        {
            if ($i -eq 0)
            {
                $firstMatches = $true
            }
            $found = $true
            continue
        }
        $remaining.Add($entry)
    }

    if ($Prepend)
    {
        if ($firstMatches -and $remaining.Count -eq ($entries.Count - 1))
        {
            return
        }
        $newEntries = @($Directory) + @($remaining)
        $env:PATH = $newEntries -join [System.IO.Path]::PathSeparator
        return
    }

    if ($found)
    {
        return
    }

    if ([string]::IsNullOrEmpty($env:PATH))
    {
        $env:PATH = $Directory
    }
    else
    {
        $env:PATH += "$([System.IO.Path]::PathSeparator)$Directory"
    }
}

# Discover user-installed commands before configuring optional integrations.
$cargoHome = $env:CARGO_HOME
if ([string]::IsNullOrEmpty($cargoHome))
{
    $cargoHome = Join-Path $HOME ".cargo"
}
Add-PathEntry -Directory (Join-Path $cargoHome "bin") -Prepend

$goBinDir = $env:GOBIN
if ([string]::IsNullOrEmpty($goBinDir))
{
    $goPath = $env:GOPATH
    if ([string]::IsNullOrEmpty($goPath))
    {
        $goWorkspace = Join-Path (Join-Path $HOME "src") "go"
    }
    else
    {
        $goWorkspace = ($goPath -split [System.IO.Path]::PathSeparator)[0]
    }
    if (-not [string]::IsNullOrEmpty($goWorkspace))
    {
        $goBinDir = Join-Path $goWorkspace "bin"
    }
}
if (-not [string]::IsNullOrEmpty($goBinDir))
{
    Add-PathEntry -Directory $goBinDir -Prepend
}

Add-PathEntry -Directory (Join-Path $HOME ".bin") -Prepend

$localBinDir = Join-Path (Join-Path $HOME ".local") "bin"
Add-PathEntry -Directory $localBinDir -Prepend

if (Get-Module PSReadLine)
{
    Set-PSReadLineOption -BellStyle None
    Set-PSReadLineOption -HistorySearchCursorMovesToEnd
    Set-PSReadLineOption -MaximumHistoryCount 100000
    # Terminals emit ESC DEL (Alt+Backspace) for Ctrl+Backspace so word deletion survives tmux.
    if (Get-Command Set-PSReadLineKeyHandler -ErrorAction SilentlyContinue)
    {
        Set-PSReadLineKeyHandler -Chord 'Alt+Backspace' -Function BackwardKillWord
    }
    # Older bundled PSReadLine versions lack some display options.
    $psReadLineParameters = (Get-Command Set-PSReadLineOption).Parameters
    if ($psReadLineParameters.ContainsKey('PredictionSource'))
    {
        Set-PSReadLineOption -PredictionSource History
    }
    if ($psReadLineParameters.ContainsKey('PredictionViewStyle'))
    {
        Set-PSReadLineOption -PredictionViewStyle InlineView
    }
    if ($psReadLineParameters.ContainsKey('Colors'))
    {
        Set-PSReadLineOption -Colors @{
            "Command"   = "#7aa2f7"
            "Comment"   = "#565f89"
            "Default"   = "#c0caf5"
            "Emphasis"  = "#bb9af7"
            "Error"     = "#f7768e"
            "Keyword"   = "#bb9af7"
            "Member"    = "#7dcfff"
            "Number"    = "#ff9e64"
            "Operator"  = "#7dcfff"
            "Parameter" = "#e0af68"
            "String"    = "#9ece6a"
            "Type"      = "#7dcfff"
            "Variable"  = "#7aa2f7"
        }
    }
}

$Global:GitExists = [bool](Get-Command "git" -ErrorAction SilentlyContinue)

function Test-DotfilesAliasWritable
{
    param([string] $Name)

    $existing = Get-Alias -Name $Name -ErrorAction SilentlyContinue
    $protected = [System.Management.Automation.ScopedItemOptions]'ReadOnly, Constant'
    return $null -eq $existing -or -not ($existing.Options -band $protected)
}

function Resolve-ExecutablePath
{
    param (
        [string]$Path
    )

    if ([string]::IsNullOrWhiteSpace($Path))
    {
        return $Path
    }

    try
    {
        $info = [System.IO.FileInfo]::new($Path)
        if ($info.Exists -and ($info | Get-Member -Name 'ResolveLinkTarget' -MemberType Method))
        {
            $target = $info.ResolveLinkTarget($true)
            if ($null -ne $target)
            {
                return $target.FullName
            }
            if ($null -ne $info.Directory)
            {
                $dirTarget = $info.Directory.ResolveLinkTarget($true)
                if ($null -ne $dirTarget)
                {
                    return Join-Path $dirTarget.FullName $info.Name
                }
            }
        }
        return $info.FullName
    }
    catch
    {
        return $Path
    }
}

function Test-CodeInsidersAvailable
{
    param(
        [string] $HomeDirectory = $HOME,
        [string] $RealBinary = '/usr/bin/code-insiders',
        [bool] $WindowsPlatform = ([IO.Path]::DirectorySeparatorChar -eq '\')
    )

    $command = Get-Command "code-insiders" -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($null -eq $command)
    {
        return $false
    }
    if ($WindowsPlatform -or $command.CommandType -ne 'Application')
    {
        return $true
    }

    $managedShim = Join-Path (Join-Path (Join-Path $HomeDirectory ".local") "bin") "code-insiders"
    if (-not (Test-Path -LiteralPath $managedShim -PathType Leaf))
    {
        return $true
    }
    if ((Resolve-ExecutablePath -Path $command.Source) -cne (Resolve-ExecutablePath -Path $managedShim))
    {
        return $true
    }

    $lines = @(Get-Content -LiteralPath $managedShim -TotalCount 2 -ErrorAction SilentlyContinue)
    if ($lines.Count -ge 2 -and $lines[1] -ceq '# dotfiles-managed-shim: code-insiders')
    {
        if (-not (Test-Path -LiteralPath $RealBinary -PathType Leaf))
        {
            return $false
        }
        $mode = [System.IO.File]::GetUnixFileMode($RealBinary)
        $execBits = [System.IO.UnixFileMode]::UserExecute -bor
            [System.IO.UnixFileMode]::GroupExecute -bor
            [System.IO.UnixFileMode]::OtherExecute
        return [bool]($mode -band $execBits)
    }

    return $true
}

if ((Test-CodeInsidersAvailable) -and (Test-DotfilesAliasWritable 'code'))
{
    Set-Alias -Name code -Value code-insiders
}

if ((Test-Path -LiteralPath (Join-Path $localBinDir 'dot.cmd') -PathType Leaf) -and (Test-DotfilesAliasWritable 'dotfiles'))
{
    Set-Alias -Name dotfiles -Value dot
}

# AI CLI aliases
if ((Get-Command "codex" -ErrorAction SilentlyContinue) -and (Test-DotfilesAliasWritable 'ai'))
{
    function Invoke-CodexChat
    {
        codex @args
    }

    Set-Alias -Name ai -Value Invoke-CodexChat
}

$powerShellConfig = Join-Path (Join-Path $HOME ".config") "powershell"
$promptPath = Join-Path $powerShellConfig "prompt.ps1"
if (Test-Path -LiteralPath $promptPath -PathType Leaf)
{
    . $promptPath
}
else
{
    Write-Warning "Missing PowerShell prompt: $promptPath. Run 'dot up' to install the link."
}

# Load additional profile scripts from profile.d directory
$profileDir = Join-Path $powerShellConfig "profile.d"
if (Test-Path -LiteralPath $profileDir -PathType Container)
{
    Get-ChildItem -LiteralPath $profileDir -Filter "*.ps1" -File |
        Sort-Object -Property FullName |
        ForEach-Object {
            $fragment = $_.FullName
            try
            {
                . $fragment
            }
            catch
            {
                Write-Warning "Could not load PowerShell profile fragment '${fragment}': $_"
            }
        }
}
