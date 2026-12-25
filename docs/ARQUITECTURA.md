# Monitor de hardware y overlay: documento técnico (Fase 0)

Fecha: 24-12-2026. El nombre, Framelay, se eligió el 25-12-2026: antes era `hw-overlay` y los programas empezaban por `hwo`.

Cómo leer las afirmaciones:

- **[Probado]**: medido en el equipo de desarrollo, sin administrador, el 24-12-2026.
- **[Doc]**: leído en documentación, repositorio o licencia oficial.
- **[Pendiente]**: conocimiento técnico o suposición razonable que todavía no se ha comprobado aquí.

---

## 0. Resumen

| Decisión | Elección |
|---|---|
| Lenguaje del núcleo | Rust, compilador MSVC, sin interfaz |
| Sensores de placa y temperatura de CPU | Proceso auxiliar opcional en .NET con LibreHardwareMonitor |
| FPS y frametime | PresentMon (MIT) como proceso hijo |
| GPU NVIDIA | NVML, cargada desde el driver instalado |
| GPU AMD | ADLX, cargada desde el driver instalado |
| GPU Intel | IGCL desde el driver, con Level Zero Sysman como alternativa |
| Respaldo para cualquier GPU | D3DKMT y contadores PDH de Windows |
| Overlay | Proceso separado: ventana nativa con DirectComposition, sin inyección |
| Permisos | Todo sin administrador, salvo el auxiliar de sensores |

Qué obtiene la aplicación en este PC **sin administrador ni drivers**: FPS (validado con un juego DirectX 11), uso y consumo de CPU, casi todas las métricas de la RTX 5080, RAM, red, discos y temperatura de los NVMe.

Qué **no** obtiene así: temperatura y voltaje de CPU, ventiladores, bomba y temperaturas de placa.

---

## 1. Arquitectura propuesta

```text
 Sin administrador                                          Con administrador (opcional)
┌───────────────────────────────────────────────┐         ┌──────────────────────────┐
│ framelay-cli.exe (motor, sin interfaz)        │  pipe   │ framelay-sensors (.NET)  │
│                                               │◄────────│ LibreHardwareMonitor     │
│  Proveedores ─► Registro ─► Selector de fuente│ lectura │ + driver PawnIO          │
│                     │                         │         └──────────────────────────┘
│                     ├─► Histórico/estadística │  stdout ┌──────────────────────────┐
│  Procesos ─► Perfiles ─► API interna          │◄────────│ PresentMon (hijo)        │
│  Hotkeys ───────────────────┘                 │         └──────────────────────────┘
└──────────────────────────────┬────────────────┘
                               │ pipe local (instantáneas + órdenes)
                 ┌─────────────┴─────────────┐
                 ▼                           ▼
       framelay-overlay.exe        Framelay.exe (ventana)
```

Por qué varios procesos:

- **Seguridad:** solo se eleva el componente que lo necesita.
- **Fallos:** si el overlay, .NET o PresentMon se caen, el motor sigue y los reinicia.
- **Evolución:** la interfaz y el overlay consumen la misma API y nunca tocan sensores.

### Módulos

La lista de módulos, sus dependencias y sus contratos están en [MODULOS.md](MODULOS.md), que una prueba compara con el código.

Las dependencias solo van hacia abajo. Cargo rechaza ciclos entre paquetes, así que la regla la vigila el compilador.

### Contrato de un proveedor

```rust
trait Provider: Send {
    fn info(&self) -> ProviderInfo;                    // id, versión, prioridad, permisos
    fn probe(&mut self) -> Compatibility;              // compatible / no compatible + motivo
    fn start(&mut self) -> Result<Vec<SensorDescriptor>, ProviderError>;
    fn poll(&mut self, group: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError>;
    fn stop(&mut self);
}
```

Estados: `NoIniciado → Detectando → Activo ⇄ Degradado → Recuperando`, más `NoCompatible` y `SinRespuesta`. Los reintentos usan espera creciente con límite.

Cada proveedor corre en su propio hilo. Hay dos límites que conviene conocer:

- Un hilo bloqueado dentro de una DLL ajena **no se puede matar con seguridad**. Se marca `SinRespuesta`, se abandona y no se crean hilos nuevos sin límite.
- Un fallo de memoria dentro de una DLL cargada tumbaría el motor. El contrato permite mover cualquier proveedor a otro proceso sin cambiar el núcleo. Se hará con los que resulten inestables.

### Métrica unificada

Cada lectura lleva identificador, nombre, categoría, valor, unidad, tipo, dispositivo, proveedor, marca de tiempo monotónica, estado, calidad y periodo.

```rust
enum Reading {
    Valid(Value),
    SensorUnavailable, TemporaryFailure, DeviceDisconnected,
    ProviderNotStarted, Stale { last: Value, age_ms: u64 }, NotSupported,
}
```

El valor solo existe en `Valid` y `Stale`, de modo que no se puede mostrar un cero cuando falta el sensor: el tipo no lo permite.

