<#
Command-line check of the Windows installer, called by .github/workflows/build-windows.yml. The cmd counterpart is
windows-cli-check.cmd in the same directory; both check the same things.

Why: kabegame-cli.exe is a thin wrapper next to the app (src-tauri/kabegame/src/bin/kabegame-cli.rs) that prepends
--cli and hands the arguments to kabegame.exe. The app is a GUI program, so a terminal does not wait for it; the wrapper
is a console program, so the terminal waits for the wrapper and the wrapper waits for the app, which is what makes the
prompt and the exit code right. In command-line mode the app also attaches to the terminal that started it
(src-tauri/kabegame/src/cli/console.rs). There is no Windows on the development machine, so this has only been
type-checked and tried under wine; the pipeline installs the real installer and runs it for real.

  -Action install    Install silently into -InstallDir. Both exes must be in the install root with no bin\, and the
                     PE headers must say kabegame.exe is a GUI program and kabegame-cli.exe a console program.
  -Action check      Run the command line once in the current PowerShell. The workflow calls it from both
                     shell: pwsh and shell: powershell.
  -Action uninstall  Uninstall silently, wait for both exes to disappear, and list anything left behind.

What check covers:
  - Waiting for the command: redirect kabegame-cli --version to a file and read it right away; it must contain
    "kabegame-cli <version>" with exit code 0. PowerShell reads the child's output itself and only returns at its end,
    so here the file is always complete and the exit code is what matters: if the wrapper did not wait for the app,
    it could not return the app's exit code. cmd hands the file handle straight to the child, so over there the file
    content is meaningful too.
  - Running the app directly: kabegame.exe --cli --version redirected to a file, same as above. Shows that attaching to
    the terminal does not overwrite the redirection.
  - Pipe: kabegame-cli --version | Select-String sees the output.
  - Exit codes: 2 without a subcommand, 1 for plugin run on a .kgpg that does not exist.
  - Special characters: plugin run "<work dir>\a b&c%d.kgpg" must report exactly that path. No double quotes in the
    path: Windows paths cannot contain them, and Windows PowerShell 5 rewrites double quotes inside arguments.

Read-only: only --version, a missing subcommand and a missing .kgpg are used, and all of them stop before touching the
data directory.

Constraints on how this is written:
  - The same file must run under Windows PowerShell 5.1 and PowerShell 7: no syntax that only 7 has (&&, ||, the
    ternary operator, ??).
  - Keep it ASCII-only. Windows PowerShell 5.1 decodes a script without a BOM in the ANSI code page.
  - Never compare the Chinese error text: its encoding differs between terminals. Compare only the path part and the
    exit code.
  - Native commands are only run through the functions below, which relax $ErrorActionPreference to Continue: in a
    host whose output is redirected (a pipeline step is one), Windows PowerShell 5.1 wraps every stderr line of a native
    command in an error record, and under Stop the first one throws NativeCommandError. PowerShell 7 does not, and
    relaxing it there does no harm.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('install', 'check', 'uninstall')]
    [string] $Action,

    [Parameter(Mandatory = $true)]
    [string] $InstallDir,

    # install: path of the installer
    [string] $Setup,

    # check: scratch directory for the output files, emptied first
    [string] $WorkDir,

    # check: the expected version, i.e. [workspace.package] version in the root Cargo.toml
    [string] $Version,

    # check: which PowerShell this is supposed to be. A mismatch fails, so that a wrong shell in the workflow does not
    # look as if both had been tested
    [ValidateSet('pwsh', 'powershell')]
    [string] $Shell
)

Set-StrictMode -Version 3.0
$ErrorActionPreference = 'Stop'
# PowerShell 7.3+ has this switch; when on, a non-zero exit code of a native command also throws under
# $ErrorActionPreference. This script checks exit codes itself, so turn it off. 5.1 does not have it and the assignment
# only creates an ordinary variable
$PSNativeCommandUseErrorActionPreference = $false

# Mark an error in the pipeline and stop with exit code 1
function Fail([string] $Message) {
    Write-Host "::error::$Message"
    exit 1
}

function Pass([string] $Message) {
    Write-Host "  ok: $Message"
}

function Assert-Equal([string] $What, [string] $Actual, [string] $Expected) {
    if ($Actual -cne $Expected) {
        Fail ('{0}: got [{1}], expected [{2}]' -f $What, $Actual, $Expected)
    }
}

