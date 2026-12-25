//! Consola provisional para probar el motor. La interfaz definitiva será otro proceso.

mod client;
mod console;
mod overlay;
mod profiles;
mod run;
mod session;
mod setup;

use console::print_sensors;
use framelay_diagnostics::{Log, UsageMeter};
use framelay_engine::{Engine, EngineConfig};
use framelay_metrics::Reading;
use framelay_providers::{Options, Target};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Console::{
    CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT, SetConsoleCtrlHandler, SetConsoleOutputCP,
};

const HELP: &str = "\
framelay-cli: motor de monitorización (consola de pruebas)

  framelay-cli devices              hardware detectado
  framelay-cli sensors [--all]      una lectura de cada métrica (--all: todas las fuentes)
  framelay-cli watch                todas las lecturas en continuo hasta Ctrl+C
  framelay-cli json                 lectura completa en JSON
  framelay-cli run                  perfil de la aplicación activa, teclas globales y su página
                           (--json: una línea con cada cambio; --quiet: no escribe nada)
  framelay-cli app                  aplicación activa y por qué se considera un juego (--pid N: otra)
  framelay-cli profiles             lista de perfiles
      add NOMBRE [EXE]     lo crea; sin EXE, para el juego abierto (con «run» en marcha)
      show NOMBRE          opciones vigentes y cuáles son propias
      set NOMBRE CLAVE V   cambia una opción: set Demo overlay.position top-right
      unset NOMBRE CLAVE   la quita: vuelve a la del perfil Global
      remove NOMBRE        borra el perfil
  framelay-cli config               comprueba el archivo; «config init» lo crea comentado
  framelay-cli helper               estado del auxiliar de sensores; «helper start» lo abre
                           (Windows pedirá permiso de administrador)
  framelay-cli setup fps            da a tu usuario el permiso para medir FPS
  framelay-cli setup sensors [off]  activa o quita la temperatura del procesador (instala PawnIO)
                           (Windows pedirá permiso de administrador)
  framelay-cli api ORDEN [JSON]     pregunta al motor abierto con «run»: state, data, devices, providers,
                           sensors, history, action, subscribe
  framelay-cli report               qué va mal y por qué; guarda un informe sin datos personales
  framelay-cli record               una línea JSON por segundo, para comparar con otras herramientas
  framelay-cli providers            estado, tiempos y consumo del motor

Opciones: --config RUTA otro archivo de configuración
          --overlay     muestra el overlay (provisional); --renderer gpu|layered fija la técnica
          --logs RUTA   otra carpeta de registros; --no-logs no los escribe
          --output RUTA archivo del informe
          --seconds N   duración o espera antes de leer
          --pid N       mide los FPS de ese proceso en vez del que está en primer plano
          --filter X    solo métricas que contengan X
          --only A,B    carga solo esos proveedores
          --updates     busca versiones nuevas y las instala cuando no hay ningún juego
          --gpu-time    mide el tiempo de GPU por fotograma (puede dar un tirón al arrancar)";

static QUIT: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn on_ctrl(event: u32) -> i32 {
    QUIT.store(true, Ordering::Relaxed);
    // Al cerrar la ventana o la sesión, Windows termina el programa en cuanto se vuelve de aquí. Se
    // espera a que `main` acabe; si tarda más de unos segundos, Windows no espera más.
    if matches!(event, CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT) {
        std::thread::sleep(Duration::from_secs(10));
    }
    1
}

struct Args {
    command: String,
    all: bool,
    seconds: Option<u64>,
    pid: Option<u32>,
    filter: String,
    only: Vec<String>,
    gpu_time: bool,
    json: bool,
    quiet: bool,
    config: Option<PathBuf>,
    overlay: bool,
    renderer: Option<String>,
    logs: Option<PathBuf>,
    no_logs: bool,
    output: Option<PathBuf>,
    updates: Option<String>,
    /// Ventana que pide el permiso: el aviso de Windows sale delante de ella.
    window: isize,
    /// Argumentos propios de la orden.
    rest: Vec<String>,
}

impl Args {
    fn log_dir(&self, config: &Path) -> PathBuf {
        self.logs.clone().unwrap_or_else(|| Log::default_dir(config))
    }
}

/// Órdenes con argumentos propios.
const WITH_ARGS: [&str; 7] = ["profiles", "config", "helper", "api", "setup", "setup-apply", "update-apply"];