### Elegir entre fuentes duplicadas

1. Las lecturas se agrupan por **dispositivo físico** (dirección PCI, LUID, número de disco), nunca por nombre.
2. Se prefiere la fuente elegida en el perfil; después, prioridad, estado y antigüedad.
3. Si la principal falla varias veces, se cambia a la siguiente. Para volver, debe estar estable un tiempo; así no hay saltos continuos.
4. El valor siempre conserva su proveedor de origen. No se promedian fuentes.

Caso real encontrado: D3DKMT devuelve **dos veces la RTX 5080**, una de ellas sin nombre y con valores idénticos. Este PC tiene un monitor virtual de Meta, que es la causa probable. Sin deduplicar aparecería una gráfica fantasma. **[Probado]**

---

## 2. Lenguaje y framework

| Criterio | Rust | C++20 | C# / .NET 10 |
|---|---|---|---|
| Acceso a API de C y Win32 | Bueno (`windows`, oficial de Microsoft) | Directo | Bueno (P/Invoke) |
| ADLX (interfaces C++/C) | Requiere una capa pequeña | Directo | Requiere una capa |
| Errores de memoria y de hilos | Los evita fuera de los bloques `unsafe` | Dependen de la disciplina | Los evita en gran parte |
| Recolector de basura | No | No | Sí |
| LibreHardwareMonitor | Proceso aparte | Proceso aparte | Directo |
| Pruebas y dependencias | Integradas en Cargo | Herramientas aparte | Integradas |
| Ya instalado aquí | **No** | Sí | Sí |

**Recomendación: Rust para motor y overlay, y .NET solo para el auxiliar de sensores.**

El motor combina muchos hilos con DLL de terceros y debe funcionar durante días. Ahí es donde Rust aporta más: el código `unsafe` queda encerrado en cada proveedor.

La ventaja principal de C#, usar LibreHardwareMonitor directamente, se reduce porque sus sensores de bajo nivel necesitan administrador. Habría que separarlo en otro proceso igualmente.

C++ es la alternativa válida si no se quiere añadir Rust. La arquitectura no cambiaría.

---

## 3. Dependencias

| Dependencia | Uso | Licencia | Distribución |
|---|---|---|---|
| `windows-sys` y `windows` (Microsoft) | Win32 en el motor; Direct2D y DirectComposition en el overlay | MIT o Apache-2.0 **[Doc]** | Compilada |
| `serde`, `serde_json` | Informes, IPC | MIT o Apache-2.0 **[Doc]** | Compilada |
| `toml_edit` | Configuración; conserva los comentarios | MIT o Apache-2.0 **[Doc]** | Compilada |
| PresentMon 2.6.1, consola | Fotogramas | MIT **[Doc]** | Junto a la app, con aviso y SHA-256 fijado |
| LibreHardwareMonitorLib 0.9.6 | Sensores | MPL-2.0 **[Doc]** | En el auxiliar, sin modificar; al repartirla hay que incluir la licencia e indicar dónde está su código |
| BlackSharp.Core, DiskInfoToolkit, RAMSPDToolkit-NDD | Las exige la anterior; no se usan | MPL-2.0 **[Doc]** | En el auxiliar, igual que la anterior |
| HidSharp 2.6.4 | La exige LibreHardwareMonitor; no se usa | Apache-2.0 **[Doc]** | En el auxiliar, con aviso |
| PawnIO | Driver de LibreHardwareMonitor | GPL-2.0 o posterior, con excepción **[Doc]** | **No se incluye**; lo instala el usuario |
| NVML / NVAPI | GPU NVIDIA | Bibliotecas de NVAPI: MIT **[Doc]** | NVML no se incluye; viene con el driver |
| ADLX | GPU AMD | MIT **[Doc]** | La DLL viene con el driver |
| IGCL | GPU Intel | Licencia propia de Intel **[Doc]** | La DLL viene con el driver |

Nota sobre IGCL: su licencia permite uso y redistribución "solely for use on Intel platforms". Solo se cargará si hay una GPU Intel. Level Zero (MIT) es la salida si esa condición molesta.

Descartadas:

- **OpenHardwareMonitor:** último cambio en julio de 2024 y sin versiones publicadas en GitHub. LibreHardwareMonitor es su sucesor activo.
- **AMD ADL:** ADLX es el SDK moderno, con licencia MIT y versión 2.0 de diciembre de 2026.
- **Servicio de PresentMon:** añade un servicio de Windows y un instalador de 170 MB. La versión de consola ocupa 1 MB y basta.
- **MSI Afterburner como fuente:** no aporta nada necesario.

---

## 4. Fuentes de telemetría

Latencias medidas en este PC. La segunda lectura inmediata de NVML tarda cerca de 0,001 ms y repite el valor, así que el driver parece guardarla en caché. Consultar muy rápido no da datos más nuevos.

