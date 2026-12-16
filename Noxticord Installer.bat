@echo off
:: NoxtiCord — ouvre l'interface graphique (Discord Phoenix)
:: Tout est dans noxtcord.exe : GUI + loader natif embarque, aucune dependance.
title NoxtiCord
if not exist "%~dp0noxtcord.exe" (
    echo noxtcord.exe introuvable dans %~dp0
    echo Telechargez-le depuis https://github.com/NayzDevFN/NoxtiCord
    pause
    exit /b 1
)
start "" "%~dp0noxtcord.exe"
