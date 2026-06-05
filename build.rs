fn main() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rustc-link-lib=bcrypt");
        println!("cargo:rustc-link-lib=strmiids");
        println!("cargo:rustc-link-lib=ole32");
        println!("cargo:rustc-link-lib=mfuuid");
        println!("cargo:rustc-link-lib=user32");
        println!("cargo:rustc-link-lib=secur32");
        println!("cargo:rustc-link-lib=crypt32");
        println!("cargo:rustc-link-lib=ncrypt");
    }

    #[cfg(target_os = "android")]
    {
        println!("cargo:warning=android cfg hit, adding system libs");
        // 系统库 — 运行时动态链接
        println!("cargo:rustc-link-lib=dylib=mediandk");
        println!("cargo:rustc-link-lib=dylib=android");
        println!("cargo:rustc-link-lib=dylib=log");
        // cdylib 兜底：直接传 linker flag，防止被覆盖
        println!("cargo:rustc-cdylib-link-arg=-lmediandk");
        println!("cargo:rustc-cdylib-link-arg=-landroid");
        println!("cargo:rustc-cdylib-link-arg=-llog");
    }
}