| Fuente | Qué aporta | ¿Admin? | Resultado aquí |
|---|---|---|---|
| NVML | Temperatura, uso, relojes, W, límite, VRAM, RPM, códec, throttling | No | **[Probado]** 0,01–0,26 ms por lectura |
| D3DKMT | Temperatura, RPM, % de potencia y reloj de memoria de cualquier GPU | No | **[Probado]** RTX 5080 y Radeon integrada, menos de 0,3 ms |
| PDH `Processor Information` | Uso, rendimiento y límites por núcleo | No | **[Probado]** |
| PDH `Energy Meter` | Vatios de CPU, paquete y núcleos | No | **[Probado]** unos 61 W de paquete |
| PDH `GPU Engine` | Uso por motor y por proceso | No | **[Probado]** 834 instancias |
| PDH `PhysicalDisk` | Actividad, latencia, velocidad | No | **[Probado]** |
| IOCTL de almacenamiento | Temperatura, desgaste y avisos NVMe | No | **[Probado]** en los dos discos, 0,5–2,4 ms |
| ETW / PresentMon | Fotogramas | No, con el grupo adecuado | **[Probado]** con un juego DirectX 11 real |
| ADLX | GPU AMD | No | **[Probado]** con la Radeon integrada, 0,1 ms; sin probar en una dedicada |
| IGCL | GPU Intel | No | **[Pendiente]** solo contra una DLL simulada |
| LibreHardwareMonitor | Temp. y voltaje de CPU, placa, ventiladores | Sí | **[Pendiente]** requiere PawnIO; sin él devuelve valores falsos, que se descartan |
| HWiNFO | Lo que HWiNFO detecte | Lo decide HWiNFO | **[Pendiente]** no está en ejecución |

### PresentMon

- Se lanza con nombre de sesión propio y CSV por la salida estándar. Nunca se detienen sesiones ajenas.
- Requiere pertenecer a "Usuarios del registro de rendimiento" **[Doc]**. Esta cuenta ya pertenece; **la del amigo puede que no**. Se detectará y se explicará.
- Si el proceso muere de golpe, la sesión ETW puede quedar huérfana. Al arrancar se limpia únicamente la nuestra.
- **Tiempo de GPU por fotograma desactivado por defecto.** Al iniciar esa captura se midió un tirón de 30 a 67 ms en el juego; sin ella, ninguno. Se activa con `--gpu-time`.
- Escribe en UTF-16 o UTF-8 según el tipo de salida. El lector acepta ambos.
- Con OpenGL y Vulkan hay menos información y algo menos de precisión en el tiempo de CPU **[Doc]**.
- Con planificación de GPU por hardware (HAGS), el tiempo de GPU puede salir mayor que el real **[Doc]**.

### Definiciones de rendimiento

| Métrica | Definición |
|---|---|
| FPS | Fotogramas medidos / tiempo de la ventana. Nunca se estima desde el uso de GPU |
| FPS presentados y FPS mostrados | Dos métricas distintas; importa con generación de fotogramas |
| Frametime | Milisegundos entre presentaciones consecutivas de la misma cadena |
| 1 % low | 1000 / media del 1 % de fotogramas más lentos |
| 0,1 % low | Igual con el 0,1 %; con menos de 1000 fotogramas se marca como no disponible |
| P99 | Se publica aparte; no equivale al 1 % low |

Afterburner, CapFrameX y otros no siempre usan la misma definición, por lo que pueden mostrar cifras distintas.

### HWiNFO

Proveedor opcional que lee su memoria compartida si el usuario la activa. En la versión gratuita se apaga a las 12 horas y hay que reactivarla a mano; Pro no tiene ese límite, y la licencia personal no permite uso comercial.

**Sin verificar:** las condiciones para integrar la memoria compartida en otra aplicación. Su web bloquea la consulta automática. No se programará hasta leerlas.

---

## 5. Compatibilidad por fabricante

| Métrica de GPU | NVIDIA | AMD | Intel |
|---|---|---|---|
| Temperatura, uso, relojes, VRAM | NVML **[Probado]** | ADLX | IGCL |
| Vatios | NVML **[Probado]** | ADLX | IGCL, según modelo |
| Límite de potencia | NVML **[Probado]** 360 W | ADLX, según modelo | IGCL, según modelo |
| RPM de ventilador | NVML **[Probado]** los 3 | ADLX | IGCL, según modelo |
| Hotspot | **No disponible en la RTX 5080** | ADLX **[Doc]** | Por comprobar |
| Temperatura de memoria | NVML responde "Not Supported"; NVAPI no documentada da 40 °C | ADLX, según modelo | IGCL, según modelo |
| Voltaje | Solo NVAPI no documentada (0,955 V) | ADLX, según modelo | IGCL, según modelo |
| Throttling | NVML **[Probado]** | Limitado | IGCL |
| Codificación / decodificación | NVML **[Probado]** | PDH | PDH |

