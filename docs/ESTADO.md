# Estado del proyecto

Última actualización: 25-12-2026

| Hito | Estado |
|---|---|
| Fase 0. Investigación y arquitectura | Terminado |
| **H1.** Métricas, contrato, motor, simulaciones, consola | Terminado y probado |
| **H2.** Windows, NVML, D3DKMT, discos, red | Terminado y probado en este PC |
| **H3.** PresentMon, histórico, estadísticas | Terminado; probado con un juego DirectX 11 |
| **H4.** Procesos, perfiles, hotkeys, configuración | Terminado y probado con un juego en primer plano |
| **H5.** ADLX, IGCL, auxiliar LibreHardwareMonitor | Programado. AMD probado con la Radeon integrada; Intel, solo simulado; temperatura de CPU y placa, probada con PawnIO en este PC |
| **H6.** API entre procesos, logs, informe, estabilidad larga | Terminado y probado; falta una sesión de varias horas |
| **H7.** Overlay mínimo | Terminado y probado |
| **H8.** Perfiles completos (fase 8 del encargo) | Terminado y probado con ventanas de prueba |
| **H9.** Diagnóstico y logs completos (fase 9 del encargo) | Terminado y probado |
| **H10.** Pruebas automáticas (fase 10 del encargo) | Terminado; lo que solo está simulado se indica en la verificación |
| **H11.** Arquitectura y mantenimiento (fase 11 del encargo) | Terminado y probado |
| **H12.** Seguridad y compatibilidad (fase 12 del encargo) | Terminado y probado en este PC; antes de repartirlo falta lo indicado en [SEGURIDAD.md](SEGURIDAD.md) |
| **H13.** Base para la futura interfaz (fase 13 del encargo) | Terminado y probado |
| **H14.** Hardware de prueba (fase 14 del encargo) | Terminado en este PC; en otros equipos, solo simulado. Falta el informe de un equipo distinto |
| **H15.** Criterios de aceptación (fase 15 del encargo) | Cumplidos en este PC, con `tools/verify/h15.py`. Es una primera versión del núcleo, no un producto terminado |

Resultados y límites: [VERIFICACION.md](VERIFICACION.md). Uso desde otros programas: [API.md](API.md).

## Limitaciones actuales del código

- Un proveedor en pausa no detecta dispositivos nuevos hasta que se reanuda.
- Con dos GPU, la principal es la que tiene más memoria, no la que usa el juego.
- La ventana dibuja sus propios controles: un lector de pantalla no puede leerla. Con el teclado sí se maneja entera.
- El overlay no se ha probado con escalado de Windows distinto del 100 %, HDR ni cambios reales de resolución: solo la lógica y avisos simulados.
- En pantalla completa exclusiva el overlay sale en otro monitor, con un aviso. Probado con una ventana propia en exclusiva real, no con un juego comercial. Con un solo monitor no está probado, y lo normal es que no se vea.
- Si se mantiene Mayús, Ctrl, Alt o Win, la tecla del overlay no responde: para Windows es otra combinación. Puede notarse al correr o agacharse en un juego.
- Lo que se decide con las teclas se recuerda por aplicación mientras siga abierta (16 como máximo).
- Los discos se identifican por su tabla de particiones. Sin ella, o si están clonados, se usa el número de Windows, que puede cambiar.
- En un portátil con dos GPU, consultar la NVIDIA puede impedir que se apague. Sin probar; se evita con `disabled_sources`.
- La frecuencia media de una CPU híbrida es aproximada: mezcla dos tipos de núcleo. La de cada hilo usa la suya.
- El consumo de CPU por contadores solo cubre el primer zócalo.
- En GPU integradas no se publican potencia ni voltaje: el driver da los del procesador entero.
- Una GPU AMD o Intel conectada en caliente no se detecta hasta reiniciar su fuente.
- El auxiliar solo cubre el primer procesador, y solo se ha probado con un Ryzen 7 9800X3D. De los ventiladores de esa placa solo da las RPM del de la CPU.
- Si otra ventana tapa el juego por completo no hay FPS: Windows deja de mostrarlo y PresentMon no da fotogramas. Vuelven al destaparlo.
- El botón «Activar FPS» está sin probar entero: este equipo ya tiene el permiso. Falta confirmarlo en uno que no lo tenga.
- El histórico solo está en memoria: no hay estadísticas de sesiones anteriores.

## Decisiones pendientes

- [x] PawnIO para temperatura de CPU, ventiladores y placa: instalado y probado el 25-12-2026. [Plan](PLAN-PAWNIO.md).
- [ ] Condiciones de integración de HWiNFO y del SDK de RTSS.
- [ ] Pruebas en GPU AMD dedicada e Intel (necesitan otro equipo). `tools/portable.ps1` prepara la carpeta para hacerlas.

## Versión 0.2.0

Avisa si falta el permiso para medir FPS y lo da con un botón. Se actualiza sola, tanto instalada como portátil. Todo está en el paquete `framelay-setup`.

## Interfaz

Primera versión hecha el 25-12-2026: `Framelay.exe`, con la mezcla elegida de los bocetos Nocturno y Consola. El mismo día se añadió el editor por piezas. Probada y aprobada ese día por quien la encargó; **falta confirmarla dentro de un juego comercial.** Cómo está hecha y qué gasta: [INTERFAZ.md](INTERFAZ.md).
