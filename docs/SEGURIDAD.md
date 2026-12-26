# Seguridad y compatibilidad

Lo marcado con ✔ lo vigila una prueba que falla si deja de cumplirse.

## Permisos

- **El programa funciona sin administrador.** ✔ Si se abre como administrador, el informe lo avisa.
- **Solo lo pide si se pulsa un botón**, con el aviso normal de Windows y para una sola cosa. Todo lo que cambia algo está en `framelay-setup`. ✔
- **«Activar FPS»:** Windows solo deja medirlos a los miembros de «Usuarios del registro de rendimiento». El botón añade a ese grupo al usuario que lo pide, y nada más. Vale a partir del siguiente inicio de sesión.
- **«Activar» la temperatura del procesador:** instala PawnIO, descargado de su autor y con la huella comprobada, copia el lector en «Archivos de programa» y crea la tarea de Windows `Framelay\Sensores`, que lo abre cuando hace falta. Antes intenta crear un punto de restauración. Probado en un equipo; `tools\publicar.ps1 -Sensores` lo incluye.
- El motor solo hace caso al lector si su canal lo ha creado un administrador. Los usuarios del equipo pueden poner en marcha la tarea, pero no cambiarla.
- **Un límite:** Framelay se instala en una carpeta del usuario. Otro programa suyo podría cambiarlo antes de aceptar el aviso, como con cualquier programa instalado así.
- **El auxiliar solo habla, nunca escucha.** Su canal es de un único sentido: no se le puede pedir nada. ✔ Se cierra tras un minuto sin uso.

## Solo monitorización

- Ninguna función que cambie frecuencias, voltajes, límites o ventiladores. De los drivers de NVIDIA e Intel solo se llaman funciones de consulta. ✔ ADLX, de AMD, se usa por posición y no por nombre: esa parte está revisada a mano.
- La API no tiene ninguna orden que toque el hardware.

## Antitrampas

El programa **no** hace nada de esto: ✔

- inyectar código, leer o escribir la memoria de otro proceso;
- enganchar teclas, ratón o ventanas (las teclas usan `RegisterHotKey`);
- cargar drivers propios.

De un juego solo se pide el permiso mínimo de Windows (`PROCESS_QUERY_LIMITED_INFORMATION`), que sirve para saber su nombre y si sigue abierto. El overlay es una ventana normal, y los FPS salen de los eventos de Windows.

**Esto reduce el riesgo, pero nadie puede prometer que ningún antitrampas proteste.** No se ha probado con juegos en línea protegidos. PawnIO añade un riesgo propio: ver su [plan](PLAN-PAWNIO.md).

## Código de terceros

- **PresentMon** solo se ejecuta si su SHA-256 es el esperado. Queda bloqueado mientras se usa: nadie puede cambiarlo entre la comprobación y el arranque. ✔
- **DLL de los drivers y de Windows:** solo desde System32. Una copia falsa junto al programa no se carga. ✔
- **Bibliotecas:** versiones fijadas con su hash en `Cargo.lock` y `packages.lock.json`. El 24-12-2026, ninguno de los 63 paquetes tenía avisos en [OSV](https://osv.dev).
- **Sin datos de quien lo compila:** hay que compilar con `tools/cargo.ps1`, que quita de los programas la ruta de la carpeta y, con ella, el nombre del usuario. ✔

## Actualizaciones

- **Solo se habla con GitHub** ✔, por HTTPS, a los 20 segundos de abrir y cada 6 horas. Son descargas de archivos públicos: no se envía ningún dato. Solo la ventana abre el motor con `--updates`; sin eso no hay ninguna conexión. ✔
- **Firma.** La ficha de cada versión va firmada con ECDSA P-256 y el programa solo acepta la de su autor. Dentro van el tamaño y la huella SHA-256 de cada archivo. Se comprueba al descargar y justo antes de instalar, con el archivo bloqueado. ✔
- **Nunca vuelve a una versión anterior** ✔, ni se instala con un juego o la ventana abiertos. Si falla dos veces, deja de intentarlo sola.
- **Si algo sale mal**, la copia portátil recupera los archivos que había ✔ y Framelay se vuelve a abrir.
- **La clave privada** está solo en el equipo del autor, fuera del proyecto. Quien se la llevara podría publicar versiones falsas si además entrara en la cuenta de GitHub. Si se pierde, habrá que instalar a mano una versión con otra clave.
- Se apagan en Ajustes, o con `auto_update = false` en `[global]`.
- **«Invítame a un café» no es una conexión del programa:** al pulsarlo, Windows abre la página de Ko-fi en el navegador. La dirección es fija y no lleva ningún dato. ✔

## Licencias

Framelay tiene licencia **MIT** ([LICENSE](../LICENSE)), que también debe ir con el programa.

`LICENCIAS-DE-TERCEROS.txt` debe acompañar siempre al programa. Lo genera `tools/licencias.py`, que falla si aparece una licencia sin revisar.

| Qué | Licencia | Se puede repartir |
|---|---|---|
| Bibliotecas de Rust | MIT, Apache-2.0 y Unicode-3.0 | Sí, con el aviso |
| PresentMon | MIT | Sí, con el aviso |
| LibreHardwareMonitor y afines | MPL-2.0 | Sí, sin modificar e indicando dónde está su código |
| Módulos de PawnIO incluidos en ella | LGPL-2.1 | Sí, igual que arriba |
| PawnIO (driver) | GPL-2.0 | **No se incluye**: lo instala cada usuario |
| NVML, ADLX, IGCL | Del fabricante | **No se incluyen**: se usan las que instala su driver |
| Cabecera de Intel IGCL | Propia de Intel | **No se incluye** |

## Compatibilidad

- **Windows 10 u 11 de 64 bits.** Solo se ha probado en Windows 11. En ARM no se ha probado.
- **Nada que instalar:** la biblioteca de Visual C++ va dentro de los programas. ✔ El auxiliar opcional usa el .NET que ya trae Windows.
- Para usarlo en otro equipo basta con copiar juntos `framelay-cli.exe`, `framelay-overlay.exe`, `PresentMon-2.6.1-x64.exe` y los avisos de licencia. ✔

## Instalador

`tools/publicar.ps1` crea `Framelay-Setup.exe`, con Inno Setup, y `Framelay-Portable.zip`.

- **Sin administrador:** instala en `%LOCALAPPDATA%\Programs\Framelay`, solo para el usuario actual. ✔
- **Qué añade a Windows:** un acceso en el menú Inicio, otro en el escritorio si se pide y la entrada para desinstalarlo. Ni servicios, ni drivers, ni arranque automático. Los cambios de permisos solo llegan si se pulsan sus botones.
- **Actualizar y desinstalar** cierran antes el motor, el overlay, la ventana y el icono. ✔
- **Al desinstalar** se conservan los ajustes y el registro del usuario. ✔

## Pendiente

- **Firma digital.** Sin ella, Windows SmartScreen avisará al abrirlo en otro equipo.
- **Probar el lector de temperatura** en otros procesadores y con juegos que lleven antitrampas.
