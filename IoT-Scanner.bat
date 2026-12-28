@echo off
setlocal
title IoT Scanner
pushd "%~dp0"

set "MODE=auto"
if /i "%~1"=="--dev" set "MODE=dev"
if /i "%~1"=="--build" set "MODE=build"

if "%MODE%"=="auto" goto :check_release
goto :dev_or_build

:check_release
set "RELEASE_EXE="
if exist "iot-scanner.exe" set "RELEASE_EXE=iot-scanner.exe"
if not defined RELEASE_EXE if exist "iot-scanner-windows-x64.exe" set "RELEASE_EXE=iot-scanner-windows-x64.exe"
if not defined RELEASE_EXE if exist "bin\iot-scanner.exe" set "RELEASE_EXE=bin\iot-scanner.exe"
if not defined RELEASE_EXE if exist "bin\iot-scanner-windows-x64.exe" set "RELEASE_EXE=bin\iot-scanner-windows-x64.exe"
if not defined RELEASE_EXE if exist "bin\windows\iot-scanner.exe" set "RELEASE_EXE=bin\windows\iot-scanner.exe"
if not defined RELEASE_EXE if exist "bin\windows\iot-scanner-windows-x64.exe" set "RELEASE_EXE=bin\windows\iot-scanner-windows-x64.exe"
if not defined RELEASE_EXE if /i "%PROCESSOR_ARCHITECTURE%"=="ARM64" if exist "src-tauri\target\aarch64-pc-windows-msvc\release\iot-scanner.exe" set "RELEASE_EXE=src-tauri\target\aarch64-pc-windows-msvc\release\iot-scanner.exe"
if not defined RELEASE_EXE if exist "src-tauri\target\release\iot-scanner.exe" set "RELEASE_EXE=src-tauri\target\release\iot-scanner.exe"
if not defined RELEASE_EXE if exist "src-tauri\target\x86_64-pc-windows-msvc\release\iot-scanner.exe" set "RELEASE_EXE=src-tauri\target\x86_64-pc-windows-msvc\release\iot-scanner.exe"
if not defined RELEASE_EXE if exist "%LOCALAPPDATA%\iot-scanner\iot-scanner.exe" set "RELEASE_EXE=%LOCALAPPDATA%\iot-scanner\iot-scanner.exe"
if not defined RELEASE_EXE if exist "%ProgramFiles%\iot-scanner\iot-scanner.exe" set "RELEASE_EXE=%ProgramFiles%\iot-scanner\iot-scanner.exe"
if not defined RELEASE_EXE if exist "%ProgramFiles(x86)%\iot-scanner\iot-scanner.exe" set "RELEASE_EXE=%ProgramFiles(x86)%\iot-scanner\iot-scanner.exe"

if not defined RELEASE_EXE goto :dev_or_build

echo [IoT Scanner] Menjalankan aplikasi: %RELEASE_EXE%
start "" "%RELEASE_EXE%"
popd
exit /b 0

:dev_or_build
if exist "%USERPROFILE%\.cargo\bin" set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
if exist "%ProgramFiles%\nodejs" set "PATH=%ProgramFiles%\nodejs;%PATH%"
if exist "%LOCALAPPDATA%\Programs\nodejs" set "PATH=%LOCALAPPDATA%\Programs\nodejs;%PATH%"

where node >nul 2>&1
if errorlevel 1 goto :no_node

where npm >nul 2>&1
if errorlevel 1 goto :no_node

where cargo >nul 2>&1
if errorlevel 1 goto :no_cargo

set "NEED_NPM=0"
if not exist "node_modules\.bin\tauri.cmd" set "NEED_NPM=1"
if not exist "node_modules\.bin\vite.cmd" set "NEED_NPM=1"
if "%NEED_NPM%"=="1" goto :do_npm_install

call "node_modules\.bin\tauri.cmd" --version >nul 2>&1
if errorlevel 1 goto :do_npm_install

call "node_modules\.bin\vite.cmd" --version >nul 2>&1
if errorlevel 1 goto :do_npm_install
goto :npm_ready

:do_npm_install
echo [IoT Scanner] Menginstall / menyesuaikan dependensi Node.js untuk Windows...
call npm ci
if errorlevel 1 goto :npm_failed

call "node_modules\.bin\tauri.cmd" --version >nul 2>&1
if not errorlevel 1 goto :npm_ready

echo [IoT Scanner] Membersihkan cache node_modules lintas-OS dan install ulang...
rmdir /s /q node_modules 2>nul
call npm ci
if errorlevel 1 goto :npm_failed

:npm_ready
if "%MODE%"=="build" goto :do_build

echo [IoT Scanner] Menjalankan IoT Scanner...
call npm run tauri dev
if errorlevel 1 goto :run_failed
popd
exit /b 0

:do_build
echo [IoT Scanner] Membuild versi release IoT Scanner...
call npm run tauri build
if errorlevel 1 goto :run_failed
if exist "src-tauri\target\release\iot-scanner.exe" (
    echo [IoT Scanner] Menjalankan hasil build...
    start "" "src-tauri\target\release\iot-scanner.exe"
)
popd
exit /b 0

:no_node
echo.
echo [ERROR] Binary Windows "iot-scanner.exe" belum ada, dan Node.js tidak ditemukan.
echo.
echo Tanpa install Node.js/Rust (paling mudah):
echo   - Taruh file "iot-scanner.exe" di folder utama atau di "bin\iot-scanner.exe", ATAU
echo   - Install paket .msi / -setup.exe dari GitHub Releases.
echo.
echo Jika ingin build dari source:
echo   Install Node.js LTS dari https://nodejs.org
echo.
pause
popd
exit /b 1

:no_cargo
echo.
echo [ERROR] Binary Windows "iot-scanner.exe" belum ada, dan Rust/Cargo belum terinstall.
echo.
echo Tanpa install Rust (paling mudah):
echo   - Taruh file "iot-scanner.exe" di folder utama atau di "bin\iot-scanner.exe", ATAU
echo   - Install paket .msi / -setup.exe dari GitHub Releases.
echo   Setelah itu klik IoT-Scanner.bat lagi dan aplikasi akan langsung terbuka.
echo.
echo Jika ingin build dari source di Windows:
echo   1. Install Rust dari https://rustup.rs (atau: winget install Rustlang.Rustup)
echo   2. Pastikan Visual Studio C++ Build Tools sudah terinstall.
echo.
pause
popd
exit /b 1

:npm_failed
echo.
echo [ERROR] Gagal menjalankan "npm ci". Pastikan koneksi internet aktif.
echo.
pause
popd
exit /b 1

:run_failed
echo.
echo [ERROR] Aplikasi gagal dijalankan. Periksa pesan error di atas.
echo.
pause
popd
exit /b 1
