# Seguridad y compatibilidad

Lo marcado con ✔ lo vigila una prueba que falla si deja de cumplirse.

## Permisos

- **El programa no necesita administrador ni lo pide.** ✔ Si se abre como administrador, el informe lo avisa.
- **FPS sin administrador:** Windows solo deja medirlos a los miembros de «Usuarios del registro de rendimiento». Si el usuario no está en el grupo, el resto funciona y el informe lo explica. El programa nunca cambia grupos.
- **Una sola excepción, opcional y aparte:** `framelay-sensors.exe`, para temperatura del procesador, ventiladores y placa. Solo se abre con `framelay-cli helper start`, que explica para qué sirve antes del aviso de Windows. Si falta PawnIO no serviría de nada, así que ni siquiera pide permiso. ✔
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
- **Sin red:** no se conecta a nada ni busca actualizaciones. ✔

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
- **Nada que instalar:** la biblioteca de Visual C++ va dentro de los programas. ✔ El auxiliar opcional sí necesita .NET 10.
- Para usarlo en otro equipo basta con copiar juntos `framelay-cli.exe`, `framelay-overlay.exe`, `PresentMon-2.6.1-x64.exe` y los avisos de licencia. ✔

## Instalador

`tools/publicar.ps1` crea `Framelay-Setup.exe`, con Inno Setup, y `Framelay-Portable.zip`.

- **Sin administrador:** instala en `%LOCALAPPDATA%\Programs\Framelay`, solo para el usuario actual. ✔
- **Qué añade a Windows:** un acceso en el menú Inicio, otro en el escritorio si se pide y la entrada para desinstalarlo. Ni servicios, ni drivers, ni arranque automático, ni cambios de grupos.
- **Actualizar y desinstalar** cierran antes el motor, el overlay, la ventana y el icono. ✔
- **Al desinstalar** se conservan los ajustes y el registro del usuario. ✔

## Pendiente

- **Firma digital.** Sin ella, Windows SmartScreen avisará al abrirlo en otro equipo.
- **Auxiliar en «Archivos de programa».** Hoy está en una carpeta que cualquier programa del usuario puede cambiar, y se ejecuta como administrador. `helper start` lo avisa.
