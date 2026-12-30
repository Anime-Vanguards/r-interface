//! The desktop allocator and browser link options. The raster crate builds the glyphs with
//! FreeType from `.cache/native-app/source/freetype-2.14.2` or R_INTERFACE_FREETYPE_SRC.
//! Existing build launchers read the archive name here when preparing a separate checkout.
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let emscripten = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("emscripten");
    // On Windows MSVC (non-wasm), override C++ global operator new/delete so vendored C++
    // allocations (Luau compiler/AST) route through mimalloc instead of the Windows CRT heap.
    let is_windows_msvc = !emscripten
        && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if is_windows_msvc {
        println!("cargo:rerun-if-changed=src/mimalloc_cpp_new.cpp");
        let mut cpp = cc::Build::new();
        cpp.cpp(true)
            .file(manifest.join("src/mimalloc_cpp_new.cpp"))
            .opt_level(3)
            .flag_if_supported("/std:c++17")
            .flag_if_supported("/EHsc");
        cpp.compile("r_interface_mimalloc_cpp_new");
    }

    // The browser module (native/web/host.js loads it): a modular factory, growable memory, a large
    // stack for deep Luau / layout recursion, WebGL2 for wgpu's GLES backend, catchable C++ exceptions
    // (Luau errors unwind as C++ exceptions through Rust frames), the in-memory file system the page
    // fills with its bundle. The exceptions are WebAssembly's own: Rust 1.93+ unwinds with them on
    // Emscripten (1.98 removed the switch back to JavaScript exceptions; 1.99 passes -fwasm-exceptions
    // itself), and Emscripten links only one model, so every C/C++ object (Luau, zstd, FreeType and the
    // EGL shim) is compiled with -fwasm-exceptions too (tools/native-app/build.mjs WEB_C_FLAGS)
    if emscripten {
        for arg in [
            "-sMODULARIZE=1",
            "-sEXPORT_NAME=createRInterfaceWeb",
            "-sENVIRONMENT=web,worker",
            "-sALLOW_MEMORY_GROWTH=1",
            "-sINITIAL_MEMORY=128MB",
            "-sMAXIMUM_MEMORY=4GB",
            "-sSTACK_SIZE=16MB",
            "-sFORCE_FILESYSTEM=1",
            "-sMIN_WEBGL_VERSION=2",
            "-sMAX_WEBGL_VERSION=2",
            "-sFULL_ES3=1",
            "-fwasm-exceptions",
            "-sEXPORTED_FUNCTIONS=_main,_r_interface_web_init,_r_interface_web_frame,_r_interface_web_scene,_r_interface_web_drop,_r_interface_web_gpu,_malloc,_free",
            "-sEXPORTED_RUNTIME_METHODS=FS,cwrap,UTF8ToString",
        ] {
            println!("cargo:rustc-link-arg-bin=r-interface-web={arg}");
        }
    }
}
