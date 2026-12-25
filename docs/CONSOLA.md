# Uso por consola

Todo lo que hace la ventana se puede hacer también con `framelay-cli.exe`.

| Orden | Qué hace |
|---|---|
| `devices` | Hardware detectado |
| `sensors` | Una lectura de cada métrica; `--all` muestra todas las fuentes |
| `run` | Perfil de la aplicación activa, con teclas globales; `run --overlay` muestra el overlay y `run --quiet` no escribe nada |
| `app` | Aplicación activa y si se considera un juego |
| `profiles` | Lista, crea (`add`), consulta (`show`), cambia (`set`, `unset`) y borra (`remove`) perfiles |
| `config` | Comprueba el archivo |
| `watch` | Lecturas en continuo |
| `providers` | Estado de las fuentes y consumo del motor |
| `setup fps`, `setup sensors [off]` | Lo mismo que los botones «Activar» de la ventana; Windows pide permiso |
| `helper` | Estado del auxiliar de sensores; `helper start` lo abre como administrador (solo si PawnIO está instalado) |
| `api` | Pregunta al motor abierto con `run`, como hacen el overlay y la ventana: [API](API.md) |
| `report` | Dice qué va mal y por qué, y guarda un informe sin datos personales |
| `json`, `record` | Datos para otras herramientas |

## Configuración

La configuración está en `%APPDATA%\Framelay\config.toml` (`framelay-cli config init` la crea comentada), o en `framelay.toml` junto al programa. Sin archivo se usan los valores predeterminados.

`run` guarda un registro en `%LOCALAPPDATA%\Framelay\logs`, de 16 MiB como máximo. `--logs RUTA` lo cambia de sitio y `--no-logs` lo desactiva.

## Perfiles

Un perfil solo guarda lo que cambia; el resto sale de `Global`, que se usa con cualquier aplicación sin perfil propio. Los cambios se aplican al momento.

```powershell
.\target\release\framelay-cli.exe profiles add "Mi juego" juego.exe
.\target\release\framelay-cli.exe profiles set "Mi juego" overlay.position top-right
.\target\release\framelay-cli.exe profiles set "Mi juego" pages "[{ name = 'A', metrics = ['Performance.FPS', 'GPU.Power'] }]"
.\target\release\framelay-cli.exe profiles show "Mi juego"
```

Con `run` en marcha y el juego abierto, `add` no necesita el ejecutable. `show` enseña todas las claves que admite `set`.
