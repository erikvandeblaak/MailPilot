# Generates the MailPilot icon (reproducible, no external tools):
#   packaging\windows\mailpilot.ico          (16, 24, 32, 48, 64, 128, 256 px; PNG-compressed ICO)
#   packaging\linux\mailpilot.png            (256 px)
#   packaging\windows\installer-sidebar.bmp  (164x314, NSIS welcome/finish image)
# Design: midnight rounded square, cyan envelope, emerald check mark ("approved by you").
#   pwsh scripts/windows/make-icon.ps1
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)

function New-IconBitmap([int]$size) {
    $bmp = [Drawing.Bitmap]::new($size, $size, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.Clear([Drawing.Color]::Transparent)
    $s = $size / 256.0
    # Rounded background.
    $r = 56 * $s
    $path = [Drawing.Drawing2D.GraphicsPath]::new()
    $d = 2 * $r
    $w = $size - 1
    $path.AddArc(0, 0, $d, $d, 180, 90); $path.AddArc($w - $d, 0, $d, $d, 270, 90)
    $path.AddArc($w - $d, $w - $d, $d, $d, 0, 90); $path.AddArc(0, $w - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    $bg = [Drawing.Drawing2D.LinearGradientBrush]::new([Drawing.PointF]::new(0, 0), [Drawing.PointF]::new(0, $size), [Drawing.Color]::FromArgb(255, 22, 28, 40), [Drawing.Color]::FromArgb(255, 14, 18, 26))
    $g.FillPath($bg, $path)
    # Envelope.
    $pen = [Drawing.Pen]::new([Drawing.Color]::FromArgb(255, 86, 204, 230), [Math]::Max(1.5, 14 * $s))
    $pen.LineJoin = 'Round'; $pen.StartCap = 'Round'; $pen.EndCap = 'Round'
    $x0 = 44 * $s; $y0 = 72 * $s; $x1 = 212 * $s; $y1 = 184 * $s
    $g.DrawRectangle($pen, $x0, $y0, $x1 - $x0, $y1 - $y0)
    $g.DrawLines($pen, [Drawing.PointF[]]@([Drawing.PointF]::new($x0, $y0), [Drawing.PointF]::new(128 * $s, 136 * $s), [Drawing.PointF]::new($x1, $y0)))
    # Emerald approval badge.
    $cx = 192 * $s; $cy = 188 * $s; $cr = 40 * $s
    $g.FillEllipse([Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(255, 14, 18, 26)), $cx - $cr - 6 * $s, $cy - $cr - 6 * $s, 2 * ($cr + 6 * $s), 2 * ($cr + 6 * $s))
    $g.FillEllipse([Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(255, 52, 211, 153)), $cx - $cr, $cy - $cr, 2 * $cr, 2 * $cr)
    $chk = [Drawing.Pen]::new([Drawing.Color]::FromArgb(255, 14, 18, 26), [Math]::Max(1.5, 11 * $s))
    $chk.StartCap = 'Round'; $chk.EndCap = 'Round'; $chk.LineJoin = 'Round'
    $g.DrawLines($chk, [Drawing.PointF[]]@([Drawing.PointF]::new($cx - 17 * $s, $cy + 1 * $s), [Drawing.PointF]::new($cx - 4 * $s, $cy + 14 * $s), [Drawing.PointF]::new($cx + 19 * $s, $cy - 13 * $s)))
    $g.Dispose()
    return $bmp
}

function Get-PngBytes([Drawing.Bitmap]$bmp) {
    $ms = [IO.MemoryStream]::new()
    $bmp.Save($ms, [Drawing.Imaging.ImageFormat]::Png)
    return $ms.ToArray()
}

$win = Join-Path $root 'packaging\windows'
$lin = Join-Path $root 'packaging\linux'
New-Item -ItemType Directory -Force $win, $lin | Out-Null

# ICO with PNG-compressed entries (supported since Windows Vista).
$sizes = 16, 24, 32, 48, 64, 128, 256
$images = [System.Collections.Generic.List[byte[]]]::new()
foreach ($sz in $sizes) { $images.Add([byte[]](Get-PngBytes (New-IconBitmap $sz))) }
$ms = [IO.MemoryStream]::new()
$bw = [IO.BinaryWriter]::new($ms)
$bw.Write([UInt16]0); $bw.Write([UInt16]1); $bw.Write([UInt16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $sz = $sizes[$i]; $len = $images[$i].Length
    $bw.Write([byte]($(if ($sz -ge 256) { 0 } else { $sz }))); $bw.Write([byte]($(if ($sz -ge 256) { 0 } else { $sz })))
    $bw.Write([byte]0); $bw.Write([byte]0); $bw.Write([UInt16]1); $bw.Write([UInt16]32)
    $bw.Write([UInt32]$len); $bw.Write([UInt32]$offset)
    $offset += $len
}
foreach ($img in $images) { $bw.Write($img) }
$bw.Flush()
[IO.File]::WriteAllBytes((Join-Path $win 'mailpilot.ico'), $ms.ToArray())
[IO.File]::WriteAllBytes((Join-Path $lin 'mailpilot.png'), (Get-PngBytes (New-IconBitmap 256)))

# NSIS sidebar (164x314, 24-bit BMP).
$side = [Drawing.Bitmap]::new(164, 314, [Drawing.Imaging.PixelFormat]::Format24bppRgb)
$g = [Drawing.Graphics]::FromImage($side)
$g.SmoothingMode = 'AntiAlias'; $g.TextRenderingHint = 'AntiAliasGridFit'
$g.FillRectangle([Drawing.Drawing2D.LinearGradientBrush]::new([Drawing.PointF]::new(0, 0), [Drawing.PointF]::new(0, 314), [Drawing.Color]::FromArgb(22, 28, 40), [Drawing.Color]::FromArgb(14, 18, 26)), 0, 0, 164, 314)
$icon = New-IconBitmap 96
$g.DrawImage($icon, 34, 48, 96, 96)
$f1 = [Drawing.Font]::new('Segoe UI Semibold', 15)
$f2 = [Drawing.Font]::new('Segoe UI', 8.5)
$fmt = [Drawing.StringFormat]::new(); $fmt.Alignment = 'Center'
$g.DrawString('MAILPILOT', $f1, [Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(86, 204, 230)), [Drawing.RectangleF]::new(0, 160, 164, 30), $fmt)
$g.DrawString("Uw inbox.`nUw gesprek.", $f2, [Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(214, 222, 235)), [Drawing.RectangleF]::new(0, 196, 164, 40), $fmt)
$g.DrawString('Erik van de Blaak', $f2, [Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(120, 134, 158)), [Drawing.RectangleF]::new(0, 284, 164, 20), $fmt)
$g.Dispose()
$side.Save((Join-Path $win 'installer-sidebar.bmp'), [Drawing.Imaging.ImageFormat]::Bmp)

Get-ChildItem $win, $lin | Format-Table Name, Length
