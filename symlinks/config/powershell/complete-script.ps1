# Queries PowerShell's TabExpansion2 for a .ps1 script invocation and emits
# tab-separated "completion<TAB>tooltip" lines on stdout.
#
# Input: NUL-delimited tokens on stdin: <scriptPath>\0[prevArgs...]\0<current>\0
# Reading tokens from stdin avoids pwsh -File splitting arguments like "-Env:d".
#
# Exit codes:
#   0 - Completed (zero or more matches printed; empty means no valid matches)
#   1 - Invalid invocation or PowerShell completion error
#   2 - All matches are filesystem provider paths (delegate to native shell files)

$ErrorActionPreference = 'Stop'

$rawInput = [Console]::In.ReadToEnd()
if ([string]::IsNullOrEmpty($rawInput)) {
    exit 1
}
if ($rawInput.EndsWith([char]0)) {
    $rawInput = $rawInput.Substring(0, $rawInput.Length - 1)
}
$inputTokens = $rawInput.Split([char]0)
if ($inputTokens.Count -lt 2) {
    exit 1
}

function ConvertTo-PowerShellLiteral {
    param([Parameter(Mandatory)][AllowEmptyString()][string]$Value)
    return "'" + ($Value -replace "'", "''") + "'"
}

function ConvertFrom-PowerShellCompletionText {
    param([Parameter(Mandatory)][AllowEmptyString()][string]$Text)

    if ($Text.Length -ge 2 -and $Text[0] -eq "'" -and $Text[-1] -eq "'") {
        return $Text.Substring(1, $Text.Length - 2) -replace "''", "'"
    }

    if ($Text.Length -ge 2 -and $Text[0] -eq '"' -and $Text[-1] -eq '"') {
        $tokens = $null
        $parseErrors = $null
        $ast = [System.Management.Automation.Language.Parser]::ParseInput(
            $Text,
            [ref]$tokens,
            [ref]$parseErrors
        )
        if ($parseErrors.Count -eq 0) {
            $literal = $ast.Find(
                { param($node) $node -is [System.Management.Automation.Language.StringConstantExpressionAst] },
                $true
            )
            if ($null -ne $literal) {
                return $literal.Value
            }
        }
    }

    return $Text
}

$scriptPath = [string]$inputTokens[0]
if ($scriptPath -eq '~') {
    $scriptPath = $HOME
} elseif ($scriptPath.StartsWith('~/')) {
    $scriptPath = Join-Path -Path $HOME -ChildPath $scriptPath.Substring(2)
}

$parts = [System.Collections.Generic.List[string]]::new()
$parts.Add('&')
$parts.Add((ConvertTo-PowerShellLiteral -Value $scriptPath))

for ($i = 1; $i -lt ($inputTokens.Count - 1); $i++) {
    $token = [string]$inputTokens[$i]
    if ($token -match '^-[A-Za-z_][A-Za-z0-9_]*:?$') {
        $parts.Add($token)
    } elseif ($token -match '^(-[A-Za-z_][A-Za-z0-9_]*:)(.*)$') {
        $paramName = $Matches[1]
        $paramValue = $Matches[2]
        if ($paramValue -match '^\$(?i:true|false)$') {
            $parts.Add($paramName + $paramValue)
        } else {
            $parts.Add($paramName + (ConvertTo-PowerShellLiteral -Value $paramValue))
        }
    } else {
        $parts.Add((ConvertTo-PowerShellLiteral -Value $token))
    }
}

$current = [string]$inputTokens[$inputTokens.Count - 1]
$valuePrefix = ''

if ($current -eq '') {
    $inputScript = ($parts -join ' ') + ' '
} elseif ($current -match '^-[A-Za-z0-9_]*$') {
    $parts.Add($current)
    $inputScript = $parts -join ' '
} elseif ($current -match '^(-[A-Za-z_][A-Za-z0-9_]*:)(.*)$') {
    $valuePrefix = $Matches[1]
    $partialValue = $Matches[2]
    if ($partialValue -eq '') {
        $parts.Add($valuePrefix)
    } elseif ($partialValue -match '^\$[A-Za-z]*$') {
        $parts.Add($valuePrefix + $partialValue)
    } else {
        $parts.Add($valuePrefix + (ConvertTo-PowerShellLiteral -Value $partialValue))
    }
    $inputScript = $parts -join ' '
} else {
    $parts.Add((ConvertTo-PowerShellLiteral -Value $current))
    $inputScript = $parts -join ' '
}

try {
    $result = TabExpansion2 -inputScript $inputScript -cursorColumn $inputScript.Length
} catch {
    exit 1
}

if ($null -eq $result -or $result.CompletionMatches.Count -eq 0) {
    exit 0
}

$allProviderPaths = $true
foreach ($match in $result.CompletionMatches) {
    if (
        $match.ResultType -ne [System.Management.Automation.CompletionResultType]::ProviderItem -and
        $match.ResultType -ne [System.Management.Automation.CompletionResultType]::ProviderContainer
    ) {
        $allProviderPaths = $false
        break
    }
}

if ($allProviderPaths) {
    exit 2
}

foreach ($match in $result.CompletionMatches) {
    $text = ConvertFrom-PowerShellCompletionText -Text $match.CompletionText
    if ($valuePrefix -ne '' -and -not $text.StartsWith($valuePrefix, [System.StringComparison]::OrdinalIgnoreCase)) {
        $text = $valuePrefix + $text
    }
    if ($text -match "[\r\n\t]") {
        continue
    }

    $tooltip = ''
    if (-not [string]::IsNullOrWhiteSpace($match.ToolTip)) {
        $normalized = ($match.ToolTip -replace '[\r\n\t]+', ' ').Trim()
        if ($normalized -cne $text -and $normalized -cne $match.CompletionText) {
            $tooltip = $normalized
        }
    }

    [Console]::Out.WriteLine("$text`t$tooltip")
}
