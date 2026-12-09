$env:PATH = "$env:USERPROFILE\.cargo\bin;C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin;$env:PATH"

if (-not $env:LIBCLANG_PATH) {
    if (Test-Path "C:\Program Files\LLVM\bin\libclang.dll") {
        $env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin"
    } else {
        $pyClang = python -c "import clang.cindex, pathlib; print(pathlib.Path(clang.cindex.__file__).parent / 'native')" 2>$null
        if ($pyClang -and (Test-Path (Join-Path $pyClang "libclang.dll"))) {
            $env:LIBCLANG_PATH = $pyClang
        }
    }
}

Set-Location (Split-Path -Parent $PSScriptRoot)
npm run tauri dev
