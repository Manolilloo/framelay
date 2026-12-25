# Verificación en el equipo de desarrollo

Fecha: 24-12-2026. Ryzen 7 9800X3D, RTX 5080, Windows 11, sin administrador, con un juego DirectX 11 en marcha.

## Motor frente a fuentes independientes

Unos 20 segundos, medidos a la vez (`tools/verify/compare.py`).

| Métrica | Motor | Referencia | Diferencia |
|---|---|---|---|
| FPS | 157,21 | 157,67 (otra captura de PresentMon) | -0,29 % |
| Uso de CPU | 34,19 % | 33,94 % (`GetSystemTimes`) | 0,73 % |
| GPU: temperatura | 47,65 °C | 47,75 °C (`nvidia-smi`) | -0,20 % |
| GPU: consumo | 167,43 W | 167,77 W (`nvidia-smi`) | -0,21 % |
| GPU: uso | 72,30 % | 73,03 % (`nvidia-smi`) | -0,99 % |
| GPU: frecuencia | 2820 MHz | 2820 MHz (`nvidia-smi`) | 0,01 % |
| VRAM | 8402 MiB | 8402 MiB (`nvidia-smi`) | -0,01 % |
| RAM | 24,93 GiB | 24,82 GiB (WMI) | 0,43 % |
| Espacio libre en C: | 251,39 GB | 251,39 GB (`Get-Volume`) | 0,00 % |

`nvidia-smi` también usa NVML: confirma que se lee e interpreta bien, no que el sensor sea exacto.

El 1 % low, 0,1 % low y P99 se comprobaron con los mismos 3000 fotogramas reales, calculados aparte en Python. Coinciden, y es una prueba automática.

