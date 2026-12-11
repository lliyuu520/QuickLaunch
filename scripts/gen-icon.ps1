# Generates src-tauri/icons/* from the same rounded-"Q" mark the tray uses.
# Run once (or after changing the mark): powershell -File scripts/gen-icon.ps1
Add-Type -AssemblyName System.Drawing
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root "src-tauri/icons"
New-Item -ItemType Directory -Force -Path $out | Out-Null

function New-IconBitmap([int]$size) {
  $bmp = New-Object System.Drawing.Bitmap $size, $size
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
  $g.Clear([System.Drawing.Color]::Transparent)
  $s = [float]$size
  $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255,138,196,255)), ([float]($s * 0.13))
  $g.DrawEllipse($pen, $s * 0.12, $s * 0.12, $s * 0.76, $s * 0.76)
  $g.DrawLine($pen, $s * 0.55, $s * 0.55, $s * 0.82, $s * 0.82)
  $pen.Dispose()
  $g.Dispose()
  return $bmp
}

foreach ($size in 32, 128, 256, 512) {
  $bmp = New-IconBitmap $size
  $bmp.Save((Join-Path $out "$size`x$size.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  if ($size -eq 256) {
    $icon = [System.Drawing.Icon]::FromHandle($bmp.GetHicon())
    $fs = [System.IO.File]::Create((Join-Path $out "icon.ico"))
    $icon.Save($fs)
    $fs.Close()
  }
  $bmp.Dispose()
}
Write-Output "icons written to $out"
