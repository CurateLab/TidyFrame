@echo off
rem Builds TidyFrame (release) and then the installer. The window stays open.
setlocal
cd /d "%~dp0.."
set "LLVM=D:\workspace\tools\llvm-mingw\llvm-mingw-20261202-ucrt-x86_64\bin"
if exist "%LLVM%" set "PATH=%LLVM%;%PATH%"
set "TC="
rustup toolchain list | findstr /c:"gnullvm" >nul && set "TC=+stable-x86_64-pc-windows-gnullvm"
rem No local folder names in the program
set "RUSTFLAGS=--remap-path-prefix=%USERPROFILE%=user --remap-path-prefix=%CD%=tidyframe"
cargo %TC% build --release || goto :fail
powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch_model.ps1 || goto :fail
python packaging\make_graphics.py || goto :fail
set "ISCC=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe"
if not exist "%ISCC%" set "ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
findstr /m /i /c:"%USERNAME%" target\release\tidyframe.exe >nul && (echo The user name is in the program.& goto :fail)
"%ISCC%" packaging\tidyframe.iss || goto :fail
echo.
echo Done: dist\TidyFrame-Setup-*.exe
pause
exit /b 0
:fail
echo.
echo ERROR while building.
pause
exit /b 1
