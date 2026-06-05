fn main() {
    // Windows / Android vcpkg 构建需要显式链接 FFmpeg 依赖的系统库。
    // Linux / macOS / iOS 由 ffmpeg-sys-next 的 pkg-config 自动处理。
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

    #[cfg(target_os = "android")]
    {
        // vcpkg arm64-android 的 FFmpeg 启用 mediacodec，依赖这些系统库
        println!("cargo:rustc-link-lib=mediandk");  // AMediaFormat_* (mediacodec)
        println!("cargo:rustc-link-lib=android");   // Android native API
        println!("cargo:rustc-link-lib=log");       // __android_log_print
        println!("cargo:rustc-link-lib=OpenSLES");  // opensles 音频（如果启用）
    }
}
