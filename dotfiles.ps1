<#
.SYNOPSIS
    PowerShell entry point for dotfiles management engine.
.DESCRIPTION
    Thin wrapper that downloads (or builds with --build) the dotfiles Rust binary
    and forwards all other arguments to it. Works on both Windows and Linux (pwsh).

    Default: downloads the latest published binary from GitHub Releases if no
    binary is present, then runs it. The binary handles its own updates.
    --build: builds the Rust binary from source (requires cargo).
.EXAMPLE
    PS> .\dotfiles.ps1 update --profile base --dry-run --only symlinks
.EXAMPLE
    PS> .\dotfiles.ps1 update --profile desktop
.EXAMPLE
    PS> .\dotfiles.ps1 --build update --profile desktop
#>

$ErrorActionPreference = 'Stop'
# Native failures are handled explicitly so caller preferences cannot replace their exit codes.
$PSNativeCommandUseErrorActionPreference = $false
$DotfilesRoot = ($PSScriptRoot -replace '^\\\\\?\\UNC\\', '\\') -replace '^\\\\\?\\', ''
$env:DOTFILES_ROOT = $DotfilesRoot
$env:DOTFILES_WRAPPER = "pwsh"
$BinDir = Join-Path $DotfilesRoot "bin"
$ConnectTimeout = 10    # seconds — TCP/TLS connection timeout (PowerShell 7.4+)
$TransferTimeout = 120  # seconds — total transfer timeout
$Build = $false
$EndOfOptions = $false
$CliArgs = @()
foreach ($arg in $args)
{
    if (-not $EndOfOptions -and $arg -ceq '--build')
    {
        $Build = $true
        continue
    }

    if ($arg -ceq '--') { $EndOfOptions = $true }
    $CliArgs += $arg
}

function Test-IsWindows
{
    return ($IsWindows -or ($null -eq $IsWindows -and $env:OS -eq 'Windows_NT'))
}

function Get-BinaryName
{
    if (Test-IsWindows)
    {
        return "dotfiles.exe"
    }

    if ($IsLinux)
    {
        return "dotfiles"
    }

    Write-Error "Unsupported operating system. Supported operating systems: Windows, Linux."
    exit 1
}

function Get-TargetAssetName
{
    if (Test-IsWindows)
    {
        $arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
        switch ($arch)
        {
            { $_ -in @('AMD64', 'x86_64') } {
                return "dotfiles-windows-x86_64.exe"
            }
            default {
                Write-Error "Unsupported Windows architecture: $arch. Supported architectures: AMD64, x86_64."
                exit 1
            }
        }
    }

    if (-not $IsLinux)
    {
        Write-Error "Unsupported operating system. Supported operating systems: Windows, Linux."
        exit 1
    }

    $arch = (uname -m).Trim()
    switch ($arch)
    {
        { $_ -in @('x86_64', 'amd64') } {
            return "dotfiles-linux-x86_64"
        }
        { $_ -in @('aarch64', 'arm64') } {
            return "dotfiles-linux-aarch64"
        }
        default {
            Write-Error "Unsupported Linux architecture: $arch. Supported architectures: x86_64, amd64, aarch64, arm64."
            exit 1
        }
    }
}

$BinaryName = Get-BinaryName
$Binary = Join-Path $BinDir $BinaryName

function Format-LegacyNativeArgument([AllowEmptyString()][string]$Argument)
{
    if ($Argument.Length -eq 0) {
        return '""'
    }
    $escaped = [regex]::Replace($Argument, '(\\*)"', '$1$1\"')
    if ($escaped -match '[ \t]') {
        $escaped = [regex]::Replace($escaped, '(\\+)$', '$1$1')
    }
    return $escaped
}

