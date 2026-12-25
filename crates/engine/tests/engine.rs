use framelay_engine::*;
use framelay_metrics::*;
use framelay_mock::{Behaviour, GROUP, Mock, rigs, sensor};
use framelay_provider_api::*;
use std::time::{Duration, Instant};

const fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

fn cfg() -> EngineConfig {
    EngineConfig { backoff_min: ms(20), backoff_max: ms(200), supervisor_tick: ms(10), ..EngineConfig::default() }
}

fn run(mocks: &[&Mock]) -> Engine {
    run_with(cfg(), mocks)
}

fn run_with(c: EngineConfig, mocks: &[&Mock]) -> Engine {
    let mut e = Engine::new(c, mocks.iter().map(|m| m.factory()).collect());
    e.start();
    e
}

#[track_caller]
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "tiempo agotado esperando: {what}");
        std::thread::sleep(ms(3));
    }
}

fn get(e: &Engine, metric: &str) -> SensorSnapshot {
    e.snapshot().into_iter().find(|s| s.sensor.metric == metric).unwrap_or_else(|| panic!("falta {metric}"))
}

fn has(e: &Engine, metric: &str, f: impl Fn(&Reading) -> bool) -> bool {
    e.snapshot().iter().any(|s| s.sensor.metric == metric && f(&s.reading))
}

fn state(e: &Engine, id: &str) -> ProviderState {
    e.providers().into_iter().find(|p| p.id == id).unwrap().state
}

#[test]
fn supported_rigs_report_only_what_they_have() {
    // CPU AMD/Intel con GPU de cada fabricante, y un equipo sin GPU.
    for (cpu, temp, gpu) in [
        ("amd", true, Some("nvidia")),
        ("intel", false, Some("amd")),
        ("amd", false, Some("intel")),
        ("intel", true, None),
    ] {
        let c = rigs::cpu(cpu, 16, temp);
        let g = gpu.map(|v| rigs::gpu(v, 1, 100));
        let mut all = vec![&c];
        all.extend(&g);
        let e = run(&all);
        until("uso de CPU", || has(&e, "CPU.Usage.Total", Reading::is_valid));
        let t = get(&e, "CPU.Temperature.Package").reading;
        if temp {
            assert!(t.is_valid() || t == Reading::ProviderNotStarted)
        } else {
            assert_eq!(t, Reading::NotSupported)
        }
        if let Some(v) = gpu {
            until("GPU", || has(&e, "GPU.Usage.Total", Reading::is_valid));
            assert_eq!(get(&e, "GPU.Temperature.HotSpot").reading == Reading::NotSupported, v != "amd");
            assert!(e.devices().iter().any(|d| d.category == Category::Gpu));
        } else {
            assert!(!e.snapshot().iter().any(|s| s.sensor.category == Category::Gpu));
        }
    }
}

#[test]
fn hung_provider_does_not_stop_the_others_and_is_replaced() {
    let (cpu, gpu) = (rigs::cpu("amd", 8, true), rigs::gpu("nvidia", 1, 100));
    let e = run(&[&cpu, &gpu]);
    until("ambos activos", || {
        has(&e, "GPU.Usage.Total", Reading::is_valid) && has(&e, "CPU.Usage.Total", Reading::is_valid)
    });
    gpu.poll_as(Behaviour::Hang);
    until("GPU sin respuesta", || state(&e, "mock-gpu-nvidia") == ProviderState::Unresponsive);
    assert_eq!(get(&e, "GPU.Usage.Total").reading, Reading::TemporaryFailure);
    cpu.with(|s| s.value = 77.0);
    until("la CPU sigue viva", || get(&e, "CPU.Usage.Total").reading.as_number() == Some(77.0));
    gpu.poll_as(Behaviour::Normal);
    until("GPU recuperada", || has(&e, "GPU.Usage.Total", Reading::is_valid));
    until("hilos huérfanos terminados", || e.providers().iter().all(|p| p.abandoned_threads == 0));
}