Las columnas de AMD e Intel son **[Pendiente]** salvo indicación. ADLX se puede probar aquí con la Radeon integrada, pero no equivale a una gráfica AMD dedicada. **No hay hardware Intel disponible.**

| Componente | Sin administrador | Con auxiliar elevado |
|---|---|---|
| CPU | Modelo, núcleos, uso, frecuencia efectiva, límites, vatios | Temperaturas, voltaje |
| RAM | Uso, disponible, comprometida, caché, módulos, velocidad | — |
| Discos | Todo lo pedido en NVMe | SMART de algunos SATA/USB |
| Placa | Fabricante y modelo | Temperaturas, ventiladores, bomba, voltajes |
| Red | Todo; distingue físicas y virtuales | — |

La compatibilidad de LibreHardwareMonitor con los sensores de la MPG X870E CARBON WIFI está **[Pendiente]**.

---

## 6. Limitaciones conocidas

1. **Temperatura de CPU:** Windows no ofrece aquí ninguna lectura; las zonas térmicas ACPI no devuelven datos **[Probado]**. Hace falta un driver.
2. **Integridad de memoria (HVCI) está activa** en este PC. Se mantiene así. Se descarta WinRing0, el driver vulnerable que usaban las versiones antiguas.
3. **Hotspot de la RTX 5080:** devuelve 255, un valor centinela y no una temperatura **[Probado]**. Se mostrará como no compatible.
4. **NVAPI no documentada** puede cambiar con cualquier driver. Será un proveedor separado, desactivado por defecto.
5. **Ceros engañosos:** D3DKMT da 0 RPM para la Radeon integrada, que no tiene ventilador. Cada proveedor debe distinguir "0 real" de "no existe".
6. **% de potencia de D3DKMT:** *corregido*. La diferencia que se anotó al principio venía de comparar lecturas de momentos distintos. Con lecturas simultáneas coincide con NVML en la RTX 5080 (46,2 % frente a 46,5 %). En otras GPU está sin comprobar, así que se publica como métrica aparte.
7. **PDH:** `GPU Engine` creó 834 instancias; se consultará a 1 s o más y solo si se usa.
8. **ETW:** Windows limita las sesiones simultáneas y las que pueden activar un mismo proveedor **[Pendiente]**. Este PC ya tiene unas 40, varias de monitorización de juegos (FrameView, Discord, iCUE, Steam).

### Overlay: qué esperar en cada modo

La ventana nativa se compone con el escritorio, por lo que depende del **modo de presentación** y no de si el juego usa DX11, DX12, Vulkan u OpenGL.

| Situación | Ventana nativa sin inyección |
|---|---|
| Ventana o sin bordes | Se ve con DX11, DX12, Vulkan y OpenGL **[Probado]** |
| Pantalla completa con optimizaciones de Windows | Debería verse: en realidad es una ventana sin bordes, y DWM retoma la composición cuando hay un overlay **[Doc]** |
| Pantalla completa exclusiva real | **No se garantiza.** Lo normal es que no se vea |

- PresentMon indica el modo real. `Hardware: Legacy Flip` significa que el juego es dueño de la pantalla **[Doc]**: el diagnóstico podrá decir **por qué** no se ve y sugerir el modo sin bordes.
- Mostrar un overlay puede sacar al juego de la ruta directa y añadir una pequeña latencia. Se medirá con PresentMon con y sin overlay.
- No se inyectará código. Ninguna aplicación puede prometer aprobación de todos los anti-cheat.

Técnicas comparadas:

