# API interna

La usan el overlay y la ventana del programa. Está disponible mientras `framelay-cli run` está abierto.

- **Canal:** `\\.\pipe\framelay-api`, un objeto JSON por línea, UTF-8.
- **Acceso:** solo el usuario que abrió el motor. La red está bloqueada.
- **Límites:** 8 programas a la vez; peticiones de hasta 64 KiB; quien no lea durante 2 s se desconecta.
- **Seguridad:** ninguna orden toca el hardware ni ejecuta programas.

Al conectar llega `{"event":"hello","protocol":1,"version":"…"}`. Si `protocol` no coincide, hay que desconectarse.

**Versiones.** `protocol` solo cambia si algo deja de funcionar como antes. Pueden aparecer órdenes, avisos y campos nuevos sin que cambie: quien lee debe ignorar lo que no conozca.

```json
{"id":1,"cmd":"history","args":{"device":"cpu:0","metric":"CPU.Usage.Total","window_ms":60000}}
{"id":1,"result":{"provider":"windows-cpu","points":[[858,47.9]]}}
{"id":2,"error":"orden desconocida: x"}
```

| Orden | Argumentos | Devuelve |
|---|---|---|
| `state` | | Aplicación, perfil, página, teclas, avisos y `setup` |
| `data` | | Líneas de la página activa, en orden, y si el overlay podrá verse |
| `devices`, `providers` | | Hardware y estado de las fuentes |
| `sensors` | `all` | Todas las métricas; con `all`, de todas las fuentes |
| `watch` | `metrics`, `period_ms` opcional | Pide esas métricas mientras dure la conexión, y las devuelve |
| `history` | `device`, `metric`, `window_ms` | `points`: [antigüedad en ms, valor]; `now_ms`: instante de la respuesta, para unir varias sin repetir puntos; `summary`: media, mínimo, máximo y tendencia |
| `config` | | Perfiles con todas sus opciones, y qué valores se admiten |
| `edit` | `edits`, `check` opcional | Guarda todos los cambios o ninguno |
| `action` | `action` | Lo mismo que la tecla: `toggle_overlay`, `next_page`… |
| `subscribe` | `period_ms`, 100–60000 | Avisos `state` al momento y `data` si hay cambios |
| `unsubscribe` | | |
| `overlay_status` | `renderer`, `shown`, `reason`, `error`, `monitor` | Lo envía el overlay cada pocos segundos; si calla 12 s, se da por cerrado |
| `report` | | Informe de diagnóstico |
| `update` | | Busca una versión nueva o, si ya está descargada, la instala |
| `quit` | | Cierra el motor y el overlay |

Una lectura solo tiene `value` si `status` es `valid`. En cualquier otro caso no hay dato, y **no debe mostrarse un cero**. `sensor: null` significa que este equipo no tiene esa métrica. `label` es un nombre que se entiende solo: «GPU uso», no «Uso».

`setup`, dentro de `state`, dice lo que depende de un permiso o de la versión:

- `fps`: `ok`, `missing` (falta el permiso de Windows) o `relogin` (dado, pero hay que volver a iniciar sesión).
- `sensors`: `on`, `off` (se puede activar) o `unavailable` (esta copia no trae el lector).
- `version`, y `update` con `phase` (`waiting`, `checking`, `up_to_date`, `downloading`, `ready`, `installing`, `failed`), `version` y `error`. Es `null` si el motor se abrió sin `--updates`.

La API no da permisos: los pide `framelay-cli setup`, con el aviso de Windows.

## Métricas que el overlay no muestra

El motor solo consulta lo que alguien necesita. Lo demás aparece en `sensors` como `paused`. Un panel de hardware pide lo suyo con `watch`:

```json
{"id":3,"cmd":"watch","args":{"metrics":["GPU.*@*","CPU.Usage.Thread.*"],"period_ms":500}}
```

- Las métricas se escriben como en los perfiles. Devuelve filas como las de `data`.
- Se repite la misma orden para volver a leer. Una lista vacía, o desconectarse, la anula.
- La primera respuesta puede llegar aún sin valores: la fuente acaba de despertar.
- Si varios piden lo mismo, se consulta al ritmo del más rápido. Las fuentes lentas, como la temperatura de los discos, conservan el suyo.

## Gráficas

`history` guarda unos 600 puntos por métrica, solo en memoria y solo mientras se consulta. `Performance.Frametime.Each` tiene un punto **por fotograma**: es la que sirve para la gráfica de frametime. Las demás de rendimiento son resúmenes de un periodo.

## Configuración

`config` da, para el global y cada perfil, cada opción con su valor vigente y su origen: `own` (propio), `global` o `default`. `null` significa sin asignar. `choices` lleva las posiciones, frecuencias, límites y acciones admitidas, para que la interfaz no repita esas reglas.

```json
{"id":4,"cmd":"edit","args":{"edits":[
  {"op":"add","profile":"Mi juego","exe":"juego.exe"},
  {"op":"set","profile":"Mi juego","key":"overlay.position","value":"top-right"},
  {"op":"unset","profile":"Mi juego","key":"overlay.scale"},
  {"op":"remove","profile":"Otro"}
]}}
```

- Con `"check":true` solo comprueba. El error está escrito para enseñarlo al usuario.
- Los cambios se aplican al momento y llegan por el aviso `state`. Se conservan los comentarios del archivo.
- Una tecla vacía (`""`) la desactiva en ese perfil. Si una combinación está ocupada, lo dice `hotkeys` en `state`.
- `auto_update`, solo en `Global`, permite buscar e instalar versiones nuevas. De fábrica, `true`.
- `disabled_sources`, solo en `Global`, es la lista de fuentes que no deben usarse.
- `pages` es la lista de páginas: `name`, `metrics` (lo que se mide) y, si lo tiene, `design`. `page` es el nombre de la primera que se enseña.
- El motor envía el diseño en `state.page.design` sin entenderlo. Sus opciones: [INTERFAZ.md](INTERFAZ.md#aspecto-del-overlay). Quien lo escriba debe poner en `metrics` todo lo que enseña.
- `style.LO_QUE_SEA` guarda opciones de aspecto. El motor las une (global y perfil) y las envía en `state` sin entenderlas: overlay e interfaz pueden añadir las suyas sin tocarlo.

## Probarla

`framelay-cli api data`, `framelay-cli api subscribe '{"period_ms":500}'`.
