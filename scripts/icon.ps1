# Renders the app icon from its SVG sources and packs it into an ICO file.
#
# The SVGs are the source of truth:
#   assets/icon/mygearpanel.svg        the icon at 32 px and above
#   assets/icon/mygearpanel-small.svg  a simplified variant for 16, 20 and 24 px
#
# To change the icon: edit the SVGs, run this script, commit the SVGs
# together with the files it writes. Never edit the ICO or the PNG by hand.
#
# Writes:
#   assets/icon/mygearpanel.ico      every size Windows asks for (16 to 256 px),
#                                 embedded in omnigear-app.exe and used by the
#                                 Velopack installer
#   assets/icon/mygearpanel-256.png  the 256 px image shown in README.md
#
# Needs the resvg CLI: cargo install --locked resvg
#
# Usage (from PowerShell, in the repository):
#   .\scripts\icon.ps1
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

$Sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
# Up to this size the small variant is used.
$SmallMaxPx = 24

if (-not (Get-Command resvg -ErrorAction SilentlyContinue)) {
    [Console]::Error.WriteLine('resvg not found. Install it: cargo install --locked resvg')
    exit 2
}

$work = 'target/icon'
New-Item -ItemType Directory -Force $work | Out-Null

$images = foreach ($size in $Sizes) {
    $source = if ($size -le $SmallMaxPx) { 'assets/icon/mygearpanel-small.svg' } else { 'assets/icon/mygearpanel.svg' }
    $png = "$work/mygearpanel-$size.png"
    resvg --width $size --height $size $source $png
    if ($LASTEXITCODE -ne 0) { throw "resvg failed for $size px" }
    [pscustomobject]@{ Size = $size; Bytes = [IO.File]::ReadAllBytes((Resolve-Path $png)) }
}

# ICO layout (all values little endian): a 6-byte ICONDIR, one 16-byte
# ICONDIRENTRY per image, then the images. Every image is stored as a
# whole PNG file, which Windows reads since Vista.
#   ICONDIR       [0..2] reserved 0  [2..4] type 1 (icon)  [4..6] image count
#   ICONDIRENTRY  [0] width  [1] height (0 means 256)  [2] palette size 0
#                 [3] reserved 0  [4..6] color planes 1  [6..8] bits per pixel 32
#                 [8..12] image size in bytes  [12..16] offset of the image
$stream = [IO.MemoryStream]::new()
$writer = [IO.BinaryWriter]::new($stream)
$writer.Write([uint16]0)
$writer.Write([uint16]1)
$writer.Write([uint16]$images.Count)
$offset = 6 + 16 * $images.Count
foreach ($image in $images) {
    $side = if ($image.Size -ge 256) { 0 } else { $image.Size }
    $writer.Write([byte]$side)
    $writer.Write([byte]$side)
    $writer.Write([byte]0)
    $writer.Write([byte]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]32)
    $writer.Write([uint32]$image.Bytes.Length)
    $writer.Write([uint32]$offset)
    $offset += $image.Bytes.Length
}
foreach ($image in $images) {
    $writer.Write($image.Bytes)
}
$writer.Flush()
[IO.File]::WriteAllBytes((Join-Path $PWD 'assets/icon/mygearpanel.ico'), $stream.ToArray())
Copy-Item "$work/mygearpanel-256.png" 'assets/icon/mygearpanel-256.png'

Write-Host ('OK   assets/icon/mygearpanel.ico ({0:N0} bytes, {1} sizes), assets/icon/mygearpanel-256.png' -f
    $stream.Length, $images.Count) -ForegroundColor Green