| Técnica | Decisión |
|---|---|
| Ventana por capas con `UpdateLayeredWindow` | **Principal** desde la H7: la mitad de CPU y la sexta parte de memoria, con el mismo efecto en el juego |
| DirectComposition + `WS_EX_NOREDIRECTIONBITMAP` | Respaldo; se revisará si el diseño pide animaciones |
| RTSS mediante su memoria compartida | Aplazado. Se engancha a los juegos y algún anti-cheat puede rechazarlo; no se han encontrado las condiciones de su SDK |
| Widget de Xbox Game Bar | Descartado por ahora: exige una aplicación UWP empaquetada, y Microsoft avisa de que a menudo no puede mostrarse con Vulkan u OpenGL a pantalla completa ([fuente](https://learn.microsoft.com/xbox/game-bar/known-issues)) |
| Inyección o hooks propios | Descartado |

Estilos: `WS_EX_TOPMOST`, `WS_EX_NOACTIVATE`, `WS_EX_TOOLWINDOW` y, para dejar pasar el ratón, `WS_EX_LAYERED | WS_EX_TRANSPARENT`.

### Hotkeys

- `RegisterHotKey` con `MOD_NOREPEAT`, sin hooks ni sondeo. El hilo duerme hasta recibir el mensaje.
- Un duplicado devuelve el error 1409 **[Probado]**: así se detectan conflictos.
- **F12 no se permitirá**: está reservada para el depurador. Las combinaciones con la tecla Windows están reservadas al sistema **[Doc]**.
- Si un juego se ejecuta como administrador o lee el teclado de forma especial, el comportamiento queda **[Pendiente]** de prueba.

---

## 7. Estrategia de rendimiento

| Grupo | Periodo predeterminado |
|---|---|
| Fotogramas | Por eventos; estadísticas publicadas cada 250 ms |
| GPU principal (NVML / ADLX) | 500 ms |
| CPU, RAM, red | 1000 ms |
| Discos (actividad), `GPU Engine` | 1000 ms |
| Placa y ventiladores | 2000 ms |
| Temperatura y SMART de discos | 30 s |
| Inventario de hardware | Al arrancar y cuando cambia un dispositivo |

- El usuario podrá elegir 100, 250, 500, 1000 o 2000 ms. Cada proveedor declara su mínimo útil y se informa si se aplica otro.
- Solo se consultan los grupos que necesita el perfil, el histórico o un cliente conectado.
- El histórico usa buffers circulares de tamaño fijo. No se escribe en disco de forma continua.
- El overlay solo redibuja si cambia el contenido.

Objetivos a verificar, **no resultados**:

| Medida | Objetivo |
|---|---|
| CPU del motor a 1 s | < 0,5 % del total |
| RAM del motor | < 40 MB |
| RAM del auxiliar .NET | < 100 MB |
| Histórico | ≤ 16 MB |
| Logs | ≤ 20 MB con rotación |

---

## 8. Plan de pruebas

- **Unitarias:** estados, unidades, selección de fuente, percentiles, conflictos de hotkeys, perfiles.
- **Con proveedores simulados:** CPU AMD e Intel; GPU NVIDIA, AMD, Intel o ninguna; sensores ausentes o desconectados; errores; proveedor bloqueado; miles de sensores.
- **Reloj simulado:** caducidad, reintentos y suspensión sin esperas reales.
- **Datos grabados:** CSV de PresentMon para comparar FPS y lows con resultados calculados aparte.
- **Integración real en este PC:** contraste con `nvidia-smi` y el Administrador de tareas.
- **Overlay:** foco, clic a través, DPI, monitores, y cada modo de pantalla con su resultado anotado.
- **Estabilidad:** sesiones de varias horas midiendo memoria, handles e hilos.
- **Equipo del amigo:** exportar informe de diagnóstico para validar otro hardware.

Los mocks prueban **nuestra lógica**, no que un driver real funcione. AMD dedicada e Intel seguirán como "sin validar" hasta probarlas en hardware.

---

## 9. Riesgos

| Riesgo | Impacto | Respuesta |
|---|---|---|
| PawnIO no detecta la placa, o el usuario no lo instala | Sin temperatura de CPU ni ventiladores | Es opcional; HWiNFO como segunda vía |
| Un anti-cheat rechaza el driver de sensores | El juego no arranca | El auxiliar se puede desactivar; el motor funciona sin él |
| El auxiliar elevado abre una vía de ataque | Seguridad | Pipe con permisos restringidos, solo lectura, sin órdenes de hardware |
| Un driver actualizado rompe una fuente | Métricas perdidas | Detección en ejecución y respaldo D3DKMT/PDH |
| Una DLL de terceros se cuelga o falla | Hilo perdido o cierre del motor | Vigilancia; aislar en otro proceso |
| Límite de sesiones ETW | Sin FPS | Error explícito; nunca cerrar sesiones ajenas |
| Pantalla completa exclusiva | Overlay invisible | Diagnóstico con el modo de presentación |
| Sin hardware Intel ni AMD dedicado | Errores sin detectar | Mocks, informe exportable y equipo del amigo |

---

## 10. Fases de implementación

| Hito | Contenido | Se cierra cuando |
|---|---|---|
| **H1** | Métricas, contrato, motor, mocks, consola | Un proveedor bloqueado no detiene a los demás |
| **H2** | Windows, NVML, D3DKMT, discos | Las lecturas coinciden con las herramientas de referencia |
| **H3** | PresentMon, histórico, estadísticas | FPS y lows verificados con un juego y con datos grabados |
| **H4** | Procesos, perfiles, hotkeys, configuración | Cambio automático de perfil y teclas en un juego |
| **H5** | ADLX, IGCL, auxiliar LibreHardwareMonitor | ADLX probado con la Radeon integrada; temperatura de CPU real |
| **H6** | IPC, logs, informe, estabilidad | Criterios de la Fase 15 del encargo cumplidos |
| **H7** | Overlay mínimo | Matriz de modos de pantalla rellenada con pruebas reales |
| **H8** | Perfiles completos (fase 8 del encargo) | Cada opción de un perfil comprobada con el overlay real |
| **H9** | Diagnóstico y logs completos (fase 9 del encargo) | Cada suceso de la lista del encargo comprobado |
| **H10** | Pruebas automáticas (fase 10 del encargo) | Cada caso de la lista del encargo tiene prueba |
| **H11** | Arquitectura y mantenimiento (fase 11 del encargo) | Dependencias y contratos escritos, y vigilados por pruebas |
| **H12** | Seguridad y compatibilidad (fase 12 del encargo) | Cada punto del encargo, revisado y con prueba si es posible |
| **H13** | Base para la futura interfaz (fase 13 del encargo) | Las diez funciones previstas se pueden hacer solo con la API |
| **H14** | Hardware de prueba (fase 14 del encargo) | Lecturas contrastadas en este PC, y nada depende de su hardware |
| **H15** | Criterios de aceptación (fase 15 del encargo) | Todos demostrados con el programa real en una sola prueba |

HWiNFO y RTSS se añadirán como opcionales cuando se confirmen sus condiciones.

---

## Fuentes

- [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) · [PawnIO](https://github.com/namazso/PawnIO)
- [PresentMon](https://github.com/GameTechDev/PresentMon) · [consola](https://github.com/GameTechDev/PresentMon/blob/main/README-ConsoleApplication.md) · [servicio](https://github.com/GameTechDev/PresentMon/blob/main/README-Service.md)
- [NVML](https://docs.nvidia.com/deploy/nvml-api/api/group__nvmlDeviceQueries.html) · [NVAPI](https://github.com/NVIDIA/nvapi)
- [ADLX](https://github.com/GPUOpen-LibrariesAndSDKs/ADLX) · [métricas de GPU en ADLX](https://gpuopen.com/manuals/adlx/adlx-sdk-references/adlx-interfaces/performance-monitoring/iadlxgpumetrics/)
- [IGCL](https://github.com/intel/drivers.gpu.control-library) · [Level Zero](https://github.com/oneapi-src/level-zero)
- [RegisterHotKey](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-registerhotkey) · [estilos de ventana](https://learn.microsoft.com/windows/win32/winmsg/extended-window-styles)
- [D3DKMT_ADAPTER_PERFDATA](https://learn.microsoft.com/windows-hardware/drivers/ddi/d3dkmthk/ns-d3dkmthk-_d3dkmt_adapter_perfdata)
- [Optimizaciones de pantalla completa](https://devblogs.microsoft.com/directx/demystifying-full-screen-optimizations/) · [flip model](https://learn.microsoft.com/windows/win32/direct3ddxgi/for-best-performance--use-dxgi-flip-model)
- HWiNFO: [cambios de la versión 7](https://www.hwinfo.com/forum/threads/important-changes-to-hwinfo64-coming-soon.7092/)
- [RTSS](https://www.guru3d.com/download/rtss-rivatuner-statistics-server-download)

Los resultados de la implementación están en [VERIFICACION.md](VERIFICACION.md). Las sondas usadas están en `tools/probes/`. Solo leen datos y se ejecutan con `python -I`.

## Anexo. Decisiones de la H4

- **Módulos:** `config` (archivo y perfiles), `process` (aplicación activa), `hotkeys` y `runtime`, que los une con el motor. La lógica es pura y se prueba sin Windows.
- **Detección:** se mira la ventana activa dos veces por segundo, sin hooks. Del proceso solo se pide el permiso mínimo (`PROCESS_QUERY_LIMITED_INFORMATION`): ni memoria ni módulos.
- **Indicios de juego, por orden:** el perfil (`game = true/false`), la lista de juegos de Windows, una carpeta de biblioteca con pantalla completa, y Direct3D exclusivo. La pantalla completa sola no basta: puede ser un vídeo.
- **Lista de juegos de Windows** (`HKCU\System\GameConfigStore`): no es una API documentada y contiene errores, como Discord. Se lee, nunca se modifica, y hay una lista de excepciones.
- **Juego en segundo plano:** su perfil sigue activo hasta que se cierra.
- **Teclas:** `RegisterHotKey`. Se rechazan las combinaciones que impedirían escribir con AltGr.
- **Dispositivo principal:** si no tiene una métrica, se indica; nunca se muestra la de otro dispositivo en su lugar.
- **Consultas bajo demanda:** los grupos que nadie muestra quedan en estado `Paused`. PresentMon sigue en marcha para no repetir su arranque durante el juego.

## Anexo. Decisiones de la H5

- **Prioridad entre fuentes de GPU:** NVML 100, ADLX e IGCL 90, D3DKMT 40. El auxiliar tiene 30: solo aporta lo que las demás no dan.
- **ADLX e IGCL solo se cargan si hay una GPU de ese fabricante**, y siempre desde System32. Nunca se llama a funciones de ajuste.
- **Identificación:** por dirección PCI, para no duplicar la GPU que también ve D3DKMT. La DLL 1.4 de ADLX no la da, así que se obtiene del identificador Plug and Play.
- **GPU integradas:** se descartan potencia y voltaje. En el 9800X3D, ADLX atribuía a la Radeon en reposo 56–100 W, que son del procesador. En Intel se aplica la misma regla por precaución.
- **Consumo:** `GPU.Power` es el de la tarjeta entera. Si solo se conoce el del chip, el nombre lo indica.
- **IGCL:** da contadores de energía y actividad; vatios y uso se calculan entre dos lecturas. La cabecera de Intel no se incluye por su licencia: las estructuras se comparan con ella mediante `tools/verify/igcl_stub.ps1`.
- **LibreHardwareMonitor sin PawnIO no da error:** devuelve 0 °C, 0 W y 1,55 V. Hay dos barreras: el auxiliar no lee nada si el driver no responde, y el motor descarta valores imposibles.
- **Auxiliar:** solo CPU y placa. No se activan los módulos de RAM ni los controladores USB, que podrían chocar con el software de iluminación.
- **Canal de un solo sentido:** el auxiliar nunca lee de los clientes, así que no se le puede ordenar nada. El motor comprueba que quien responde es su propio ejecutable. Sin clientes durante un minuto, se cierra.
- **Ventiladores:** un conector que siempre ha marcado 0 RPM se muestra como «sin dato», porque puede estar vacío.

## Anexo. Decisiones de la H6

- **Módulos:** `ipc` solo conoce el canal y el protocolo; `runtime` responde con los datos; `diagnostics` tiene registros e informe. Detalles en [API.md](API.md).
- **Sin dependencias nuevas.** Se descarta `tracing`: hacían falta unos pocos sucesos, un límite de tamaño y quitar datos personales, y habría que haber programado esto último igualmente.
- **Registro:** JSON por líneas, 4 archivos de 4 MiB y 200 líneas por minuto como máximo. Solo se anotan cambios; un fallo que se repite se anota cada vez que se duplica el número de intentos. El consumo se anota cada diez minutos.
- **Privacidad:** se quitan usuario, equipo y carpetas personales. De las aplicaciones que no son juegos no se guarda el nombre. En el informe, discos y redes aparecen numerados.
- **Nada se envía.** El informe es un archivo local que el usuario decide si comparte.
- **Una sola instancia** atiende la API y escribe el registro. Otra funciona, pero avisa.
- **¿Se verá el overlay?** Se deduce del modo de presentación que mide PresentMon, igual para cualquier juego. `Hardware: Legacy …` es pantalla completa exclusiva: se avisa y se recomienda «ventana sin bordes». Los demás modos deberían funcionar, a falta de comprobarlo con el overlay real (H7).

## Anexo. Decisiones de la H7

- **Proceso aparte:** `framelay-cli run --overlay` abre `framelay-overlay.exe` y lo reabre si se cierra, con esperas crecientes. Si el motor muere, el overlay se cierra solo.
- **Reparto:** el overlay no lee sensores ni decide qué se muestra; todo llega por la API. Dentro, `model` (textos), `place` (posición y visibilidad) y `recovery` (fallos) no usan Windows y tienen pruebas; `follow`, `window` y `render` son la parte de Windows.
- **Dos técnicas:** `layered` (por software) y `gpu` (Direct2D con DirectComposition). Se preveía al revés, pero las mediciones favorecen a `layered`. Un fallo de dibujo rehace todo desde cero; tras tres seguidos se pasa a `gpu`. La tecla «reiniciar presentación» vuelve a la principal.
- **Dónde se coloca:** dentro de la ventana del juego y en su monitor. Con otras aplicaciones, en la zona libre del escritorio.
- **Cuándo se oculta solo:** juego minimizado, u otra ventana tapando el sitio del overlay mientras el juego no está en uso. Con el juego delante nunca se oculta por su cuenta.
- **Pantalla completa exclusiva:** si hay otro monitor, se muestra en él con el aviso.
- **Sin dato no hay número:** «no disponible», «no compatible» o «—». Un valor caducado se ve atenuado.
- **Aspecto provisional:** texto blanco sobre panel oscuro. Las gráficas se quedan en su valor actual hasta el diseño.

## Anexo. Decisiones de la H8

La H8 es la fase 8 del encargo: perfiles. La base se hizo en la H4; aquí se completa y se comprueba con el overlay.

- **Lo decidido con las teclas se recuerda por aplicación** (visibilidad, página, gráficas y perfil elegido a mano) hasta que se cierra. Antes se perdía al pasar por otra aplicación con perfil. No se guarda en disco: para dejarlo fijo está el perfil.
- **Editar sin abrir el archivo:** `profiles set` y `unset` usan las mismas claves que el archivo y conservan comentarios. El resultado se valida antes de guardar. Las funciones están en `config`, sin nada de consola, para que las use la futura interfaz.
- **Comentarios:** los del final del archivo quedan antes del perfil nuevo, y los que hay sobre un perfil borrado no se pierden.
- **La API interna no escribe perfiles.** Se decidirá con la interfaz; hoy basta con el archivo, que se vigila en marcha.
- **Fuente preferida que no sirve:** se avisa si no existe o si no da esa métrica en este equipo, y se usa la automática.

## Anexo. Decisiones de la H9

La H9 es la fase 9 del encargo: diagnóstico y logs. La base se hizo en la H6.

- **Nada se pierde entre dos miradas.** El registro compara el estado una vez por segundo. Los fallos de las fuentes se cuentan en el motor y los errores de dibujo se guardan hasta anotarlos.
- **El informe da conclusiones** (`diagnosis`): qué va mal, por qué y qué hacer. Lo opcional o voluntario se separa de los problemas. Son reglas sencillas y sin Windows, con pruebas.
- **Discos y redes numerados también en el registro**, no solo en el informe: su identificador reconoce el equipo. Tras conectar uno nuevo, los números del informe y del registro pueden no coincidir.
- **Consumo de los programas hijos** (overlay y PresentMon), con el permiso mínimo de consulta.

## Anexo. Decisiones de la H10

- **Suspensión del equipo.** Si el supervisor lleva más de 5 s sin mirar, el equipo ha estado suspendido: el plazo de las consultas en curso empieza de nuevo. Antes se daban por colgadas.
- **Reloj del motor desplazable** (`EngineConfig::skipped_ms`, solo para pruebas): permite simular ocho horas de suspensión sin suspender el equipo.
- **El sitio del overlay se decide sin Windows** (`place::choose`). `follow.rs` solo reúne los datos, así que se prueban resoluciones, escalas y monitores que este equipo no tiene.

## Anexo. Decisiones de la H11

- **Motor completo sin pantalla** (`session.rs` en `framelay-cli`): une fuentes, teclas, perfiles, API, registro y overlay. La consola solo lo mira. `framelay-cli run --quiet` no escribe nada.
- **Cada fuente dice qué aporta** (`ProviderInfo::optional`). Antes, el diagnóstico suponía que toda fuente con permisos de administrador era la de temperatura del procesador.
- **Gestión de sensores en `slot.rs`**, separada de `Engine`. `runtime` ya no tiene módulos que dependan entre sí en círculo.
- **La documentación se comprueba.** `architecture.rs` lee las tablas de MODULOS.md y API.md: una dependencia o una orden sin documentar hace fallar las pruebas.
- **El overlay conserva sus propios tipos** en vez de compartirlos con el motor, para que puedan cambiar por separado. Una prueba le da mensajes del motor de verdad.

## Anexo. Decisiones de la H12

Las garantías y lo pendiente están en [SEGURIDAD.md](SEGURIDAD.md).

- **Biblioteca de Visual C++ dentro de los programas** (`.cargo/config.toml`). Antes necesitaban `VCRUNTIME140.dll`, que falta en muchos equipos. El consumo medido es el mismo.
- **Opciones del enlazador en `build.rs`:** sin administrador y DLL solo desde System32.
- **PresentMon queda abierto y bloqueado** desde que se comprueba hasta que se deja de usar.
- **El auxiliar no admite código indicado por variables de entorno** (`StartupHookSupport`), y sus paquetes solo se restauran si coinciden con los anotados.

## Anexo. Decisiones de la H13

Qué puede usar la interfaz: [INTERFAZ.md](INTERFAZ.md).

- **La configuración se cambia a través del motor** (`settings.rs`), no escribiendo el archivo. Así hay un único sitio con las reglas, y dos programas no se pisan. Un grupo de cambios se guarda entero o nada, y solo se comprueba el resultado: por eso se pueden intercambiar dos teclas.
- **`watch` va ligado a la conexión.** Si la interfaz se cierra o falla, el motor deja de consultar lo que ella pedía.
- **Una petición no frena a otra:** un grupo de sensores va al ritmo del más rápido (`Interest::Faster`).
- **Desactivar una fuente la cierra con calma** y, si ya estaba desactivada al abrir el motor, no llega a arrancar.
- **Un punto por fotograma:** la fuente entrega varios valores por consulta con su antigüedad (`SampleSink::past`). La hora se calcula sumando intervalos, porque PresentMon los entrega a ráfagas.
- **`style` son claves libres.** Overlay e interfaz podrán añadir opciones de aspecto sin tocar el motor. A cambio, el motor no puede avisar de una clave mal escrita.

## Anexo. Decisiones de la H14

- **Frecuencia nominal por hilo** (`Nominal`). Se corrige con `% of Maximum Frequency`, por si Windows ya la da reducida al arrancar.
- **Una sola sesión de ADLX** (`SPARE`). Al parar la fuente se guarda y la siguiente la reutiliza. Tras un error de lectura se cierra y se abre otra, porque el driver puede haberse reiniciado.
- **Lo que un equipo nunca ha tenido es «no admitido», no un fallo.** Se decide al arrancar cada fuente; solo es un fallo lo que antes funcionaba.
- **El otro equipo se prueba con un informe**, no con acceso remoto: una carpeta sin instalación que escribe `informe.json` para revisarlo y enviarlo a mano.