# Start the installer or uninstaller, wait for that process only, and return its exit code.
# - Not Start-Process -Wait: it also waits for every descendant, and the updater left behind when the installer installs
#   WebView2 on the way would keep it waiting forever.
# - Started through ShellExecute: CreateProcess would let it inherit this step's output pipe, and while such an updater
#   is alive the runner never sees the pipe close, so the step hangs. ShellExecute inherits no handles, and neither the
#   installer nor the uninstaller writes to the terminal anyway
function Start-AndWait([string] $FilePath, [string] $Arguments, [int] $TimeoutSeconds) {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $FilePath
    $info.Arguments = $Arguments
    $info.UseShellExecute = $true
    $process = [System.Diagnostics.Process]::Start($info)
    if (-not $process.WaitForExit($TimeoutSeconds * 1000)) {
        $process.Kill()
        Fail ('{0} {1} did not finish within {2} s' -f $FilePath, $Arguments, $TimeoutSeconds)
    }
    return $process.ExitCode
}

# Subsystem in the PE header: 2 is a GUI program, 3 a console program
function Get-PeSubsystem([string] $Path) {
    $stream = [System.IO.File]::OpenRead($Path)
    try {
        $reader = [System.IO.BinaryReader]::new($stream)
        if ($reader.ReadUInt16() -ne 0x5A4D) {
            Fail "$Path has no MZ header"
        }
        $stream.Position = 0x3C
        $peOffset = $reader.ReadInt32()
        $stream.Position = $peOffset
        if ($reader.ReadUInt32() -ne 0x00004550) {
            Fail "$Path has no PE signature"
        }
        # The optional header follows the 4-byte signature and the 20-byte COFF header; Subsystem is at offset 68 in it
        # (the same for PE32 and PE32+)
        $stream.Position = $peOffset + 4 + 20 + 68
        return [int] $reader.ReadUInt16()
    }
    finally {
        $stream.Dispose()
    }
}

# Run a native command with stdout redirected to a file; return its exit code
function Invoke-ToFile([string] $FilePath, [string[]] $ArgumentList, [string] $OutFile) {
    $ErrorActionPreference = 'Continue'
    & $FilePath @ArgumentList > $OutFile
    return $LASTEXITCODE
}

# Run a native command and collect its output line by line (stdout and stderr), together with the exit code
function Invoke-Captured([string] $FilePath, [string[]] $ArgumentList) {
    $ErrorActionPreference = 'Continue'
    $lines = New-Object 'System.Collections.Generic.List[string]'
    & $FilePath @ArgumentList 2>&1 | ForEach-Object { $lines.Add($_.ToString()) }
    $code = $LASTEXITCODE
    return New-Object psobject -Property @{ ExitCode = $code; Lines = $lines.ToArray() }
}

# Pipe the stdout of a native command into Select-String; return the number of matching lines
function Invoke-Piped([string] $FilePath, [string[]] $ArgumentList, [string] $Pattern) {
    $ErrorActionPreference = 'Continue'
    $hits = @(& $FilePath @ArgumentList | Select-String -SimpleMatch -CaseSensitive -Pattern $Pattern)
    return $hits.Count
}

# The whole content of a file, trimmed; empty if the file is missing or empty
function Read-Text([string] $Path) {
    if (-not (Test-Path -LiteralPath $Path)) {
        return ''
    }
    return ([string] (Get-Content -LiteralPath $Path -Raw)).Trim()
}

# The error reads "<message>: <path>". The message is Chinese and its encoding differs between terminals, so compare
# only what follows the first ": ", which must equal the path passed in exactly
function Test-ReportedPath([string[]] $Lines, [string] $Path) {
    foreach ($line in $Lines) {
        $i = $line.IndexOf(': ', [System.StringComparison]::Ordinal)
        if ($i -ge 0 -and $line.Substring($i + 2) -ceq $Path) {
            return $true
        }
    }
    return $false
}

function Show-Lines([string] $Title, [string[]] $Lines) {
    Write-Host "  ${Title}:"
    foreach ($line in $Lines) {
        Write-Host "    $line"
    }
}

