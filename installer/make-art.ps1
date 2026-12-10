# 설치 화면에 쓰는 그림(installer\welcome.bmp, installer\header.bmp)을 다시 만든다.
# 그림을 바꿀 때만 실행하면 된다. 사용법: powershell -ExecutionPolicy Bypass -File installer\make-art.ps1 [-Scale 2]
param([double]$Scale = 1)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot -Parent

function Rounded([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    $p
}

function Canvas([int]$w, [int]$h) {
    $bmp = New-Object System.Drawing.Bitmap ([int]($w * $Scale)), ([int]($h * $Scale)), ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.TextRenderingHint = 'AntiAlias'
    $g.InterpolationMode = 'HighQualityBicubic'
    $g.ScaleTransform($Scale, $Scale)
    $bmp, $g
}

function Fill($g, [string]$color, $path) {
    $b = New-Object System.Drawing.SolidBrush ([System.Drawing.ColorTranslator]::FromHtml($color))
    $g.FillPath($b, $path)
    $b.Dispose()
}

# ── 환영/완료 화면 왼쪽 그림 (164 × 314) ──
$bmp, $g = Canvas 164 314
$rect = New-Object System.Drawing.RectangleF 0, 0, 164, 314
$bg = New-Object System.Drawing.Drawing2D.LinearGradientBrush $rect,
    ([System.Drawing.ColorTranslator]::FromHtml('#2A7DEA')), ([System.Drawing.ColorTranslator]::FromHtml('#0F4DAE')), 90
# 가장자리가 안티에일리어싱으로 어둡게 섞이지 않도록 그림보다 1px 넓게 칠한다.
$g.FillRectangle($bg, -1, -1, 166, 316)

# 아이콘과 같은 3분할 모양
Fill $g '#FFFFFF' (Rounded 38 62 48 88 11)
Fill $g '#A9D0FF' (Rounded 92 62 34 41 9)
Fill $g '#F28C22' (Rounded 92 109 34 41 9)

# 이 그림은 모든 설치 언어(영어·한국어·중국어·일본어)에 같이 쓰이므로 글자는 영어로만 넣는다.
$center = New-Object System.Drawing.StringFormat
$center.Alignment = 'Center'
$title = New-Object System.Drawing.Font 'Segoe UI Semibold', 19, ([System.Drawing.FontStyle]::Regular), ([System.Drawing.GraphicsUnit]::Pixel)
$sub = New-Object System.Drawing.Font 'Segoe UI', 11.5, ([System.Drawing.FontStyle]::Regular), ([System.Drawing.GraphicsUnit]::Pixel)
$white = [System.Drawing.Brushes]::White
$soft = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(215, 255, 255, 255))
$g.DrawString('WindowSplit', $title, $white, (New-Object System.Drawing.RectangleF 0, 170, 164, 28), $center)
$g.DrawString("Every window in its place,`nin one move.", $sub, $soft, (New-Object System.Drawing.RectangleF 0, 201, 164, 40), $center)
$title.Dispose()
$sub.Dispose()
$soft.Dispose()
$bg.Dispose()
$g.Dispose()
$bmp.Save("$root\installer\welcome.bmp", [System.Drawing.Imaging.ImageFormat]::Bmp)
$bmp.Dispose()

# ── 나머지 화면 위쪽 그림 (150 × 57, 오른쪽 정렬) ──
$bmp, $g = Canvas 150 57
$g.Clear([System.Drawing.Color]::White)
$icon = [System.Drawing.Image]::FromFile("$root\assets\icon.png")
$g.DrawImage($icon, 104, 9, 39, 39)
$icon.Dispose()
$g.Dispose()
$bmp.Save("$root\installer\header.bmp", [System.Drawing.Imaging.ImageFormat]::Bmp)
$bmp.Dispose()
'welcome.bmp, header.bmp 생성 완료'