#[test]
fn permanently_hung_provider_leaks_a_bounded_number_of_threads() {
    let gpu = rigs::gpu("nvidia", 1, 100);
    gpu.poll_as(Behaviour::Hang);
    let mut e = run(&[&gpu]);
    until("límite de hilos", || e.providers()[0].abandoned_threads == cfg().max_abandoned + 1);
    std::thread::sleep(ms(400));
    assert_eq!(gpu.with(|s| s.created), cfg().max_abandoned + 1);
    let t = Instant::now();
    e.stop(ms(200));
    assert!(t.elapsed() < Duration::from_secs(1), "un proveedor bloqueado no puede impedir el cierre");
    gpu.poll_as(Behaviour::Normal);
}

#[test]
fn panic_fatal_and_lost_device_recover() {
    for (b, seen) in [
        (Behaviour::Panic, Reading::TemporaryFailure),
        (Behaviour::Fatal, Reading::TemporaryFailure),
        (Behaviour::DeviceLost, Reading::DeviceDisconnected),
    ] {
        let gpu = rigs::gpu("amd", 3, 100);
        let e = run(&[&gpu]);
        until("activa", || has(&e, "GPU.Usage.Total", Reading::is_valid));
        gpu.poll_as(b);
        until("fallo visible", || has(&e, "GPU.Usage.Total", |r| *r == seen));
        gpu.poll_as(Behaviour::Normal);
        until("recuperada", || has(&e, "GPU.Usage.Total", Reading::is_valid));
        assert!(e.providers()[0].restarts >= 1);
    }
}

#[test]
fn failed_start_is_retried() {
    let gpu = rigs::gpu("intel", 0, 100);
    gpu.with(|s| s.start = Behaviour::Fatal);
    let e = run(&[&gpu]);
    until("reintentos", || gpu.with(|s| s.created) >= 3);
    assert!(e.snapshot().is_empty());
    gpu.with(|s| s.start = Behaviour::Normal);
    until("arranca", || has(&e, "GPU.Usage.Total", Reading::is_valid));
}

#[test]
fn incompatible_provider_is_not_retried() {
    let gpu = rigs::gpu("nvidia", 1, 100);
    gpu.with(|s| s.compatible = false);
    let e = run(&[&gpu]);
    until("no compatible", || matches!(state(&e, "mock-gpu-nvidia"), ProviderState::NotCompatible(_)));
    std::thread::sleep(ms(150));
    assert_eq!(gpu.with(|s| s.created), 1);
}

#[test]
fn transient_failure_degrades_then_recovers_without_zeroes() {
    let gpu = rigs::gpu("nvidia", 1, 100);
    gpu.with(|s| s.value = 42.0);
    let e = run(&[&gpu]);
    until("activa", || has(&e, "GPU.Temperature.Core", Reading::is_valid));
    gpu.poll_as(Behaviour::Transient);
    until("fallo temporal", || has(&e, "GPU.Temperature.Core", |r| *r == Reading::TemporaryFailure));
    gpu.poll_as(Behaviour::Unavailable);
    until("sin nada que medir", || has(&e, "GPU.Temperature.Core", |r| *r == Reading::SensorUnavailable));
    gpu.poll_as(Behaviour::Normal);
    until("recuperada", || get(&e, "GPU.Temperature.Core").reading.as_number() == Some(42.0));
}

#[test]
fn duplicate_sources_are_merged_with_failover() {
    let (main, backup) = (rigs::gpu("nvidia", 1, 100), rigs::gpu("amd", 1, 50));
    main.with(|s| s.value = 10.0);
    backup.with(|s| s.value = 20.0);
    let e = run(&[&backup, &main]);
    until("principal", || get_opt(&e) == Some(("mock-gpu-nvidia".into(), 10.0)));
    assert_eq!(e.devices().len(), 1, "misma dirección PCI = un dispositivo");
    assert_eq!(e.snapshot().iter().filter(|s| s.sensor.metric == "GPU.Usage.Total").count(), 1);
    main.poll_as(Behaviour::Hang);
    until("cambio a la reserva", || get_opt(&e) == Some(("mock-gpu-amd".into(), 20.0)));
    main.poll_as(Behaviour::Normal);
    e.prefer_source("GPU.Usage.Total", Some("mock-gpu-nvidia"));
    until("vuelta por preferencia", || get_opt(&e) == Some(("mock-gpu-nvidia".into(), 10.0)));

    fn get_opt(e: &Engine) -> Option<(String, f64)> {
        let s = e.snapshot().into_iter().find(|s| s.sensor.metric == "GPU.Usage.Total")?;
        Some((s.provider, s.reading.as_number()?))
    }
}

