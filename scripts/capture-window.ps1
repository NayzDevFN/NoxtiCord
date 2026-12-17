# Capture la fenetre principale de Discord (Phoenix) via PrintWindow,
# sans lui prendre le premier plan (fonctionne en arrière-plan, D3D inclus).
param([string]$Out = "$env:TEMP\noxticord-discord.png", [int]$TargetPid = 0)
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Win32Cap {
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hwnd);
    public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
$proc = Get-Process Discord -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 -and ($TargetPid -eq 0 -or $_.Id -eq $TargetPid) } | Select-Object -First 1
if (-not $proc) { Write-Output "fenetre Discord introuvable"; exit 1 }
$h = $proc.MainWindowHandle
$r = New-Object Win32Cap+RECT
[Win32Cap]::GetWindowRect($h, [ref]$r) | Out-Null
$w = $r.Right - $r.Left; $ht = $r.Bottom - $r.Top
if ($w -le 0 -or $ht -le 0) { Write-Output "dimensions invalides"; exit 1 }
$bmp = New-Object System.Drawing.Bitmap($w, $ht)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
# 2 = PW_RENDERFULLCONTENT (indispensable pour le rendu D3D/GPUI)
$ok = [Win32Cap]::PrintWindow($h, $hdc, 2)
$g.ReleaseHdc($hdc); $g.Dispose()
if (-not $ok) { Write-Output "PrintWindow a echoue"; $bmp.Dispose(); exit 1 }
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Output "capture fenetre: $Out (${w}x${ht}) pid=$($proc.Id)"
