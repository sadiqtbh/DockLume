@echo off
title Docklume - release build
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0release-all.ps1" %*
