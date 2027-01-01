<p><img src="docs/img/portada.svg" width="100%" alt="Framelay: los FPS, los tirones y todo tu PC, encima del juego"></p>

**Framelay es un monitor de hardware con overlay para quien juega en Windows.** Mide los FPS, cada fotograma, la gráfica, el procesador, la memoria, los discos y la red, y lo enseña sobre el juego. Va por su cuenta: no necesita MSI Afterburner, RTSS ni HWiNFO.

<p><img src="docs/img/overlay.webp" width="100%" alt="El overlay sobre un vuelo por un valle al atardecer: primero el diseño Compacto, luego el Completo y al final una tira fina arriba"></p>

<sub>Grabación real de tres de los diseños incluidos. El «juego» es una escena de prueba propia. Grabar la pantalla la frena a mitad del clip, y el overlay lo delata.</sub>

**[Descargar para Windows](https://github.com/Manolilloo/framelay/releases/latest/download/Framelay-Setup.exe)** · [Empezar](#empezar) · [El editor](#móntalo-pieza-a-pieza) · [Lo que gasta](#lo-que-gasta) · [Tus datos](#tus-datos) · [Lo que aún no hace](#lo-que-aún-no-hace)

## La media no se entera de los tirones

<p><img src="docs/img/ritmo.svg" width="100%" alt="Una barra por fotograma: la media dice 140 FPS, pero unos pocos fotogramas largos son los tirones que notas"></p>

<sub>Ilustración con datos de ejemplo.</sub>

Un segundo a 140 FPS puede esconder un parón que notas en las manos. Por eso Framelay dibuja **una barra por cada fotograma** y pinta en naranja los que tardan 1,8 veces lo normal o más.

## Doce diseños para empezar

<p><img src="docs/img/disenos.webp" width="100%" alt="Los doce diseños incluidos: Compacto, Completo, Tira, Solo FPS, Pulso, Isla, Aros, Directo, Mosaico, Arco, Niveles y Clásico"></p>

<sub>La galería del programa. Los FPS son de ejemplo hasta que abres un juego; lo demás, de este equipo.</sub>

Desde una sola cifra hasta un panel completo, pasando por un cuentarrevoluciones, un rótulo de directo o una isla que se abre sola cuando algo va al límite. Pulsa **+ Nuevo**, elige uno y cámbialo a tu gusto.

## Móntalo pieza a pieza

<p><img src="docs/img/editor.webp" width="100%" alt="En el editor se arrastra una gráfica nueva al panel, se pasa a barras, se pinta de violeta, se lleva el panel a otra esquina y se prueba sobre un atardecer"></p>

Arrastra lo que quieras ver y déjalo donde quieras. El editor y el overlay se dibujan con el mismo código, así que lo que ves al editar es lo que sale en el juego.

- **Dieciséis piezas** para cambiar un diseño o montar el tuyo: cifras, gráficas, barras, consejos, aros, columnas, fichas…
- **Cada una, a tu gusto:** qué dato enseña, su color, su tamaño y a partir de qué valor avisa.
- **Un overlay para cada juego**, con todos los diseños que quieras.
- **Se comparten con un código** que solo lleva el diseño, nada de tu equipo.

Mientras juegas se maneja con el teclado, y las teclas se pueden cambiar:

| Tecla | Qué hace |
|---|---|
| <kbd>Ctrl</kbd> <kbd>Mayús</kbd> <kbd>F9</kbd> | Mostrar u ocultar el overlay |
| <kbd>Ctrl</kbd> <kbd>Mayús</kbd> <kbd>F10</kbd> | Pasar al siguiente diseño |
| <kbd>Ctrl</kbd> <kbd>Mayús</kbd> <kbd>F11</kbd> | Mostrar u ocultar las gráficas |
| <kbd>Ctrl</kbd> <kbd>Mayús</kbd> <kbd>F8</kbd> | Cambiar de perfil |

## Vuelve al momento del tirón

<p><img src="docs/img/inicio.webp" width="100%" alt="El panel de inicio en directo. Al pasar el ratón por la gráfica de FPS, todas las cifras retroceden a ese instante"></p>

El panel de inicio guarda el último minuto. Pasa el ratón por la gráfica y **todas las cifras retroceden a ese instante**: qué hacían la gráfica, el procesador y la memoria justo cuando se notó.

## Lo que gasta

<p><img src="docs/img/consumo.svg" width="100%" alt="Overlay 1 % de un núcleo y 13 MB; motor 1,4 % y 36 MB; icono junto al reloj 0 % y 2,4 MB; ventana abierta en Inicio 3,3 % y 68 MB"></p>

<sub>Medido en un Ryzen 7 9800X3D con una RTX 5080. El porcentaje es de <b>un</b> núcleo, no del procesador entero.</sub>

Es nativo, en Rust y Direct2D, sin un navegador dentro. Al cerrar la ventana se devuelve toda su memoria: solo quedan el motor, el overlay y el icono junto al reloj.

## Tres reglas

- **Si no hay dato, lo dice.** Un sensor que falta sale como «—» o «sin sensor», nunca como un cero.
- **No toca el juego.** No inyecta código, no lee su memoria y no engancha el teclado. Aun así, nadie puede prometer que ningún antitrampas proteste, y no se ha probado con juegos en línea protegidos.
- **Solo mira.** No cambia frecuencias, voltajes ni ventiladores.

## Empezar

1. Descarga **[Framelay-Setup.exe](https://github.com/Manolilloo/framelay/releases/latest/download/Framelay-Setup.exe)** y ábrelo. Se instala solo para tu usuario, sin administrador.
2. Windows avisará de que no conoce el programa, porque no está firmado. Pulsa **Más información** y luego **Ejecutar de todas formas**.
3. Pon el juego en **ventana sin bordes**. En pantalla completa exclusiva, Windows no deja dibujar encima.

¿Prefieres no instalar nada? Descarga **[Framelay-Portable.zip](https://github.com/Manolilloo/framelay/releases/latest/download/Framelay-Portable.zip)**, descomprímelo y abre `Framelay.exe`. Dentro está también `Comprobar equipo.cmd`, que guarda un informe de tu hardware por si algo no sale bien.

Funciona en Windows 11 de 64 bits. En Windows 10 debería, pero no se ha probado.

<details>
<summary><b>¿No salen los FPS?</b></summary>
<br>

Para medirlos, Windows exige un permiso que muchos usuarios no tienen. Framelay te avisa:

1. Pulsa **Activar FPS** en la ventana y acepta el aviso de Windows.
2. Cierra la sesión de Windows y vuelve a entrar.

Solo se hace una vez. Lo que cambia es que tu usuario entra en el grupo «Usuarios del registro de rendimiento», y nada más. Para deshacerlo, en PowerShell como administrador:

```powershell
Remove-LocalGroupMember -SID S-1-5-32-559 -Member (whoami)
```

</details>

## Tus datos

- **Por su cuenta solo se conecta a GitHub, para actualizarse.** No envía nada: descarga la versión nueva, comprueba que lleva la firma de Framelay y la instala cuando no hay ningún juego ni la ventana abierta. Se apaga en Ajustes.
- **«Avisar de un fallo» envía lo que escribes, y solo al pulsar Enviar**: tu mensaje, tu nombre si lo pones y la versión de Framelay. Va a un buzón en Cloudflare, que lo borra a los 180 días, y a un canal privado de Discord.
- **El botón de la taza solo abre una web**, la de Ko-fi, en tu navegador y cuando lo pulsas. Framelay no se conecta a ella ni sabe si has donado.
- **Solo pide administrador si pulsas un botón que lo necesita**, como «Activar FPS» o la temperatura del procesador. Esta última descarga PawnIO del GitHub de su autor.
- Los ajustes están en `%APPDATA%\Framelay` y el registro en `%LOCALAPPDATA%\Framelay`. El historial solo vive en memoria.
- El informe de diagnóstico lleva modelos, sensores y lecturas, sin tu nombre, el del equipo ni números de serie.
- Para quitarlo, desinstálalo desde los ajustes de Windows. Si usas el ZIP, pulsa «Cerrar todo» en el icono junto al reloj y borra la carpeta. Tus ajustes se quedan en las dos carpetas de arriba, por si vuelves.

## Lo que aún no hace

Es una versión temprana. Funciona, pero conviene saber esto:

- La **temperatura del procesador** necesita un driver aparte, [PawnIO](docs/PLAN-PAWNIO.md), porque Windows no la da. Se instala con el botón «Activar» de Ajustes. Solo se ha probado con un Ryzen 7 9800X3D, y algún antitrampas, como FACEIT, puede bloquearlo.
- Probado a fondo solo en un PC con NVIDIA y una gráfica AMD integrada. **Intel está simulado**, sin probar en una de verdad.
- Los fotogramas llegan al overlay con entre 0,5 y 1,7 s de retraso.
- En **pantalla completa exclusiva** el overlay sale en otro monitor. Si solo hay uno, lo normal es que no se vea.
- Un lector de pantalla no puede leer la ventana. Con el teclado sí se maneja entera.

La lista completa está en [Estado](docs/ESTADO.md).

## Por dentro

<p><img src="docs/img/piezas.svg" width="100%" alt="Windows, NVML, ADLX, IGCL y PresentMon alimentan al motor, que reparte los datos por una API local al overlay y a la ventana"></p>

Son tres programas: `Framelay.exe` es la ventana, `framelay-overlay.exe` lo que sale sobre el juego y `framelay-cli.exe` el motor. Si la ventana falla, el overlay sigue; si falla una fuente, las demás también. La ventana solo usa la [API local](docs/API.md), así que puedes hacer la tuya.

<details>
<summary><b>Para desarrolladores: pruebas y documentos</b></summary>
<br>

Necesitas [Rust](https://rustup.rs) 1.100 o posterior y las herramientas de C++ de Visual Studio. Para el instalador, además, [Inno Setup 6](https://jrsoftware.org/isinfo.php).

```powershell
git clone https://github.com/Manolilloo/framelay
cd framelay
.\tools\portable.ps1     # el programa, en target\portable\Framelay
.\tools\publicar.ps1     # el instalador y el ZIP, en target\publicar
```

Antes de enviar un cambio:

```powershell
.\tools\cargo.ps1 test --workspace
.\tools\cargo.ps1 clippy --workspace --all-targets -- -D warnings
```

Las comprobaciones con el programa real están en `tools/verify`; las grabaciones y los gráficos de esta página se hacen con `tools/readme`.

| Documento | De qué va |
|---|---|
| [Arquitectura](docs/ARQUITECTURA.md) | Qué se eligió y qué se descartó |
| [Módulos](docs/MODULOS.md) | Las piezas y sus contratos |
| [Interfaz](docs/INTERFAZ.md) | Cómo está hecha la ventana y qué opciones tiene un diseño |
| [Consola](docs/CONSOLA.md) | Lo mismo, sin ventana |
| [Seguridad](docs/SEGURIDAD.md) | Permisos, antitrampas y licencias |
| [Verificación](docs/VERIFICACION.md) | Qué está probado y qué no |

</details>

## Apoyar el proyecto

Si Framelay te ha ayudado a dar con un tirón, puedes [invitarme a un café](https://ko-fi.com/manolilloo). La taza de la ventana lleva al mismo sitio.

## Con ayuda de

[PresentMon](https://github.com/GameTechDev/PresentMon) de Intel para los fotogramas, [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) para los sensores opcionales y la letra [Geist](https://github.com/vercel/geist-font). Sus licencias están en [LICENCIAS-DE-TERCEROS.txt](LICENCIAS-DE-TERCEROS.txt).

## Licencia

[MIT](LICENSE): puedes usar, cambiar y repartir Framelay, también en proyectos comerciales, si conservas el aviso de autor. Lo hecho por otros mantiene su propia licencia.
