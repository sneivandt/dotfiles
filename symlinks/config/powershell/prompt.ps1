# Prompt state persists between commands in the current session.
[Diagnostics.CodeAnalysis.SuppressMessageAttribute("PSAvoidGlobalVars", "")]
param()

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
