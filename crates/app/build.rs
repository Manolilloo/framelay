//! Opciones de seguridad del ejecutable y su icono.

use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icono.ico");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Las DLL de Windows se buscan solo en System32: una copia falsa junto al programa no se carga.
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
        // Declara que no necesita administrador.
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='asInvoker' uiAccess='false'");
        let out = Path::new(&env::var("OUT_DIR").unwrap()).join("icono.res");
        fs::write(&out, resources(&fs::read("icono.ico").unwrap())).unwrap();
        println!("cargo:rustc-link-arg-bins={}", out.display());
    }
}

/// Convierte un `.ico` en recursos de Windows. Es un formato sencillo: así no hace falta el compilador
/// de recursos ni otra dependencia.
fn resources(ico: &[u8]) -> Vec<u8> {
    let n16 = |at: usize| u16::from_le_bytes([ico[at], ico[at + 1]]);
    let n32 = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let mut out = vec![];
    let mut add = |kind: u16, id: u16, data: &[u8]| {
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(32u32.to_le_bytes());
        for v in [0xFFFF, kind, 0xFFFF, id, 0, 0, 0, 0, 0, 0, 0, 0] {
            out.extend(v.to_le_bytes());
        }
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    };
    add(0, 0, &[]);
    let count = n16(4);
    let mut group = ico[..6].to_vec();
    for i in 0..count {
        let e = 6 + i as usize * 16;
        let (size, from) = (n32(e + 8), n32(e + 12));
        add(3, i + 1, &ico[from..from + size]);
        // Igual que en el archivo, pero con el número de recurso en vez de la posición.
        group.extend(&ico[e..e + 12]);
        group.extend((i + 1).to_le_bytes());
    }
    add(14, 1, &group);
    out
}