#[test]
fn hardware_change_updates_inventory_and_keeps_history() {
    let gpu = rigs::gpu("nvidia", 1, 100);
    let e = run(&[&gpu]);
    let dev = DeviceId::pci(1, 0, 0);
    let count = |e: &Engine| e.summary("mock-gpu-nvidia", &dev, "GPU.Usage.Total", ms(60_000)).map_or(0, |s| s.count);
    until("historial", || count(&e) >= 5);
    let before = count(&e);
    gpu.with(|s| {
        s.sensors.push(sensor("GPU.Fan.0.Speed", Category::Gpu, Unit::Rpm, &DeviceId::pci(1, 0, 0)));
        s.poll = Behaviour::TopologyChanged;
    });
    until("redetección", || gpu.with(|s| s.created) >= 2);
    gpu.poll_as(Behaviour::Normal);
    until("sensor nuevo", || has(&e, "GPU.Fan.0.Speed", Reading::is_valid));
    assert!(count(&e) >= before);
    assert_eq!(e.providers()[0].restarts, 0, "un cambio de hardware no es un fallo");
}

#[test]
fn slow_provider_goes_stale_instead_of_pretending_to_be_current() {
    let gpu = rigs::gpu("nvidia", 1, 100);
    gpu.with(|s| s.value = 5.0);
    let mut c = cfg();
    c.supervisor_tick = Duration::from_secs(30); // el supervisor no interviene
    let e = run_with(c, &[&gpu]);
    until("activa", || has(&e, "GPU.Usage.Total", Reading::is_valid));
    gpu.poll_as(Behaviour::Hang);
    until("obsoleta", || {
        has(&e, "GPU.Usage.Total", |r| matches!(r, Reading::Stale { last: Value::Number(v), .. } if *v == 5.0))
    });
    gpu.poll_as(Behaviour::Normal);
    until("actual", || has(&e, "GPU.Usage.Total", Reading::is_valid));
}

#[test]
fn period_change_respects_provider_minimum() {
    let cpu = rigs::cpu("intel", 4, false);
    let e = run(&[&cpu]);
    until("activa", || has(&e, "CPU.Usage.Total", Reading::is_valid));
    assert_eq!(e.set_period("mock-cpu-intel", GROUP, ms(1)), Some(ms(5)));
    assert_eq!(e.set_period("mock-cpu-intel", GROUP, ms(500)), Some(ms(500)));
    assert_eq!(e.set_period("no-existe", GROUP, ms(500)), None);
    until("periodo nuevo", || get(&e, "CPU.Usage.Total").period_ms == 500);
    std::thread::sleep(ms(50));
    let a = e.providers()[0].polls;
    std::thread::sleep(ms(300));
    assert!(e.providers()[0].polls - a <= 1);
}

#[test]
fn thousands_of_sensors_from_many_providers() {
    let mocks: Vec<_> = (0..20)
        .map(|p| {
            let id = DeviceId::new(format!("dev:{p}"));
            let s = (0..500).map(|i| sensor(&format!("Board.Aux.{i}"), Category::Board, Unit::Volt, &id)).collect();
            Mock::new(&format!("bulk-{p}"), 10, s)
        })
        .collect();
    let mut e = run(&mocks.iter().collect::<Vec<_>>());
    until("10 000 sensores válidos", || e.snapshot().iter().filter(|s| s.reading.is_valid()).count() == 10_000);
    assert_eq!(e.stop(Duration::from_secs(5)), Vec::<String>::new());
}

