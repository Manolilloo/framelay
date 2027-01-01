//! Vigila que el código siga la arquitectura escrita en `docs/MODULOS.md` y `docs/API.md`.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Con saltos de línea iguales, los haya escrito quien los haya escrito.
fn read_file(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())).replace("\r\n", "\n")
}

fn read(p: &str) -> String {
    read_file(&root().join(p))
}

/// Lo escrito entre comillas invertidas.
fn quoted(s: &str) -> BTreeSet<String> {
    s.split('`').skip(1).step_by(2).map(str::to_owned).collect()
}

/// Filas de la tabla que empieza por `header`, en columnas.
fn table(doc: &str, header: &str) -> Vec<Vec<String>> {
    let from = doc.find(header).unwrap_or_else(|| panic!("falta la tabla «{header}»"));
    let rows = doc[from..].lines().skip(2).take_while(|l| l.starts_with('|'));
    rows.map(|l| l.trim_matches('|').split('|').map(|c| c.trim().to_owned()).collect()).collect()
}

struct Package {
    dir: PathBuf,
    uses: BTreeSet<String>,
    windows: bool,
}

/// Paquetes con lo que usan de verdad, sin contar las pruebas.
fn packages() -> BTreeMap<String, Package> {
    let mut out = BTreeMap::new();
    for d in fs::read_dir(root().join("crates")).unwrap() {
        let dir = d.unwrap().path();
        let toml = read_file(&dir.join("Cargo.toml"));
        let (mut section, mut name) = ("", String::new());
        let (mut uses, mut windows) = (BTreeSet::new(), false);
        for l in toml.lines().map(str::trim) {
            if l.starts_with('[') {
                section = l.trim_matches(['[', ']']);
                windows |= section.starts_with("dependencies.windows");
                continue;
            }
            let key = l.split(['=', '.']).next().unwrap().trim();
            match section {
                "package" if key == "name" => name = l.split('"').nth(1).unwrap().into(),
                "dependencies" => {
                    windows |= key.starts_with("windows");
                    uses.extend(key.strip_prefix("framelay-").map(str::to_owned));
                }
                _ => {}
            }
        }
        out.insert(name, Package { dir, uses, windows });
    }
    out
}

/// Código de un paquete sin comentarios ni pruebas: archivo y texto.
fn code(p: &Package) -> Vec<(String, String)> {
    let files = fs::read_dir(p.dir.join("src")).unwrap().map(|f| f.unwrap().path());
    files
        .filter(|f| f.extension().is_some_and(|e| e == "rs"))
        .map(|f| {
            let text = read_file(&f);
            let text = text.split("#[cfg(test)]\nmod tests").next().unwrap();
            let lines: Vec<_> = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
            (f.display().to_string(), lines.join("\n"))
        })
        .collect()
}

#[test]
fn dependencies_are_the_documented_ones() {
    let rows = table(&read("docs/MODULOS.md"), "| Paquete | Usa |");
    let documented: BTreeMap<_, _> = rows.iter().map(|r| (quoted(&r[0]).pop_first().unwrap(), quoted(&r[1]))).collect();
    let real: BTreeMap<_, _> = packages().into_iter().map(|(n, p)| (n, p.uses)).collect();
    assert_eq!(real, documented);
}

#[test]
fn the_core_is_pure_and_knows_no_particular_source() {
    let all = packages();
    for n in ["framelay-metrics", "framelay-provider-api", "framelay-history", "framelay-engine", "framelay-config"] {
        assert!(!all[n].windows, "{n} no debe llamar a Windows");
    }
    let ids: Vec<String> = code(&all["framelay-providers"])
        .iter()
        .flat_map(|(_, t)| t.lines())
        .filter_map(|l| l.trim().strip_prefix("pub const ID: &str = ")?.split('"').nth(1).map(str::to_owned))
        .collect();
    assert!(ids.len() >= 11, "{ids:?}");
    for (name, p) in all.iter().filter(|(n, _)| !["framelay-providers", "framelay-cli"].contains(&n.as_str())) {
        for (file, text) in code(p) {
            for id in &ids {
                assert!(!text.contains(&format!("\"{id}\"")), "{file} depende de la fuente {id}");
            }
            // Escribir en la consola es cosa de los programas, no de la lógica.
            let prints = ["println!", "print!("].iter().any(|m| text.contains(m));
            assert!(name == "framelay-overlay" || !prints, "{file} escribe en la consola");
        }
    }
    // El motor completo tampoco: lo usará también la interfaz.
    let session = code(&all["framelay-cli"]).into_iter().find(|f| f.0.ends_with("session.rs")).unwrap().1;
    assert!(!session.contains("print") && !session.contains("console"));
}

/// Overlay, interfaz y los que vengan: cambian sin tocar el motor y no llegan a los sensores.
#[test]
fn programs_that_show_data_only_know_the_api() {
    let mut seen = 0;
    for (name, p) in packages().iter().filter(|(n, p)| *n != "framelay-cli" && p.dir.join("src/main.rs").is_file()) {
        for x in &p.uses {
            assert!(["metrics", "ipc", "osd"].contains(&x.as_str()), "{name} no debe usar framelay-{x}: solo la API");
        }
        seen += 1;
    }
    assert!(seen > 0);
}

