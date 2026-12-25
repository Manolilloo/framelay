# Plan para instalar PawnIO

**Estado: instalado en el equipo de desarrollo el 25-12-2026, con un punto de restauración antes. Falta probarlo con juegos que lleven antitrampas.**

## Qué es y qué aporta

Un driver firmado que permite a LibreHardwareMonitor leer sensores a los que Windows no da acceso. Sustituye a WinRing0, que tenía fallos de seguridad conocidos.

- **Con PawnIO:** temperatura y voltaje de la CPU, ventiladores, bomba, temperaturas y voltajes de la placa.
- **Sin PawnIO:** todo lo demás ya funciona, incluidos los vatios de la CPU. No es imprescindible.

| | |
|---|---|
| Versión | 2.2.0, del 15-03-2026 |
| Licencia | GPL-2.0 o posterior, con excepción para programas que solo se comunican con él. No lo incluimos en el proyecto |
| Actividad | Código actualizado en agosto de 2026; lo usan LibreHardwareMonitor y Fan Control |
| Archivo oficial | `PawnIO_setup.exe`, 3.410.960 bytes |
| SHA-256 | `1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032` |

## Riesgos

- **Antitrampas.** FACEIT lo bloquea o lo ha bloqueado; el autor lo da por resuelto desde la 2.1.0, pero la página de FACEIT aún lo menciona. Aquí hay instalados Vanguard, BattlEye, Easy Anti-Cheat, EA y Ubisoft, y no FACEIT. No se han encontrado avisos de bloqueo con ellos, pero **eso no garantiza que no los haya**.
- **Pantallazo azul.** La 2.1.0 los causaba al instalarse en Windows Server 2019. El autor lo corrigió en la 2.2.0. No se han visto casos en Windows 11.
- **Seguridad.** Es un acceso potente al hardware. Por defecto solo lo pueden usar programas con administrador, y así debe quedarse.
- **Código.** El driver es abierto; el instalador, no. Se comprueban su hash y su firma.
- **Tu placa.** LibreHardwareMonitor incluye la MPG X870E CARBON WIFI, pero hay usuarios que no ven las RPM o ven ventiladores con el nombre cambiado. Puede que solo funcione una parte.

Este equipo tiene activos el arranque seguro y la integridad de memoria. No se desactivará ninguno: si el driver no es compatible, se desinstala. El disco C: no tiene BitLocker, así que la recuperación no pedirá clave.

## Pasos

Los marcados con 👤 necesitan administrador y los haces tú.

1. 👤 Crear un punto de restauración, en PowerShell como administrador:

   ```powershell
   Checkpoint-Computer -Description "Antes de PawnIO" -RestorePointType MODIFY_SETTINGS
   ```

2. 👤 Comprobar que existe. Windows no crea otro si ya hubo uno en las últimas 24 horas, y falla si la protección del sistema está desactivada. **Sin punto de restauración no se sigue.**

   ```powershell
   Get-ComputerRestorePoint | Select-Object -Last 3
   ```

3. Descargar el instalador oficial en `third_party/pawnio` y comprobar tamaño, SHA-256 y firma digital. Si algo no coincide, se cancela.
4. 👤 Cerrar los juegos y ejecutar el instalador, con la edición normal; nunca la «unrestricted».
5. Comprobar que el driver se ha cargado, sin administrador.
6. 👤 Abrir el auxiliar con `framelay-cli helper start` y aceptar el aviso de Windows. Sin PawnIO instalado, la orden se niega y no pide permiso.
7. Contrastar temperatura de CPU y ventiladores con la BIOS u otra herramienta. Lo que no cuadre no se mostrará.
8. 👤 Probar los juegos con antitrampas que uses.

## Cómo deshacerlo

1. Cerrar el auxiliar y cualquier programa que use PawnIO; si está en uso, la desinstalación falla.
2. 👤 Desinstalar «PawnIO» en Configuración > Aplicaciones, o como administrador:

   ```powershell
   .\third_party\pawnio\PawnIO_setup.exe -uninstall -silent
   ```

3. Reiniciar y comprobar que no queda. Este comando debe dar error:

   ```powershell
   Get-Service PawnIO
   ```

4. Si Windows no arranca: entorno de recuperación > Solucionar problemas > Restaurar sistema > «Antes de PawnIO».

El motor sigue funcionando sin PawnIO, como ahora.

## Con el botón

Desde la 0.2.0 los pasos 3 a 6 los hace el programa al pulsar «Activar» en Ajustes, con un solo aviso de Windows: ver [SEGURIDAD.md](SEGURIDAD.md). El lector queda en «Archivos de programa», que solo cambia un administrador. Probado ese mismo día: ver [VERIFICACION.md](VERIFICACION.md).

`framelay-cli setup sensors off` quita el lector y su tarea. PawnIO se quita aparte, como arriba.

## Fuentes

[PawnIO](https://github.com/namazso/PawnIO) · [versiones](https://github.com/namazso/PawnIO.Setup/releases) · [bloqueo de FACEIT](https://github.com/namazso/PawnIO.Setup/issues/1) · [página de FACEIT](https://support.faceit.com/hc/en-us/articles/360014237259--Forbidden-driver-error-message-and-blocked-drivers) · [pantallazo azul](https://github.com/namazso/PawnIO.Setup/issues/7) · [desinstalación en uso](https://github.com/namazso/PawnIO.Setup/issues/2) · [otros antitrampas](https://github.com/Rem0o/FanControl.Releases/discussions/3537) · [ventiladores de la placa](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/issues/1688)
