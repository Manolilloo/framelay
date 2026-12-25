# Módulos y contratos

Qué hace cada pieza, de cuáles puede depender y cómo se añade una nueva. Una prueba (`crates/host/tests/architecture.rs`) compara las tablas de este documento con el código: si dejan de coincidir, falla.

## Las doce responsabilidades

| Responsabilidad | Dónde está |
|---|---|
| Detección de hardware | `Provider::start` de cada fuente la hace; `Engine::devices` la unifica por dispositivo físico |
| Fuentes de telemetría | `hwo-providers`, un archivo por fuente |
| Gestión de sensores | `hwo-engine`: `slot.rs` (valor, caducidad, ritmo), `select.rs` (elegir entre fuentes), `schedule.rs` y `worker.rs` (cuándo y en qué hilo se consulta) |
| Motor de métricas | `hwo-metrics` (tipos y unidades) y `hwo-engine` (`Engine`) |
| Histórico | `hwo-history` |
| Detección de procesos | `hwo-process` |
| Perfiles | `hwo-config` (qué dice cada uno) y `controller.rs` de `hwo-runtime` (cuál está vigente) |
| Teclas | `hwo-hotkeys` |
| Overlay | `hwo-overlay`, otro programa |
| Ventana y bandeja | `hwo-app`, otro programa |
| Aspecto del overlay y letra | `hwo-osd` |
| Diagnóstico | `hwo-diagnostics` |
| Configuración | `hwo-config`; `settings.rs` de `hwo-runtime` la ofrece a otros programas |

## Dependencias permitidas

| Paquete | Usa |
|---|---|
| `hwo-metrics` | nada |
| `hwo-history` | nada |
| `hwo-hotkeys` | nada |
| `hwo-process` | nada |
| `hwo-ipc` | nada |
| `hwo-provider-api` | `metrics` |
| `hwo-providers` | `metrics`, `provider-api`, `history` |
| `hwo-engine` | `metrics`, `provider-api`, `history` |
| `hwo-config` | `metrics`, `hotkeys` |
| `hwo-runtime` | `metrics`, `engine`, `config`, `process`, `hotkeys`, `ipc` |
| `hwo-diagnostics` | `metrics`, `engine`, `runtime` |
| `hwo-osd` | `metrics` |
| `hwo-overlay` | `osd`, `ipc` |
| `hwo-app` | `osd`, `ipc` |
| `hwo-mock` | `metrics`, `provider-api` |
| `hwo` | `metrics`, `engine`, `providers`, `config`, `process`, `ipc`, `runtime`, `diagnostics` |

Reglas que también vigila la prueba:

- `metrics`, `provider-api`, `history`, `engine` y `config` no llaman a Windows: se prueban enteros con simulaciones.
- Solo `hwo-providers` y `hwo` conocen fuentes concretas. El resto funciona con cualquiera.
- Un programa que muestra datos (el overlay y la ventana) no puede usar el motor ni las fuentes: solo la API. Ver [INTERFAZ.md](INTERFAZ.md).
- Solo `hwo` y `hwo-overlay` escriben en la consola.
- Todas las órdenes de la API están en [API.md](API.md).
- Nadie usa funciones que inyecten, enganchen teclas, cambien el hardware o abran la red: ver [SEGURIDAD.md](SEGURIDAD.md).

`hwo-mock` es solo para pruebas.

## Contratos

| Entre | Contrato | Lo esencial |
|---|---|---|
| Fuente → motor | `Provider`, en `hwo-provider-api` | Un hilo por fuente. Puede fallar, tardar o colgarse sin afectar al resto |
| Motor → quien lo use | `Engine` y `SensorSnapshot` | Cada lectura dice su fuente y su estado. Sin dato no hay número |
| Qué hace falta → motor | `Plan` | Una función que dice, para cada sensor, si se consulta y a qué ritmo |
| Sistema → detección | `System`, en `hwo-process` | Ventana activa y procesos vivos; se sustituye en las pruebas |
| Teclas → Windows | `Registrar`, en `hwo-hotkeys` | Registrar y liberar; se sustituye en las pruebas |
| Teclas, ventanas y archivo → decisión | `Controller` y `Event` | Entran sucesos, sale una `View`. Sin Windows |
| Motor → overlay e interfaz | [API](API.md), versión `PROTOCOL` | Único camino hacia los datos |
| Programa → motor completo | `Session`, en `hwo` | Une todo sin escribir en pantalla. `hwo run --quiet` lo usa sin consola |

## Añadir una fuente

1. Crear `crates/providers/src/mi_fuente.rs` con un `Provider`:
   - `info`: identificador, prioridad (la mayor gana si dos dan lo mismo) y cada cuánto conviene consultarla. `optional` dice qué aporta si se puede prescindir de ella.
   - `probe`: si este equipo es compatible y, si no, por qué.
   - `start`: dispositivos y sensores. Lo que el dispositivo no mide se declara con `unsupported`.
   - `poll`: lecturas de un grupo. Si no hay dato se envía el estado, **nunca un cero**. Lo que ocurre muchas veces entre dos consultas va también al histórico con `past`.
   - `stop`: liberar todo.
2. Añadir una línea en `all`, en `crates/providers/src/lib.rs`.

No hay que tocar nada más: motor, perfiles, overlay, registro e informe la reconocen. Los dispositivos deben usar la misma identidad que las demás fuentes (`DeviceId::pci` para una GPU) para que no aparezcan repetidos.

Solo una categoría nueva, además de CPU, GPU, memoria, disco, red, placa y rendimiento, exige ampliar `Category` en `hwo-metrics`.
