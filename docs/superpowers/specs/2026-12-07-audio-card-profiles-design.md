# Perfiles de tarjeta en el selector de Sonido

## Intención

Permitir elegir salidas mutuamente excluyentes de una tarjeta ALSA compartida, como HDMI y analógico, directamente desde Sonido, manteniendo intactos el layout y los estilos actuales. El cambio es para quien necesita cambiar el perfil de salida sin salir del panel.

## Reglas aprobadas

- Leer tarjetas con `pactl -f json list cards`; `active_profile` es string y `profiles` es un objeto por nombre. Los conteos reales son `sinks`/`sources` y la bandera `available`; se aceptan además `n_sinks`/`n_sources`/`availability` de variantes anteriores.
- Ofrecer solo perfiles `output:<identificador>` distintos de `off`, con `n_sinks == 1`, y availability `yes` o `unknown` (también boolean `true` observado en el JSON real). Excluir perfiles multi-sink como `pro-audio`.
- Una salida física ocupa una sola fila: las variantes de canal (`hdmi-stereo`, `hdmi-surround`, `hdmi-surround71`, …) compiten entre sí y la salida activa no se vuelve a ofrecer. `extra1`, `extra2`, etc. siguen siendo salidas distintas.
- El sink inferido para deduplicar es `alsa_output.<card-name-sin-alsa_card.>.<perfil-output-sin-output:-ni-+input:...>`. Es una inferencia, no un destino garantizado.
- Si hay perfiles para la misma salida, preferir el perfil que conserva la parte `input:` activa; en su defecto, el de mayor prioridad.
- Mostrar una entrada «<description> (activar)» únicamente cuando el sink inferido no esté en la lista real; no mostrarla con check.
- Al activar, fijar el perfil, esperar como máximo 5 s en intervalos de 200 ms y comparar los sinks anteriores con los actuales. Elegir el sink inferido si apareció; si no, elegir solo cuando apareció exactamente un sink nuevo. Con cero o varios sinks nuevos, no cambiar default, mostrar «No se pudo identificar la nueva salida», registrar detalle en stderr y refrescar el estado.
- Durante la operación, deshabilitar la lista y mostrar «Cambiando…». Cambiar default y mover solo streams que permanezcan en el sink anterior o en un sink que ya no exista; refrescar todo al final.
- Eventos `sink`, `card` y `server` usan el debounce actual de 100 ms y releen juntos sinks y perfiles.
- Rueda arriba sube y abajo baja; corregir signo en el handler de icono.
- Un sink con más de un puerto toma el ícono de su `active_port`: `headphone`/`headset` → Headphones, `speaker` → Speaker, `hdmi` → Monitor. `handsfree-output` no decide el ícono; los sinks Bluetooth conservan su lógica. Si el sink tiene un solo puerto, ícono y descripción quedan como están.
- Con varios puertos, la fila muestra la descripción del puerto activo cuando ese puerto es usable o hay más de uno usable. Los textos de `availability` son `available`, `not available` y `availability unknown`; `available` y `availability unknown` cuentan como usables.
- Sin cambios visuales de geometría, estilo ni dependencias nuevas. Sin acciones contra el perfil real durante implementación/pruebas; no commit.

## Alternativas consideradas

1. Inferir únicamente perfiles `output:<identificador>` y observar el conjunto de sinks tras activar. Elegida por el usuario: no hardcodea nombres, evita escoger perfiles multi-sink y mantiene la inferencia explícitamente limitada a deduplicación/preferencia.
2. Mostrar perfiles multi-sink y elegir el primer sink que aparezca. Descartada: el orden no identifica la salida que la persona eligió.
3. Activar y buscar por substring fijo de perfiles del equipo. Descartada: hardcodea nombres de hardware/perfil y no generaliza.

## Decisiones de implementación

- El proveedor es el único dueño de las operaciones externas; UI manda una orden y recibe snapshots.
- Los perfiles candidatos y su sink inferido son datos derivados del JSON real, no constantes por hardware.
- La transición de perfil será síncrona dentro del thread proveedor y no bloqueará el frame loop.
- Pruebas usan parser puro y backend falso; ninguna prueba modifica PipeWire real.
- La prueba real de activación queda pendiente de autorización explícita del usuario.
