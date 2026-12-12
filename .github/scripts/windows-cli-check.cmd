@echo off
rem Command-line check of the Windows installer, cmd version; called by .github/workflows/build-windows.yml.
rem PowerShell 7 and Windows PowerShell 5 use windows-cli-check.ps1 in the same directory, whose header lists the
rem checks and the reasons for them; this file checks the same things.
rem
rem Usage: windows-cli-check.cmd INSTALL_DIR WORK_DIR VERSION
rem   INSTALL_DIR  already installed by windows-cli-check.ps1 -Action install
rem   WORK_DIR     scratch directory for the output files, emptied first
rem   VERSION      [workspace.package] version in the root Cargo.toml
rem
rem Read-only: only --version, a missing subcommand and a missing .kgpg are used, and all of them stop before
rem touching the data directory.
rem The error text is Chinese and its encoding differs between terminals, so whole messages are never compared;
rem only the path part and the exit code are.
rem
rem Constraints on how this is written:
rem   - cmd does not stop when a command fails, so every check ends with its own exit /b 1.
rem   - Percent signs are doubled in a batch file. REM lines are percent-expanded too, so no comment here uses one.
rem   - Text echoed inside a parenthesized block has no closing parenthesis and no redirection characters, or the
rem     block would end early.
rem   - .gitattributes checks this file out with CRLF. Keep it ASCII-only.
setlocal EnableExtensions EnableDelayedExpansion

if "%~3"=="" (
  echo ::error::usage: windows-cli-check.cmd INSTALL_DIR WORK_DIR VERSION
  exit /b 2
)
set "INSTALL_DIR=%~1"
set "WORK=%~2"
set "VERSION=%~3"
set "CLI=%INSTALL_DIR%\kabegame-cli.exe"
set "APP=%INSTALL_DIR%\kabegame.exe"
set "EXPECTED=kabegame-cli %VERSION%"

if not exist "%CLI%" (
  echo ::error::cmd: !CLI! does not exist
  exit /b 1
)
if exist "%WORK%" rmdir /s /q "%WORK%"
mkdir "%WORK%"
if errorlevel 1 (
  echo ::error::cmd: cannot create !WORK!
  exit /b 1
)
ver

rem Waiting for the command: cmd hands the file handle straight to the child, so if the wrapper did not wait for the
rem app, the file would still be empty here
"%CLI%" --version > "%WORK%\cli-version.txt"
set "CODE=%ERRORLEVEL%"
set "LINE="
for /f "usebackq delims=" %%L in ("%WORK%\cli-version.txt") do if not defined LINE set "LINE=%%L"
if not "!CODE!"=="0" (
  echo ::error::cmd: kabegame-cli --version to a file exited with !CODE!, expected 0
  exit /b 1
)
if not "!LINE!"=="!EXPECTED!" (
  echo ::error::cmd: kabegame-cli --version to a file wrote [!LINE!], expected [!EXPECTED!]
  exit /b 1
)
echo   ok: kabegame-cli --version to a file

rem The app directly, without the wrapper. In a batch file cmd waits for a GUI program to finish; at an interactive
rem prompt it does not
"%APP%" --cli --version > "%WORK%\app-version.txt"
set "CODE=%ERRORLEVEL%"
set "LINE="
for /f "usebackq delims=" %%L in ("%WORK%\app-version.txt") do if not defined LINE set "LINE=%%L"
if not "!CODE!"=="0" (
  echo ::error::cmd: kabegame.exe --cli --version to a file exited with !CODE!, expected 0
  exit /b 1
)
if not "!LINE!"=="!EXPECTED!" (
  echo ::error::cmd: kabegame.exe --cli --version to a file wrote [!LINE!], expected [!EXPECTED!]
  exit /b 1
)
echo   ok: kabegame.exe --cli --version to a file

rem Pipe
"%CLI%" --version | findstr /L /B /C:"%EXPECTED%" > nul
if errorlevel 1 (
  echo ::error::cmd: findstr did not see [!EXPECTED!] in the piped output of kabegame-cli --version
  exit /b 1
)
echo   ok: kabegame-cli --version piped into findstr

rem Exit code: 2 for wrong arguments
"%CLI%" > "%WORK%\no-command.out" 2> "%WORK%\no-command.err"
set "CODE=%ERRORLEVEL%"
if not "!CODE!"=="2" (
  echo ::error::cmd: kabegame-cli without a subcommand exited with !CODE!, expected 2
  type "%WORK%\no-command.err"
  exit /b 1
)
echo   ok: kabegame-cli without a subcommand exits with 2

rem Exit code: 1 for a failed command. The error reads MESSAGE: PATH with a Chinese message, so compare only what
rem follows the first colon and space
set "MISSING=%WORK%\missing.kgpg"
"%CLI%" plugin run "%WORK%\missing.kgpg" > nul 2> "%WORK%\missing.err"
set "CODE=%ERRORLEVEL%"
set "FOUND="
for /f "usebackq delims=" %%L in ("%WORK%\missing.err") do (
  set "ERRLINE=%%L"
  if "!ERRLINE:*: =!"=="!MISSING!" set "FOUND=1"
)
if not "!CODE!"=="1" (
  echo ::error::cmd: kabegame-cli plugin run on a missing .kgpg exited with !CODE!, expected 1
  type "%WORK%\missing.err"
  exit /b 1
)
if not defined FOUND (
  echo ::error::cmd: the error of kabegame-cli plugin run does not end with [!MISSING!]
  type "%WORK%\missing.err"
  exit /b 1
)
echo   ok: kabegame-cli plugin run on a missing .kgpg exits with 1

rem Special characters: a space, an ampersand and a percent sign, written the way a user would in a batch file; the
rem path in the error must equal the one passed in exactly
set "SPECIAL=%WORK%\a b&c%%d.kgpg"
"%CLI%" plugin run "%WORK%\a b&c%%d.kgpg" > nul 2> "%WORK%\special.err"
set "CODE=%ERRORLEVEL%"
set "FOUND="
for /f "usebackq delims=" %%L in ("%WORK%\special.err") do (
  set "ERRLINE=%%L"
  if "!ERRLINE:*: =!"=="!SPECIAL!" set "FOUND=1"
)
if not "!CODE!"=="1" (
  echo ::error::cmd: kabegame-cli plugin run [!SPECIAL!] exited with !CODE!, expected 1
  type "%WORK%\special.err"
  exit /b 1
)
if not defined FOUND (
  echo ::error::cmd: the error of kabegame-cli plugin run does not end with exactly [!SPECIAL!]
  type "%WORK%\special.err"
  exit /b 1
)
echo   ok: a path with a space, an ampersand and a percent sign reaches the app unchanged

exit /b 0