fn args() -> Result<Args, String> {
    let mut a = Args {
        command: String::new(),
        all: false,
        seconds: None,
        pid: None,
        filter: String::new(),
        only: vec![],
        gpu_time: false,
        json: false,
        quiet: false,
        config: None,
        overlay: false,
        renderer: None,
        logs: None,
        no_logs: false,
        output: None,
        updates: None,
        window: 0,
        rest: vec![],
    };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        let mut value = || it.next().ok_or(format!("falta el valor de {x}"));
        let number = |v: String| v.parse::<u32>().map_err(|_| format!("número no válido: {v}"));
        match x.as_str() {
            "--all" => a.all = true,
            "--seconds" => a.seconds = Some(number(value()?)? as u64),
            "--pid" => a.pid = Some(number(value()?)?),
            "--filter" => a.filter = value()?.to_lowercase(),
            "--json" => a.json = true,
            "--quiet" => a.quiet = true,
            "--config" => a.config = Some(value()?.into()),
            "--overlay" => a.overlay = true,
            "--renderer" => a.renderer = Some(value()?),
            "--logs" => a.logs = Some(value()?.into()),
            "--no-logs" => a.no_logs = true,
            "--output" => a.output = Some(value()?.into()),
            "--updates" => a.updates = Some(framelay_setup::SOURCE.into()),
            // Para probarlas. Da igual de dónde vengan: sin la firma no se instala nada.
            "--updates-from" => a.updates = Some(value()?),
            "--window" => a.window = value()?.parse().map_err(|_| "ventana no válida")?,
            "--gpu-time" => a.gpu_time = true,
            "--only" => a.only = value()?.split(',').map(str::to_owned).collect(),
            c if a.command.is_empty() && !c.starts_with('-') => a.command = x,
            c if !c.starts_with('-') && WITH_ARGS.contains(&a.command.as_str()) => a.rest.push(x),
            _ => return Err(format!("opción desconocida: {x}")),
        }
    }
    Ok(a)
}

/// PresentMon junto al ejecutable o, en desarrollo, en `third_party` del proyecto.
fn find_presentmon() -> Option<PathBuf> {
    const NAME: &str = "PresentMon-2.6.1-x64.exe";
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .skip(1)
        .flat_map(|d| [d.join(NAME), d.join("third_party/presentmon").join(NAME)])
        .find(|p| p.is_file())
}

/// Auxiliar de sensores: el instalado, el que viene con el programa o, en desarrollo, donde lo deja la compilación.
fn find_helper() -> Option<PathBuf> {
    const NAME: &str = "framelay-sensors.exe";
    if framelay_setup::sensors_installed() {
        return Some(framelay_setup::sensors_helper());
    }
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .skip(1)
        .flat_map(|d| [d.join("sensors").join(NAME), d.join("helper/bin/Release/net472").join(NAME)])
        .find(|p| p.is_file())
}

fn helper(args: &[String]) -> Result<(), String> {
    use framelay_providers::lhm;
    let exe = find_helper().ok_or("el auxiliar de sensores no está instalado; es opcional")?;
    match args {
        [a] if a == "start" => {
            println!(
                "El auxiliar aporta temperatura del procesador, ventiladores y placa. Windows solo deja leerlos\n\
                 a un administrador. Es un programa aparte que solo lee: no acepta órdenes. El resto no lo necesita."
            );
            if lhm::unprotected(&exe) {
                println!(
                    "AVISO: cualquier programa tuyo puede cambiar el contenido de su carpeta y se ejecutaría como\n\
                     administrador. Vale para pruebas; para uso diario, cópialo dentro de «Archivos de programa»."
                );
            }
            lhm::launch(&exe)?;
            println!("Auxiliar iniciado. Se cierra solo tras un minuto sin uso.");
            Ok(())
        }
        [] => {
            println!("Auxiliar: {}", exe.display());
            let h = lhm::status(&exe)?;
            println!("PawnIO: {}", h.pawnio.as_deref().unwrap_or("no instalado"));
            println!("Administrador: {}", if h.admin { "sí" } else { "no" });
            println!("Estado: {}", lhm::explain(&h).unwrap_or("leyendo sensores"));
            Ok(())
        }
        _ => Err("usa «framelay-cli helper» o «framelay-cli helper start»".into()),
    }
}

