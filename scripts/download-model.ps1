param(
    [ValidateSet("quran", "base")]
    [string]$Variant = "quran"
)

$modelsDir = Join-Path $env:APPDATA "com.ayahfloat.app\models"
New-Item -ItemType Directory -Force -Path $modelsDir | Out-Null

if ($Variant -eq "base") {
    $url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin"
    $filename = "ggml-base.bin"
} else {
    $url = "https://huggingface.co/usamaeltmsah/quran-whisper-base-ggml/resolve/main/ggml-quran-base-q8_0.bin"
    $filename = "ggml-quran-base-q8_0.bin"
}

$dest = Join-Path $modelsDir $filename
Write-Host "Downloading $filename to $dest ..."
Invoke-WebRequest -Uri $url -OutFile $dest
Write-Host "Done! Model saved at: $dest"
