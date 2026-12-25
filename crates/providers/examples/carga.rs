//! SOLO PRUEBAS. Cargas de tamaño conocido, para saber si las lecturas dicen la verdad.
//! `carga cpu HILO SEGUNDOS`: ocupa un hilo y escribe su frecuencia real, contando ciclos.
//! `carga calor HILO SEGUNDOS`: ocupa un hilo con cuentas que gastan mucho más.
//! `carga disco ARCHIVO MIB_POR_SEGUNDO SEGUNDOS`: escribe y luego lee a ese ritmo, sin caché.

use std::{
    io::{Read, Seek, Write},
    os::windows::fs::OpenOptionsExt,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadAffinityMask};

/// Cada vuelta depende de la anterior y tarda un ciclo exacto.
fn spin(n: u64) {
    // SAFETY: solo cambia el registro indicado.
    unsafe { std::arch::asm!("2: dec {n}", "jnz 2b", n = inout(reg) n => _, options(nomem, nostack)) };
}

fn pin(thread: u32) {
    // SAFETY: identificador del propio hilo.
    assert!(unsafe { SetThreadAffinityMask(GetCurrentThread(), 1 << thread) } != 0, "ese hilo no existe");
}

#[target_feature(enable = "avx2,fma")]
fn burn(x: &mut [std::arch::x86_64::__m256; 10]) {
    use std::arch::x86_64::*;
    let (a, b) = (_mm256_set1_ps(0.999), _mm256_set1_ps(0.001));
    for _ in 0..1_000_000 {
        x.iter_mut().for_each(|v| *v = _mm256_fmadd_ps(*v, a, b));
    }
}

fn heat(thread: u32, seconds: u64) {
    pin(thread);
    assert!(is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma"), "este procesador no tiene AVX2");
    let start = Instant::now();
    // SAFETY: ceros son un valor válido, y se acaba de comprobar que el procesador lo admite.
    let mut x = unsafe { std::mem::zeroed() };
    while start.elapsed() < Duration::from_secs(seconds) {
        // SAFETY: la misma comprobación.
        unsafe { burn(std::hint::black_box(&mut x)) };
    }
}

fn cpu(thread: u32, seconds: u64) {
    pin(thread);
    let (start, mut mhz) = (Instant::now(), vec![]);
    while start.elapsed() < Duration::from_secs(seconds) {
        let t = Instant::now();
        spin(1_000_000);
        mhz.push(1.0 / t.elapsed().as_secs_f64());
    }
    // Las vueltas más rápidas: otros programas solo pueden alargarlas.
    mhz.sort_by(f64::total_cmp);
    println!("{:.1}", mhz[mhz.len() * 98 / 100]);
}

/// Memoria alineada, como exige la lectura sin caché.
#[repr(align(4096))]
struct Block([u8; 1 << 20]);

fn disk(path: &str, rate: u32, seconds: u32) {
    const DIRECT: u32 = 0x2000_0000 | 0x8000_0000; // NO_BUFFERING y WRITE_THROUGH
    let mut b = Box::new(Block([0; 1 << 20]));
    b.0.iter_mut().enumerate().for_each(|(i, x)| *x = ((i * 31) >> 3) as u8);
    let mut f =
        std::fs::File::options().read(true).write(true).create_new(true).custom_flags(DIRECT).open(path).unwrap();
    for write in [true, false] {
        f.rewind().unwrap();
        let start = Instant::now();
        for i in 0..rate * seconds {
            if write { f.write_all(&b.0) } else { f.read_exact(&mut b.0) }.unwrap();
            let due = Duration::from_secs_f64((i + 1) as f64 / rate as f64);
            std::thread::sleep(due.saturating_sub(start.elapsed()));
        }
    }
    drop(f);
    std::fs::remove_file(path).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let n = |i: usize| a[i].parse::<u32>().unwrap();
    match a[0].as_str() {
        "cpu" => cpu(n(1), n(2) as u64),
        "calor" => heat(n(1), n(2) as u64),
        "disco" => disk(&a[1], n(2), n(3)),
        _ => panic!("cpu, calor o disco"),
    }
}
