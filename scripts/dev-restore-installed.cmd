@echo off
title Docklume - back to the installed version
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0dev-build-and-run.ps1" -Restore %*
