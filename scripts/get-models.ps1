# Download what the reading tools need, pinned and checked by SHA-256. Not committed to git.
#   vendor/onnxruntime             ONNX Runtime 1.31.1, CPU (Microsoft)
#   vendor/models/pix2text-mfr-1.5 equation to LaTeX (breezedeus, MIT)
#   vendor/tesseract/tessdata      English data for Tesseract (tesseract-ocr, Apache 2.0)
# See docs/spikes/s7-equations.md. The Tesseract program itself is left out: docs/spikes/s6-ocr.md.
$ErrorActionPreference = "Stop"
$vendor = Join-Path $PSScriptRoot "..\vendor"

function Get-Checked($url, $file, $sha256) {
    if ((Test-Path $file) -and (Get-FileHash $file -Algorithm SHA256).Hash -eq $sha256) { return }
    $part = "$file.part"
    Invoke-WebRequest $url -OutFile $part -UseBasicParsing
    $got = (Get-FileHash $part -Algorithm SHA256).Hash
    if ($got -ne $sha256) {
        Remove-Item $part
        throw "Wrong SHA-256 for ${url}: $got"
    }
    Move-Item $part $file -Force
}

$runtime = Join-Path $vendor "onnxruntime"
New-Item -ItemType Directory -Force $runtime | Out-Null
$zip = Join-Path $env:TEMP "onnxruntime-win-x64-1.31.1.zip"
Get-Checked "https://github.com/microsoft/onnxruntime/releases/download/v1.31.1/onnxruntime-win-x64-1.31.1.zip" $zip `
    "5869e26bb25314375f2d5ef1877e3ea06b1543d6c710e6e4a1ec2f7177ab4b2c"
$top = "onnxruntime-win-x64-1.31.1"
tar -xf $zip -C $runtime --strip-components 1 "$top/LICENSE" "$top/ThirdPartyNotices.txt"
if ($LASTEXITCODE) { throw "Could not unpack $zip" }
tar -xf $zip -C $runtime --strip-components 2 "$top/lib/onnxruntime.dll"
if ($LASTEXITCODE) { throw "Could not unpack $zip" }

$model = Join-Path $vendor "models\pix2text-mfr-1.5"
New-Item -ItemType Directory -Force $model | Out-Null
$from = "https://huggingface.co/breezedeus/pix2text-mfr-1.5/resolve/1cef9f0bdcd6a4c63df7de1311fb0894593340cc"
$files = @{
    "encoder_model.onnx"       = "080a3f660f08bc9ebcacdd96e34be6b6400f8c7e62d7cd0dd8251badc37f610b"
    "decoder_model.onnx"       = "917deb98e91a0453c5f234f58a0f32f9fb037de8527c7eb4ed394daf9e692f2a"
    "tokenizer.json"           = "4ffbeb2143e6a38324bb6111b7a8109530d38a076a8439aa5777535f0a32758a"
    "generation_config.json"   = "7363c031c6142d35a276815b0e285cc289dfb9f51d0b7c63de8f3ed65cc8d8ad"
    "preprocessor_config.json" = "36a945a7cc645688b9ef64dabae16979cf5f7c1c448569cc306694edc0598b9b"
    "README.md"                = "7ae7136c49c64378ff09a86b750ef9c2007ad8e91e148be391e3480bfd9dce97"
}
foreach ($name in $files.Keys) {
    Get-Checked "$from/$name" (Join-Path $model $name) $files[$name]
}

$tessdata = Join-Path $vendor "tesseract\tessdata"
New-Item -ItemType Directory -Force $tessdata | Out-Null
# The commit of tag 4.1.0.
Get-Checked "https://github.com/tesseract-ocr/tessdata_fast/raw/65727574dfcd264acbb0c3e07860e4e9e9b22185/eng.traineddata" `
    (Join-Path $tessdata "eng.traineddata") "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2"
Write-Host "ONNX Runtime, the equation model and Tesseract's English data are in $vendor"
# The program reads a converted decoder, not decoder_model.onnx itself.
$converted = @{
    "decoder_cross.onnx" = "345ed6e18ce63b7e398fae64216bb7f2682471ff99baac30bbeb4043047f192e"
    "decoder_step.onnx"  = "ecbf181d856dd9c439cab4ac367617267a88ad5b2c54fe14e25605922024bd6b"
}
$wrong = $converted.Keys | Where-Object {
    $file = Join-Path $model $_
    -not (Test-Path $file) -or (Get-FileHash $file -Algorithm SHA256).Hash -ne $converted[$_]
}
if ($wrong) {
    Write-Warning "Missing or not as recorded: $($wrong -join ', '). Make decoder_cross.onnx and decoder_step.onnx with scripts/add-decoder-cache.py (docs/adr/0018-equation-model-and-runtime.md)"
}
