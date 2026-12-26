# Interfaz

`Framelay.exe` es la ventana del programa. Es un programa aparte: solo conoce la [API](API.md), no lee sensores ni toca el archivo de configuración. Lo vigila `architecture.rs`.

```powershell
.\target\release\Framelay.exe
```

Abre el motor si no lo está. Al cerrar la ventana, el motor y el overlay siguen, y queda un icono junto al reloj para volver o cerrarlo todo.

## Decisiones

| Decisión | Por qué |
|---|---|
| Nativa, dibujada con Direct2D y DirectWrite | Un navegador dentro (WebView2) habría sido más rápido de hacer, pero ocupa cientos de MB. Así no hay dependencias nuevas |
| `framelay-osd` dibuja el overlay y la vista previa | Lo que se ve al editar es lo que sale en el juego |
| Letra Geist dentro del programa | Licencia OFL 1.1; no se instala nada en Windows. Cifras de igual anchura: los números no bailan |
| La ventana cerrada es otro proceso mínimo | Al cerrarla se devuelve toda su memoria; no basta con esconderla |
| Fondo con grano casi invisible | Un degradado tan oscuro se ve a franjas con 8 bits por color |

## Cuándo trabaja

- Solo pide al motor lo que se está viendo. Minimizada no pide nada.
- La gráfica avanza a 25 pasos por segundo, de un píxel cada uno, solo si la ventana está activa. En segundo plano se dibuja con cada dato nuevo, dos veces por segundo.
- El overlay solo se redibuja si cambia algo.

Medido en este PC (procesador de 16 hilos; % de **un** núcleo), con `tools/verify/ui_uso.py` y `ui_overlay_uso.py`:

| | Procesador | Memoria privada |
|---|---|---|
| Overlay, diseño Completo | 1,0 % | 13 MB |
| Overlay, diseño Compacto | 0,5 % | 11 MB |
| Overlay, Tira o Solo FPS | 0,1–0,4 % | 12 MB |
| Motor midiendo un juego | 1,4 % | 36 MB |
| Icono junto al reloj | 0 % | 2,4 MB |
| Ventana, Inicio con la gráfica en marcha | 3,3 % (y 0,4 % de la GPU) | 68 MB |
| Ventana, otras pantallas | 0,3 % | 74 MB |
| Ventana minimizada | 0,05 % | 76 MB |

Dibujar la ventana sin la gráfica (`--software`) baja a 25 MB, pero sube a un 21 % de un núcleo. Por eso se usa la gráfica.

## Aspecto del overlay

Cada página de un perfil es un diseño hecho con piezas. En la ventana se montan arrastrando; en el juego se pasa de uno a otro con Ctrl+Mayús+F10.

| Pieza (`kind`) | Qué enseña | Opciones propias |
|---|---|---|
| `big` | Una cifra grande y hasta tres datos al lado | |
| `chart` | Gráfica de 60 s o, con `Performance.Frametime`, de cada fotograma | `plot` (`area`, `line`, `bars`), `height`, `guide` (FPS), `head` |
| `stats` | Hasta cinco datos seguidos | |
| `row` | Nombre, barra y hasta cuatro valores | `bar` |
| `memory` | Lo usado del total | |
| `advice` | Qué va al límite | `only` (solo si algo va al límite) |
| `title` | Texto libre | `text`, `logo` |
| `separator` | Una línea o un hueco | `line`, `height` |
| `pulse` | La línea de cada fotograma llega hasta la cifra | `height` |
| `rings` | Hasta tres aros con su lista | `head` (la lista), `mate`, `tint` |
| `gauge` | Un arco, como un cuentarrevoluciones | `guide` (FPS al final del arco), `line` (marca del 1 % low) |
| `levels` | Columnas de ecualizador | `height` |
| `tiles` | Fichas con fondo propio | `plate` (opacidad), `mate`, `trail` |
| `banner` | Rótulo de retransmisión | `plate`, `mate`, `trail`, `tint` |
| `table` | Una línea por componente | `tint` |

`mate` pone la temperatura junto al uso, `trail` añade el ritmo de fotogramas y `tint` da un color a cada componente. En aros, columnas y arcos solo entra lo que tiene un «lleno»: un consumo en vatios no lo tiene. El arco admite además los FPS, con el final que se elija.

Las siete últimas son un diseño entero cada una. En la ventana están en «Enteras»; las demás, en «Sueltas».