#[test]
fn stop_releases_everything_and_reports_not_started() {
    let (cpu, gpu) = (rigs::cpu("amd", 2, true), rigs::gpu("nvidia", 1, 100));
    let mut e = run(&[&cpu, &gpu]);
    until("activos", || has(&e, "GPU.Usage.Total", Reading::is_valid) && has(&e, "CPU.Usage.Total", Reading::is_valid));
    assert!(e.stop(Duration::from_secs(2)).is_empty());
    for m in [&cpu, &gpu] {
        assert_eq!(m.with(|s| (s.created, s.stopped)), (1, 1));
    }
    assert!(e.snapshot().iter().all(|s| matches!(s.reading, Reading::ProviderNotStarted | Reading::NotSupported)));
}

#[test]
fn revision_only_moves_when_values_change() {
    let cpu = rigs::cpu("amd", 2, true);
    let e = run(&[&cpu]);
    until("activa", || has(&e, "CPU.Usage.Total", Reading::is_valid));
    std::thread::sleep(ms(50));
    let r = e.revision();
    std::thread::sleep(ms(100));
    assert_eq!(e.revision(), r);
    cpu.with(|s| s.value = 2.0);
    until("cambio", || e.revision() > r);
}

#[test]
fn plan_pauses_what_nobody_needs() {
    let cpu = rigs::cpu("amd", 4, true);
    let gpu = rigs::gpu("nvidia", 1, 100);
    let e = run(&[&cpu, &gpu]);
    let polls = |id: &str| e.providers().into_iter().find(|p| p.id == id).unwrap().polls;
    let ids: Vec<_> = e.providers().into_iter().map(|p| p.id).collect();
    until("ambas fuentes", || polls(&ids[0]) > 2 && polls(&ids[1]) > 2);

    let only = |c: Category| -> Option<Plan> {
        Some(std::sync::Arc::new(
            move |d: &SensorDescriptor| {
                if d.category == c { Interest::Every(ms(20)) } else { Interest::Skip }
            },
        ))
    };
    e.set_plan(only(Category::Cpu));
    assert!(has(&e, "GPU.Usage.Total", |r| *r == Reading::Paused), "nunca un valor viejo ni un cero");
    std::thread::sleep(ms(50));
    let (c, g) = (polls(&ids[0]), polls(&ids[1]));
    std::thread::sleep(ms(200));
    assert_eq!(polls(&ids[1]), g, "la GPU no se consulta");
    assert!(polls(&ids[0]) > c);
    assert_eq!(get(&e, "CPU.Usage.Total").period_ms, 20);
    assert!(has(&e, "GPU.Usage.Total", |r| *r == Reading::Paused), "no caduca ni se reactiva sola");
    assert_eq!(state(&e, &ids[1]), ProviderState::Active);

    e.set_plan(only(Category::Gpu));
    until("GPU reanudada", || has(&e, "GPU.Usage.Total", Reading::is_valid));
    assert!(has(&e, "CPU.Usage.Total", |r| *r == Reading::Paused));
    e.set_plan(None);
    until("todo activo", || has(&e, "CPU.Usage.Total", Reading::is_valid));
}

#[test]
fn plan_survives_restarts_and_applies_from_the_start() {
    let m = rigs::cpu("amd", 4, true);
    let mut e = Engine::new(cfg(), vec![m.factory()]);
    e.set_plan(Some(std::sync::Arc::new(|_: &SensorDescriptor| Interest::Skip)));
    e.start();
    let id = e.providers()[0].id.clone();
    until("activa sin consultar", || state(&e, &id) == ProviderState::Active);
    assert_eq!(e.providers()[0].polls, 0);
    assert!(has(&e, "CPU.Usage.Total", |r| *r == Reading::Paused));

    let all = |_: &SensorDescriptor| Interest::Every(ms(30));
    e.set_plan(Some(std::sync::Arc::new(all)));
    until("lee al reanudar", || has(&e, "CPU.Usage.Total", Reading::is_valid));
    m.poll_as(Behaviour::Fatal);
    until("caída", || e.providers()[0].restarts > 0);
    m.poll_as(Behaviour::Normal);
    until("recuperada", || has(&e, "CPU.Usage.Total", Reading::is_valid));
    assert_eq!(get(&e, "CPU.Usage.Total").period_ms, 30);
}

