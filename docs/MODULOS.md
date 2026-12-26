# Módulos y contratos

Qué hace cada pieza, de cuáles puede depender y cómo se añade una nueva. Una prueba (`crates/host/tests/architecture.rs`) compara las tablas de este documento con el código: si dejan de coincidir, falla.

## Las doce responsabilidades

| Responsabilidad | Dónde está |
|---|---|
| Detección de hardware | `Provider::start` de cada fuente la hace; `Engine::devices` la unifica por dispositivo físico |
| Fuentes de telemetría | `framelay-providers`, un archivo por fuente |
| Gestión de sensores | `framelay-engine`: `slot.rs` (valor, caducidad, ritmo), `select.rs` (elegir entre fuentes), `schedule.rs` y `worker.rs` (cuándo y en qué hilo se consulta) |
| Motor de métricas | `framelay-metrics` (tipos y unidades) y `framelay-engine` (`Engine`) |
| Histórico | `framelay-history` |
| Detección de procesos | `framelay-process` |
| Perfiles | `framelay-config` (qué dice cada uno) y `controller.rs` de `framelay-runtime` (cuál está vigente) |
| Teclas | `framelay-hotkeys` |
| Overlay | `framelay-overlay`, otro programa |
| Ventana y bandeja | `framelay-app`, otro programa |
| Aspecto del overlay y letra | `framelay-osd` |
| Diagnóstico | `framelay-diagnostics` |
| Configuración | `framelay-config`; `settings.rs` de `framelay-runtime` la ofrece a otros programas |

## Dependencias permitidas

| Paquete | Usa |
|---|---|
| `framelay-metrics` | nada |
| `framelay-history` | nada |
| `framelay-hotkeys` | nada |
| `framelay-process` | nada |
| `framelay-ipc` | nada |
| `framelay-provider-api` | `metrics` |
| `framelay-providers` | `metrics`, `provider-api`, `history` |
| `framelay-engine` | `metrics`, `provider-api`, `history` |
| `framelay-config` | `metrics`, `hotkeys` |
| `framelay-runtime` | `metrics`, `engine`, `config`, `process`, `hotkeys`, `ipc` |
| `framelay-diagnostics` | `metrics`, `engine`, `runtime` |
| `framelay-osd` | `metrics` |
| `framelay-overlay` | `osd`, `ipc` |
| `framelay-app` | `osd`, `ipc` |
| `framelay-setup` | nada |
| `framelay-mock` | `metrics`, `provider-api` |
| `framelay-cli` | `metrics`, `engine`, `providers`, `config`, `process`, `ipc`, `runtime`, `diagnostics`, `setup` |

Reglas que también vigila la prueba:

- `metrics`, `provider-api`, `history`, `engine` y `config` no llaman a Windows: se prueban enteros con simulaciones.
- Solo `framelay-setup` pide permisos de administrador, cambia algo en Windows o usa Internet, y solo contacta con GitHub. La ventana solo puede pasar una dirección al navegador, la de donaciones, que está en `crates/app/src/support.rs`. El auxiliar de sensores conserva además su arranque manual en `lhm.rs`.
- Solo `framelay-providers` y `framelay-cli` conocen fuentes concretas. El resto funciona con cualquiera.
- Un programa que muestra datos (el overlay y la ventana) no puede usar el motor ni las fuentes: solo la API. Ver [INTERFAZ.md](INTERFAZ.md).
- Solo `framelay-cli` y `framelay-overlay` escriben en la consola.
- Todas las órdenes de la API están en [API.md](API.md).
- Nadie usa funciones que inyecten, enganchen teclas, cambien el hardware o abran la red: ver [SEGURIDAD.md](SEGURIDAD.md).

`framelay-mock` es solo para pruebas.

## Contratos

| Entre | Contrato | Lo esencial |
|---|---|---|
| Fuente → motor | `Provider`, en `framelay-provider-api` | Un hilo por fuente. Puede fallar, tardar o colgarse sin afectar al resto |
| Motor → quien lo use | `Engine` y `SensorSnapshot` | Cada lectura dice su fuente y su estado. Sin dato no hay número |
| Qué hace falta → motor | `Plan` | Una función que dice, para cada sensor, si se consulta y a qué ritmo |
| Sistema → detección | `System`, en `framelay-process` | Ventana activa y procesos vivos; se sustituye en las pruebas |
| Teclas → Windows | `Registrar`, en `framelay-hotkeys` | Registrar y liberar; se sustituye en las pruebas |
| Teclas, ventanas y archivo → decisión | `Controller` y `Event` | Entran sucesos, sale una `View`. Sin Windows |
| Motor → overlay e interfaz | [API](API.md), versión `PROTOCOL` | Único camino hacia los datos |
| Programa → motor completo | `Session`, en `framelay-cli` | Une todo sin escribir en pantalla. `framelay-cli run --quiet` lo usa sin consola |

## Añadir una fuente

1. Crear `crates/providers/src/mi_fuente.rs` con un `Provider`:
   - `info`: identificador, prioridad (la mayor gana si dos dan lo mismo) y cada cuánto conviene consultarla. `optional` dice qué aporta si se puede prescindir de ella.
   - `probe`: si este equipo es compatible y, si no, por qué.
   - `start`: dispositivos y sensores. Lo que el dispositivo no mide se declara con `unsupported`.
   - `poll`: lecturas de un grupo. Si no hay dato se envía el estado, **nunca un cero**. Lo que ocurre muchas veces entre dos consultas va también al histórico con `past`.
   - `stop`: liberar todo.
2. Añadir una línea en `all`, en `crates/providers/src/lib.rs`.

No hay que tocar nada más: motor, perfiles, overlay, registro e informe la reconocen. Los dispositivos deben usar la misma identidad que las demás fuentes (`DeviceId::pci` para una GPU) para que no aparezcan repetidos.

Solo una categoría nueva, además de CPU, GPU, memoria, disco, red, placa y rendimiento, exige ampliar `Category` en `framelay-metrics`.
