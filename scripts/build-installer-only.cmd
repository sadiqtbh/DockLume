@echo off
title Docklume - build installer
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0build-installer-only.ps1"