#[test]
fn slow_provider_keeps_its_own_pace_and_does_not_delay_the_rest() {
    let (cpu, gpu) = (rigs::cpu("amd", 2, true), rigs::gpu("nvidia", 1, 100));
    gpu.poll_as(Behaviour::Slow(ms(60))); // periodo de 10 ms y límite de 100
    let e = run(&[&cpu, &gpu]);
    until("ambos", || has(&e, "GPU.Usage.Total", Reading::is_valid) && has(&e, "CPU.Usage.Total", Reading::is_valid));
    let polls = || {
        let p = e.providers();
        [p[0].polls, p[1].polls]
    };
    let a = polls();
    std::thread::sleep(ms(600));
    let b = polls();
    let (fast, slow) = (b[0] - a[0], b[1] - a[1]);
    assert!((2..=11).contains(&slow), "una consulta tras otra, sin acumular retraso: {slow}");
    assert!(fast >= slow * 2, "{fast} frente a {slow}");
    let g = &e.providers()[1];
    assert_eq!((&g.state, g.restarts, g.failures), (&ProviderState::Active, 0, 0), "lento no es roto");
}

#[test]
fn unplugged_device_disappears_and_comes_back() {
    let gpu = rigs::gpu("amd", 7, 100);
    let e = run(&[&gpu]);
    until("activa", || has(&e, "GPU.Usage.Total", Reading::is_valid));
    let all = gpu.with(|s| {
        s.poll = Behaviour::TopologyChanged;
        (std::mem::take(&mut s.sensors), std::mem::take(&mut s.unsupported))
    });
    until("inventario vacío", || e.devices().is_empty() && e.snapshot().is_empty());
    gpu.with(|s| (s.sensors, s.unsupported, s.poll) = (all.0, all.1, Behaviour::Normal));
    until("de vuelta", || has(&e, "GPU.Usage.Total", Reading::is_valid));
    assert_eq!((e.devices().len(), e.providers()[0].failures), (1, 0));
}

#[test]
fn driver_reset_hits_every_source_of_the_gpu_at_once() {
    let (main, backup, cpu) = (rigs::gpu("nvidia", 1, 100), rigs::gpu("intel", 1, 40), rigs::cpu("amd", 2, true));
    let e = run(&[&main, &backup, &cpu]);
    for _ in 0..3 {
        until("activa", || get_opt(&e, "GPU.Usage.Total").is_some_and(|s| s.reading.is_valid()));
        [&main, &backup].iter().for_each(|m| m.poll_as(Behaviour::DeviceLost));
        until("desconectada", || has(&e, "GPU.Usage.Total", |r| *r == Reading::DeviceDisconnected));
        assert!(has(&e, "CPU.Usage.Total", Reading::is_valid), "lo demás sigue");
        assert_eq!(e.devices().len(), 2, "sigue en el inventario: puede volver");
        [&main, &backup].iter().for_each(|m| m.poll_as(Behaviour::Normal));
    }
    until("la principal otra vez", || get(&e, "GPU.Usage.Total").reading.is_valid());

    fn get_opt(e: &Engine, m: &str) -> Option<SensorSnapshot> {
        e.snapshot().into_iter().find(|s| s.sensor.metric == m)
    }
}

#[test]
fn suspending_the_computer_is_not_a_failure() {
    let (cpu, busy) = (rigs::cpu("amd", 2, true), rigs::gpu("nvidia", 1, 100));
    let c = cfg();
    let clock = c.skipped_ms.clone();
    // Siempre a mitad de una consulta: la suspensión la pilla en curso.
    busy.poll_as(Behaviour::Slow(ms(60)));
    let e = run_with(c, &[&cpu, &busy]);
    until("activos", || has(&e, "GPU.Usage.Total", Reading::is_valid) && has(&e, "CPU.Usage.Total", Reading::is_valid));
    for _ in 0..4 {
        let before: Vec<_> = e.providers().iter().map(|p| p.polls).collect();
        clock.fetch_add(8 * 3600 * 1000, std::sync::atomic::Ordering::Relaxed);
        std::thread::sleep(ms(200));
        let p = e.providers();
        assert!(p[0].polls > before[0] && p[0].polls - before[0] <= 25, "sin ráfaga: {}", p[0].polls - before[0]);
        until("al día", || has(&e, "GPU.Usage.Total", Reading::is_valid));
        for p in &p {
            assert_eq!((&p.state, p.failures, p.abandoned_threads), (&ProviderState::Active, 0, 0), "{}", p.id);
        }
    }
    let old =
        e.history("mock-cpu-amd", &DeviceId::new("cpu:0"), "CPU.Usage.Total", Duration::from_secs(60), e.now_ms());
    assert!(old.iter().all(|(age, _)| *age < 60_000), "la gráfica no mezcla lo anterior");
}

