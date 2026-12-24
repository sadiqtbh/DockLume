@echo off
title Docklume - release build and install
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0release-all.ps1" -Install %*
