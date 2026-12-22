<p align="center">
  <img src="assets/icono.png" width="112" alt="Logo de Calco">
</p>

<h1 align="center">Calco</h1>

<p align="center">Portapapeles nativo para Windows: ligero, al instante y con tus comandos siempre a mano.</p>

Reemplazo del portapapeles de **Win + V** para Windows 11: una ventana pequeña con lo que has copiado, tus textos
guardados en carpetas y nada más. Sin emojis, GIF ni símbolos. Según lo que copies puede sacar el texto de una
imagen, transcribir un audio, traducir, leer en voz alta o convertir el archivo, **todo en tu equipo**.

> **En desarrollo.** Ya funciona como portapapeles: historial, buscador, los dos diseños, Win + V y limpieza
> automática. Faltan los guardados, la IA, el conversor y el instalador.

![Calco: diseño Foco, diseño Lista y Ajustes](assets/captura.png)

## Qué hace

- **Copiado**: texto, enlaces, HTML, imágenes y archivos, con buscador que no distingue tildes ni mayúsculas. Se maneja
  entero con el teclado o con el ratón, y se pueden fijar elementos.
- **Limpieza automática**: al apagar el equipo, cada día o cada varios días, hasta una semana. Lo fijado no se borra.
- **Dos diseños**, Lista y Foco, en tema claro u oscuro y tres tamaños.
- **Win + V** o Ctrl + Alt + V, sin permisos de administrador ni cambios en Windows: al cerrar Calco, Win + V vuelve a
  ser el de Windows.
- **Privado**: no registra lo que las aplicaciones marcan como confidencial, como hacen los gestores de contraseñas.
  Lo demás se guarda sin cifrar en `%APPDATA%\Calco`.

## Qué falta

- **Guardados**: carpetas y subcarpetas con su nombre, color e icono (Python, Rust, Docker…) para los comandos y textos
  que se olvidan. No caducarán nunca.
- **IA bajo demanda**: los modelos correrán en un proceso aparte que arranca al usarlos y se cierra tras unos minutos,
  con lo que devuelve toda la memoria.
- **Conversor**: imágenes, audio y HTML a otros formatos con Filee, si está instalado.
- **Instalador** e inicio con Windows.

## Modelos previstos

| Función | Modelo | Tamaño |
|---|---|---|
| Imagen a texto | [OCRia-nano 1.5](https://huggingface.co/llamaindex/OCRia-nano) | 99 MB |
| Audio a texto | [Whistle](https://huggingface.co/Cactus-Compute/whistle) | 17 MB |
| Audio a texto (opcional) | [Cohere Transcribe 2.0 Nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano) | unos 370 MB |
| Traducir | [VersorMT-EU10](https://huggingface.co/software-mansion/versorMT-EU10) | unos 140 MB |
| Texto a voz | Voces de Windows | 0 MB |
| Texto a voz (opcional) | [Supertonic 3](https://huggingface.co/Supertone/supertonic-3) | unos 400 MB |

Cada uno se descargará la primera vez que se use, avisando antes del tamaño.

## Atajos

| Atajo | Qué hace |
|---|---|
| Win + V | Abrir o cerrar Calco (configurable) |
| ↑ / ↓ | Moverse por la lista |
| Enter o doble clic | Pegar |
| Escribir | Buscar |
| Tab | Ir a los botones |
| Ctrl + P | Fijar |
| Supr | Borrar el elemento |
| Esc | Cerrar |

## Probarlo

```powershell
cargo build --release
.\target\release\calco.exe
```

La primera vez pregunta qué atajo usar. Después vive en el icono junto al reloj: con el botón derecho se pausa el
registro o se sale. `calco --muestra` abre la ventana con datos de ejemplo.

## Cómo está hecho

- **Rust** con [Slint](https://slint.dev) para la ventana: código nativo, sin navegador.
- Historial y guardados en **SQLite**.
- `crates/nucleo` guarda, busca y limpia, sin saber nada de ventanas; `crates/app` habla con Windows.
- En reposo gasta unos 30 MB, unos 7 de ellos propios, y nada de procesador. Al pulsar el atajo aparece en unos 50 ms;
  la primera vez, en unos 100.
- Modelos, cuando lleguen, con [ONNX Runtime](https://onnxruntime.ai), [LiteParse](https://github.com/run-llama/liteparse) y el motor
  de [Needle](https://github.com/cactus-compute/needle).
- Iconos de [Lucide](https://lucide.dev) y [Simple Icons](https://simpleicons.org).

## Créditos

- Built with versorMT-EU10 by Software Mansion S.A. ([ai.swmansion.com](https://ai.swmansion.com)).

Pruebas: `cargo test --workspace`.
