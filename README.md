<img src="docs/img/portada.svg" width="100%" alt="Framelay: monitor de hardware y overlay para Windows">

<br>

**Framelay** mide FPS, fotogramas, gráfica, procesador, memoria, discos y red, y lo enseña encima del juego. Es un programa nativo, sin navegador dentro, y no necesita MSI Afterburner, RTSS ni HWiNFO.

<img src="docs/img/app.webp" width="100%" alt="La ventana de Framelay: panel de inicio en directo, y el overlay arrastrado de una esquina a otra y cambiando de diseño">

<sub>Grabación real del programa. El «juego» es una ventana de prueba con tirones a propósito.</sub>

<br>

## La media no se entera de los tirones

<img src="docs/img/ritmo.svg" width="100%" alt="Una barra por fotograma: la media dice 140 FPS, pero dos fotogramas largos son dos tirones">

<sub>Ilustración con datos de ejemplo.</sub>

Un segundo a 140 FPS puede esconder un parón que notas en las manos. Por eso el overlay dibuja **una barra por cada fotograma** y pinta en naranja los que tardan 1,8 veces lo normal o más.

## Móntalo a tu gusto

El overlay está hecho de piezas: cifras grandes, gráficas, barras, memoria, consejos, textos. Se arrastran al panel, se ordenan y se cambia su dato, color, tamaño y aviso. Lo que ves al editar es lo que sale en el juego.

| Diseño incluido | Qué enseña |
|---|---|
| **Compacto** | Los FPS en grande, el ritmo de fotogramas y una barra por componente |
| **Completo** | Además, 1 % low, qué va al límite, VRAM, relojes, disco y red |
| **Tira** | Una línea fina arriba |
| **Solo FPS** | La cifra y nada más |

Puedes hacer los que quieras, darle a cada juego los suyos y pasarle uno a otra persona con un código. Dentro del juego se maneja con el teclado.

| Tecla | Qué hace |
|---|---|
| <kbd>Ctrl</kbd> <kbd>Mayús</kbd> <kbd>F9</kbd> | Mostrar u ocultar el overlay |
| <kbd>Ctrl</kbd> <kbd>Mayús</kbd> <kbd>F10</kbd> | Pasar al siguiente diseño |
| <kbd>Ctrl</kbd> <kbd>Mayús</kbd> <kbd>F11</kbd> | Mostrar u ocultar las gráficas |
| <kbd>Ctrl</kbd> <kbd>Mayús</kbd> <kbd>F8</kbd> | Cambiar de perfil |

## Lo que gasta

<img src="docs/img/consumo.svg" width="100%" alt="Overlay 1,0 % de un núcleo y 13 MB; motor 1,4 % y 36 MB; icono junto al reloj 0 % y 2,4 MB; ventana abierta en Inicio 3,3 % y 68 MB">

<sub>Medido en un Ryzen 7 9800X3D con una RTX 5080. El porcentaje es de <b>un</b> núcleo, no del procesador entero.</sub>

Al cerrar la ventana se devuelve toda su memoria: solo quedan el motor, el overlay y el icono junto al reloj.

## Tres reglas

- **Si no hay dato, lo dice.** Un sensor que falta sale como «—» o «sin sensor», nunca como un cero.
- **No toca el juego.** No inyecta código, no lee su memoria y no engancha el teclado. Aun así, nadie puede prometer que ningún antitrampas proteste, y no se ha probado con juegos en línea protegidos.
- **Solo mira.** No cambia frecuencias, voltajes ni ventiladores. Tampoco pide administrador ni se conecta a Internet.

## Empezar

Necesitas Windows 11, [Rust](https://rustup.rs) 1.100 o posterior y las herramientas de C++ de Visual Studio.

```powershell
git clone https://github.com/Manolilloo/framelay
cd framelay
.\tools\portable.ps1
.\target\portable\Framelay\Framelay.exe
```

`portable.ps1` deja una carpeta que se copia a otro PC y funciona sin instalar nada. No está firmada, así que Windows puede avisar al abrirla.

> **¿No salen los FPS?** Para medirlos sin ser administrador, Windows exige que tu usuario esté en el grupo «Usuarios del registro de rendimiento». Sin eso, todo lo demás funciona.

## Por dentro

<img src="docs/img/piezas.svg" width="100%" alt="Windows, NVML, ADLX, IGCL y PresentMon alimentan al motor framelay-cli, que reparte los datos por una API local a framelay-overlay y a la ventana, Framelay">

Son tres programas en Rust: `Framelay.exe` es la ventana, `framelay-overlay.exe` lo que sale sobre el juego y `framelay-cli.exe` el motor. Si la ventana falla, el overlay sigue; si falla una fuente, las demás también. La ventana y el overlay se dibujan con Direct2D y comparten el mismo código, así que la vista previa es idéntica a lo que sale en el juego.

La ventana solo usa la [API local](docs/API.md), de modo que puedes hacer la tuya. También hay una [versión de consola](docs/CONSOLA.md).

| Documento | De qué va |
|---|---|
| [Arquitectura](docs/ARQUITECTURA.md) | Qué se eligió y qué se descartó |
| [Módulos](docs/MODULOS.md) | Las piezas y sus contratos |
| [Interfaz](docs/INTERFAZ.md) | Cómo está hecha la ventana |
| [Seguridad](docs/SEGURIDAD.md) | Permisos, antitrampas y licencias |
| [Verificación](docs/VERIFICACION.md) | Qué está probado y qué no |

```powershell
.\tools\cargo.ps1 test --workspace
```

## Cómo está

Es una primera versión. Funciona, pero conviene saber esto:

- La **temperatura del procesador**, los ventiladores y la placa necesitan un driver aparte, [PawnIO](docs/PLAN-PAWNIO.md), que no se incluye.
- Probado a fondo solo en un PC con NVIDIA y una gráfica AMD integrada. **Intel está simulado**, sin probar en una de verdad.
- Los fotogramas llegan al overlay con entre 0,5 y 1,7 s de retraso.
- En **pantalla completa exclusiva** el overlay sale en otro monitor; si solo hay uno, lo normal es que no se vea. En ventana sin bordes sale encima del juego.
- Un lector de pantalla no puede leer la ventana. Con el teclado sí se maneja entera.

La lista completa está en [Estado](docs/ESTADO.md).

## Con ayuda de

[PresentMon](https://github.com/GameTechDev/PresentMon) de Intel para los fotogramas, [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) para los sensores opcionales y la letra [Geist](https://github.com/vercel/geist-font). Sus licencias están en [LICENCIAS-DE-TERCEROS.txt](LICENCIAS-DE-TERCEROS.txt).
