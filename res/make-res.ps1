# Builds feather.res (icon + manifest) by hand, so no resource compiler is needed.
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$out = New-Object IO.MemoryStream; $w = New-Object IO.BinaryWriter $out
function Add-Res([int]$type,[int]$id,[byte[]]$data){
  $w.Write([int]$data.Length); $w.Write([int]32)
  $w.Write([uint16]0xFFFF); $w.Write([uint16]$type); $w.Write([uint16]0xFFFF); $w.Write([uint16]$id)
  $w.Write([int]0); $w.Write([uint16]0x1030); $w.Write([uint16]0x409); $w.Write([int]0); $w.Write([int]0)
  $w.Write($data); while($out.Length % 4){ $w.Write([byte]0) }
}
Add-Type -AssemblyName System.Drawing
function Get-Dib([int]$n){
  $b = New-Object Drawing.Bitmap $n,$n; $g=[Drawing.Graphics]::FromImage($b); $g.SmoothingMode='AntiAlias'; $g.ScaleTransform($n/32,$n/32)
  $g.FillPolygon((New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(255,0,120,212))),[Drawing.PointF[]]@('2,6','12,6','15,9','30,9','30,27','2,27'|%{$p=$_ -split ',';New-Object Drawing.PointF $p[0],$p[1]}))
  $g.FillRectangle((New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(255,96,190,255))),2,12,28,15)
  $pen=New-Object Drawing.Pen ([Drawing.Color]::White),2; $g.DrawBezier($pen,9,25,12,18,17,15,24,14); $g.DrawBezier($pen,11,22,18,23,23,20,24,14); $g.Dispose()
  $m=New-Object IO.MemoryStream; $x=New-Object IO.BinaryWriter $m
  $x.Write([int]40);$x.Write([int]$n);$x.Write([int]($n*2));$x.Write([uint16]1);$x.Write([uint16]32);0..5|%{$x.Write([int]0)}
  for($y=$n-1;$y -ge 0;$y--){for($i=0;$i -lt $n;$i++){$x.Write([int]$b.GetPixel($i,$y).ToArgb())}}
  $x.Write((New-Object byte[] ([int]([Math]::Ceiling($n/32)*4)*$n))); ,$m.ToArray()
}
Add-Res 0 0 (New-Object byte[] 0); $out.Position=8; $w.Write([uint16]0xFFFF);$w.Write([uint16]0);$w.Write([uint16]0xFFFF);$w.Write([uint16]0);0..3|%{$w.Write([int]0)}; $out.Position=$out.Length
$dir=New-Object IO.MemoryStream; $d=New-Object IO.BinaryWriter $dir
$sizes=16,32,48; $d.Write([uint16]0);$d.Write([uint16]1);$d.Write([uint16]$sizes.Count); $id=1
foreach($s in $sizes){ $data=Get-Dib $s; Add-Res 3 $id $data; $d.Write([byte]$s);$d.Write([byte]$s);$d.Write([uint16]0);$d.Write([uint16]1);$d.Write([uint16]32);$d.Write([int]$data.Length);$d.Write([uint16]$id); $id++ }
Add-Res 14 1 $dir.ToArray()
Add-Res 24 1 ([IO.File]::ReadAllBytes("$here\app.manifest"))
[IO.File]::WriteAllBytes("$here\feather.res",$out.ToArray()); "wrote $($out.Length) bytes"