La frecuencia de CPU, los discos, la red y la RAM se contrastan con cargas de tamaño conocido en [Equipo de desarrollo](#equipo-de-desarrollo-y-otros-equipos-h14).

**Sin contrastar con otra fuente:** vatios de CPU y temperatura de los NVMe.

## Efecto sobre el juego

Se midió con una captura independiente (`tools/verify/hitch*.py`).

| Situación | Frametime máximo |
|---|---|
| Arrancar el motor, versión inicial | 55–67 ms (3 de 3 arranques) |
| Arrancar PresentMon sin tiempo de GPU | 7–9 ms (6 de 6) |
| Arrancar el motor, versión corregida | 8,15 ms (3 arranques) |
| Resto de la captura | 11,35 ms |

En otra captura de 55 s aparecieron dos bloqueos del juego, de 3,4 s y 0,4 s, y 1,3 s a 30 FPS. No coinciden con arranques ni paradas y parecen una carga del juego, pero la causa no se confirmó. No se repitieron en los 42 s siguientes.

## Fallos provocados

`tools/verify/robustness.py`:

| Prueba | Resultado |
|---|---|
| Matar PresentMon | Los FPS vuelven en 2,6–3,6 s, sin ceros |
| Segunda instancia | Se explica el motivo y no interfiere |
| Matar el motor | PresentMon termina solo |
| Arrancar tras ese cierre | Mide y limpia la sesión ETW huérfana |
| Cierre normal | No deja sesión ETW ni procesos |

## Consumo

| | Medido | Objetivo |
|---|---|---|
| CPU del motor | 0,03 % del total | < 0,5 % |
| CPU de PresentMon | 0,03 % del total | — |
| Memoria privada del motor | 31–32 MiB | < 40 MB |
| Memoria residente del motor | 44 MiB | — |
| Memoria privada de PresentMon | 8 MiB | — |

En 52 s, los handles pasaron de 233 a 234 y la memoria se estabilizó. **No sustituye a la prueba de varias horas**, que sigue pendiente.

## Detección, perfiles y teclas (H4)

`tools/verify/h4.py`, con el programa real y pulsaciones simuladas de F13 a F20:

| Prueba | Resultado |
|---|---|
| Las 8 acciones responden a su tecla | Sí, en 49 ms como máximo |
| Teclas ocupadas por otro programa | Se avisa; el dueño las conserva |
| Archivo con un error | Se avisa y sigue la configuración anterior |
| Cambiar teclas con el programa en marcha | Se aplican y se liberan las antiguas |
| Crear y borrar un perfil para la aplicación activa | Se aplica sin reiniciar y conserva los comentarios |
| Cerrar | Libera todas las teclas en 0,1 s |
| Baldur's Gate 3 en primer plano | Reconocido como juego en 0,11 s |

Consultar solo lo que se muestra reduce el trabajo del motor. En millones de ciclos por segundo (un núcleo son unos 5000), sin contar PresentMon: página de dos métricas, 14–16; overlay oculto, 9–13; todo, 32–33.

Repetido con Baldur's Gate 3 en primer plano, a unos 157 FPS: detectado en 0,11 s, las 8 teclas responden dentro del juego en 50 ms como máximo, y el frametime más alto fue de 11,4 ms. La diferencia de consumo se mantiene: 18, 11 y 34 millones de ciclos.

## AMD, Intel y auxiliar de sensores (H5)

| Prueba | Resultado |
|---|---|
| Radeon integrada, ADLX frente a D3DKMT | Coinciden: 41 °C y 3000 MHz de memoria |
| Consumo de la Radeon según ADLX | **Falso:** 56–100 W en reposo, del procesador. Ya no se publica |
| 45 s con ADLX | 10,1 MiB (10,0 a los 10 s) y 329 handles (328) |
| Estructuras de Intel frente a su cabecera oficial | Coinciden los 13 tamaños y posiciones comprobados |
| Fuente de Intel completa contra una DLL simulada | Correcta. **No equivale a probar una GPU Intel** |
| Auxiliar sin PawnIO | Lo explica y no publica nada |
| Auxiliar de prueba que finge tener PawnIO | El motor descarta los 10 valores falsos |
| Otro ejecutable en el mismo canal | Se ignora |
| Escribir en el canal | Rechazado |
| Cliente que se conecta y no lee | No bloquea a los demás |
| Auxiliar sin clientes | Se cierra solo a los 61 s |

Motor completo durante 45 s: 0,037 % de CPU y 34,4 MiB privados. El auxiliar sin sensores ocupa 9 MiB privados y 37 residentes; falta medirlo leyendo. Se repite con `tools/verify/helper.py`.

## API, registros e informe (H6)

| Prueba | Resultado |
|---|---|
| Página, estado, historia y acciones desde otro proceso | Correctos |
| Cambio de estado hacia el overlay | Llega sin esperar al siguiente envío |
| Cliente que no lee, basura o una línea sin fin | Se desconecta o recibe un error; los demás no lo notan |
| Segunda instancia del motor | Funciona y avisa; no toca el registro ni la API |
| Registro lleno, disco con error o línea a medias | Respeta el límite y cuenta lo perdido |
| Informe de este equipo | 18 dispositivos y 199 sensores; sin nombre de usuario ni de equipo |
| Modo de pantalla de Baldur's Gate 3 | `Hardware Composed: Independent Flip`: el overlay debería verse |

Doce informes seguidos con el juego a 157 FPS no produjeron ningún fotograma de más de 25 ms. En otra captura de 40 s, durante la prueba de estabilidad, hubo dos de unos 50 ms **sin causa confirmada**. Los tramos fijos a 30 FPS son del propio juego.

**Estabilidad (`tools/verify/soak.py`), 30 minutos** con un cliente fijo a 250 ms y otros 1000 entrando y saliendo:

| Medida | Resultado |
|---|---|
| Memoria privada | De 37,0 a 37,2 MiB |
| Identificadores | 391 al principio y al final |
| Hueco más largo sin datos | 0,28 s |
| Errores, o ceros en temperatura y potencia | Ninguno |

## Overlay (H7)

Scripts: `h7.py` (sobre un juego abierto), `h7_modes.py`, `h7_window.py` y `h7_leaks.py`. El juego fue Baldur's Gate 3 en uso, a 2560×1440 y 158 FPS.

**Dónde se ve.** Comprobado copiando lo que Windows envía al monitor, con el texto dentro:

| Caso | Modo que mide PresentMon | ¿Se ve? |
|---|---|---|
| Baldur's Gate 3 (DX11) | Hardware Composed: Independent Flip | Sí |
| DX11 y DX12 sin bordes | Hardware Composed: Independent Flip | Sí |
| DX11 y DX12 en ventana | Composed: Flip | Sí |
| Vulkan y OpenGL, sin bordes y en ventana | Composed: Copy with GPU GDI | Sí |
| DX11 en pantalla completa exclusiva, con dos monitores | Hardware: Legacy Flip | En el otro monitor, con el aviso |

Salvo Baldur's Gate 3, son ventanas de prueba propias (`examples/pantalla.rs`), no juegos comerciales.

En la prueba exclusiva la ventana estaba en el segundo monitor y el overlay pasó al principal. La ventana siguió en exclusiva, a 75 FPS y sin fotogramas de más de 18 ms. Windows no le dio el foco, así que falta repetirlo con un juego real que lo tenga.

**Comportamiento:**

| Prueba | Resultado |
|---|---|
| Foco | El juego lo conserva todo el tiempo |
| Ratón | Atraviesa el overlay |
| Tecla mostrar u ocultar | De 2 a 8 ms |
| 8 posiciones, escala y opacidad | Cambian al guardar el archivo |
| Mover o redimensionar el juego | Lo sigue en 0,16 s como máximo |
| Minimizar, tapar o llevar a otro monitor | Se oculta y vuelve |
| Parpadeo | Ninguno en 5 s de lecturas |
| Matar el overlay | Se reabre en 2,3–2,6 s |
| Matar el motor | El overlay desaparece y no deja procesos |
| 1 y 3 fallos de dibujo simulados | Se rehace; al tercero cambia de técnica |
| 376 cambios de página y visibilidad | Sin fugas de memoria, identificadores ni objetos gráficos |

**Coste** en el juego: mismos FPS y mismo modo de presentación, sin fotogramas de más de 14 ms. Latencia media hasta la pantalla: 2,46 ms sin overlay y 2,49 con él; en otra tanda, 4,19 y 4,13. En la primera prueba hubo 12 s fijos a 30 FPS; no se repitieron en las otras tres.

| Técnica | Millones de ciclos por segundo | Memoria privada |
|---|---|---|
| `layered` (principal) | 21–24 | 10 MiB |
| `gpu` (respaldo) | 27–47 | 58 MiB |

No se ha medido el coste para el compositor de Windows (`dwm.exe`): necesita permisos de administrador.

## Perfiles con el overlay (H8)

`tools/verify/h8_options.py`, con una ventana de prueba en el segundo monitor y sin tomar el foco:

| Opción de un perfil | Comprobado |
|---|---|
| Métricas y su orden | Sí |
| Frecuencia | 250 ms para la GPU |
| Posición y margen | Exactos al píxel |
| Tamaño de letra y escala | Sí, medidos en pantalla |
| Opacidad | Llega al overlay; a la vista en la captura |
| Fuente preferida | Pasa de `nvidia-nvml` a `windows-d3dkmt`, y vuelve |
| Gráficas | Se activan solo en su perfil; de momento, como valor |
| Teclas | La propia sustituye a la global, que queda libre |
| Visibilidad inicial | Empieza oculto y se muestra con la tecla |
| Lo que no se indica | Se hereda del global |
| Cambio automático | Con la aplicación en uso; sin perfil propio, el global |
| `set`, `unset`, `add` sin ejecutable | Se aplican en marcha y conservan los comentarios |
| Fuente que no da esa métrica | Se avisa y se usa la automática |

Corregido un fallo de la H4: el primer perfil creado se insertaba antes de los comentarios del final del archivo.

`tools/verify/h8.py`, saltando entre dos ventanas de prueba con perfiles distintos (toma el foco unos 10 s):

| Prueba | Resultado |
|---|---|
| Cambio de perfil al cambiar de ventana | En 0,43 y 0,46 s |
| Posición, fuente, teclas, gráficas y visibilidad | Cambian con el perfil |
| Ocultar en una y volver a ella | Cada una sigue como se dejó |
| Cerrar las dos | Vuelve el global; no queda ningún overlay |

Son ventanas propias que imitan un juego, no dos juegos comerciales.

## Diagnóstico y logs (H9)

`tools/verify/h9.py` provoca problemas con el programa real, sin tomar el foco:

| Lo que pide el encargo | Suceso | Comprobado |
|---|---|---|
| Inicio y cierre | `start`, `stop`, `previous_session_unclean` | Cierre normal, consola cerrada y motor terminado a la fuerza |
| Hardware detectado y sus cambios | `device_added`, `device_removed` | 18 dispositivos; desconexión, solo simulada |
| Proveedores y sus fallos | `provider`, `provider_failures` | Carga real; fallos, simulados |
| Sensores disponibles | `sensors` | Por nombre, también los no compatibles |
| Errores de lectura | `read_errors`, `read_errors_solved` | Con el nombre de la métrica; simulados |
| Perfiles, teclas y configuración | `profile`, `hotkey`, `config_*` | Cambio, tecla ocupada, archivo roto y corregido |
| Overlay y errores de dibujo | `overlay`, `render_error` | Un fallo resuelto en medio segundo queda anotado |
| Tiempos y consumo | `usage`, `stop` | Motor, overlay y PresentMon |

El informe explica los problemas provocados, y ni él ni el registro contienen usuario, equipo ni identificadores de disco o red (14 textos buscados).

Corregido: al cerrar la ventana de la consola, Windows terminaba el programa en 0,01 s, sin anotar el cierre ni parar PresentMon. Ahora se cierra con orden en 0,2 s.

## Casos de la fase 10 del encargo (H10)

«Simulado» quiere decir que nunca se ha visto en un equipo real.

| Caso | Prueba automática | En este equipo |
|---|---|---|
| CPU AMD e Intel | Páginas por defecto con 6 equipos simulados | AMD; Intel, simulado |
| GPU NVIDIA, AMD, Intel o ninguna | Las mismas, y con dos GPU a la vez | NVIDIA y Radeon integrada; Intel y sin GPU, simulado |
| Sensores no disponibles, desconectados o con error | Nunca un cero ni el valor de otra pieza | Sin PawnIO faltan sensores reales |
| Proveedor bloqueado o lento | Se sustituye; los demás siguen a su ritmo | Simulado |
| Cambios de hardware | Desaparece y vuelve sin contar como fallo | Simulado |
| Reinicio del driver gráfico | Tres veces seguidas, en todas las fuentes de la GPU | Simulado en los sensores |
| Suspender y reanudar | Cuatro saltos de ocho horas a mitad de una consulta | Simulado |
| Juegos que se abren y cierran, cambios rápidos | 20 000 pasos al azar y 3000 cambios sobre el motor | Ventanas de prueba y Baldur's Gate 3 |
| Conflictos de teclas | Todas ocupadas y luego libres; 60 000 cambios de perfil | Tecla ocupada por otro programa |
| Resolución, escala y monitores | 6 resoluciones × 4 escalas × 4 posiciones × 8 anclajes; monitor que desaparece | Dos monitores al 100 %; lo demás, simulado |
| Muchos sensores y actualizaciones a la vez | 10 000 sensores de 20 fuentes | Unos 90 sensores |
| Estabilidad | Caos: 8 fuentes fallando al azar con otros 2 hilos preguntando | 60 s de caos, y 1 min con el programa real |

Repetidas con el procesador cargado: motor 8 veces, equipos completos 25 y comunicación 8, sin ningún fallo. El caos dura 3 s; con `FRAMELAY_CHAOS_SECONDS=60`, un minuto.

**Fallo encontrado y corregido:** al reanudar tras una suspensión, la fuente que estaba consultándose se daba por colgada y se anotaba un fallo falso. La prueba falla si se quita la corrección.

`h7_window.py` falló una vez por un defecto suyo: la ventana que debía tapar el overlay se quedaba 2 píxeles corta. Corregida, pasa dos veces seguidas.

## Arquitectura (H11)

- `architecture.rs` falla, como debe, al añadir una dependencia sin documentar, nombrar una fuente concreta en el diagnóstico o quitar una orden de API.md.
- `framelay-cli run --quiet --overlay`: 0 bytes en la consola, con la API, el registro y el overlay en marcha y un cierre correcto.
- Tras separar el código se repitieron `h9.py`, `h7_window.py` y `h8_options.py`: todo bien. Las dos últimas fallaban si otra ventana ocupaba el segundo monitor, porque el overlay se oculta correctamente. Ahora la ventana de prueba se pone delante, sin tomar el foco.
- Consumo igual que antes de separar el código. Las dos versiones a la vez, sin PresentMon y en ambos órdenes: 29,6 millones de ciclos por segundo la nueva y 30,4 la anterior, con la misma memoria.

## Seguridad y compatibilidad (H12)

`tools/verify/h12.py` usa una copia del programa en una carpeta con «ñ» y espacios, sin PATH y con diez DLL falsas al lado:

- Arranca, con 9 fuentes activas, overlay y PresentMon.
- Los dos programas solo necesitan DLL de Windows, y ninguna es de red. Tampoco hay conexiones ni puertos abiertos en marcha.
- Ningún proceso es administrador. Sin PawnIO, `helper start` no pide permiso.
- Nadie puede cambiar PresentMon mientras se usa. Con un solo bit cambiado, no se ejecuta.

`architecture.rs` falla, como debe, al añadir una llamada que cambia el límite de consumo de la GPU.

Consumo con y sin la biblioteca de Visual C++ dentro, a la vez y en ambos órdenes: 29,1 y 30,0 millones de ciclos por segundo.

Ocho minutos seguidos con 990 conexiones de clientes, sin errores: la memoria privada sube de 35,0 a 37,5 MiB en los tres primeros minutos y después se queda entre 37,4 y 38,0. Los identificadores no crecen (de 392 a 388). Es una prueba corta: no descarta una fuga muy lenta.

## Base para la interfaz (H13)

`tools/verify/h13.py` se comporta como la futura interfaz: abre el motor y usa las diez funciones solo por la API, con el programa y el overlay reales.

- Con el overlay oculto, un panel recibe las métricas que pide; al cerrarse, dejan de consultarse.
- Mueve y escala el overlay, crea y borra perfiles, elige métricas, intercambia dos teclas y comprueba que funcionan.
- Desactiva y recupera NVML y PresentMon en marcha.
- Gráfica de frametime: 162,0 fotogramas por segundo en el histórico y 162,0 FPS medidos.

**Corregido:** al reaparecer, el overlay enseñaba un instante un recuadro vacío.

Consumo junto a la versión anterior, a la vez y en ambos órdenes: 25,7–27,0 y 22,2–26,5 millones de ciclos por segundo. La diferencia es menor que la variación entre repeticiones.

La prueba de ocho minutos con 1828 interfaces entrando y saliendo descubrió una fuga: los identificadores subían de 407 a 610. Era de la biblioteca de AMD y se corrigió en la H14. Repetida cinco minutos con 1108 interfaces: de 406 a 401 identificadores, y la memoria privada entre 37 y 40 MiB desde el segundo minuto.

## Equipo de desarrollo y otros equipos (H14)

`tools/verify/h14.py` compara el inventario con el de Windows y las lecturas con cargas de tamaño conocido (`examples/carga.rs`), con el equipo en uso y al 20–50 % de CPU.

| Lectura | Motor | Referencia | Diferencia |
|---|---|---|---|
| Procesador, módulos de RAM, gráficas, discos y placa | Iguales | WMI | – |
| Frecuencia de un hilo cargado | 5221 y 5223 MHz | 5222 y 5230 MHz, contando ciclos | -0,02 y -0,14 % |
| Uso por hilo | 100 % en el hilo cargado | Carga fijada a ese hilo | Hilos 4 y 11 |
| Consumo por núcleo | El mayor es el del núcleo cargado | Carga fijada a ese núcleo | Núcleos 2 y 5 |
| Disco, escritura y lectura | 59,3 y 50,1 MiB/s | 59,4 y 49,9 (contador de Windows) | -0,27 y +0,41 % |
| Red, subida | 2,2 MB/s | 2,2 MB/s enviados por una red virtual | menos del 1 % |
| RAM | 1985 MiB | 2048 MiB reservados | -3,08 %, con otros programas en marcha |

El consumo por núcleo comprueba el reparto, no que los vatios sean exactos. Windows pide administrador para dar la temperatura de los discos, así que esa sigue sin contrastar.

**Corregido, porque solo era cierto en este equipo:**

| Supuesto | Qué pasaba en otros |
|---|---|
| Todos los núcleos tienen la misma frecuencia nominal | En un Intel híbrido, los núcleos eficientes saldrían con una frecuencia demasiado alta |
| Toda GPU da datos por D3DKMT | Una que no los diera se tomaría por perdida y ocultaría los de las demás |
| Hay salida a Internet por IPv4 | Solo con IPv6 no habría red principal |
| Windows cuenta la actividad de todos los discos | Sin contador, un fallo temporal que no acaba nunca |
| La BIOS dice quién fabrica cada pieza | Textos como «Unknown» o «To Be Filled By O.E.M.» como si fueran datos (aquí, en la RAM) |

Los casos de la frecuencia, D3DKMT, los discos y la BIOS tienen prueba automática. El de IPv6 no se ha podido probar.

**Fuga corregida.** La biblioteca de AMD (ADLX) pierde identificadores de Windows cada vez que se abre y se cierra, también aislada y sin este programa. Al apagar y encender la fuente 25 veces se perdían 123; ahora se conserva la sesión y con 60 no se pierde ninguno. `tools/verify/h14_leaks.py` lo repite con cada fuente activa, y las demás están limpias.

**Otros equipos, simulados en este:** sin drivers de NVIDIA ni AMD, solo con uno de los dos, sin GPU y sin discos. Ninguna fuente falla, y sin drivers del fabricante Windows aún da uso, temperatura, memoria y ventilador. La Intel simulada también pasa.

**Carpeta portátil:** `tools/portable.ps1` prepara `target/portable/Framelay`. Probada desde otra ruta con «ñ» y espacios, y con un entorno mínimo: crea su informe y no contiene el usuario ni el nombre del equipo. **No se ha probado en otro ordenador.**


## Prueba de aceptación (H15)

`tools/verify/h15.py` comprueba los criterios de la fase 15 con el programa real, un motor, un overlay y una ventana de prueba. Con el equipo tranquilo pasan todos.

| Criterio | Cómo se demuestra |
|---|---|
| Detectar hardware | Las mismas gráficas y discos que Windows, más procesador, memoria, placa y red |
| Detectar sensores | 193, cada uno con su dispositivo |
| Recopilar métricas | 155 con valor, ninguna imposible, y 80 cambian en 2 s |
| Unificar los datos | La temperatura de las dos gráficas llega por fuentes distintas con el mismo nombre y unidad |
| Identificar lo no disponible | Siempre con su motivo, sin valor; ninguna temperatura a cero |
| Gestionar proveedores | 9 activos. Sin NVML, otra fuente da la temperatura y lo dice; al volver, vuelve la mejor |
| Evitar duplicados | 205 lecturas de todas las fuentes quedan en 193 |
| Recuperarse de fallos | Se matan PresentMon y el overlay: 2,5 s cada uno |
| Calcular estadísticas | Media, mínimo y máximo recalculados aparte. 162,0 FPS, igual que otra captura independiente |
| Detectar juegos | Marcado a mano. La detección automática se probó con un juego real en la [H4](#detección-perfiles-y-teclas-h4) |
| Asociar perfiles | A la aplicación en uso, sin reiniciar; al borrarlo vuelve al Global |
| Gestionar hotkeys | Dos acciones y el aviso de tecla ocupada |
| API interna | Varios programas a la vez, avisos y errores explicados |
| Registrar diagnósticos | El registro anota los fallos provocados, sin usuario ni nombre del equipo |
| Pruebas automatizadas | 169 correctas |

**Overlay:** sus datos coinciden con `nvidia-smi` y el texto sale por el monitor. Aparece y desaparece con su tecla 10 veces de 10, en menos de 10 ms.

**No molesta:** no toma el foco, el ratón lo atraviesa y no sale en Alt+Tab. Motor y overlay gastan un 0,06 % de la CPU y unos 50 MiB, sin contar PresentMon. La ventana de prueba va a 162,0 FPS sin el programa y a 161,9 con él; el fotograma más lento pasa de 6,4 a 10,2 ms. Al cerrar no quedan procesos ni teclas ocupadas.

**Corregido:** una aplicación marcada como juego en su perfil seguía siéndolo tras borrar el perfil.

**Con el equipo en uso** la prueba puede interrumpirse sin que sea un fallo: si otra ventana tapa el juego, el overlay se oculta. Con Mayús, Ctrl, Alt o Win pulsadas, Windows no reconoce la tecla: se comprobó con 751 pulsaciones y una tecla testigo de otro programa, que perdió las mismas 5.

## Permisos y actualizaciones (0.2.0)

Con una copia de otro nombre y un servidor local que imita a GitHub, sin tocar la instalada:

- **Portátil:** de la 0.1.0 a la 0.1.1 en 5 s al pedirlo. Conserva los ajustes, no deja restos y vuelve a abrirse junto al reloj.
- **Instalada:** encuentra la nueva sola a los 21 s y, sin ningún juego, se cambia y se abre en 6 s, sin preguntar nada ni quitar el foco. Después se desinstala entera.
- **Con un juego abierto** no se actualiza: esperó todo lo que duró la prueba.
- Una firma de otra clave, un archivo cambiado, uno más grande o una versión anterior se rechazan (pruebas automáticas).
- El lector de sensores funciona con el .NET de Windows y su canal cumple lo mismo que antes. Sin PawnIO no publica nada.

**Temperatura del procesador** (PawnIO 2.2.0, Ryzen 7 9800X3D, `setup sensors`): instalado en 5 s y sin reiniciar. Con 20 s de carga pasa de 52 a 82 °C y luego baja. Difiere 1 °C o menos del sensor de la placa, salvo en los cambios bruscos, donde la placa va más despacio. El lector se cierra solo al minuto.

**Sin probar:** dar el permiso de FPS en un equipo que no lo tenga, el lector en otros procesadores y PawnIO con juegos que lleven antitrampas.

## Pruebas automáticas

169 pruebas correctas; Clippy sin avisos.

## No probado

- Un equipo sin Visual C++, Windows 10 y juegos en línea con antitrampas.
- Desconectar un monitor: solo simulado.
- El salto entre dos juegos comerciales con perfiles distintos.
- Auxiliar elevado y con PawnIO: temperatura de CPU, ventiladores y voltajes reales.
- Una sesión de varias horas seguidas, y la pantalla completa exclusiva con un juego real o con un solo monitor.
- Otro hardware: CPU Intel, GPU Intel, AMD dedicada, SATA, USB, discos mecánicos.
- Juegos comerciales con DirectX 12, Vulkan u OpenGL, y generación de fotogramas.
- Suspensión real del equipo, reinicio del driver gráfico y conexión de discos en caliente (la lógica sí está probada con simulaciones).
- Teclas con un juego ejecutado como administrador, y juegos de la Tienda de Microsoft.
- Que el identificador de un disco se mantenga tras reiniciar (se basa en datos que no cambian).
- Cuentas fuera de "Usuarios del registro de rendimiento".