/// Números al azar repetibles.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// Todo falla a la vez mientras varios hilos preguntan y cambian el plan. Dura 3 s; con
/// `FRAMELAY_CHAOS_SECONDS` puede alargarse.
#[test]
fn chaos_never_shows_a_wrong_value_and_everything_recovers() {
    let seconds = std::env::var("FRAMELAY_CHAOS_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    // Cada fuente da un valor propio: si se mezclaran, se notaría. Las dos últimas comparten GPU.
    let mocks: Vec<_> = (0..8u32)
        .map(|i| {
            let id = DeviceId::pci(i.min(6), 0, 0);
            let list = ["GPU.Usage.Total", "GPU.Power"].map(|m| sensor(m, Category::Gpu, Unit::Percent, &id));
            let m = Mock::new(&format!("caos-{i}"), i as u8, list.to_vec());
            m.with(|s| s.value = 10.0 + i as f64);
            m
        })
        .collect();
    let mut e = run(&mocks.iter().collect::<Vec<_>>());
    let end = Instant::now() + Duration::from_secs(seconds);
    let checked = std::sync::atomic::AtomicU64::new(0);
    let check = |e: &Engine| {
        for s in e.snapshot().iter().chain(&e.all_sensors()) {
            let last = match &s.reading {
                Reading::Valid { value: Value::Number(v) } | Reading::Stale { last: Value::Number(v), .. } => *v,
                Reading::Valid { .. } | Reading::Stale { .. } => panic!("tipo inesperado"),
                _ => continue,
            };
            let own: f64 = s.provider.strip_prefix("caos-").unwrap().parse().unwrap();
            assert_eq!(last, 10.0 + own, "{} de {}", s.sensor.metric, s.provider);
            checked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        assert!(e.providers().iter().all(|p| p.abandoned_threads <= cfg().max_abandoned + 1));
    };
    std::thread::scope(|t| {
        for seed in 1..=2 {
            let (e, check) = (&e, &check);
            t.spawn(move || {
                let mut d = Dice(seed * 7919);
                while Instant::now() < end {
                    check(e);
                    match d.roll(6) {
                        0 => e.set_plan(Some(std::sync::Arc::new(|_: &SensorDescriptor| Interest::Skip))),
                        1 => e.set_plan(Some(std::sync::Arc::new(|_: &SensorDescriptor| Interest::Every(ms(5))))),
                        2 => e.prefer_source("GPU.Power", Some("caos-6")),
                        3 => e.prefer_source("GPU.Power", None),
                        _ => e.set_plan(None),
                    }
                    std::thread::sleep(ms(d.roll(4)));
                }
            });
        }
        let mut d = Dice(104_729);
        while Instant::now() < end {
            let b = [
                Behaviour::Normal,
                Behaviour::Transient,
                Behaviour::DeviceLost,
                Behaviour::Fatal,
                Behaviour::Hang,
                Behaviour::Slow(ms(20)),
                Behaviour::TopologyChanged,
                Behaviour::Unavailable,
            ];
            mocks[d.roll(8) as usize].poll_as(b[d.roll(8) as usize].clone());
            std::thread::sleep(ms(d.roll(15)));
        }
    });
    assert!(checked.into_inner() > 100, "se han visto valores");
    e.set_plan(None);
    mocks.iter().for_each(|m| m.poll_as(Behaviour::Normal));
    until("todo recuperado", || {
        let s = e.all_sensors();
        s.len() == 16 && s.iter().all(|s| s.reading.is_valid())
    });
    until("ningún hilo perdido", || e.providers().iter().all(|p| p.abandoned_threads == 0));
    assert_eq!(e.stop(Duration::from_secs(5)), Vec::<String>::new());
}

#[test]
fn a_disabled_source_is_closed_and_comes_back() {
    let (a, b) = (rigs::gpu("nvidia", 1, 100), rigs::cpu("amd", 2, false));
    let (id, never) = (a.factory().0, b.factory().0);
    let mut e = Engine::new(cfg(), vec![a.factory(), b.factory()]);
    e.disable(std::slice::from_ref(&never));
    e.start();
    until("la otra funciona", || has(&e, "GPU.Usage.Total", Reading::is_valid));
    assert_eq!((state(&e, &never), b.with(|s| s.created)), (ProviderState::Disabled, 0), "ni se abre");
    e.disable(std::slice::from_ref(&id));
    until("se cierra", || state(&e, &id) == ProviderState::Disabled);
    assert_eq!((e.all_sensors().iter().filter(|s| s.provider == id).count(), a.with(|s| s.stopped)), (0, 1));
    until("vuelve la otra", || has(&e, "CPU.Usage.Total", Reading::is_valid));
    // Activar y desactivar deprisa, sin esperar a que se cierre.
    for i in 0..21 {
        e.disable(if i % 2 == 0 { &[] } else { std::slice::from_ref(&id) });
    }
    until("queda activa", || has(&e, "GPU.Usage.Total", Reading::is_valid));
    // Colgada: se abandona el hilo y no se sustituye.
    a.poll_as(Behaviour::Hang);
    std::thread::sleep(ms(50));
    e.disable(std::slice::from_ref(&id));
    until("se abandona", || state(&e, &id) == ProviderState::Disabled);
    a.poll_as(Behaviour::Normal);
    let n = a.with(|s| s.created);
    std::thread::sleep(ms(200));
    assert_eq!((state(&e, &id), a.with(|s| s.created)), (ProviderState::Disabled, n));
    e.stop(ms(2000));
    assert_eq!(state(&e, &id), ProviderState::Disabled);
}

/// Da varios valores por consulta, como los fotogramas.
struct Burst;

impl Provider for Burst {
    fn info(&self) -> ProviderInfo {
        let groups = vec![GroupSpec::new(framelay_mock::GROUP, 10, 5)];
        ProviderInfo {
            id: "burst".into(),
            priority: 1,
            needs_admin: false,
            optional: None,
            groups,
            call_timeout: ms(500),
        }
    }
    fn probe(&mut self) -> Compatibility {
        Compatibility::Compatible
    }
    fn start(&mut self) -> Result<Discovery, ProviderError> {
        let mut d = Discovery::default();
        let id = DeviceId::new("x");
        let i = d.sensor(framelay_mock::sensor("Performance.Each", Category::Performance, Unit::None, &id));
        d.long.push((i, 1000));
        Ok(d)
    }
    fn poll(&mut self, _: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        // Las antigüedades se solapan con la consulta anterior: el histórico no debe retroceder.
        (0..5).rev().for_each(|i| out.past(SensorIdx(0), ms(i * 8), i as f64));
        out.past(SensorIdx(0), ms(1), f64::NAN);
        out.number(SensorIdx(0), 0.0);
        Ok(())
    }
    fn stop(&mut self) {}
}

#[test]
fn what_happens_between_two_polls_reaches_the_history() {
    let small = EngineConfig { history_points: 10, ..cfg() };
    let mut e = Engine::new(small, vec![("burst".into(), Box::new(|| Box::new(Burst)))]);
    e.start();
    let history = || e.history("burst", &DeviceId::new("x"), "Performance.Each", ms(60_000), e.now_ms());
    until("más puntos de lo normal", || history().len() >= 50);
    let h = history();
    assert_eq!(h[..5].iter().map(|p| p.1).collect::<Vec<_>>(), [4.0, 3.0, 2.0, 1.0, 0.0]);
    assert!(h.windows(2).all(|w| w[0].0 >= w[1].0) && h.iter().all(|p| p.1.is_finite()), "{h:?}");
    e.stop(ms(2000));
}
