$ErrorActionPreference = 'Stop'

$repositoryRoot = [IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot, '..', '..'))
$profilePath = [IO.Path]::Combine($repositoryRoot, 'symlinks', 'config', 'powershell', 'Microsoft.PowerShell_profile.ps1')
$promptPath = Join-Path (Split-Path -Parent $profilePath) 'prompt.ps1'
$tokens = $null
$parseErrors = $null
$definitions = @{}
$promptFunctions = @('Format-PromptPath', 'Test-PromptRoot', 'Get-PromptHostPrefix', 'Prompt')
foreach ($source in @($profilePath, $promptPath))
{
    $ast = [Management.Automation.Language.Parser]::ParseFile($source, [ref]$tokens, [ref]$parseErrors)
    if ($parseErrors.Count -gt 0)
    {
        throw "Parse errors in ${source}: $parseErrors"
    }
    $names = if ($source -eq $promptPath) { $promptFunctions } else { @('Add-PathEntry', 'Resolve-ExecutablePath', 'Test-CodeInsidersAvailable') }
    foreach ($name in $names)
    {
        $definition = $ast.Find({
                param($node)
                $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq $name
            }, $true)
        if ($null -eq $definition)
        {
            throw "$source must define $name."
        }
        $definitions[$name] = $definition.Extent.Text
    }
}
$promptSetup = $promptFunctions |
    ForEach-Object { $definitions[$_] }
if (-not (Get-Command git -ErrorAction SilentlyContinue))
{
    throw 'These prompt tests require Git.'
}

$cases = @(
    @{ Name = 'successful Git query'; ExitCode = 42; GitExists = $true; InvalidGitDirectory = $false; ThrowFromGit = $false }
    @{ Name = 'failed Git query'; ExitCode = 0; GitExists = $true; InvalidGitDirectory = $true; ThrowFromGit = $false }
    @{ Name = 'Git unavailable'; ExitCode = 42; GitExists = $false; InvalidGitDirectory = $false; ThrowFromGit = $false }
    @{ Name = 'terminating Git error'; ExitCode = 42; GitExists = $true; InvalidGitDirectory = $false; ThrowFromGit = $true }
)

foreach ($case in $cases)
{
    # Load only prompt functions, not the profile's PATH, aliases, or extensions.
    $setup = ($promptSetup -join "`n") + "`n" +
    '$Global:IsNestedPwsh = $false; $Global:GitExists = $' + $case.GitExists.ToString().ToLowerInvariant() +
    '; $global:LASTEXITCODE = ' + $case.ExitCode
    if ($case.ThrowFromGit)
    {
        $setup += "`n" + 'function git { $global:LASTEXITCODE = 7; throw "Synthetic Git failure" }'
    }

    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = (Get-Process -Id $PID).Path
    $start.WorkingDirectory = $repositoryRoot
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.Environment.Remove('GIT_DIR') | Out-Null
    $start.Environment.Remove('GIT_WORK_TREE') | Out-Null
    $start.Environment['GIT_CONFIG_NOSYSTEM'] = '1'
    $start.Environment['GIT_CONFIG_GLOBAL'] = ''
    if ($case.InvalidGitDirectory)
    {
        $start.Environment['GIT_DIR'] = Join-Path $repositoryRoot ('.missing-git-' + [Guid]::NewGuid())
    }
    foreach ($argument in @('-NoLogo', '-NoProfile', '-NoExit', '-EncodedCommand',
            [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($setup))))
    {
        $start.ArgumentList.Add($argument)
    }

    $process = [Diagnostics.Process]::Start($start)
    try
    {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        # The host renders Prompt before reading this next interactive command.
        $process.StandardInput.WriteLine('Write-Output ("PROMPT_EXITCODE:" + $global:LASTEXITCODE)')
        $process.StandardInput.WriteLine('exit 0')
        $process.StandardInput.Close()
        if (-not $process.WaitForExit(15000))
        {
            $process.Kill($true)
            throw "Prompt test timed out: $($case.Name)"
        }
        $output = $stdout.GetAwaiter().GetResult()
        $errors = $stderr.GetAwaiter().GetResult()
        $expected = "PROMPT_EXITCODE:$($case.ExitCode)"
        $plainOutput = [regex]::Replace($output, '\x1b\[[0-?]*[ -/]*[@-~]', '')
        if ($process.ExitCode -ne 0 -or $expected -notin ($plainOutput -split '\r?\n'))
        {
            throw "Prompt test failed: $($case.Name)`nExpected $expected`n$output`n$errors"
        }
        Write-Output "PASS: $($case.Name)"
    }
    finally
    {
        $process.Dispose()
    }
}