- Comunes: `metric`, `more`, `label`, `size` (%), `color`, `alert`, `half` (media línea) y `below` (en una tira, debajo de las demás).
- Del panel: `direction` (`row` es una tira), `width`, `gap`, `padding`, `radius`, `x`, `y`, `size`, `opacity`, `background`, `border`, `shadow`, `stuck` (sin margen en los bordes que toque), `fade` (el fondo se desvanece, sin caja), `pieces`. `x` e `y` van de 0 a 1 del hueco libre: valen para cualquier pantalla. El margen con los bordes (`overlay.offset`) ya no crece con el tamaño del overlay, solo con la escala de Windows.
- `design` puede ser también el nombre de uno incluido: `compact`, `complete`, `strip`, `fps`, `pulse`, `island`, `rings`, `banner`, `tiles`, `gauge`, `levels` o `classic`. En la ventana se eligen con «+ Nuevo», que los enseña dibujados con los datos del equipo.
- Si una pieza aparece o se va (el consejo de la Isla), el panel se abre o se cierra en un cuarto de segundo. Con las animaciones de Windows quitadas, cambia de golpe.
- La 0.2.1 y anteriores no conocen las siete piezas nuevas: al pegar allí un código que las lleve, no salen.
- Una página sin `design` se coloca sola a partir de sus métricas, como antes.
- Lo que no se entiende o se sale de sus límites vale lo que trae una pieza nueva: un archivo o un código ajeno no puede romper el dibujo.
- «Copiar código» deja el diseño en un texto que empieza por `FL1.`. No lleva nada del equipo. Al pegarlo solo se aceptan métricas conocidas.
- En naranja, los fotogramas que duran 1,8 veces la mediana o más.

**El consejo no adivina.** Dice «la gráfica va al límite» con más de un 94 % de uso, «el procesador» si su hilo más cargado pasa del 92 % y «la VRAM» por encima del 93 %. Tiene que durar dos segundos. Sin esas lecturas dice que le faltan datos.

## El botón de apoyar

Es la taza del pie del lateral (`support.rs`). Está en todas las pantallas de la ventana y nunca en el overlay.

- Al pasar el ratón o llegar con Tab se abre hacia la derecha con «Invítame a un café», en un cuarto de segundo, y el vapor da una pasada. Son barras de fotogramas, con la larga en naranja.
- Quieto no pide ningún redibujado. Con las animaciones de Windows quitadas, cambia de golpe.
- Dos pulsaciones seguidas abren la página una vez. Si no hay navegador, un aviso dice la dirección.

## Datos que faltan

- Un rato sin dato es un hueco en la gráfica, nunca una línea. Lo vigila `a_gap_is_never_drawn_as_a_value`.
- Con el PC bloqueado o con salvapantallas, Windows descarta lo que se dibuja. La ventana lo detecta y se repinta al volver. No hay prueba automática: exige bloquear el equipo.

## Icono y gráficos del README

`tools/icono.py` dibuja el icono: uno detallado y otro más simple para 16 a 24 píxeles. `tools/readme/graficos.py` hace los SVG animados, y `tools/readme/demo.py` graba el programa real en el segundo monitor. El editor y el inicio se copian de su propia ventana. El overlay hay que grabarlo de la pantalla: si otra ventana pisa la escena, no se guarda nada.

## Lo que aún no está

- **Lectores de pantalla.** Los controles son propios y no se anuncian a Windows. El teclado sí funciona: Tab, Intro, flechas, Ctrl+1 a Ctrl+4.
- **Resolución interna, modo de DLSS y reparto de la VRAM.** No se pueden leer sin meterse en el juego, y Framelay no lo hace.
- **En el editor, el ritmo de fotogramas es de muestra.** Los FPS y lo demás son reales si hay un juego abierto. La pantalla lo dice.
- **Estadísticas de días o de partidas anteriores.** El histórico solo vive en memoria. Guardarlo exige decidir cuánto y durante cuánto tiempo.
- **Elegir fuente por métrica o cambiar el nombre de un perfil** solo se puede en el archivo o con `framelay-cli profiles set`.
- **Los fotogramas llegan con entre 0,5 y 1,7 s de retraso**, porque Windows y PresentMon los entregan por bloques.
- **Al elegir una tecla que ya usa el programa,** la ventana no la recibe: se la queda la acción asignada.
- **Abrirse con Windows.** Es un cambio en el sistema: falta decidirlo.

## Pruebas

- `tools/verify/ui_editor.py` arrastra piezas, cambia opciones, deshace y mira lo que queda en el archivo.
- `tools/verify/ui_manejo.py` pulsa los controles de verdad y comprueba en el motor lo guardado.
- `tools/verify/ui_apoyar.py` abre y cierra el botón de apoyar en el tamaño normal y en el mínimo, y mira que quieto no gaste.
- `tools/verify/ui_galeria.py` añade cada diseño nuevo desde la galería y mira lo que queda en el archivo.
- `tools/verify/ui_disenos.py` enseña los doce en el overlay de verdad, mide lo que gasta cada uno y abre y cierra la Isla.
- `tools/verify/laminas.py` los dibuja sin abrir ventanas sobre tres fondos, con cifras normales, enormes, mínimas, sin datos, con tirones y con las opciones cambiadas. Lo feo hay que mirarlo ahí; lo que se sale o se pisa lo vigilan `everything_fits_inside` y `no_words_overlap`.
- `ui_app.py` y `ui_overlay.py` guardan capturas en `target/out/ui`.
- Salvo `laminas.py`, todas usan el segundo monitor y no quitan el foco.
