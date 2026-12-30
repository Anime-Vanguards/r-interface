//! Compiles FreeType 2.14.2 (the release Studio's glyphs match; notes/text.md "FreeType") and
//! src/glyphs/r_interface_glyph.c, the C port of tools/glyphs/rasterize.py, into the crate (src/glyphs.rs).
//! The source is the pinned official archive tools/native-host/source.mjs extracts to
//! `.cache/native-app/source/freetype-2.14.2` (next to the Lune and Luau sources Cargo.toml uses),
//! or R_INTERFACE_FREETYPE_SRC.
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../src/glyphs/r_interface_glyph.c");
    println!("cargo:rerun-if-env-changed=R_INTERFACE_FREETYPE_SRC");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let manifest = manifest.parent().unwrap().parent().unwrap();
    let source = std::env::var_os("R_INTERFACE_FREETYPE_SRC")
        .map(|path| manifest.join(path))
        .unwrap_or_else(|| manifest.join("../.cache/native-app/source/freetype-2.14.2"));
    if !source.join("include/ft2build.h").is_file() {
        panic!(
            "FreeType source not found at {} (run `node tools/native-app/build.mjs --prepare` or set R_INTERFACE_FREETYPE_SRC)",
            source.display()
        );
    }
    // The translation units below also include other C files. A caller can supply a local source tree.
    for folder in ["include", "src"] {
        println!("cargo:rerun-if-changed={}", source.join(folder).display());
    }
    // The CMake build's source list (CMakeLists.txt BASE_SRCS) with the default module set of
    // include/freetype/config/ftmodule.h and the default ftoption.h (no HarfBuzz, PNG, Brotli or bzip2)
    let files = [
        "src/autofit/autofit.c",
        "src/base/ftbase.c",
        "src/base/ftbbox.c",
        "src/base/ftbdf.c",
        "src/base/ftbitmap.c",
        "src/base/ftcid.c",
        "src/base/ftfstype.c",
        "src/base/ftgasp.c",
        "src/base/ftglyph.c",
        "src/base/ftgxval.c",
        "src/base/ftinit.c",
        "src/base/ftmm.c",
        "src/base/ftotval.c",
        "src/base/ftpatent.c",
        "src/base/ftpfr.c",
        "src/base/ftstroke.c",
        "src/base/ftsynth.c",
        "src/base/ftsystem.c",
        "src/base/fttype1.c",
        "src/base/ftwinfnt.c",
        "src/base/ftdebug.c",
        "src/bdf/bdf.c",
        "src/bzip2/ftbzip2.c",
        "src/cache/ftcache.c",
        "src/cff/cff.c",
        "src/cid/type1cid.c",
        "src/gzip/ftgzip.c",
        "src/lzw/ftlzw.c",
        "src/pcf/pcf.c",
        "src/pfr/pfr.c",
        "src/psaux/psaux.c",
        "src/pshinter/pshinter.c",
        "src/psnames/psnames.c",
        "src/raster/raster.c",
        "src/sdf/sdf.c",
        "src/sfnt/sfnt.c",
        "src/smooth/smooth.c",
        "src/svg/svg.c",
        "src/truetype/truetype.c",
        "src/type1/type1.c",
        "src/type42/type42.c",
        "src/winfonts/winfnt.c",
    ];
    let mut build = cc::Build::new();
    build
        .include(source.join("include"))
        .define("FT2_BUILD_LIBRARY", None)
        .warnings(false)
        .opt_level(3);
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        build.define("_CRT_SECURE_NO_WARNINGS", None);
    }
    for file in files {
        build.file(source.join(file));
    }
    build.file(manifest.join("src/glyphs/r_interface_glyph.c"));
    let emscripten = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("emscripten");
    if emscripten {
        println!("cargo:rerun-if-changed=../../web/egl_shim.c");
        build.file(manifest.join("web/egl_shim.c"));
    }
    build.compile("r_interface_freetype");
}