& {
    foreach ($definition in $definitions.Values)
    {
        . ([scriptblock]::Create($definition))
    }

    $pathCases = @(
        @{ Path = '/home/alex'; HomeDirectory = '/home/alex'; WindowsPlatform = $false; Expected = '~' }
        @{ Path = '/home/alex/src'; HomeDirectory = '/home/alex'; WindowsPlatform = $false; Expected = '~/src' }
        @{ Path = '/home/alexander'; HomeDirectory = '/home/alex'; WindowsPlatform = $false; Expected = '/home/alexander' }
        @{ Path = '/home/Alex/src'; HomeDirectory = '/home/alex'; WindowsPlatform = $false; Expected = '/home/Alex/src' }
        @{ Path = '/home/alex/src'; HomeDirectory = '/home/alex/'; WindowsPlatform = $false; Expected = '~/src' }
        @{ Path = '/'; HomeDirectory = '/'; WindowsPlatform = $false; Expected = '~' }
        @{ Path = '/src'; HomeDirectory = '/'; WindowsPlatform = $false; Expected = '~/src' }
        @{ Path = '/src'; HomeDirectory = ''; WindowsPlatform = $false; Expected = '/src' }
        @{ Path = 'C:\Users\Alex'; HomeDirectory = 'c:\users\alex'; WindowsPlatform = $true; Expected = '~' }
        @{ Path = 'C:\Users\Alex\src'; HomeDirectory = 'c:/users/alex/'; WindowsPlatform = $true; Expected = '~\src' }
        @{ Path = 'C:\Users\Alexander'; HomeDirectory = 'C:\Users\Alex'; WindowsPlatform = $true; Expected = 'C:\Users\Alexander' }
        @{ Path = 'C:\'; HomeDirectory = 'C:\'; WindowsPlatform = $true; Expected = '~' }
        @{ Path = 'C:\src'; HomeDirectory = 'C:\'; WindowsPlatform = $true; Expected = '~\src' }
    )
    foreach ($case in $pathCases)
    {
        $actual = Format-PromptPath -Path $case.Path -HomeDirectory $case.HomeDirectory -WindowsPlatform $case.WindowsPlatform
        if ($actual -cne $case.Expected)
        {
            throw "Path formatting failed: $($case.Path) => $actual; expected $($case.Expected)"
        }
    }
    Write-Output "PASS: $($pathCases.Count) platform-specific home-path cases"

    foreach ($case in @(
            @{ UserName = 'root'; WindowsPlatform = $false; Expected = $true }
            @{ UserName = 'Root'; WindowsPlatform = $false; Expected = $false }
            @{ UserName = 'alex'; WindowsPlatform = $false; Expected = $false }
            @{ UserName = 'root'; WindowsPlatform = $true; Expected = $false }
        ))
    {
        if ((Test-PromptRoot -UserName $case.UserName -WindowsPlatform $case.WindowsPlatform) -ne $case.Expected)
        {
            throw "Root detection failed: $($case.UserName), Windows=$($case.WindowsPlatform)"
        }
    }
    $expectedRoot = [IO.Path]::DirectorySeparatorChar -eq '/' -and [Environment]::UserName -ceq 'root'
    $originalUser = $env:USER
    $originalUsername = $env:USERNAME
    try
    {
        $env:USER = 'someone-else'
        $env:USERNAME = 'root'
        if ((Test-PromptRoot) -ne $expectedRoot)
        {
            throw 'Root detection must use the process identity, not a username environment variable.'
        }
    }
    finally
    {
        $env:USER = $originalUser
        $env:USERNAME = $originalUsername
    }

    $dockerMarker = Join-Path ([IO.Path]::GetTempPath()) ('dotfiles-dockerenv-' + [Guid]::NewGuid())
    try
    {
        [IO.File]::WriteAllText($dockerMarker, '')
        $missingMarker = $dockerMarker + '.missing'
        foreach ($case in @(
                @{ Ssh = ''; Docker = $missingMarker; HostName = 'box'; Win = $false; Expected = '' }
                @{ Ssh = 'client 1234 server 22'; Docker = $missingMarker; HostName = 'box'; Win = $false; Expected = 'box ' }
                @{ Ssh = 'client 1234 server 22'; Docker = $missingMarker; HostName = 'winbox'; Win = $true; Expected = 'winbox ' }
                @{ Ssh = ''; Docker = $dockerMarker; HostName = 'ctr'; Win = $false; Expected = 'ctr ' }
                @{ Ssh = ''; Docker = $dockerMarker; HostName = 'winbox'; Win = $true; Expected = '' }
            ))
        {
            $actual = Get-PromptHostPrefix -SshConnection $case.Ssh -DockerEnvPath $case.Docker -HostName $case.HostName -WindowsPlatform $case.Win
            if ($actual -cne $case.Expected)
            {
                throw "Host prefix failed: Ssh='$($case.Ssh)', Win=$($case.Win) => '$actual'; expected '$($case.Expected)'"
            }
        }
        $savedVars = @{}
        foreach ($name in @('PromptHostPrefix', 'IsNestedPwsh', 'GitExists'))
        {
            $variable = Get-Variable -Name $name -Scope Global -ErrorAction SilentlyContinue
            $savedVars[$name] = @{ Exists = $null -ne $variable; Value = $variable.Value }
        }
        try
        {
            Set-Variable -Name PromptHostPrefix -Value 'remote-host ' -Scope Global
            Set-Variable -Name IsNestedPwsh -Value $true -Scope Global
            Set-Variable -Name GitExists -Value $false -Scope Global
            $rendered = [regex]::Replace((Prompt), '\x1b\[[0-?]*[ -/]*[@-~]', '')
            if (-not $rendered.StartsWith('remote-host pwsh '))
            {
                throw "Prompt must prepend host context before nested shell label: $rendered"
            }
        }
        finally
        {
            foreach ($entry in $savedVars.GetEnumerator())
            {
                if (-not $entry.Value.Exists)
                {
                    Remove-Variable -Name $entry.Key -Scope Global -ErrorAction SilentlyContinue
                }
                else
                {
                    Set-Variable -Name $entry.Key -Value $entry.Value.Value -Scope Global
                }
            }
        }
        Write-Output 'PASS: SSH and container host prefix detection and prompt ordering'
    }
    finally
    {
        if ([IO.File]::Exists($dockerMarker))
        {
            Remove-Item -LiteralPath $dockerMarker -Force
        }
    }
    Write-Output 'PASS: Unix root and Windows non-root identity cases'

    & {
        $originalVariables = @{}
        foreach ($name in @('GitExists', 'IsNestedPwsh', 'LASTEXITCODE'))
        {
            $variable = Get-Variable -Name $name -Scope Global -ErrorAction SilentlyContinue
            $originalVariables[$name] = @{ Exists = $null -ne $variable; Value = $variable.Value }
        }
        try
        {
            Set-Variable -Name GitExists -Value $true -Scope Global
            Set-Variable -Name IsNestedPwsh -Value $false -Scope Global
            $Global:LASTEXITCODE = 42
            function git { $global:LASTEXITCODE = 128; 'HEAD' }
            $text = Prompt
            if ($text.Contains('HEAD') -or $Global:LASTEXITCODE -ne 42)
            {
                throw 'A failed Git query must not display its stdout as a branch or change LASTEXITCODE.'
            }
            Write-Output 'PASS: failed Git stdout is excluded from the prompt'
            function git { $global:LASTEXITCODE = 128; throw 'Synthetic terminating Git error' }
            $text = Prompt
            $expectedPath = Format-PromptPath -Path (Get-Location).Path -HomeDirectory $HOME
            if (-not $text.Contains($expectedPath) -or $Global:LASTEXITCODE -ne 42)
            {
                throw 'A terminating Git error must still render the path and preserve LASTEXITCODE.'
            }
            Write-Output 'PASS: prompt still renders after a terminating Git error'

            function git
            {
                if (($args -join ' ') -ne 'symbolic-ref --quiet --short HEAD')
                {
                    throw 'Expected a symbolic branch lookup before the first commit.'
                }
                $global:LASTEXITCODE = 0
                return 'project-start'
            }
            if (-not (Prompt).Contains(' project-start') -or $Global:LASTEXITCODE -ne 42)
            {
                throw 'Prompt must display the initial branch and preserve LASTEXITCODE.'
            }

            # Detached HEAD resolves exact tag before @<short-sha>.
            function git
            {
                if ($args[0] -eq 'symbolic-ref')
                {
                    $global:LASTEXITCODE = 1
                    return $null
                }
                if ($args[0] -eq 'describe')
                {
                    $global:LASTEXITCODE = 0
                    return 'v2.0.0'
                }
                $global:LASTEXITCODE = 1
            }
            $tagPrompt = [regex]::Replace((Prompt), '\x1b\[[0-?]*[ -/]*[@-~]', '')
            if (-not $tagPrompt.Contains(' v2.0.0'))
            {
                throw "Detached HEAD tag must appear in prompt: $tagPrompt"
            }
            function git
            {
                if ($args[0] -eq 'symbolic-ref')
                {
                    $global:LASTEXITCODE = 1
                    return $null
                }
                if ($args[0] -eq 'describe')
                {
                    $global:LASTEXITCODE = 128
                    return $null
                }
                if ($args[0] -eq 'rev-parse' -and $args[1] -eq '--short')
                {
                    $global:LASTEXITCODE = 0
                    return 'abc1234'
                }
                $global:LASTEXITCODE = 1
            }
            $shaPrompt = [regex]::Replace((Prompt), '\x1b\[[0-?]*[ -/]*[@-~]', '')
            if (-not $shaPrompt.Contains(' @abc1234'))
            {
                throw "Detached HEAD short SHA must appear in prompt: $shaPrompt"
            }
            Write-Output 'PASS: detached HEAD resolves exact tag or @short-sha'

            # Exit status highlights the prompt sigil red after a failed command.
            Set-Variable -Name GitExists -Value $false -Scope Global
            $null = Get-Item -LiteralPath (Join-Path ([IO.Path]::GetTempPath()) ('missing-' + [Guid]::NewGuid())) -ErrorAction SilentlyContinue
            $failPrompt = Prompt
            $okPrompt = Prompt
            if (-not $failPrompt.Contains("$([char]27)[38;2;247;118;142m"))
            {
                throw "Failed command must highlight prompt sigil red: $failPrompt"
            }
            if (-not (Test-PromptRoot) -and -not $okPrompt.Contains("$([char]27)[38;2;122;162;247m"))
            {
                throw "Successful command must render normal blue sigil: $okPrompt"
            }
            Write-Output 'PASS: prompt sigil reflects command failure and recovery'

            # Commands lasting >= 5s show duration once, then clear on empty Enter.
            Set-Variable -Name PromptLastHistoryId -Value $null -Scope Global
            $historyEntry = [PSCustomObject]@{
                Id = 9001
                StartExecutionTime = [datetime]::UtcNow.AddSeconds(-65)
                EndExecutionTime = [datetime]::UtcNow
            }
            $mockGetHistory = { $historyEntry }.GetNewClosure()
            Set-Item -Path Function:\Get-History -Value $mockGetHistory
            try
            {
                $durPrompt = [regex]::Replace((Prompt), '\x1b\[[0-?]*[ -/]*[@-~]', '')
                $repeatPrompt = [regex]::Replace((Prompt), '\x1b\[[0-?]*[ -/]*[@-~]', '')
            }
            finally
            {
                Remove-Item -Path Function:\Get-History -ErrorAction SilentlyContinue
            }
            if (-not $durPrompt.Contains(' 1m5s'))
            {
                throw "Expected 1m5s duration in prompt: $durPrompt"
            }
            if ($repeatPrompt.Contains('1m5s'))
            {
                throw "Repeated prompt with same history Id must clear duration: $repeatPrompt"
            }
            Write-Output 'PASS: prompt formats >= 5s command duration and clears on repeat'

            # Prompt renders cleanly under Set-StrictMode -Version Latest when
            # $LASTEXITCODE and $Global:PromptLastHistoryId are unset.
            Remove-Variable -Name PromptLastHistoryId -Scope Global -ErrorAction SilentlyContinue
            Remove-Variable -Name LASTEXITCODE -Scope Global -ErrorAction SilentlyContinue
            Set-Variable -Name GitExists -Value $true -Scope Global
            function git { $global:LASTEXITCODE = 0; return 'main' }
            $strictPrompt = & {
                Set-StrictMode -Version Latest
                $first = Prompt
                $second = Prompt
                @{
                    First = $first
                    Second = $second
                    HasExitCode = Test-Path -LiteralPath Variable:global:LASTEXITCODE
                }
            }
            if ($strictPrompt.HasExitCode)
            {
                throw 'Prompt must not leave global:LASTEXITCODE defined when it was originally unset.'
            }
            $strictPlain = [regex]::Replace($strictPrompt.First, '\x1b\[[0-?]*[ -/]*[@-~]', '')
            if (-not $strictPlain.Contains(' main'))
            {
                throw "Strict-mode prompt did not render branch: $strictPlain"
            }
            Write-Output 'PASS: prompt renders cleanly under Set-StrictMode -Version Latest'
        }
        finally
        {
            Remove-Variable -Name PromptLastHistoryId -Scope Global -ErrorAction SilentlyContinue
            # GitHub's pwsh wrapper exits with LASTEXITCODE after dot-sourcing.
            foreach ($entry in $originalVariables.GetEnumerator())
            {
                if (-not $entry.Value.Exists)
                {
                    Remove-Variable -Name $entry.Key -Scope Global -ErrorAction SilentlyContinue
                }
                else
                {
                    Set-Variable -Name $entry.Key -Scope Global -Value $entry.Value.Value
                }
            }
        }
    }

    $pathFixture = Join-Path $repositoryRoot ('.dotfiles-path-' + [Guid]::NewGuid())
    $originalPath = $env:PATH
    try
    {
        $directory = Join-Path $pathFixture '[literal] bin'
        [IO.Directory]::CreateDirectory($directory) | Out-Null
        $file = Join-Path $pathFixture 'ordinary-file'
        [IO.File]::WriteAllText($file, 'fixture')
        $env:PATH = ''
        Add-PathEntry -Directory $file
        if (-not [string]::IsNullOrEmpty($env:PATH))
        {
            throw 'Ordinary files must not be added to PATH.'
        }
        Add-PathEntry -Directory $directory
        Add-PathEntry -Directory $directory
        if ($env:PATH -cne $directory)
        {
            throw 'Literal directory names containing brackets must be added exactly once.'
        }
        $alternateDirectory = $directory.Replace(
            [IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar
        ) + [IO.Path]::AltDirectorySeparatorChar
        $env:PATH = $alternateDirectory
        Add-PathEntry -Directory $directory
        if ($env:PATH -cne $alternateDirectory)
        {
            throw 'Equivalent directory separators and trailing slashes must not duplicate PATH entries.'
        }
        $systemDir = Join-Path $pathFixture 'system-bin'
        [IO.Directory]::CreateDirectory($systemDir) | Out-Null
        $sep = [IO.Path]::PathSeparator
        $env:PATH = "$systemDir$sep$directory"
        Add-PathEntry -Directory $directory -Prepend
        if ($env:PATH -cne "$directory$sep$systemDir")
        {
            throw "Prepending must promote an existing PATH entry ahead of system directories: $env:PATH"
        }
        $env:PATH = $alternateDirectory
        Add-PathEntry -Directory $directory -Prepend
        if ($env:PATH -cne $alternateDirectory)
        {
            throw 'Prepending an already-leading equivalent PATH entry must remain idempotent.'
        }
        $savedWindir = $env:windir
        try
        {
            $upperDir = $directory.ToUpperInvariant()
            $env:windir = 'C:\Windows'
            $env:PATH = $upperDir
            Add-PathEntry -Directory $directory -WindowsPlatform $true
            if ($env:PATH -cne $upperDir)
            {
                throw "Windows PATH deduplication must be case-insensitive: $env:PATH"
            }
            $env:PATH = $upperDir
            Add-PathEntry -Directory $directory -WindowsPlatform $false
            if ($env:PATH -cne "$upperDir$sep$directory")
            {
                throw "Unix PATH deduplication must stay case-sensitive even when windir is set: $env:PATH"
            }
        }
        finally
        {
            if ($null -eq $savedWindir)
            {
                Remove-Item Env:windir -ErrorAction SilentlyContinue
            }
            else
            {
                $env:windir = $savedWindir
            }
        }
        if ([IO.Path]::DirectorySeparatorChar -eq '/')
        {
            $linkTarget = Join-Path $pathFixture 'real-pwsh'
            $linkAliasA = Join-Path $pathFixture 'bin-pwsh'
            $linkAliasB = Join-Path $pathFixture 'usr-bin-pwsh'
            [IO.File]::WriteAllText($linkTarget, "#!/bin/sh`n")
            New-Item -ItemType SymbolicLink -Path $linkAliasA -Target $linkTarget | Out-Null
            New-Item -ItemType SymbolicLink -Path $linkAliasB -Target $linkTarget | Out-Null
            $resolvedA = Resolve-ExecutablePath -Path $linkAliasA
            $resolvedB = Resolve-ExecutablePath -Path $linkAliasB
            if ($resolvedA -cne $resolvedB -or $resolvedA -cne $linkTarget)
            {
                throw "Symlinked pwsh executables must resolve identically: '$resolvedA' vs '$resolvedB'"
            }

            $shimHome = Join-Path $pathFixture 'shim-home'
            $shimBin = Join-Path $shimHome '.local/bin'
            [IO.Directory]::CreateDirectory($shimBin) | Out-Null
            $shimPath = Join-Path $shimBin 'code-insiders'
            [IO.File]::WriteAllText($shimPath, "#!/bin/sh`n# dotfiles-managed-shim: code-insiders`nexit 0`n")
            [IO.File]::SetUnixFileMode($shimPath,
                [IO.UnixFileMode]::UserRead -bor [IO.UnixFileMode]::UserWrite -bor [IO.UnixFileMode]::UserExecute)
            $realBinary = Join-Path $pathFixture 'real-code-insiders'
            $env:PATH = $shimBin
            if (Test-CodeInsidersAvailable -HomeDirectory $shimHome -RealBinary $realBinary -WindowsPlatform $false)
            {
                throw 'Managed code-insiders shim must not count as installed when the real binary is missing.'
            }
            [IO.File]::WriteAllText($realBinary, "#!/bin/sh`nexit 0`n")
            [IO.File]::SetUnixFileMode($realBinary, [IO.UnixFileMode]::UserRead)
            if (Test-CodeInsidersAvailable -HomeDirectory $shimHome -RealBinary $realBinary -WindowsPlatform $false)
            {
                throw 'Managed code-insiders shim must not count as installed when the real binary is not executable.'
            }
            [IO.File]::SetUnixFileMode($realBinary,
                [IO.UnixFileMode]::UserRead -bor [IO.UnixFileMode]::UserWrite -bor [IO.UnixFileMode]::UserExecute)
            if (-not (Test-CodeInsidersAvailable -HomeDirectory $shimHome -RealBinary $realBinary -WindowsPlatform $false))
            {
                throw 'Managed code-insiders shim must count as installed when the real binary is executable.'
            }
            if (-not (Test-CodeInsidersAvailable -HomeDirectory $shimHome -RealBinary (Join-Path $pathFixture 'absent') -WindowsPlatform $true))
            {
                throw 'Windows code-insiders detection must not apply the Linux shim check.'
            }
        }
        Write-Output 'PASS: literal PATH directories, prepending, symlink resolution, file rejection, shim guard and idempotency'
    }
    finally
    {
        $env:PATH = $originalPath
        if ([IO.Directory]::Exists($pathFixture))
        {
            Remove-Item -LiteralPath $pathFixture -Recurse -Force
        }
    }

    $profileFixture = Join-Path $repositoryRoot ('.powershell-profile-' + [Guid]::NewGuid())
    try
    {
        $fixtureHome = Join-Path $profileFixture '[literal] home'
        $localBin = Join-Path $fixtureHome '.local\bin'
        $userBin = Join-Path $fixtureHome '.bin'
        $defaultGoBin = Join-Path $fixtureHome 'src\go\bin'
        $customGoPath = Join-Path $profileFixture 'custom gopath'
        $customGoBin = Join-Path $profileFixture 'custom gobin'
        $defaultCargo = Join-Path $fixtureHome '.cargo'
        $customCargo = Join-Path $profileFixture 'custom cargo'
        $extensions = Join-Path $fixtureHome '.config\powershell\profile.d'
        foreach ($directory in @(
                $localBin,
                $userBin,
                $defaultGoBin,
                (Join-Path $customGoPath 'bin'),
                $customGoBin,
                (Join-Path $defaultCargo 'bin'),
                (Join-Path $customCargo 'bin'),
                $extensions
            ))
        {
            [IO.Directory]::CreateDirectory($directory) | Out-Null
        }
        foreach ($commandPath in @(
                (Join-Path $localBin 'git'),
                (Join-Path $localBin 'code-insiders'),
                (Join-Path $defaultCargo 'bin\codex'),
                (Join-Path $customCargo 'bin\codex')
            ))
        {
            if ([IO.Path]::DirectorySeparatorChar -eq '\')
            {
                [IO.File]::WriteAllText("$commandPath.ps1", "'fixture'")
            }
            else
            {
                # Unix command lookup does not infer .ps1 extensions.
                [IO.File]::WriteAllText($commandPath, "#!/bin/sh`nexit 0`n")
                [IO.File]::SetUnixFileMode($commandPath,
                    [IO.UnixFileMode]::UserRead -bor [IO.UnixFileMode]::UserWrite -bor [IO.UnixFileMode]::UserExecute)
            }
        }
        [IO.File]::Copy($promptPath, (Join-Path $fixtureHome '.config\powershell\prompt.ps1'))
        [IO.File]::WriteAllText((Join-Path $extensions '20-second.ps1'), '$script:ExtensionOrder += "second"; function Prompt { "local" }')
        [IO.File]::WriteAllText((Join-Path $extensions '10-first.ps1'), '$script:ExtensionOrder += "first"')
        [IO.File]::WriteAllText((Join-Path $extensions '15-completion.ps1'), 'dot')
        $startupTest = {
            $ErrorActionPreference = 'Stop'
            Set-Variable -Name HOME -Value $env:PROFILE_TEST_HOME -Force
            $env:PATH = ''
            # Emulate a loaded legacy module: it supports history options but
            # has no -Colors or prediction parameters. Unknown parameters fail.
            $legacyReadLine = New-Module -Name PSReadLine -ScriptBlock {
                function Receive-FixtureReadLineOption {
                    [CmdletBinding()]
                    param([string]$BellStyle, [switch]$HistorySearchCursorMovesToEnd, [int]$MaximumHistoryCount)
                    if ($PSBoundParameters.ContainsKey('MaximumHistoryCount'))
                    {
                        $script:FixtureHistoryLimit = $MaximumHistoryCount
                    }
                }
                Set-Alias -Name Set-PSReadLineOption -Value Receive-FixtureReadLineOption
                Export-ModuleMember -Function Receive-FixtureReadLineOption -Alias Set-PSReadLineOption
            }
            Import-Module $legacyReadLine
            $script:ExtensionOrder = @()
            $warnings = @(. $env:PROFILE_TEST_SOURCE 3>&1)
            if (-not (Get-Command Format-PromptPath) -or (Prompt) -cne 'local')
            {
                throw 'The managed prompt must load before local profile overrides.'
            }
            if ($legacyReadLine.SessionState.PSVariable.GetValue('FixtureHistoryLimit') -ne 100000)
            {
                throw 'A legacy PSReadLine must still receive its supported history settings.'
            }
            if ((Get-Alias dotfiles -ErrorAction SilentlyContinue) -or
                $warnings.Count -ne 1 -or $warnings[0] -isnot [Management.Automation.WarningRecord] -or
                $warnings[0].Message -notlike '*15-completion.ps1*dot*')
            {
                throw 'An unavailable completion launcher must identify its fragment without stopping profile startup.'
            }
            if (-not (Get-Variable -Name GitExists -Scope Global -ValueOnly) -or (Get-Alias code).Definition -ne 'code-insiders' -or
                (Get-Alias ai).Definition -ne 'Invoke-CodexChat')
            {
                throw 'First startup must detect integrations installed in user bin directories.'
            }
            $expected = @(
                (Join-Path $HOME '.local\bin'),
                (Join-Path $HOME '.bin'),
                $env:PROFILE_TEST_GOBIN,
                (Join-Path $env:PROFILE_TEST_CARGO 'bin')
            )
            if (($env:PATH -split [IO.Path]::PathSeparator | ConvertTo-Json -Compress) -cne
                ($expected | ConvertTo-Json -Compress))
            {
                throw "Startup did not honor expected PATH precedence: $env:PATH"
            }
            if (($script:ExtensionOrder -join ',') -ne 'first,second')
            {
                throw 'Profile fragments beneath literal bracket paths must load in sorted order.'
            }
            $initialPath = $env:PATH
            # Simulate the launcher returning before the profile is reloaded.
            [IO.File]::WriteAllText((Join-Path $HOME '.local\bin\dot.cmd'), '@exit /b 0')
            function dot { $script:ExtensionOrder += 'completion' }
            $script:ExtensionOrder = @()
            . $env:PROFILE_TEST_SOURCE
            if ($env:PATH -cne $initialPath -or ($script:ExtensionOrder -join ',') -ne 'first,completion,second' -or
                (Get-Alias dotfiles).Definition -ne 'dot')
            {
                throw 'Reload must retry the repaired fragment in order and leave PATH unchanged.'
            }
            # An earlier all-hosts profile can protect these aliases, including
            # before Insiders or Codex first becomes available.
            Set-Alias -Name code -Value Get-Item -Option ReadOnly
            Remove-Item -LiteralPath Alias:ai
            function Invoke-CodexChat { "custom: $($args -join '|')" }
            Set-Alias -Name ai -Value Invoke-CodexChat -Option Constant
            $script:ExtensionOrder = @()
            . $env:PROFILE_TEST_SOURCE
            if ((Get-Alias code).Definition -ne 'Get-Item' -or (ai 'two words' 'x') -cne 'custom: two words|x' -or
                ($script:ExtensionOrder -join ',') -ne 'first,completion,second')
            {
                throw 'Protected aliases must be preserved without aborting profile startup.'
            }
        }.ToString()
        foreach ($case in @(
                @{ Cargo = ''; GoPath = ''; GoBin = ''; ExpectedGoBin = $defaultGoBin }
                @{ Cargo = $customCargo; GoPath = ($customGoPath + [IO.Path]::PathSeparator + $profileFixture); GoBin = ''; ExpectedGoBin = (Join-Path $customGoPath 'bin') }
                @{ Cargo = $customCargo; GoPath = $customGoPath; GoBin = $customGoBin; ExpectedGoBin = $customGoBin }
            ))
        {
            # Each reload creates a launcher in the shared fixture home.
            [IO.File]::Delete((Join-Path $localBin 'dot.cmd'))
            $start = [Diagnostics.ProcessStartInfo]::new()
            $start.FileName = (Get-Process -Id $PID).Path
            $start.WorkingDirectory = $repositoryRoot
            $start.UseShellExecute = $false
            $start.RedirectStandardOutput = $true
            $start.RedirectStandardError = $true
            $start.Environment['PATH'] = ''
            $start.Environment['CARGO_HOME'] = $case.Cargo
            $start.Environment['GOPATH'] = $case.GoPath
            $start.Environment['GOBIN'] = $case.GoBin
            $start.Environment['PROFILE_TEST_HOME'] = $fixtureHome
            $start.Environment['PROFILE_TEST_SOURCE'] = $profilePath
            $start.Environment['PROFILE_TEST_CARGO'] = if ($case.Cargo) { $case.Cargo } else { $defaultCargo }
            $start.Environment['PROFILE_TEST_GOBIN'] = $case.ExpectedGoBin
            foreach ($argument in @('-NoLogo', '-NoProfile', '-NonInteractive', '-EncodedCommand',
                    [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($startupTest))))
            {
                $start.ArgumentList.Add($argument)
            }
            $process = [Diagnostics.Process]::Start($start)
            try
            {
                $stdout = $process.StandardOutput.ReadToEndAsync()
                $stderr = $process.StandardError.ReadToEndAsync()
                if (-not $process.WaitForExit(15000))
                {
                    $process.Kill($true)
                    throw 'Isolated profile startup timed out.'
                }
                $output = $stdout.GetAwaiter().GetResult()
                $errors = $stderr.GetAwaiter().GetResult()
                if ($process.ExitCode -ne 0)
                {
                    throw "Isolated profile startup failed (CARGO_HOME='$($case.Cargo)', GOPATH='$($case.GoPath)', GOBIN='$($case.GoBin)'):`n$output`n$errors"
                }
            }
            finally
            {
                $process.Dispose()
            }
        }
        Write-Output 'PASS: first-start integration discovery, custom/default Cargo & Go homes, ~/.bin, literal profile fragments and reload'
    }
    finally
    {
        if ([IO.Directory]::Exists($profileFixture))
        {
            Remove-Item -LiteralPath $profileFixture -Recurse -Force
        }
    }

    Set-Item Function:dot -Value { , $args }
    Set-Alias -Name dotfiles -Value dot
    $actual = dotfiles up -v
    if (($actual | ConvertTo-Json -Compress) -cne '["up","-v"]')
    {
        throw 'dotfiles must not consume -v as a PowerShell common parameter.'
    }
    foreach ($arguments in @(
            @('up', '-v'),
            @('up', '--verbose', '--dry-run'),
            @('-d', '--', '--help', 'two words', '"quoted"', '', [string][char]0x03BB)
        ))
    {
        $actual = dotfiles @arguments
        if (($actual | ConvertTo-Json -Compress) -cne ($arguments | ConvertTo-Json -Compress))
        {
            throw "dotfiles changed the native arguments: $($actual | ConvertTo-Json -Compress)"
        }
    }
    Write-Output 'PASS: transparent dotfiles forwarding, including -v, option terminator and empty arguments'

    # Exercise the production registration without building or invoking the CLI.
    $completionSource = Get-Content -Raw (Join-Path $repositoryRoot 'cli/src/app/completion.rs')
    $registration = [regex]::Match(
        $completionSource,
        '(?s)const POWERSHELL_ALIAS_COMPLETER: &str = r"(?<script>.*?)";'
    )
    if (-not $registration.Success)
    {
        throw 'The production dot completion registration was not found.'
    }
    $completionErrors = $null
    $completionAst = [Management.Automation.Language.Parser]::ParseInput(
        $registration.Groups['script'].Value, [ref]$null, [ref]$completionErrors
    )
    if ($completionErrors.Count -gt 0)
    {
        throw "Completion registration parse errors: $completionErrors"
    }
    . ($completionAst.GetScriptBlock())
    Set-Item Function:dot -Value { throw 'Completion must not invoke dot.' }
    Register-ArgumentCompleter -Native -CommandName dot -ScriptBlock {
        param($wordToComplete)

        if ($wordToComplete -eq '' -or $wordToComplete -like 'u*')
        {
            [Management.Automation.CompletionResult]::new('up', 'up', 'ParameterValue', 'Mock up')
        }
        if ($wordToComplete -like '--on*')
        {
            [Management.Automation.CompletionResult]::new('--only', '--only', 'ParameterName', 'Mock selector')
        }
        if ($wordToComplete -like '--ver*')
        {
            [Management.Automation.CompletionResult]::new('--verbose', '--verbose', 'ParameterName', 'Mock verbosity')
        }
    }
    foreach ($case in @(
            @{ Text = 'dot u'; Expected = 'up' }
            @{ Text = 'dotfiles up --on'; Expected = '--only' }
            @{ Text = 'dotfiles up --ver'; Expected = '--verbose' }
            @{ Text = 'Write-Output ignored; dotfiles u'; Expected = 'up' }
            @{ Text = 'dotfiles u trailing'; Cursor = 'dotfiles u'.Length; Expected = 'up' }
            @{ Text = 'dotfiles '; Expected = 'up' }
        ))
    {
        $cursorColumn = if ($case.ContainsKey('Cursor')) { $case.Cursor } else { $case.Text.Length }
        $completionMatches = (TabExpansion2 -InputScript $case.Text -CursorColumn $cursorColumn).CompletionMatches
        if ($completionMatches.Count -ne 1 -or $completionMatches[0].CompletionText -cne $case.Expected)
        {
            throw "Native dot completion failed: $($case.Text), cursor $cursorColumn"
        }
    }
    Write-Output 'PASS: native dot completion, command offsets, mid-line cursor and trailing space'
}
