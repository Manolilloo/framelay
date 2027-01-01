//! Descargas por HTTPS con la biblioteca de Windows, que usa el proxy y los certificados del equipo.

use crate::wide;
use std::ffi::c_void;
use windows_sys::Win32::{Foundation::GetLastError, Networking::WinHttp::*};

struct Net(*mut c_void);

impl Net {
    fn new(h: *mut c_void) -> Result<Self, String> {
        // SAFETY: solo lee el último error de este hilo.
        if h.is_null() { Err(format!("sin conexión (error {})", unsafe { GetLastError() })) } else { Ok(Self(h)) }
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        // SAFETY: identificador propio, cerrado una sola vez.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Partes de una dirección: cifrada, servidor, puerto y ruta. Sin cifrar solo vale este mismo equipo,
/// que es como se prueba.
fn parts(url: &str) -> Option<(bool, &str, u16, String)> {
    let (tls, rest) = match url.strip_prefix("https://") {
        Some(r) => (true, r),
        None => (false, url.strip_prefix("http://127.0.0.1:")?),
    };
    let (host, path) = rest.split_once('/')?;
    let path = format!("/{path}");
    if tls {
        (!host.is_empty()).then_some((true, host, 443, path))
    } else {
        Some((false, "127.0.0.1", host.parse().ok()?, path))
    }
}

/// El buzón de quien hace el programa. Solo se usa al pulsar «Enviar» en «Avisar de un fallo».
const MAILBOX: &str = "https://buzon-apps.fastify-amigos.workers.dev/";

/// Lleva un fallo o una idea al buzón: lo escrito, la versión y nada más.
pub fn tell(letter: &str) -> Result<(), String> {
    let l: serde_json::Value = serde_json::from_str(letter).map_err(|_| "el mensaje no se entiende")?;
    let body = serde_json::json!({ "app": "framelay", "kind": l["kind"], "text": l["text"], "name": l["name"],
        "version": env!("CARGO_PKG_VERSION"), "system": "Windows" });
    let (status, said) = post(MAILBOX, body.to_string().as_bytes())
        .map_err(|_| "No se ha podido enviar: no hay conexión. Lo escrito sigue aquí")?;
    if status == 200 {
        return Ok(());
    }
    let why =
        serde_json::from_slice::<serde_json::Value>(&said).ok().and_then(|v| v["message"].as_str().map(str::to_owned));
    Err(why.unwrap_or("El buzón no responde. Prueba en un momento".into()))
}

fn post(url: &str, body: &[u8]) -> Result<(u32, Vec<u8>), String> {
    let (tls, host, port, path) = parts(url).ok_or("dirección no válida")?;
    let null = std::ptr::null();
    let offline = || Net::new(std::ptr::null_mut()).err().unwrap_or_default();
    // SAFETY: como en `get`. El cuerpo vive hasta recibir la respuesta.
    unsafe {
        let session =
            Net::new(WinHttpOpen(wide("Framelay").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null, null, 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 15_000);
        let server = Net::new(WinHttpConnect(session.0, wide(host).as_ptr(), port, 0))?;
        let flags = if tls { WINHTTP_FLAG_SECURE } else { 0 };
        let (verb, path, head) = (wide("POST"), wide(&path), wide("Content-Type: application/json"));
        let r = WinHttpOpenRequest(server.0, verb.as_ptr(), path.as_ptr(), null, null, std::ptr::null(), flags);
        let r = Net::new(r)?;
        let n = body.len() as u32;
        if WinHttpSendRequest(r.0, head.as_ptr(), u32::MAX, body.as_ptr().cast(), n, n, 0) == 0
            || WinHttpReceiveResponse(r.0, std::ptr::null_mut()) == 0
        {
            return Err(offline());
        }
        let (mut status, mut n) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(r.0, what, null, (&raw mut status).cast(), &mut n, std::ptr::null_mut());
        let (mut said, mut got) = (vec![0u8; 4 << 10], 0);
        if WinHttpReadData(r.0, said.as_mut_ptr().cast(), said.len() as u32, &mut got) == 0 {
            return Err(offline());
        }
        said.truncate(got as usize);
        Ok((status, said))
    }
}

/// Contenido de una dirección, si no pasa de `limit` bytes.
pub fn get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let (tls, host, port, path) = parts(url).ok_or("dirección no válida")?;
    // No dice nada de quien lo usa: ni versión, ni equipo.
    let agent = wide("Framelay");
    let null = std::ptr::null();
    let offline = || Net::new(std::ptr::null_mut()).err().unwrap_or_default();
    // SAFETY: cadenas terminadas en nulo y buffers con su tamaño, vivos durante cada llamada. Los
    // identificadores se cierran en orden inverso.
    unsafe {
        let session = Net::new(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null, null, 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000);
        let server = Net::new(WinHttpConnect(session.0, wide(host).as_ptr(), port, 0))?;
        let flags = if tls { WINHTTP_FLAG_SECURE } else { 0 };
        let (verb, path) = (wide("GET"), wide(&path));
        let r = WinHttpOpenRequest(server.0, verb.as_ptr(), path.as_ptr(), null, null, std::ptr::null(), flags);
        let r = Net::new(r)?;
        if WinHttpSendRequest(r.0, null, 0, std::ptr::null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(r.0, std::ptr::null_mut()) == 0
        {
            return Err(offline());
        }
        let (mut status, mut n) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(r.0, what, null, (&raw mut status).cast(), &mut n, std::ptr::null_mut());
        if status != 200 {
            return Err(format!("el servidor ha respondido {status}"));
        }
        let (mut out, mut block) = (vec![], vec![0u8; 64 << 10]);
        loop {
            let mut got = 0;
            if WinHttpReadData(r.0, block.as_mut_ptr().cast(), block.len() as u32, &mut got) == 0 {
                return Err(offline());
            }
            if got == 0 {
                return Ok(out);
            }
            out.extend(&block[..got as usize]);
            if out.len() as u64 > limit {
                return Err("la descarga es más grande de lo esperado".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn only_encrypted_or_from_this_computer() {
        assert_eq!(parts("https://a.b/c/d"), Some((true, "a.b", 443, "/c/d".into())));
        assert_eq!(parts("http://127.0.0.1:81/x"), Some((false, "127.0.0.1", 81, "/x".into())));
        for bad in ["http://a.b/c", "ftp://a/b", "https:///x", "https://a", "http://127.0.0.1.malo.com/x", ""] {
            assert_eq!(parts(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_page_an_error_and_too_much() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/x", l.local_addr().unwrap().port());
        let serve = std::thread::spawn(move || {
            for (status, body) in [("200 OK", "hola"), ("404 No", "nada"), ("200 OK", "demasiado")] {
                let mut c = l.accept().unwrap().0;
                let _ = c.read(&mut [0; 2048]);
                let n = body.len();
                write!(c, "HTTP/1.1 {status}\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n{body}").unwrap();
            }
        });
        assert_eq!(get(&url, 4).unwrap(), b"hola");
        assert!(get(&url, 4).unwrap_err().contains("404"));
        assert!(get(&url, 4).unwrap_err().contains("más grande"));
        serve.join().unwrap();
    }
}
