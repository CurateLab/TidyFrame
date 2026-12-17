# Fetches everything needed for subject detection into models\ and verifies the SHA-256:
#   yolox_s.onnx      YOLOX-S detection model (Megvii, Apache-2.0)
#   onnxruntime.dll   ONNX Runtime 1.32.0 CPU (Microsoft, MIT) + license texts
# None of this is in Git; the installer bundles it. Usage: powershell -File tools\fetch_model.ps1
$ErrorActionPreference = 'Stop'
$dir = Join-Path $PSScriptRoot '..\models'
New-Item -ItemType Directory -Force $dir | Out-Null

function Get-Checked($url, $file, $sha) {
    if ((Test-Path $file) -and ((Get-FileHash $file -Algorithm SHA256).Hash -eq $sha)) {
        Write-Host "Present: $file"
        return
    }
    $tmp = "$file.part"
    Write-Host "Downloading $url"
    Invoke-WebRequest -Uri $url -OutFile $tmp -UseBasicParsing
    $got = (Get-FileHash $tmp -Algorithm SHA256).Hash
    if ($got -ne $sha) {
        Remove-Item $tmp
        throw "SHA-256 mismatch for $url : $got"
    }
    Move-Item -Force $tmp $file
}

Get-Checked 'https://github.com/Megvii-BaseDetection/YOLOX/releases/download/0.1.1rc0/yolox_s.onnx' `
    (Join-Path $dir 'yolox_s.onnx') 'C5C2D13E59AE883E6AF3B45DAEA64AF4833A4951C92D116EC270D9DDBE998063'

$dll = Join-Path $dir 'onnxruntime.dll'
$dllSha = '348C3D29D6995EEE37E3451825EADDB7EA7400BE3AFDA6CA2286B12BC775F042'
if (-not ((Test-Path $dll) -and ((Get-FileHash $dll -Algorithm SHA256).Hash -eq $dllSha))) {
    $zip = Join-Path $dir 'onnxruntime.zip'
    Get-Checked 'https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-win-x64-1.32.0.zip' `
        $zip 'AAA1D04FCF86BD31E84B90BC0CBDE80E632BD0720DCC5D8BA05C4FE45C09D127'
    $tmp = Join-Path $dir 'ort-tmp'
    Expand-Archive -Force $zip $tmp
    $src = Join-Path $tmp 'onnxruntime-win-x64-1.32.0'
    Copy-Item -Force (Join-Path $src 'lib\onnxruntime.dll') $dll
    Copy-Item -Force (Join-Path $src 'LICENSE') (Join-Path $dir 'onnxruntime-LICENSE.txt')
    Copy-Item -Force (Join-Path $src 'ThirdPartyNotices.txt') (Join-Path $dir 'onnxruntime-ThirdPartyNotices.txt')
    Remove-Item -Recurse -Force $tmp, $zip
    if ((Get-FileHash $dll -Algorithm SHA256).Hash -ne $dllSha) { throw "SHA-256 mismatch for onnxruntime.dll" }
}
Write-Host "Done: $dir"
