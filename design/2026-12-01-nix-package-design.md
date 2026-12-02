# omn-bar: paquete Nix

## Intención

En NixOS, `omn-bar` debe poder arrancar desde una terminal o desde el atajo de niri sin entrar a `nix-shell`. El paquete debe compilar desde la fuente del workspace Rune con las bibliotecas de ejecución disponibles para las cargas dinámicas de Wayland, GL/Vulkan, X11 y fuentes.

## Objetivos

- `nix build .#omn-bar` produce un paquete instalable y `nix run .#omn-bar` lo ejecuta.
- La derivación construye el binario desde la fuente y usa la versión Rust fijada por `rust-toolchain.toml` (1.99.1), no el Rust 1.95.0 de este nixpkgs. `cargo check -p omn-bar` sí pasó con 1.95.0, pero todavía falta comprobar el build completo del binario.
- El ejecutable envuelto encuentra las bibliotecas que winit, wgpu y rune-text cargan con `dlopen`, sin depender de `nix-shell` ni de `LD_LIBRARY_PATH` de la sesión de desarrollo.
- Los archivos de configuración del usuario, el socket de control, el `PATH` de los comandos externos y la selección de drivers gráficos siguen siendo responsabilidad del runtime/sistema, no se copian al paquete. El wrapper preserva el `PATH` heredado.
- Anotar en `examples/omn-bar/TODO.md` como trabajo futuro separar el bar a un repo propio y publicar releases ejecutables para otras distros.
- El cambio entrega el paquete y sus instrucciones, pero no sustituye ni borra `~/.local/bin/omn-bar` o `omn-bar-dev`; cualquier instalación local será un paso manual posterior.

## No objetivos

- No crear todavía el repo separado ni una pipeline de releases cross-distro.
- No empaquetar drivers Mesa/Vulkan del usuario: el loader forma parte de la derivación, los ICD y drivers siguen siendo del sistema.
- No cambiar la lógica del bar, sus dependencias Rust o el atajo de niri.

## Enfoques considerados

1. **Derivación que compila desde fuente (elegida).** Una flake en la raíz fija nixpkgs, Rust 1.99.1 y las dependencias; `buildRustPackage` construye `omn-bar` desde el workspace. Un wrapper agrega las bibliotecas de ejecución que se cargan dinámicamente. Es la opción reproducible para NixOS y sirve como base local sin comprometer el futuro empaquetado para otras distros.
2. **Envolver un binario ya compilado.** Menos trabajo inicial, pero el resultado depende de un `target/release` previo, de cómo fue compilado y de sus rutas del store. No satisface el requisito de paquete reproducible desde fuente.

## Diseño propuesto

- Añadir `flake.nix` y `flake.lock` en la raíz. Fijar una revisión de nixpkgs y un input de `rust-overlay`, y pedir Rust 1.99.1 para respetar `rust-toolchain.toml` sin depender del rustup instalado en esta máquina.
- Usar `rustPlatform.buildRustPackage` con `Cargo.lock` del workspace, el source root del repositorio y `cargoBuildFlags` dirigidos solo al paquete/binario `omn-bar`. El source debe conservar las crates Rune y `vendor/` que necesita el workspace. Mantener el lockfile intacto; si la versión de nixpkgs fijada exige hashes de salida para dependencias Git, añadir `cargoLock.outputHashes` para los paquetes pertinentes en vez de duplicar crates Rune fuera del workspace.
- Incluir herramientas de build (`pkg-config`) y librerías nativas requeridas para compilar. Para ejecutar, envolver el binario con un `LD_LIBRARY_PATH` Nix que contenga Wayland, libxkbcommon, libGL/EGL, el loader Vulkan, X11/Xcursor/Xi/Xrandr, fontconfig y freetype. No incluir compiladores en el runtime closure salvo que Nix los necesite por referencias reales.
- Exponer `packages.<system>.omn-bar` y `apps.<system>.omn-bar`, de forma que `nix build .#omn-bar` y `nix run .#omn-bar` funcionen en Linux.
- No cambiar automáticamente la instalación local actual. Tras la verificación, el usuario puede decidir manualmente si apunta `~/.local/bin/omn-bar` al ejecutable empaquetado y retira el helper local `omn-bar-dev`.
- Las instrucciones de dependencias para compilar en distros no-Nix y las releases binarias quedan para el futuro repo separado.

## Criterios de aceptación

- La build Nix termina correctamente desde fuente limpia/derivación, no solo reutilizando `target/`.
- El paquete puede arrancar desde el entorno normal del usuario y se ve como `omn-bar` en `niri msg layers`.
- `status`, `hide`, `show` y `toggle` funcionan a través del socket del paquete.
- La derivación no referencia el directorio efímero `nix-shell` de desarrollo en sus rutas de ejecución.
- Los cambios quedan explicados en el README del ejemplo o en la propia flake; los pasos futuros de repo separado/releases quedan anotados en el TODO.

## Llamadas para quien implemente

- La flake es una adición al repo principal Rune para empaquetar este ejemplo; no crea aún otro repositorio.
- Si el pin de nixpkgs no tiene binarios Rust 1.99.1, el input fijado `rust-overlay` debe proveerlo. Si el builder real revela incompatibilidad entre `buildRustPackage` y el workspace, se prioriza construir desde el workspace con `Cargo.lock` intacto antes que duplicar las crates Rune fuera del workspace.