function Invoke-DotfilesCli([string]$Path, [object[]]$Arguments)
{
    # PowerShell's legacy mode can discard quotes and empty arguments.
    if (Test-Path Variable:PSNativeCommandArgumentPassing) {
        Set-Variable -Name PSNativeCommandArgumentPassing -Value Standard -Scope Local
        & $Path @Arguments
        return
    }
    $command = Get-Command -Name $Path -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($command -and $command.CommandType -eq 'Application') {
        $escapedArguments = @(foreach ($argument in $Arguments) {
            Format-LegacyNativeArgument ([string]$argument)
        })
        & $Path @escapedArguments
        return
    }
    & $Path @Arguments
}

# Build mode: build from source
if ($Build)
{
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue))
    {
        Write-Error "cargo not found. Install Rust to use --build mode."
        exit 1
    }
    $BuildBinary = $null
    Push-Location -LiteralPath (Join-Path $DotfilesRoot "cli")
    try
    {
        cargo build --profile dev-opt --bin dotfiles --message-format=json-render-diagnostics |
            ForEach-Object {
                $message = $_ | ConvertFrom-Json
                if ($message.reason -eq 'compiler-artifact' -and
                    $message.target.name -eq 'dotfiles' -and $message.executable)
                {
                    if ($BuildBinary) { throw 'Cargo reported more than one dotfiles executable.' }
                    $BuildBinary = $message.executable
                }
            }
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
    finally
    {
        Pop-Location
    }
    if (-not $BuildBinary)
    {
        Write-Error "Cargo did not report a dotfiles executable."
        exit 1
    }
    if ($IsLinux) {
        # PowerShell can open a non-executable as a document instead of running it.
        & test -f $BuildBinary -a -x $BuildBinary
        if ($LASTEXITCODE -ne 0) { throw "Cargo artifact is not an executable file: $BuildBinary" }
    }
    Invoke-DotfilesCli -Path $BuildBinary -Arguments $CliArgs
    exit $LASTEXITCODE
}

# Production mode: bootstrap binary if not present.
# Subsequent update checks are handled by the binary itself.

function Invoke-GitHubRequest
{
    param(
        [Parameter(Mandatory = $true)][string]$Uri,
        [string]$OutFile,
        [hashtable]$Headers
    )
    $requestParams = @{
        Uri = $Uri
        UseBasicParsing = $true
    }
    if ($OutFile)
    {
        $requestParams.Method = 'Get'
        $requestParams.OutFile = $OutFile
    }
    if ($Headers)
    {
        $requestParams.Headers = $Headers
    }
    # PowerShell 7.4+ aliases TimeoutSec to ConnectionTimeoutSeconds and adds OperationTimeoutSeconds.
    $webCmd = Get-Command Invoke-WebRequest -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($webCmd -and $webCmd.Parameters.ContainsKey('ConnectionTimeoutSeconds'))
    {
        $requestParams.ConnectionTimeoutSeconds = $ConnectTimeout
        if ($webCmd.Parameters.ContainsKey('OperationTimeoutSeconds'))
        {
            $requestParams.OperationTimeoutSeconds = $TransferTimeout
        }
    }
    else
    {
        $requestParams.TimeoutSec = $TransferTimeout
    }
    return Invoke-WebRequest @requestParams
}

function Resolve-ReleaseTag
{
    param([Parameter(Mandatory = $true)][string]$Repo)
    $url = "https://api.github.com/repos/$Repo/releases/latest"
    $headers = @{ Accept = 'application/vnd.github+json' }
    $token = if (-not [string]::IsNullOrEmpty($env:GH_TOKEN)) { $env:GH_TOKEN } elseif (-not [string]::IsNullOrEmpty($env:GITHUB_TOKEN)) { $env:GITHUB_TOKEN } else { $null }
    if ($token -and $token -cmatch '^[A-Za-z0-9_+/=.-]+\z')
    {
        $headers['Authorization'] = "Bearer $token"
    }
    try
    {
        $response = Invoke-GitHubRequest -Uri $url -Headers $headers
        $json = $response.Content | ConvertFrom-Json
        return $json.tag_name
    }
    catch
    {
        if ($_.Exception -and -not [string]::IsNullOrWhiteSpace($_.Exception.Message))
        {
            [Console]::Error.WriteLine($_.Exception.Message)
        }
        return $null
    }
}

