# Global variables justified: profile file maintains session state
[Diagnostics.CodeAnalysis.SuppressMessageAttribute("PSAvoidGlobalVars", "")]
[Diagnostics.CodeAnalysis.SuppressMessageAttribute(
    "PSUseApprovedVerbs",
    "dot",
    Justification = "dot is the established short form of the dotfiles command"
)]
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

function dot
{
    dotfiles @args
}

function Format-PromptPath
{
    param(
        [string] $Path,
        [string] $HomeDirectory,
        [bool] $WindowsPlatform = ([IO.Path]::DirectorySeparatorChar -eq '\')
    )

    if ([string]::IsNullOrEmpty($HomeDirectory))
    {
        return $Path
    }

    $comparison = [StringComparison]::Ordinal
    $separator = '/'
    if ($WindowsPlatform)
    {
        $comparison = [StringComparison]::OrdinalIgnoreCase
        $separator = '\'
        $Path = $Path.Replace('/', '\')
        $HomeDirectory = $HomeDirectory.Replace('/', '\')
    }

    $homePath = $HomeDirectory.TrimEnd([char]$separator)
    if ([string]::Equals($Path.TrimEnd([char]$separator), $homePath, $comparison))
    {
        return '~'
    }
    if ($Path.StartsWith($homePath + $separator, $comparison))
    {
        return '~' + $separator + $Path.Substring($homePath.Length + 1)
    }
    return $Path
}

function Test-PromptRoot
{
    param(
        [string] $UserName = [Environment]::UserName,
        [bool] $WindowsPlatform = ([IO.Path]::DirectorySeparatorChar -eq '\')
    )

    return -not $WindowsPlatform -and $UserName -ceq 'root'
}

function Get-PromptHostPrefix
{
    param(
        [string] $SshConnection = $env:SSH_CONNECTION,
        [string] $DockerEnvPath = '/.dockerenv',
        [string] $HostName = [System.Net.Dns]::GetHostName(),
        [bool] $WindowsPlatform = ([IO.Path]::DirectorySeparatorChar -eq '\')
    )

    $inSsh = -not [string]::IsNullOrEmpty($SshConnection)
    $inContainer = (-not $WindowsPlatform) -and (Test-Path -LiteralPath $DockerEnvPath)
    if (($inSsh -or $inContainer) -and -not [string]::IsNullOrWhiteSpace($HostName))
    {
        return "$HostName "
    }
    return ""
}

$Global:PromptHostPrefix = Get-PromptHostPrefix
$Global:PromptLastHistoryId = $null

$Global:IsNestedPwsh = $false
if ([IO.Path]::DirectorySeparatorChar -ne '\')
{
    $pwshCmd = Get-Command "pwsh" -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($null -ne $pwshCmd)
    {
        if ([string]::IsNullOrEmpty($env:SHELL))
        {
            $Global:IsNestedPwsh = $true
        }
        else
        {
            $resolvedPwsh = Resolve-ExecutablePath -Path $pwshCmd.Path
            $resolvedShell = Resolve-ExecutablePath -Path $env:SHELL
            if ($resolvedPwsh -cne $resolvedShell)
            {
                $Global:IsNestedPwsh = $true
            }
        }
    }
}

function Prompt
{
    param (
    )

    $origLastSuccess = $?
    $hasOrigLastExitCode = Test-Path -LiteralPath Variable:global:LASTEXITCODE
    $origLastExitCode = if ($hasOrigLastExitCode) { $global:LASTEXITCODE } else { $null }

    $esc = [char]27
    $reset = "$esc[0m"
    $blue = "$esc[38;2;122;162;247m"
    $cyan = "$esc[38;2;125;207;255m"
    $foreground = "$esc[38;2;192;202;245m"
    $magenta = "$esc[38;2;187;154;247m"
    $red = "$esc[38;2;247;118;142m"
    $yellow = "$esc[38;2;224;175;104m"

    $promptLine = ""
    $promptHostPrefix = if (Test-Path -LiteralPath Variable:global:PromptHostPrefix) { $Global:PromptHostPrefix } else { "" }
    if (-not [string]::IsNullOrEmpty($promptHostPrefix))
    {
        $promptLine += "${cyan}${promptHostPrefix}${reset}"
    }
    $isNestedPwsh = (Test-Path -LiteralPath Variable:global:IsNestedPwsh) -and $Global:IsNestedPwsh
    if ($isNestedPwsh)
    {
        $promptLine += "${cyan}pwsh ${reset}"
    }

    $curPath = Format-PromptPath -Path $ExecutionContext.SessionState.Path.CurrentLocation.Path -HomeDirectory $HOME

    $promptLine += "${yellow}${curPath}${reset}"

    $gitExists = (Test-Path -LiteralPath Variable:global:GitExists) -and $Global:GitExists
    if ($gitExists)
    {
        try
        {
            # Detached HEAD (1) and an absent exact tag are expected native exits.
            $PSNativeCommandUseErrorActionPreference = $false
            $branchName = git symbolic-ref --quiet --short HEAD 2> $null
            if ($LASTEXITCODE -notin 0, 1)
            {
                $branchName = $null
            }
            elseif ($LASTEXITCODE -eq 1)
            {
                $branchName = git describe --tags --exact-match HEAD 2> $null
                if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($branchName))
                {
                    $sha = git rev-parse --short HEAD 2> $null
                    if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($sha))
                    {
                        $branchName = "@$sha"
                    }
                    else
                    {
                        $branchName = $null
                    }
                }
            }
        }
        catch
        {
            # Native-command errors can be terminating, including outside a worktree.
            $branchName = $null
        }
        finally
        {
            if ($hasOrigLastExitCode)
            {
                $global:LASTEXITCODE = $origLastExitCode
            }
            else
            {
                Remove-Variable -Name LASTEXITCODE -Scope Global -ErrorAction SilentlyContinue
            }
        }
        if (-not [string]::IsNullOrWhiteSpace($branchName))
        {
            $promptLine += "${foreground} ${branchName}${reset}"
        }
    }

    $durationText = ""
    $lastHistory = Get-History -Count 1 -ErrorAction SilentlyContinue
    $lastHistoryId = if (Test-Path -LiteralPath Variable:global:PromptLastHistoryId) { $Global:PromptLastHistoryId } else { $null }
    if ($null -ne $lastHistory -and $lastHistory.Id -ne $lastHistoryId)
    {
        $Global:PromptLastHistoryId = $lastHistory.Id
        if ($null -ne $lastHistory.StartExecutionTime -and $null -ne $lastHistory.EndExecutionTime)
        {
            $elapsed = [int][Math]::Floor(($lastHistory.EndExecutionTime - $lastHistory.StartExecutionTime).TotalSeconds)
            if ($elapsed -ge 5)
            {
                if ($elapsed -lt 60)
                {
                    $durationText = "${elapsed}s"
                }
                elseif ($elapsed -lt 3600)
                {
                    $mins = [int][Math]::Floor($elapsed / 60)
                    $secs = $elapsed % 60
                    $durationText = if ($secs -gt 0) { "${mins}m${secs}s" } else { "${mins}m" }
                }
                else
                {
                    $hours = [int][Math]::Floor($elapsed / 3600)
                    $mins = [int][Math]::Floor(($elapsed % 3600) / 60)
                    $durationText = if ($mins -gt 0) { "${hours}h${mins}m" } else { "${hours}h" }
                }
            }
        }
    }
    if (-not [string]::IsNullOrEmpty($durationText))
    {
        $promptLine += " ${magenta}${durationText}${reset}"
    }

    if (Test-PromptRoot)
    {
        $promptSuffix = "${red}# ${reset}"
    }
    elseif (-not $origLastSuccess)
    {
        $promptSuffix = "${red}$ ${reset}"
    }
    else
    {
        $promptSuffix = "${blue}$ ${reset}"
    }

    return "$promptLine`n$promptSuffix"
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

# Load additional profile scripts from profile.d directory
$profileDir = Join-Path (Join-Path (Join-Path $HOME ".config") "powershell") "profile.d"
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
