$target = "x86_64-pc-windows-msvc"
$build_prof = "RELEASE"

# ── 设置 FFmpeg (vcpkg static-md) ──
$env:FFMPEG_DIR = "$env:VCPKG_ROOT\installed\x64-windows-static-md"

# ── 构建 ──
cargo clean
if ($build_prof.Equals("RELEASE")) {
    cargo build --target $target --release
}
else {
    cargo build --target $target
}

# ── 部署到 Unity ──
$dst = "C:/Documents/Projects/Unity/NVideo.Unity/Assets/NVideo.Unity/libs/Windows/x86_64/"
Remove-Item "$dst/../../" -Recurse -Force | Out-Null
New-Item -ItemType Directory -Path $dst -Force | Out-Null

Write-Host "Deploying to $dst ..."
if ($build_prof.Equals("RELEASE")) {
    Copy-Item target/$target/release/nvideo_unity.dll $dst -Force
    Remove-Item $dst/nvideo_unity.pdb -Force -ErrorAction SilentlyContinue
}
else {
    Copy-Item target/$target/debug/nvideo_unity.dll $dst -Force
    Copy-Item target/$target/debug/nvideo_unity.pdb $dst -Force -ErrorAction SilentlyContinue
}

Write-Host "Done. " -ForegroundColor Green
