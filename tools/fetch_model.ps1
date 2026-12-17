# Fetches everything needed for subject detection into models\ and verifies the SHA-256:
#   yolox_s.onnx      YOLOX-S detection model (Megvii, Apache-2.0)
#   onnxruntime.dll   ONNX Runtime 1.24.4 with DirectML (Microsoft, MIT) + license texts
#   DirectML.dll      DirectML 1.15.4 for the GPU (Microsoft, redistributable) + license texts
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

# ONNX Runtime with DirectML (GPU, falls back to CPU) and DirectML itself, both from nuget.org.
# 1.24.4 is the newest ONNX Runtime release that ships DirectML.
function Get-FromNupkg($id, $ver, $sha, $files) {
    $want = $files.GetEnumerator() | Where-Object { -not ((Test-Path $_.Value[0]) -and ((Get-FileHash $_.Value[0] -Algorithm SHA256).Hash -eq $_.Value[1])) }
    if (-not $want) { Write-Host "Present: $id"; return }
    $zip = Join-Path $dir "$id.zip"
    Get-Checked "https://api.nuget.org/v3-flatcontainer/$id/$ver/$id.$ver.nupkg" $zip $sha
    $tmp = Join-Path $dir "$id-tmp"
    Expand-Archive -Force $zip $tmp
    foreach ($f in $files.GetEnumerator()) {
        Copy-Item -Force (Join-Path $tmp $f.Key) $f.Value[0]
        if ($f.Value[1] -and (Get-FileHash $f.Value[0] -Algorithm SHA256).Hash -ne $f.Value[1]) { throw "SHA-256 mismatch for $($f.Value[0])" }
    }
    Remove-Item -Recurse -Force $tmp, $zip
}

Get-FromNupkg 'microsoft.ml.onnxruntime.directml' '1.24.4' '57E9F11B73437BEF7A309496135D4C1F96B1A8E9DDBA60013FA27BFC1D788681' @{
    'runtimes\win-x64\native\onnxruntime.dll' = @((Join-Path $dir 'onnxruntime.dll'), 'E7EEDEC6A6F26DC39DC948276A75EF6D2BEE3FFF944D874CEED0BBD3B97BFF40')
    'LICENSE' = @((Join-Path $dir 'onnxruntime-LICENSE.txt'), $null)
    'ThirdPartyNotices.txt' = @((Join-Path $dir 'onnxruntime-ThirdPartyNotices.txt'), $null)
}
Get-FromNupkg 'microsoft.ai.directml' '1.15.4' '4E7CB7DDCE8CF837A7A75DC029209B520CA0101470FCDF275C1F49736A3615B9' @{
    'bin\x64-win\DirectML.dll' = @((Join-Path $dir 'DirectML.dll'), '9C9E6D822561C6C41B90E6994B3E8857CF1D66DBFB1E0C4C799C7C89B4E92DA1')
    'LICENSE.txt' = @((Join-Path $dir 'DirectML-LICENSE.txt'), $null)
    'ThirdPartyNotices.txt' = @((Join-Path $dir 'DirectML-ThirdPartyNotices.txt'), $null)
}
Write-Host "Done: $dir"
