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

# Escapes a bareword token for PowerShell's ArgumentMode without surrounding
# quotes so TabExpansion2 passes the raw text to [ArgumentCompleter] and
# [ArgumentCompletions] while keeping metacharacters inert.
function ConvertTo-PowerShellBareToken {
    param([Parameter(Mandatory)][AllowEmptyString()][string]$Value)

    if ($Value -eq '') {
        return ''
    }
    if ($Value -match '[\r\n]' -or [char]::IsWhiteSpace($Value[0])) {
        return ConvertTo-PowerShellLiteral -Value $Value
    }

    $sb = [System.Text.StringBuilder]::new($Value.Length)
    for ($i = 0; $i -lt $Value.Length; $i++) {
        $ch = $Value[$i]
        $escape = (
            [char]::IsWhiteSpace($ch) -or
            $ch -in @(
                '`', '$', '"', "'", ';', '|', '&', '(', ')', '{', '}', ',', '#', '@', '<', '>',
                [char]0x2018, [char]0x2019, [char]0x201A, [char]0x201B,
                [char]0x201C, [char]0x201D, [char]0x201E
            ) -or
            (
                $i -eq 0 -and $ch -in @(
                    '-', ']',
                    [char]0x2013, [char]0x2014, [char]0x2015
                )
            )
        )
        if ($escape) {
            [void]$sb.Append('`')
        }
        [void]$sb.Append($ch)
    }

    return $sb.ToString()
}

function Invoke-ScriptTabExpansion {
    param([Parameter(Mandatory)][string]$ScriptText)

    try {
        $result = TabExpansion2 -inputScript $ScriptText -cursorColumn $ScriptText.Length
    } catch {
        return $null
    }

    $filtered = [System.Collections.Generic.List[System.Management.Automation.CompletionResult]]::new()
    if ($null -eq $result) {
        return ,$filtered
    }

    foreach ($match in $result.CompletionMatches) {
        if ($match.ResultType -eq [System.Management.Automation.CompletionResultType]::Variable) {
            continue
        }
        $filtered.Add($match)
    }
    return ,$filtered
}

function Test-BooleanCompletionSet {
    param([Parameter(Mandatory)][System.Collections.Generic.List[System.Management.Automation.CompletionResult]]$MatchesList)

    if ($MatchesList.Count -ne 2) {
        return $false
    }
    $seenTrue = $false
    $seenFalse = $false
    foreach ($match in $MatchesList) {
        if ($match.ResultType -ne [System.Management.Automation.CompletionResultType]::ParameterValue) {
            return $false
        }
        if ($match.CompletionText -ieq '$true') {
            $seenTrue = $true
        } elseif ($match.CompletionText -ieq '$false') {
            $seenFalse = $true
        }
    }
    return ($seenTrue -and $seenFalse)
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
$completionMatches = $null
$stripBoolDollar = $false

if ($current -eq '') {
    $inputScript = ($parts -join ' ') + ' '
    $completionMatches = Invoke-ScriptTabExpansion -ScriptText $inputScript
} elseif ($current -match '^-[A-Za-z0-9_]*$') {
    $parts.Add($current)
    $inputScript = $parts -join ' '
    $completionMatches = Invoke-ScriptTabExpansion -ScriptText $inputScript
} elseif ($current -match '^(-[A-Za-z_][A-Za-z0-9_]*:)(.*)$') {
    $valuePrefix = $Matches[1]
    $partialValue = $Matches[2]
    $basePrefixScript = (($parts + @($valuePrefix)) -join ' ')
    if ($partialValue -eq '') {
        $completionMatches = Invoke-ScriptTabExpansion -ScriptText $basePrefixScript
        if ($null -ne $completionMatches -and (Test-BooleanCompletionSet -MatchesList $completionMatches)) {
            $stripBoolDollar = $true
        }
    } elseif ($partialValue.StartsWith('$')) {
        # Query the empty colon parameter instead of letting TabExpansion2
        # enter variable completion and leak helper-scope variables.
        $baseMatches = Invoke-ScriptTabExpansion -ScriptText $basePrefixScript
        if ($null -ne $baseMatches) {
            $completionMatches = [System.Collections.Generic.List[System.Management.Automation.CompletionResult]]::new()
            foreach ($match in $baseMatches) {
                $unquoted = ConvertFrom-PowerShellCompletionText -Text $match.CompletionText
                if ($unquoted.StartsWith($partialValue, [System.StringComparison]::OrdinalIgnoreCase)) {
                    $completionMatches.Add($match)
                }
            }
        }
    } else {
        $inputScript = ($parts + @($valuePrefix + (ConvertTo-PowerShellBareToken -Value $partialValue))) -join ' '
        $completionMatches = Invoke-ScriptTabExpansion -ScriptText $inputScript
        if (
            $null -ne $completionMatches -and
            $completionMatches.Count -eq 0 -and
            $partialValue -match '^(?i:t|tr|tru|true|f|fa|fal|fals|false)$'
        ) {
            $baseMatches = Invoke-ScriptTabExpansion -ScriptText $basePrefixScript
            if ($null -ne $baseMatches -and (Test-BooleanCompletionSet -MatchesList $baseMatches)) {
                $stripBoolDollar = $true
                $completionMatches = [System.Collections.Generic.List[System.Management.Automation.CompletionResult]]::new()
                foreach ($match in $baseMatches) {
                    $bareBool = $match.CompletionText.TrimStart('$')
                    if ($bareBool.StartsWith($partialValue, [System.StringComparison]::OrdinalIgnoreCase)) {
                        $completionMatches.Add($match)
                    }
                }
            }
        }
    }
} else {
    $parts.Add((ConvertTo-PowerShellBareToken -Value $current))
    $inputScript = $parts -join ' '
    $completionMatches = Invoke-ScriptTabExpansion -ScriptText $inputScript
}

if ($null -eq $completionMatches) {
    exit 1
}

if ($completionMatches.Count -eq 0) {
    exit 0
}

$allProviderPaths = $true
foreach ($match in $completionMatches) {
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

foreach ($match in $completionMatches) {
    $text = ConvertFrom-PowerShellCompletionText -Text $match.CompletionText
    if ($stripBoolDollar -and $text.StartsWith('$')) {
        $text = $text.Substring(1)
    }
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
