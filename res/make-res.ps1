# Builds feather.res (icon, manifest, and the publisher and version that Windows shows) by hand, so no resource compiler is needed.
# Run it again after changing the version in Cargo.toml.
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
# Version details: each block is its length, the length of its value, whether that is text, its name, the value, and the blocks inside.
function Get-Block([string]$name,[byte[]]$value,[int]$count,[int]$text,[object[]]$inside){
  $m=New-Object IO.MemoryStream; $x=New-Object IO.BinaryWriter $m; $x.Write([uint16]0);$x.Write([uint16]$count);$x.Write([uint16]$text);$x.Write([Text.Encoding]::Unicode.GetBytes("$name`0")); while($m.Length % 4){$x.Write([byte]0)}
  if($value){$x.Write($value)}; foreach($i in $inside){ while($m.Length % 4){$x.Write([byte]0)}; $x.Write([byte[]]$i) }; $m.Position=0; $x.Write([uint16]$m.Length); ,$m.ToArray()
}
$v=([regex]'(?m)^version = "(\d+)\.(\d+)\.(\d+)"').Match([IO.File]::ReadAllText("$here\..\Cargo.toml")); $n=1..3|%{[int]$v.Groups[$_].Value}; $ver=$n -join '.'
$fix=New-Object IO.MemoryStream; $f=New-Object IO.BinaryWriter $fix; $hi=($n[0] -shl 16) -bor $n[1]; $lo=$n[2] -shl 16
foreach($i in [BitConverter]::ToInt32([byte[]](0xBD,4,0xEF,0xFE),0),0x10000,$hi,$lo,$hi,$lo,0x3F,0,0x40004,1,0,0,0){ $f.Write([int]$i) }
$strings=[ordered]@{CompanyName='Bori3Design';FileDescription='Feather By Bori3Design';FileVersion=$ver;InternalName='feather';LegalCopyright='Copyright (c) 2026 Bori3Design. MIT License';ProductName='Feather By Bori3Design';ProductVersion=$ver}
$lines=@($strings.GetEnumerator()|%{ ,(Get-Block $_.Key ([Text.Encoding]::Unicode.GetBytes("$($_.Value)`0")) ($_.Value.Length+1) 1 @()) })
$table=Get-Block '040904B0' $null 0 1 $lines; $sfi=Get-Block 'StringFileInfo' $null 0 1 @(,$table); $tr=Get-Block 'Translation' ([byte[]](9,4,0xB0,4)) 4 0 @(); $vfi=Get-Block 'VarFileInfo' $null 0 1 @(,$tr)
Add-Res 16 1 (Get-Block 'VS_VERSION_INFO' $fix.ToArray() 52 0 @($sfi,$vfi))
[IO.File]::WriteAllBytes("$here\feather.res",$out.ToArray()); "wrote $($out.Length) bytes"
