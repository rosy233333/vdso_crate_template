use std::{fs, path::Path};

use crate::BuildConfig;

pub(crate) fn gen_wrapper(config: &BuildConfig) {
    let lib_path = Path::new(&config.out_dir).join("vdso_wrapper");
    let src_path = lib_path.join("src");
    fs::create_dir_all(&src_path).unwrap();
    let cargo_toml = cargo_toml_content(config);
    let lib_rs = lib_rs_content(config);

    fs::write(&lib_path.join("Cargo.toml"), cargo_toml).unwrap();
    fs::write(&src_path.join("lib.rs"), lib_rs).unwrap();
}

fn cargo_toml_content(config: &BuildConfig) -> String {
    let mut vdso_features = config.features.join("\", \"");
    if !config.features.is_empty() {
        vdso_features = String::from("\"") + &vdso_features + "\"";
    }
    let absolute_src_dir = fs::canonicalize(Path::new(&config.src_dir)).unwrap();
    // Match the upstream panic-reporting design: config.log controls a feature
    // on the generated wrapper itself, so its panic handler can emit through
    // the same `log` facade that vdso_helper initializes inside the shared
    // object. With logging disabled the dependency remains completely optional.
    let wrapper_features = if config.log { "\"log\"" } else { "" };
    // vDSO 源项目通常通过 Git 依赖 vdso_helper，而 build_vdso 本身可能来自
    // 一份正在开发的本地 template。生成 wrapper 时必须让两者使用同一套
    // helper；否则仅修改本地 template 的日志 ABI，实际 .so 仍可能链接旧的
    // Git helper。Cargo 的 source patch 可以做到这一点，无需修改 vDSO 项目。
    let local_helper = fs::canonicalize(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("build_vdso must be inside vdso_crate_template")
            .join("vdso_helper"),
    )
    .expect("local vdso_helper must exist next to build_vdso");
    format!(
        r#"[package]
name = "vdso_wrapper"
edition = "2021"

[lib]
crate-type = ["staticlib"]

[profile.dev]
panic = "abort"

[profile.release]
panic = "abort"

[dependencies]
{} = {{ path = "{}", features = [{}] }}
log = {{ version = "0.4", optional = true }}

[features]
log = ["dep:log"]
default = [{}]

[patch."https://github.com/rosy233333/vdso_crate_template.git"]
vdso_helper = {{ path = "{}" }}
"#,
        config.package_name,
        absolute_src_dir.display(),
        vdso_features,
        wrapper_features,
        local_helper.display(),
    )
}

fn lib_rs_content(config: &BuildConfig) -> String {
    format!(
        r#"#![no_std]

pub use {}::*;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {{
    // The vDSO uses panic=abort and cannot unwind into the host. When logging
    // is enabled, report the PanicInfo through vdso_helper's C-ABI logger
    // before entering the stable panic_loop symbol used for post-mortem debug.
    #[cfg(feature = "log")]
    log::error!("panic in vDSO: {{:?}}", info);
    panic_loop();
}}

/// 导出此符号，从而确认当在vdso中panic时，会在哪个地址循环。
#[no_mangle]
pub fn panic_loop() -> ! {{
    loop {{}}
}}

"#,
        config.package_name,
    )
}