function Invoke-Install {
    if (-not $Setup) {
        Fail 'install: -Setup is required'
    }
    # NSIS takes /D= only as the last argument and without quotes, so the directory must not contain spaces
    if ($InstallDir.Contains(' ')) {
        Fail "install: the install directory must not contain spaces: $InstallDir"
    }
    if (Test-Path -LiteralPath $InstallDir) {
        Remove-Item -LiteralPath $InstallDir -Recurse -Force
    }

    # When the WebView2 runtime is missing, tauri's NSIS template downloads and installs it first (Kabegame uses CEF and
    # does not need it, but the template installs it anyway). The Windows2025-Readme of runner-images does not list
    # WebView2, so print what is there; it explains a slow install or a failed download
    $guid = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    $webview2 = ''
    foreach ($key in @("HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$guid", "HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$guid")) {
        $item = Get-ItemProperty -LiteralPath $key -ErrorAction SilentlyContinue
        if ($null -ne $item -and $null -ne $item.PSObject.Properties['pv'] -and $item.pv) {
            $webview2 = [string] $item.pv
            break
        }
    }
    if ($webview2) {
        Write-Host "WebView2 runtime: $webview2"
    }
    else {
        Write-Host 'WebView2 runtime: not registered, the setup will download and install it first'
    }

    Write-Host "Installing $Setup into $InstallDir"
    $exit = Start-AndWait -FilePath $Setup -Arguments "/S /D=$InstallDir" -TimeoutSeconds 900
    if ($exit -ne 0) {
        Fail "install: the setup exited with $exit"
    }

    Get-ChildItem -LiteralPath $InstallDir -Force | Out-String | Write-Host
    # Both exes and the uninstaller are in the install root. kabegame-cli.exe goes next to the app through the bins list
    # of tauri.conf.json, which NSIS installs directly; an earlier design had bin\kabegame.exe, which is gone
    foreach ($name in @('kabegame.exe', 'kabegame-cli.exe', 'uninstall.exe')) {
        if (-not (Test-Path -LiteralPath (Join-Path $InstallDir $name) -PathType Leaf)) {
            Fail "install: $name is missing from $InstallDir"
        }
        Pass "$name is in the install directory"
    }
    if (Test-Path -LiteralPath (Join-Path $InstallDir 'bin')) {
        Fail "install: $InstallDir\bin exists; kabegame-cli.exe belongs next to kabegame.exe"
    }
    Pass 'no bin\ directory'

    # Terminals waiting for the wrapper, and no console flashing when the app is double-clicked, both rest on these two
    # subsystems; if they are wrong, the thin wrapper does not work as designed
    $app = Get-PeSubsystem (Join-Path $InstallDir 'kabegame.exe')
    $cli = Get-PeSubsystem (Join-Path $InstallDir 'kabegame-cli.exe')
    if ($app -ne 2) {
        Fail "install: kabegame.exe has PE subsystem $app, expected 2 (Windows GUI)"
    }
    Pass 'kabegame.exe is a GUI program (subsystem 2)'
    if ($cli -ne 3) {
        Fail "install: kabegame-cli.exe has PE subsystem $cli, expected 3 (Windows console)"
    }
    Pass 'kabegame-cli.exe is a console program (subsystem 3)'
}

