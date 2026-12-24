@echo off
setlocal
rem Private comparison build. Keep these overrides local to this launch.
set "client=%~dp0target\pure-vulkan\osu-pure.exe"
if not exist "%client%" (
    echo Missing comparison build. See docs\LAZER-FIRST-RELEASE.md.
    exit /b 1
)
set "WGPU_BACKEND=vulkan"
set "OSU_EXPERIMENTAL_MOTION_EARLY_REDRAW=adaptive-wait"
set "OSU_EXPERIMENTAL_VULKAN_EXTRA_IMAGE=1"
set "OSU_EXPERIMENTAL_VULKAN_PREWARM=1"
set "OSU_EXPERIMENTAL_VULKAN_INLINE_MIPS=1"
if not defined OSU_RS_ASSETS if exist "%~dp0.assets\lazer\" set "OSU_RS_ASSETS=%~dp0.assets\lazer"
"%client%" %*
exit /b %errorlevel%
