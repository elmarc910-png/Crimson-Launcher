# Crimson Launcher

Launcher nativo de alto rendimiento para Windows inspirado en la fluidez y claridad de launchers modernos, construido con motor propio y estética en rojo carmesí.

## Características principales
- **Motor nativo en Windows:** Arranque rápido sin ventanas de consola ni wrappers pesados.
- **Perfiles de rendimiento reales:** Aplica prioridad de proceso en Windows (Normal, AboveNormal, High), variables de entorno y parámetros de lanzamiento reales.
- **Detección de hardware:** Lectura directa de CPU, GPU y memoria RAM del sistema.
- **Configuración persistente:** Guarda rutas de ejecutables, argumentos y preferencias automáticamente en config.json.
- **Interfaz fluida:** Diseño oscuro con acentos carmesí e icono nativo integrado (crimson.ico).

## Descarga y uso
1. Ve a la pestaña **Releases** en la parte derecha de este repositorio.
2. Descarga la última versión de crimson.exe.
3. Ejecuta crimson.exe, selecciona la ruta de tu juego, elige tu perfil de rendimiento y pulsa **JUGAR**.

## Compilar desde el código fuente
Requiere tener instalado Rust (cargo) en Windows:

    cargo build --release

El ejecutable compilado se generará en target/release/crimson.exe.