function Get-ChecksumForAsset
{
    param(
        [Parameter(Mandatory = $true)]
        [string]$ChecksumContent,
        [Parameter(Mandatory = $true)]
        [string]$AssetName
    )

    foreach ($line in ($ChecksumContent -split '\r?\n'))
    {
        $fields = $line.Trim() -split '\s+'
        if ($fields.Count -lt 2)
        {
            continue
        }

        $name = $fields[1].TrimStart('*')
        if ($name -ceq $AssetName)
        {
            return $fields[0].Trim().ToLower()
        }
    }

    return $null
}

function Test-Attestation
{
    <#
    .SYNOPSIS
        Verify GitHub build provenance for a downloaded asset.
    .DESCRIPTION
        Verification requires gh by default. Set
        DOTFILES_SKIP_ATTESTATION=1 to skip the check explicitly.
    #>
    param(
        [Parameter(Mandatory = $true)]
        [string]$Path,
        [Parameter(Mandatory = $true)]
        [string]$Repo
    )

    if ($env:DOTFILES_SKIP_ATTESTATION -eq '1')
    {
        return $true
    }

    $ghCommand = Get-Command gh -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $ghCommand -or $ghCommand.CommandType -ne 'Application' -or [string]::IsNullOrWhiteSpace($ghCommand.Source))
    {
        [Console]::Error.WriteLine("ERROR: gh not found. Install GitHub CLI or use --build; DOTFILES_SKIP_ATTESTATION=1 explicitly bypasses provenance, not checksums.")
        return $false
    }

    $previousPromptDisabled = $env:GH_PROMPT_DISABLED
    $previousBusAddress = $env:DBUS_SESSION_BUS_ADDRESS
    $prevErrorActionPreference = $ErrorActionPreference
    $verified = $false
    try
    {
        $env:GH_PROMPT_DISABLED = '1'
        $env:DBUS_SESSION_BUS_ADDRESS = 'disabled:'
        if (Test-Path Variable:PSNativeCommandArgumentPassing)
        {
            Set-Variable -Name PSNativeCommandArgumentPassing -Value Standard -Scope Local
        }
        # Windows PowerShell 5.1 ignores $PSNativeCommandUseErrorActionPreference
        # and turns redirected native stderr into a terminating error under Stop.
        $ErrorActionPreference = 'Continue'
        $global:LASTEXITCODE = $null
        & $ghCommand.Source attestation verify $Path --repo $Repo 2>&1 | Out-Null
        if ($LASTEXITCODE -is [int] -and $LASTEXITCODE -eq 0)
        {
            $verified = $true
        }
    }
    catch
    {
        $verified = $false
    }
    finally
    {
        $ErrorActionPreference = $prevErrorActionPreference
        $env:GH_PROMPT_DISABLED = $previousPromptDisabled
        $env:DBUS_SESSION_BUS_ADDRESS = $previousBusAddress
    }
    if ($verified)
    {
        return $true
    }

    [Console]::Error.WriteLine("ERROR: Build provenance verification failed for $Path.")
    [Console]::Error.WriteLine("ERROR: Check GitHub access and GH_TOKEN/GITHUB_TOKEN; automatic verification disables desktop keyring access to prevent hidden credential prompts.")
    return $false
}

function Resolve-ReleaseRepo
{
    $repo = $env:DOTFILES_RELEASE_REPO
    if ($null -eq $repo)
    {
        $remote = $null
        $prevErrorActionPreference = $ErrorActionPreference
        try
        {
            # Windows PowerShell 5.1 ignores $PSNativeCommandUseErrorActionPreference
            # and turns redirected native stderr into a terminating error under Stop.
            $ErrorActionPreference = 'Continue'
            $remote = & git -C $DotfilesRoot remote get-url origin 2>$null
            if ($LASTEXITCODE -ne 0) { $remote = $null }
        }
        catch { $remote = $null }
        finally { $ErrorActionPreference = $prevErrorActionPreference }
        if ($remote -is [string] -and $remote -cmatch '^(?:https://github\.com/|git@github\.com:|ssh://git@github\.com/)(.+)\z')
        {
            $repo = $Matches[1] -creplace '\.git$', ''
        }
    }
    if ($repo -cnotmatch '^[A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9_.-]+\z' -or
        ($repo -split '/')[-1] -in @('.', '..'))
    {
        throw 'Cannot resolve a GitHub release repository. Set DOTFILES_RELEASE_REPO=owner/repo or use --build.'
    }
    return $repo
}

