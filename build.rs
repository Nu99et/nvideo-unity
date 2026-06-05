fn main() {
    // Windows vcpkg static-md 构建需要显式链接 FFmpeg 依赖的系统库。
    // 非 Windows 平台由 ffmpeg-sys-next 的 pkg-config 自动处理，无需手加。
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rustc-link-lib=bcrypt");    // AVIO buffer 分配
        println!("cargo:rustc-link-lib=strmiids");  // IID_ICodecAPI GUID
        println!("cargo:rustc-link-lib=ole32");     // CoInitializeEx / CoTaskMemFree
        println!("cargo:rustc-link-lib=mfuuid");    // IMFMediaEventGenerator / IMFTransform GUID
        println!("cargo:rustc-link-lib=user32");    // GetDesktopWindow (hwcontext_dxva2)
        println!("cargo:rustc-link-lib=secur32");   // Schannel TLS
        println!("cargo:rustc-link-lib=crypt32");   // Cert / Crypt API
        println!("cargo:rustc-link-lib=ncrypt");    // NCrypt key API
    }
}
