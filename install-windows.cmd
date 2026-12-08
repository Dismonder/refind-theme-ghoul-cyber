@echo off
rem Ghoul Cyber - double-click installer for Windows.
rem Builds the theme for this screen and installs it together with rEFInd.
rem Release archive: runs build_and_deploy_theme.exe next to this file (no Python needed).
rem Source checkout without that program: finds (or installs) Python 3 and runs
rem build_and_deploy_theme.py. Extra arguments are passed on, e.g.
rem   install-windows.cmd --theme night-city
rem   install-windows.cmd --remove-refind
rem The script folder is not entered: relative paths in the arguments keep
rem meaning what the caller typed.
setlocal

set "HERE=%~dp0"
if "%HERE:~0,2%"=="\\" (
    echo This folder is on a network share. Windows cannot install from there.
    echo Copy the unpacked folder to a local disk, then run this file again.
    goto :fail
)
if not exist "%~dp0themes\" goto :unpack
if exist "%~dp0build_and_deploy_theme.exe" goto :run_exe
if not exist "%~dp0build_and_deploy_theme.py" goto :unpack

call :find_python
if not defined PY (
    echo Python 3 is not installed on this PC.
    where winget >nul 2>nul || goto :no_python
    choice /c YN /m "Install Python 3.12 now with winget"
    if errorlevel 2 goto :no_python
    winget install --exact --id Python.Python.3.12 --scope user
    call :find_python
)
if not defined PY goto :no_python

rem one plain line: %* inside a ( ) block would break on a ")" in an argument
%PY% "%~dp0build_and_deploy_theme.py" --install %*
goto :ran

:run_exe
rem same, for the program of the release archive
"%~dp0build_and_deploy_theme.exe" --install %*

:ran
set "CODE=%ERRORLEVEL%"
echo.
if not "%CODE%"=="0" echo Something went wrong - read the message above. Nothing is changed unless it says so.
goto :end

:unpack
echo The installer files are missing next to this file.
echo Unpack the whole ZIP first (right-click it, Extract All), then run this file
echo from the unpacked folder.
:fail
set "CODE=1"
goto :end

:no_python
echo.
echo Install Python 3 from https://www.python.org/downloads/ (tick "Add python.exe to PATH"),
echo then double-click this file again.
set "CODE=1"

:end
rem keep the window open only when Explorer started this file (a double-click)
call :is_double_click && pause
exit /b %CODE%

:find_python
rem A candidate counts only after it really runs and is Python 3.9 or newer
set "PY="
for %%L in ("%LOCALAPPDATA%\Programs\Python\Launcher\py.exe" "%SystemRoot%\py.exe") do (
    if not defined PY if exist "%%~L" "%%~L" -3 -c "import sys; sys.exit(sys.version_info < (3, 9))" >nul 2>nul && set "PY="%%~L" -3"
)
if not defined PY (
    py -3 -c "import sys; sys.exit(sys.version_info < (3, 9))" >nul 2>nul && set "PY=py -3"
)
if not defined PY (
    rem "python" may be the Microsoft Store placeholder, so make sure it really runs
    python -c "import sys; sys.exit(sys.version_info < (3, 9))" >nul 2>nul && set "PY=python"
)
if not defined PY (
    rem just installed by winget: this window does not have the new PATH yet
    for /d %%D in ("%LOCALAPPDATA%\Programs\Python\Python3*") do (
        if not defined PY if exist "%%~D\python.exe" "%%~D\python.exe" -c "import sys; sys.exit(sys.version_info < (3, 9))" >nul 2>nul && set "PY="%%~D\python.exe""
    )
)
exit /b 0

:is_double_click
rem Explorer runs exactly:  cmd.exe /c ""C:\full path\install-windows.cmd" "
rem (note the trailing quote-space-quote). PowerShell, "cmd /c file args" and a
rem plain cmd prompt never produce that shape, so they do not pause.
setlocal EnableDelayedExpansion
set Q="
set "LINE=!cmdcmdline!"
set "AFTER=!LINE:*/c =!"
if not "!AFTER:~0,2!"=="!Q!!Q!" exit /b 1
if not "!LINE:~-3!"=="!Q! !Q!" exit /b 1
exit /b 0
