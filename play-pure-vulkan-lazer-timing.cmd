@echo off
call "%~dp0play-pure-vulkan.cmd" --lazer-input-timing %*
exit /b %errorlevel%