#[test]
fn every_command_of_the_api_is_documented() {
    let rows = table(&read("docs/API.md"), "| Orden | Argumentos | Devuelve |");
    let documented: BTreeSet<String> = rows.iter().flat_map(|r| quoted(&r[0])).collect();
    let api = read("crates/runtime/src/api.rs");
    let body = &api[api.find("    fn call(").unwrap()..];
    let body = &body[..body.find("\n    }\n").unwrap()];
    // Ramas de `match cmd`: `"orden" => …` o `"orden" if … => …`.
    let arms = body.lines().filter(|l| l.trim().starts_with('"') && l.contains("=>"));
    let mut real: BTreeSet<String> = arms.map(|l| l.split('"').nth(1).unwrap().to_owned()).collect();
    // De estas dos se encarga el canal.
    let server = read("crates/ipc/src/server.rs");
    for c in ["subscribe", "unsubscribe"] {
        assert!(server.contains(&format!("\"{c}\"")));
        real.insert(c.into());
    }
    assert_eq!(real, documented);
}

/// Fase 12 del encargo: solo leer y sin molestar a los antitrampas. Los permisos, los cambios en
/// Windows y la red están en un único paquete.
#[test]
fn it_only_monitors() {
    // Inyectar, enganchar teclas o ventanas, escribir en otros procesos o en el registro, y usar la red.
    const NEVER: [&str; 24] = [
        "ReadProcessMemory",
        "WriteProcessMemory",
        "CreateRemoteThread",
        "VirtualAllocEx",
        "VirtualProtectEx",
        "QueueUserAPC",
        "SetWindowsHookEx",
        "SetWinEventHook",
        "RegisterRawInputDevices",
        "GetAsyncKeyState",
        "SendInput",
        "DebugActiveProcess",
        "SuspendThread",
        "AdjustTokenPrivileges",
        "CreateServiceW",
        "NtLoadDriver",
        "NtWriteVirtualMemory",
        "RegSetValue",
        "RegCreateKey",
        "RegDelete",
        "TcpStream",
        "UdpSocket",
        "TcpListener",
        "WSAStartup",
    ];
    // Lo que solo puede hacer `framelay-setup`.
    const SETUP: [&str; 9] = [
        "WinHttp",
        "NetLocalGroup",
        "schtasks",
        "powershell",
        "RegisterTask",
        "https://",
        "http://",
        "unins000",
        "PawnIO_setup",
    ];
    const RIGHTS: [&str; 4] = [
        "PROCESS_QUERY_LIMITED_INFORMATION",
        "PROCESS_SYNCHRONIZE",
        "PROCESS_MEMORY_COUNTERS",
        "PROCESS_MEMORY_COUNTERS_EX",
    ];
    // La página de donaciones: la ventana se la pasa al navegador al pulsar su botón. No es una conexión del
    // programa. Es la única dirección que puede haber fuera de `framelay-setup`, y está una sola vez.
    const DONATE: &str = "\"https://ko-fi.com/";
    // El buzón: lo que se escribe en «Avisar de un fallo», solo al pulsar «Enviar». También una sola vez.
    const MAILBOX: &str = "\"https://buzon-apps.fastify-amigos.workers.dev/\"";
    let (mut rights, mut driver, mut donate, mut mailbox) = (0, 0, 0, 0);
    for (file, mut text) in packages().values().flat_map(code) {
        if file.replace('\\', "/").ends_with("crates/app/src/support.rs") {
            donate += text.matches(DONATE).count();
            text = text.replace(DONATE, "");
        }
        if file.replace('\\', "/").ends_with("crates/setup/src/net.rs") {
            mailbox += text.matches(MAILBOX).count();
            text = text.replace(MAILBOX, "");
        }
        for bad in NEVER {
            assert!(!text.contains(bad), "{file} usa {bad}");
        }
        let setup = file.replace('\\', "/").contains("crates/setup/");
        let asks = text.contains("\"runas\"");
        assert!(!asks || setup || file.ends_with("lhm.rs"), "{file} pide permisos de administrador");
        for only in SETUP {
            assert!(setup || !text.contains(only), "{file} usa {only}");
        }
        for url in text.split("https://").skip(1).filter(|u| u.starts_with(char::is_alphanumeric)) {
            assert!(url.starts_with("github.com/"), "{file} contacta con {url:.40}");
        }
        for word in text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
            if word.starts_with("PROCESS_") {
                assert!(RIGHTS.contains(&word), "{file} pide {word}");
                rights += 1;
            }
            // Funciones de los drivers de NVIDIA e Intel: solo consultas.
            let name = word.strip_prefix("nvml").or(word.strip_prefix("ctl")).unwrap_or_default();
            if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                let reads = ["Get", "Enum", "Init", "Shutdown", "Close", "ErrorString", "ClocksEventReason"];
                let ok = reads.iter().any(|r| name.contains(r)) && !name.contains("Set") && !name.contains("Control");
                assert!(ok, "{file} llama a {word}");
                driver += 1;
            }
        }
    }
    assert_eq!(donate, 1, "la página de donaciones va en un único sitio");
    assert_eq!(mailbox, 1, "el buzón va en un único sitio");
    assert!(rights > 5 && driver > 25, "la búsqueda ya no encuentra nada: {rights}, {driver}");
    // El auxiliar es el único con permisos: ni recibe órdenes ni toca los controles.
    let helper = read("helper/Program.cs");
    assert!(helper.contains("PipeDirection.Out,"));
    for bad in [
        "PipeDirection.In",
        "ReadAsync",
        ".Read(",
        "ReadLine",
        ".Control",
        "SetSoftware",
        "SetDefault",
        "Process.Start",
    ] {
        let code = helper.replace("SensorType.Control", "");
        assert!(!code.contains(bad), "el auxiliar usa {bad}");
    }
}