function Test-CacheEntryPresent([string]$Path)
{
    return ($null -ne (Get-Item -Force -LiteralPath $Path -ErrorAction SilentlyContinue))
}

function Test-RegularCacheFile([string]$Path)
{
    if ($IsLinux -or $IsMacOS) {
        & test -f $Path
        return ($LASTEXITCODE -eq 0)
    }
    $item = Get-Item -Force -LiteralPath $Path -ErrorAction SilentlyContinue
    if ($null -eq $item -or $item.PSIsContainer) { return $false }
    if (($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
        if ($item.PSObject.Methods['ResolveLinkTarget']) {
            try {
                $target = $item.ResolveLinkTarget($true)
                return ($null -ne $target -and $target.Exists -and -not ($target -is [System.IO.DirectoryInfo]))
            } catch {
                return $false
            }
        }
        try {
            $stream = [System.IO.File]::Open($Path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
            $stream.Dispose()
            return $true
        } catch {
            return $false
        }
    }
    return $true
}

function Test-UsableCache
{
    if ($IsLinux -or $IsMacOS) {
        & test -f $Binary -a -x $Binary -a -s $Binary
        return ($LASTEXITCODE -eq 0)
    }
    if (-not (Test-RegularCacheFile $Binary)) { return $false }
    $item = Get-Item -Force -LiteralPath $Binary -ErrorAction SilentlyContinue
    if ($null -eq $item) { return $false }
    if (($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
        if ($item.PSObject.Methods['ResolveLinkTarget']) {
            try {
                $target = $item.ResolveLinkTarget($true)
                return ($null -ne $target -and $target.Exists -and $target.Length -gt 0)
            } catch {
                return $false
            }
        }
        try {
            $stream = [System.IO.File]::Open($Binary, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
            try { return ($stream.Length -gt 0) } finally { $stream.Dispose() }
        } catch {
            return $false
        }
    }
    return ($item.Length -gt 0)
}

function Get-Binary
{
    $Repo = Resolve-ReleaseRepo
    $previousSecurityProtocol = $null
    if ($PSVersionTable.PSEdition -eq 'Desktop')
    {
        $currentSecurityProtocol = [System.Net.ServicePointManager]::SecurityProtocol
        if ($currentSecurityProtocol -ne [System.Net.SecurityProtocolType]::SystemDefault -and
            (($currentSecurityProtocol -band [System.Net.SecurityProtocolType]::Tls12) -eq 0))
        {
            $previousSecurityProtocol = $currentSecurityProtocol
            [System.Net.ServicePointManager]::SecurityProtocol = $currentSecurityProtocol -bor [System.Net.SecurityProtocolType]::Tls12
        }
    }

    try
    {
        $tag = Resolve-ReleaseTag -Repo $Repo
        if (-not $tag)
        {
            Write-Error "Failed to resolve latest release tag. Check your internet connection or use --build to build from source."
            exit 1
        }

        $releaseBaseUrl = "https://github.com/$Repo/releases/download/$tag"
        $assetName = Get-TargetAssetName
        $url = "$releaseBaseUrl/$assetName"

        if (-not (Test-Path -LiteralPath $BinDir))
        {
            New-Item -ItemType Directory -Path $BinDir -Force | Out-Null
        }
        $bootstrapDir = Join-Path $BinDir ".bootstrap-$([guid]::NewGuid().ToString('N'))"
        $stagedBinary = Join-Path $bootstrapDir $BinaryName

        try
        {
            [void][System.IO.Directory]::CreateDirectory($bootstrapDir)
            [Console]::Error.WriteLine("Bootstrap · dotfiles $tag · $($assetName -replace '^dotfiles-', '' -replace '\.exe$', '')")
            try
            {
                Invoke-GitHubRequest -Uri $url -OutFile $stagedBinary | Out-Null
            }
            catch
            {
                Write-Error "Failed to download dotfiles binary. Check your internet connection or use --build to build from source."
                exit 1
            }

            if (-not (Test-Path -LiteralPath $stagedBinary))
            {
                Write-Error "Download did not produce a binary at '$stagedBinary'. Check your internet connection or use --build to build from source."
                exit 1
            }

            # Download and verify checksum
            $checksumUrl = "$releaseBaseUrl/checksums.sha256"
            try
            {
                $checksumResponse = Invoke-GitHubRequest -Uri $checksumUrl
                $checksumContent = if ($checksumResponse.Content -is [byte[]])
                {
                    [System.Text.Encoding]::UTF8.GetString($checksumResponse.Content)
                }
                else
                {
                    $checksumResponse.Content
                }
            }
            catch
            {
                Write-Error "Failed to download checksum file: $($_.Exception.Message)"
                exit 1
            }
            $expected = Get-ChecksumForAsset -ChecksumContent $checksumContent -AssetName $assetName
            if ([string]::IsNullOrWhiteSpace($expected))
            {
                Write-Error "Checksum not found in checksum file for $assetName."
                exit 1
            }
            if ($expected -cnotmatch '^[0-9a-f]{64}\z')
            {
                Write-Error "Invalid checksum format for $assetName."
                exit 1
            }
            $actual = (Get-FileHash -LiteralPath $stagedBinary -Algorithm SHA256).Hash.ToLower()
            if ($expected -cne $actual)
            {
                Write-Error "Checksum verification failed!"
                exit 1
            }

            if (-not (Test-Attestation -Path $stagedBinary -Repo $Repo))
            {
                Write-Error "Build provenance verification failed for $assetName."
                exit 1
            }

            # Make binary executable on Linux
            if ($IsLinux -or $IsMacOS)
            {
                chmod +x $stagedBinary
                if ($LASTEXITCODE -ne 0)
                {
                    Write-Error "Failed to make binary executable"
                    exit 1
                }
            }

            try
            {
                $previousComplete = [Environment]::GetEnvironmentVariable('DOTFILES_COMPLETE')
                try
                {
                    Remove-Item Env:DOTFILES_COMPLETE -ErrorAction SilentlyContinue
                    $stagedVersion = @(& $stagedBinary --version)
                }
                finally
                {
                    [Environment]::SetEnvironmentVariable('DOTFILES_COMPLETE', $previousComplete)
                }
                if ($LASTEXITCODE -ne 0 -or $stagedVersion.Count -ne 1 -or $stagedVersion[0] -cne "dotfiles $tag")
                {
                    throw "Downloaded CLI did not start as dotfiles $tag."
                }
                $publishLock = [IO.File]::Open($statePath, 'OpenOrCreate', 'ReadWrite', 'None')
                try {
                    if ($publishLock.Length -ne 0) { throw 'CLI update recovery is pending; retry.' }
                    if ((Test-CacheEntryPresent $Binary) -and -not (Test-RegularCacheFile $Binary)) {
                        throw "CLI cache path is not a regular file: $Binary"
                    }
                    if ($repairCached) {
                        if (Test-UsableCache) { throw 'CLI cache changed during bootstrap; retry.' }
                        Move-Item -LiteralPath $stagedBinary -Destination $Binary -Force
                    } else {
                        [IO.File]::Move($stagedBinary, $Binary)
                    }
                } finally {
                    $publishLock.Dispose()
                }
            }
            catch
            {
                Write-Error "Failed to install downloaded binary: $($_.Exception.Message)"
                exit 1
            }

            [Console]::Error.WriteLine("Downloaded · checksum verified · $Binary")
        }
        finally
        {
            if (Test-Path -LiteralPath $bootstrapDir) { Remove-Item -LiteralPath $bootstrapDir -Recurse -Force }
        }
    }
    finally
    {
        if ($null -ne $previousSecurityProtocol)
        {
            [System.Net.ServicePointManager]::SecurityProtocol = $previousSecurityProtocol
        }
    }
}

function Test-CliStartup([string]$Path, [int]$TimeoutSeconds = 30)
{
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $false }
    $startInfo = [System.Diagnostics.ProcessStartInfo]::new($Path, '--version')
    $startInfo.UseShellExecute = $false
    $startInfo.RedirectStandardOutput = $true
    $startInfo.RedirectStandardError = $true
    [void]$startInfo.EnvironmentVariables.Remove('DOTFILES_COMPLETE')
    try {
        $process = [System.Diagnostics.Process]::Start($startInfo)
    } catch [System.ComponentModel.Win32Exception] {
        return $false
    }
    try {
        $stdoutTask = $process.StandardOutput.ReadToEndAsync()
        $stderrTask = $process.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        if (-not $process.WaitForExit($TimeoutSeconds * 1000)) {
            try {
                if ($PSVersionTable.PSEdition -eq 'Core') { $process.Kill($true) }
                else { $process.Kill() }
            } catch [System.InvalidOperationException] {
                # The process exited between the deadline and Kill.
                if (-not $process.HasExited) { throw }
            }
            [void]$process.WaitForExit(2000)
            return $false
        }
        # Descendants can keep redirected streams open after the probe exits.
        if ($process.ExitCode -ne 0 -or
            -not [Threading.Tasks.Task]::WaitAll(@($stdoutTask, $stderrTask), 2000)) {
            return $false
        }
        return ($stdoutTask.Result -cmatch '\Adotfiles [!-~]+\r?\n?\z')
    } finally {
        $process.Dispose()
    }
}

$statePath = Join-Path $BinDir ".$BinaryName.update-state"
$backupName = if (Test-IsWindows) { '.dotfiles-old.exe' } else { '.dotfiles.old' }
$backup = Join-Path $BinDir $backupName
if ((Test-Path -LiteralPath $statePath -PathType Leaf) -and (Get-Item -Force -LiteralPath $statePath).Length -gt 0)
{
    # FileShare.None uses flock on Unix and excludes open updater handles on Windows.
    try {
        $state = [IO.File]::Open($statePath, 'Open', 'ReadWrite', 'None')
    } catch [System.IO.IOException] {
        Write-Error 'CLI update recovery is in progress; retry.'
        exit 1
    }
    try {
        if ($state.Length -gt 0) {
            if (-not (Test-CliStartup $Binary)) {
                if (-not (Test-CliStartup $backup)) {
                    throw "Neither the installed CLI nor its backup starts; inspect $BinDir before retrying."
                }
                if ([IO.Directory]::Exists($Binary)) { throw "Binary path is a directory: $Binary" }
                Move-Item -Force -LiteralPath $backup -Destination $Binary
                [Console]::Error.WriteLine('Restored previous CLI after interrupted update.')
            }
            $state.SetLength(0)
        }
    } finally {
        $state.Dispose()
    }
} elseif (-not (Test-CacheEntryPresent $Binary) -and (Test-RegularCacheFile $backup)) {
    # Do not move the running image of a pre-journal updater.
    if (-not (Test-CliStartup $backup)) { throw "Previous CLI failed its startup check: $backup" }
    [Console]::Error.WriteLine("Using previous CLI; restore $backup to $Binary when no update is running.")
    Invoke-DotfilesCli -Path $backup -Arguments $CliArgs
    exit $LASTEXITCODE
}

# Bootstrap when no usable binary is cached.
if ((Test-CacheEntryPresent $Binary) -and -not (Test-RegularCacheFile $Binary))
{
    Write-Error "CLI cache path is not a regular file: $Binary"
    exit 1
}
$repairCached = Test-RegularCacheFile $Binary
if (-not (Test-UsableCache))
{
    Get-Binary
}

Invoke-DotfilesCli -Path $Binary -Arguments $CliArgs
exit $LASTEXITCODE