function Invoke-Check {
    if (-not $WorkDir -or -not $Version -or -not $Shell) {
        Fail 'check: -WorkDir, -Version and -Shell are required'
    }
    $edition = [string] $PSVersionTable.PSEdition
    $wanted = @{ pwsh = 'Core'; powershell = 'Desktop' }[$Shell]
    Write-Host ('{0}: PowerShell {1} ({2}), console output encoding {3}' -f $Shell, $PSVersionTable.PSVersion, $edition, [Console]::OutputEncoding.WebName)
    if ($edition -ne $wanted) {
        Fail "check: -Shell $Shell but this is PowerShell $edition; the workflow step uses the wrong shell"
    }

    $cli = Join-Path $InstallDir 'kabegame-cli.exe'
    $app = Join-Path $InstallDir 'kabegame.exe'
    $expected = "kabegame-cli $Version"
    if (Test-Path -LiteralPath $WorkDir) {
        Remove-Item -LiteralPath $WorkDir -Recurse -Force
    }
    $null = New-Item -ItemType Directory -Path $WorkDir

    # Waiting for the command
    $out = Join-Path $WorkDir 'cli-version.txt'
    $code = Invoke-ToFile $cli @('--version') $out
    Assert-Equal "${Shell}: kabegame-cli --version > file, exit code" "$code" '0'
    Assert-Equal "${Shell}: kabegame-cli --version > file, file content" (Read-Text $out) $expected
    Pass 'kabegame-cli --version > file'

    # The app directly, without the wrapper
    $out = Join-Path $WorkDir 'app-version.txt'
    $code = Invoke-ToFile $app @('--cli', '--version') $out
    Assert-Equal "${Shell}: kabegame.exe --cli --version > file, exit code" "$code" '0'
    Assert-Equal "${Shell}: kabegame.exe --cli --version > file, file content" (Read-Text $out) $expected
    Pass 'kabegame.exe --cli --version > file'

    # Pipe
    $hits = Invoke-Piped $cli @('--version') $expected
    if ($hits -lt 1) {
        Fail "${Shell}: kabegame-cli --version | Select-String did not see [$expected]"
    }
    Pass 'kabegame-cli --version | Select-String'

    # Exit code: 2 for wrong arguments
    $result = Invoke-Captured $cli @()
    if ($result.ExitCode -ne 2) {
        Show-Lines 'output' $result.Lines
        Fail ('{0}: kabegame-cli without a subcommand exited with {1}, expected 2' -f $Shell, $result.ExitCode)
    }
    Pass 'kabegame-cli without a subcommand exits with 2'

    # Exit code: 1 for a failed command
    $missing = Join-Path $WorkDir 'missing.kgpg'
    $result = Invoke-Captured $cli @('plugin', 'run', $missing)
    if ($result.ExitCode -ne 1 -or -not (Test-ReportedPath $result.Lines $missing)) {
        Show-Lines 'output' $result.Lines
        Fail ('{0}: kabegame-cli plugin run <missing .kgpg> exited with {1}, expected 1 and the path [{2}] in the error' -f $Shell, $result.ExitCode, $missing)
    }
    Pass 'kabegame-cli plugin run <missing .kgpg> exits with 1'

    # Special characters: a space, & and %. The last two need no escaping in a PowerShell string; PowerShell quotes the
    # argument because of the space
    $special = Join-Path $WorkDir 'a b&c%d.kgpg'
    $result = Invoke-Captured $cli @('plugin', 'run', $special)
    if ($result.ExitCode -ne 1 -or -not (Test-ReportedPath $result.Lines $special)) {
        Show-Lines 'output' $result.Lines
        Fail ('{0}: kabegame-cli plugin run [{1}] exited with {2}, expected 1 and exactly this path in the error' -f $Shell, $special, $result.ExitCode)
    }
    Pass 'a path with a space, & and % reaches the app unchanged'
}

function Invoke-Uninstall {
    $uninstaller = Join-Path $InstallDir 'uninstall.exe'
    if (-not (Test-Path -LiteralPath $uninstaller -PathType Leaf)) {
        Fail "uninstall: $uninstaller is missing"
    }
    # The NSIS uninstaller copies itself to the temp directory, starts that copy and exits at once, so neither its exit
    # code nor waiting for it says whether the uninstall is done. Only print the exit code and poll the install
    # directory below
    $exit = Start-AndWait -FilePath $uninstaller -Arguments '/S' -TimeoutSeconds 300
    Write-Host "uninstall.exe /S returned $exit; waiting for the files to go"

    $watched = @('kabegame.exe', 'kabegame-cli.exe')
    $deadline = (Get-Date).AddMinutes(5)
    while ($true) {
        $left = @($watched | Where-Object { Test-Path -LiteralPath (Join-Path $InstallDir $_) })
        if ($left.Count -eq 0) {
            break
        }
        if ((Get-Date) -gt $deadline) {
            Fail ('uninstall: still in {0} after 5 minutes: {1}' -f $InstallDir, ($left -join ', '))
        }
        Start-Sleep -Seconds 2
    }
    Pass 'kabegame.exe and kabegame-cli.exe are gone'

    # The uninstaller is still finishing after the two exes are gone; wait a little longer to see whether the whole
    # directory goes too. Anything else left behind is only a warning, not a failure
    $deadline = (Get-Date).AddSeconds(60)
    while ((Test-Path -LiteralPath $InstallDir) -and (Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
    }
    if (-not (Test-Path -LiteralPath $InstallDir)) {
        Pass 'the install directory is gone'
        return
    }
    $rest = @(Get-ChildItem -LiteralPath $InstallDir -Recurse -Force -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
    if ($rest.Count -eq 0) {
        Write-Host "  note: $InstallDir is empty but still there"
    }
    else {
        Write-Host ('::warning::left in {0} after uninstall: {1}' -f $InstallDir, ($rest -join ', '))
    }
}

switch ($Action) {
    'install' { Invoke-Install }
    'check' { Invoke-Check }
    'uninstall' { Invoke-Uninstall }
}
# Exit with 0 explicitly: the pwsh / powershell step of the workflow ends with exit $LASTEXITCODE, which would be the exit
# code of the last native command in this script (commands exiting with 1 and 2 were run on purpose above)
exit 0
