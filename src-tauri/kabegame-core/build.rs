fn main() {
    use std::env;

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let platform = match target_os.as_str() {
        "macos" => "macos",
        "windows" => "windows",
        "android" => "android",
        _ => "linux",
    };
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let arch = match target_arch.as_str() {
        "aarch64" => "arm64",
        _ => "x86_64",
    };
    println!("cargo:rerun-if-changed=../../bin/{platform}/{arch}/FFmpeg-build/install/lib");

    // Windows 的 libav* 是 DLL（Unix 那边是静态库、直接链进 exe，不需要这一步）。Windows 加载
    // DLL 只看 exe 同目录、system32 与 PATH，而 target/<profile> 里裸跑的 exe 旁边一个都没有，
    // 于是启动即 0xC0000135 STATUS_DLL_NOT_FOUND。照 cef-dll-sys 对 CEF runtime 的做法，在这里
    // 把它们拷到 exe 旁边。
    //
    // 开发机上这个缺口看不出来：那儿的 PATH 往往有装过的 Kabegame 安装目录，里面正好有同名
    // DLL——于是跑的是安装版那份而不是刚编出来的。干净机器（含 CI）上才会暴露。
    if target_os == "windows" {
        copy_windows_ffmpeg_dlls(platform, arch);
    }

    // Build-time injection:
    // - KABEGAME_DATA=dev | prod
    // Mode (standard / android / web) is now expressed entirely via Cargo features
    // on the consumer crate (kabegame). Core only sees feature flags like `wpe`.
    println!("cargo:rerun-if-env-changed=KABEGAME_DATA");
    // rsmpeg/rusty_ffmpeg 经此环境变量定位 bin/{platform}/{arch}/FFmpeg-build/install 的 libav* 库（由 scripts 注入）。
    println!("cargo:rerun-if-env-changed=FFMPEG_PKG_CONFIG_PATH");

    println!("cargo:rustc-check-cfg=cfg(kabegame_data, values(\"dev\", \"prod\"))");

    let data = env::var("KABEGAME_DATA").unwrap_or_else(|_| "prod".to_string());
    let normalized_data = match data.as_str() {
        "dev" => "dev",
        _ => "prod",
    };
    println!("cargo:rustc-cfg=kabegame_data=\"{}\"", normalized_data);

    // The V8 runtime registers deno extension JS normally at `init(...)` (no startup
    // snapshot, no residual lazy-JS table). See src/plugin/v8.rs.
    println!("cargo:rerun-if-changed=src/plugin/v8/prelude.js");
    println!("cargo:rerun-if-changed=src/plugin/v8/deno_dom_wasm_noinit.js");
}

/// 把 `bin/{platform}/{arch}/FFmpeg-build/install/bin` 里的 DLL 拷到 `target/<profile>/`。
///
/// 失败一律只告警：最常见的失败是目标 DLL 正被运行中的 exe 占用（os error 5），而那种情况下
/// 文件本来就已经在位，中断构建没有意义。
fn copy_windows_ffmpeg_dlls(platform: &str, arch: &str) {
    use std::path::{Path, PathBuf};

    let manifest = match std::env::var("CARGO_MANIFEST_DIR") {
        Ok(value) => value,
        Err(_) => return,
    };
    let src = Path::new(&manifest)
        .join("..")
        .join("..")
        .join("bin")
        .join(platform)
        .join(arch)
        .join("FFmpeg-build")
        .join("install")
        .join("bin");
    println!("cargo:rerun-if-changed={}", src.display());
    // FFmpeg 还没构建：不在这里报错，交给链接那一步给出更明确的信息。
    if !src.is_dir() {
        return;
    }

    // OUT_DIR 形如 `target/<profile>/build/<pkg>-<hash>/out`，往上三级即 `target/<profile>`。
    // cargo 没有提供拿这个目录的正式接口（rust-lang/cargo#9661），cef-dll-sys 也是这么推的。
    let out_dir = match std::env::var("OUT_DIR") {
        Ok(value) => PathBuf::from(value),
        Err(_) => return,
    };
    let target_dir = match out_dir.ancestors().nth(3) {
        Some(dir) => dir,
        None => return,
    };

    let entries = match std::fs::read_dir(&src) {
        Ok(entries) => entries,
        Err(err) => {
            println!("cargo:warning=读取 {} 失败：{err}", src.display());
            return;
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_dll = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"));
        if !is_dll {
            continue;
        }
        let dest = target_dir.join(entry.file_name());
        // 大小一致就当已经在位：既省掉每次构建的重写，也避开 exe 正在跑时的占用失败。
        if let (Ok(from), Ok(to)) = (entry.metadata(), dest.metadata()) {
            if from.len() == to.len() {
                continue;
            }
        }
        if let Err(err) = std::fs::copy(&path, &dest) {
            println!(
                "cargo:warning=未能把 {} 拷到 {}：{err}",
                entry.file_name().to_string_lossy(),
                target_dir.display(),
            );
        }
    }
}
