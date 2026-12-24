@echo off
setlocal
rem Private comparison on the Ryzen 5 5600X. Pin only Pure's window thread.
set "OSU_EXPERIMENTAL_WINDOW_CPU=8"
"%~dp0play-pure-vulkan.cmd" %*
