@echo off
title Docklume - build and run
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0dev-build-and-run.ps1" %*