fn wait(seconds: u64) {
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end && !QUIT.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn start_engine(a: &Args, config: &Path) -> (Engine, Target) {
    let target = Target::default();
    target.set(a.pid);
    let mut providers = framelay_providers::all(Options {
        presentmon: find_presentmon(),
        sensors_helper: find_helper,
        wake_helper: framelay_setup::wake_sensors,
        target: target.clone(),
        track_gpu_time: a.gpu_time,
    });
    providers.retain(|(id, _)| a.only.is_empty() || a.only.contains(id));
    let mut e = Engine::new(EngineConfig::default(), providers);
    // Antes de abrir ninguna. Con `--only` manda lo que se pide.
    let wanted = framelay_config::read(config).and_then(|t| framelay_config::Config::parse(&t));
    if let (Ok(c), true) = (wanted, a.only.is_empty()) {
        e.disable(&c.global.disabled_sources);
    }
    e.start();
    (e, target)
}

fn main() -> std::process::ExitCode {
    // SAFETY: página de códigos UTF-8 y controlador que solo escribe un atómico.
    unsafe {
        SetConsoleOutputCP(65001);
        SetConsoleCtrlHandler(Some(on_ctrl), 1);
    }
    let a = match args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\n\n{HELP}");
            return 2.into();
        }
    };
    let config = a.config.clone().unwrap_or_else(framelay_config::default_path);
    let special = match a.command.as_str() {
        "helper" => Some(helper(&a.rest)),
        "setup" => Some(setup::ask(&a.rest, a.window)),
        "setup-apply" => Some(setup::apply(&a.rest)),
        "update-apply" => Some(match &a.rest[..] {
            [home, how] => framelay_setup::apply(Path::new(home), how == "window"),
            _ => Err("faltan argumentos".into()),
        }),
        "api" => Some(client::api(&a)),
        "report" => Some(client::write_report(&a, &config, || start_engine(&a, &config).0)),
        _ => profiles::command(&a.command, &a.rest, a.pid, &config),
    };
    if let Some(r) = special {
        return match r {
            Ok(()) => 0.into(),
            Err(e) => {
                eprintln!("{e}");
                1.into()
            }
        };
    }
    if !matches!(a.command.as_str(), "devices" | "sensors" | "watch" | "json" | "record" | "providers" | "run") {
        println!("{HELP}");
        return if a.command.is_empty() { 0 } else { 2 }.into();
    }
    let (mut e, target) = start_engine(&a, &config);
    if a.command == "run" {
        return run::run(e, &a, config, target);
    }
    match a.command.as_str() {
        "devices" => {
            wait(a.seconds.unwrap_or(2));
            for d in e.devices() {
                println!("{:?}: {} {}  [{}]", d.category, d.vendor.unwrap_or_default(), d.name, d.id.0);
                d.properties.iter().for_each(|(k, v)| println!("    {k}: {v}"));
            }
        }
        "sensors" => {
            wait(a.seconds.unwrap_or(3));
            print_sensors(&e, &a);
        }
        "json" => {
            wait(a.seconds.unwrap_or(3));
            let v = serde_json::json!({ "devices": e.devices(), "providers": e.providers(), "sensors": e.snapshot() });
            println!("{v:#}");
        }
        "record" => {
            let end = a.seconds.map(|s| Instant::now() + Duration::from_secs(s));
            while !QUIT.load(Ordering::Relaxed) && end.is_none_or(|t| Instant::now() < t) {
                wait(1);
                let unix =
                    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
                let mut v = serde_json::Map::from_iter([("unix".into(), unix.into())]);
                for s in e.snapshot() {
                    // Solo lecturas válidas: una ausencia no se registra como cero.
                    if let (Reading::Valid { value }, true) =
                        (&s.reading, s.sensor.metric.to_lowercase().contains(&a.filter))
                    {
                        v.insert(format!("{}/{}", s.sensor.device.0, s.sensor.metric), serde_json::json!(value));
                    }
                }
                println!("{}", serde_json::Value::Object(v));
            }
        }
        "providers" => {
            wait(2);
            let (t, mut meter) = (Instant::now(), UsageMeter::default());
            wait(a.seconds.unwrap_or(10));
            let (dt, now) = (t.elapsed().as_secs_f64(), meter.read());
            for p in e.providers() {
                println!(
                    "{:<22} {:<30} {:>3} sensores  {:>5} lecturas  media {:>7.3} ms  máx {:>7.3} ms  reinicios {}",
                    p.id,
                    format!("{:?}", p.state),
                    p.sensors,
                    p.polls,
                    p.average_poll_ms,
                    p.max_poll_ms,
                    p.restarts
                );
            }
            println!(
                "\nMotor: {:.3} % de CPU total  {:.1} MiB privados  {:.1} MiB residentes  {} handles (en {dt:.0} s)",
                now.cpu_percent,
                now.private_bytes as f64 / 1048576.0,
                now.resident_bytes as f64 / 1048576.0,
                now.handles
            );
        }
        _ => {
            let end = a.seconds.map(|s| Instant::now() + Duration::from_secs(s));
            let mut seen = 0;
            while !QUIT.load(Ordering::Relaxed) && end.is_none_or(|t| Instant::now() < t) {
                wait(1);
                if std::mem::replace(&mut seen, e.revision()) != seen {
                    print!("\x1b[2J\x1b[H");
                    print_sensors(&e, &a);
                }
            }
        }
    }
    let late = e.stop(Duration::from_secs(4));
    if !late.is_empty() {
        eprintln!("No terminaron a tiempo: {}", late.join(", "));
    }
    0.into()
}
