use framelay_ipc::{Client, Handler, Server};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

const T: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Fake {
    state: AtomicU64,
    data: AtomicU64,
    gone: AtomicU64,
}

impl Handler for Fake {
    fn state_revision(&self) -> u64 {
        self.state.load(SeqCst)
    }
    fn data_revision(&self) -> u64 {
        self.data.load(SeqCst)
    }
    fn state(&self) -> Value {
        json!(self.state_revision())
    }
    fn data(&self) -> Value {
        json!(self.data_revision())
    }
    fn gone(&self, client: u64) {
        self.gone.store(client, SeqCst);
    }
    fn call(&self, client: u64, cmd: &str, args: &Value) -> Result<Value, String> {
        match cmd {
            "who" => Ok(client.into()),
            "echo" => Ok(args.clone()),
            "big" => Ok(json!("ñ".repeat(3_000_000))),
            "panic" => panic!("simulado"),
            _ => Err(format!("orden desconocida: {cmd}")),
        }
    }
}

fn server(test: &str) -> (String, Arc<Fake>, Server) {
    let name = format!(r"\\.\pipe\framelay-test-{}-{test}", std::process::id());
    let f = Arc::new(Fake::default());
    let s = Server::start(&name, f.clone()).unwrap();
    (name, f, s)
}

#[test]
fn requests_errors_big_replies_and_panics() {
    let (name, _, _s) = server("requests");
    let mut c = Client::connect(&name, T).unwrap();
    let args = json!({ "texto": "línea\ncon salto", "n": [1, null] });
    assert_eq!(c.request("echo", args.clone(), T).unwrap(), Ok(args));
    assert!(c.request("nada", Value::Null, T).unwrap().unwrap_err().contains("desconocida"));
    assert_eq!(c.request("panic", Value::Null, T).unwrap(), Err("error interno".into()));
    assert_eq!(c.request("big", Value::Null, T).unwrap().unwrap().as_str().unwrap().len(), 6_000_000);
    assert!(c.request("echo", Value::Null, T).unwrap().is_ok());
}

#[test]
fn state_arrives_at_once_and_data_only_when_it_changes() {
    let (name, f, s) = server("events");
    let mut c = Client::connect(&name, T).unwrap();
    // Un periodo largo demuestra que el estado no espera al siguiente turno.
    let r = c.request("subscribe", json!({ "period_ms": 30_000 }), T).unwrap().unwrap();
    assert_eq!(r["period_ms"], 30_000);
    let next = |c: &mut Client| c.event(T).unwrap().map(|e| (e["event"].as_str().unwrap().to_owned(), e)).unwrap();
    assert_eq!((next(&mut c).0, next(&mut c).0), ("state".into(), "data".into()));
    f.state.store(7, SeqCst);
    let at = Instant::now();
    s.notifier()();
    let (n, e) = next(&mut c);
    assert_eq!((n.as_str(), &e["state"]), ("state", &json!(7)));
    assert!(at.elapsed() < Duration::from_secs(1), "{:?}", at.elapsed());
    assert_eq!(next(&mut c).0, "data");

    assert_eq!(c.request("subscribe", json!({ "period_ms": 1 }), T).unwrap().unwrap()["period_ms"], 100);
    assert_eq!((next(&mut c).0, next(&mut c).0), ("state".into(), "data".into()));
    assert_eq!(c.event(Duration::from_millis(350)).unwrap(), None, "sin cambios no se envía nada");
    f.data.store(3, SeqCst);
    assert_eq!(next(&mut c).1["data"], 3);
    c.request("unsubscribe", Value::Null, T).unwrap().unwrap();
    f.data.store(4, SeqCst);
    assert_eq!(c.event(Duration::from_millis(250)).unwrap(), None);
}

#[test]
fn the_name_cannot_be_shared_and_is_released() {
    let (name, f, s) = server("name");
    assert!(Server::start(&name, f.clone()).is_err());
    let mut c = Client::connect(&name, T).unwrap();
    c.request("subscribe", Value::Null, T).unwrap().unwrap();
    let at = Instant::now();
    drop(s);
    assert!(at.elapsed() < Duration::from_secs(1), "cerrar con clientes conectados no espera");
    while c.event(T).is_ok() {}
    assert!(Client::connect(&name, Duration::ZERO).is_err());
    drop(Server::start(&name, f).unwrap());
}

#[test]
fn hostile_clients_do_not_disturb_the_rest() {
    let (name, _, _s) = server("hostile");
    let raw = || {
        let end = Instant::now() + T;
        loop {
            // Error 231: el servidor aún está preparando el sitio para el siguiente.
            match std::fs::File::options().read(true).write(true).open(&name) {
                Err(e) if e.raw_os_error() == Some(231) && Instant::now() < end => std::thread::yield_now(),
                r => break r.unwrap(),
            }
        }
    };
    // Pide respuestas enormes y nunca las lee.
    let mut deaf = raw();
    deaf.write_all(b"{\"id\":1,\"cmd\":\"big\"}\n").unwrap();
    // Basura, y una línea que no acaba nunca.
    let mut garbage = raw();
    garbage.write_all(b"\n{]\n[1,2]\n").unwrap();
    let mut endless = raw();
    while endless.write_all(&[b'x'; 4096]).is_ok() {}
    let mut c = Client::connect(&name, T).unwrap();
    let at = Instant::now();
    assert!(c.request("echo", Value::Null, T).unwrap().is_ok());
    assert!(at.elapsed() < Duration::from_millis(500));
    let (mut b, mut text) = ([0u8; 4096], String::new());
    while text.matches("no válida").count() < 3 {
        let n = garbage.read(&mut b).unwrap();
        text += &String::from_utf8_lossy(&b[..n]);
    }
    std::thread::sleep(Duration::from_millis(2300));
    let mut all = vec![];
    assert!(deaf.read_to_end(&mut all).is_err() || all.len() < 6_000_000, "quien no lee se desconecta");
}

#[test]
fn too_many_clients_are_told_and_places_are_reused() {
    let (name, _, _s) = server("many");
    let mut all: Vec<_> = (0..8).map(|_| Client::connect(&name, T).unwrap()).collect();
    assert!(Client::connect(&name, T).is_err());
    all.clear();
    let end = Instant::now() + T;
    while Client::connect(&name, T).is_err() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..200 {
        let mut c = Client::connect(&name, T).or_else(|_| Client::connect(&name, T)).unwrap();
        let _ = c.request("subscribe", Value::Null, T);
    }
}

#[test]
fn each_connection_has_its_number_and_leaves_with_it() {
    let (name, f, _s) = server("who");
    let mut all: Vec<_> = (0..3).map(|_| Client::connect(&name, T).unwrap()).collect();
    let who: Vec<_> = all.iter_mut().map(|c| c.request("who", Value::Null, T).unwrap().unwrap()).collect();
    assert_eq!(who, [1, 2, 3]);
    drop(all.remove(1));
    let end = Instant::now() + T;
    while f.gone.load(SeqCst) != 2 {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(Client::connect(&name, T).unwrap().request("who", Value::Null, T).unwrap(), Ok(4.into()));
}
