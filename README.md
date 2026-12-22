<p align="center">
  <img src="assets/icono.png" width="112" alt="Logo de Calco">
</p>

<h1 align="center">Calco</h1>

<p align="center">Portapapeles nativo para Windows: ligero, al instante y con tus comandos siempre a mano.</p>

Reemplazo del portapapeles de **Win + V** para Windows 11: una ventana pequeña con lo que has copiado, tus textos
guardados en carpetas y nada más. Sin emojis, GIF ni símbolos. Según lo que copies puede sacar el texto de una
imagen, transcribir un audio, traducir, leer en voz alta o convertir el archivo, **todo en tu equipo**.

> **En desarrollo.** Todavía no hay una versión para instalar. Lo que sigue describe la primera versión, y la imagen
> es del prototipo de diseño.

![Calco: lo copiado y los guardados](assets/captura.png)

## Qué hará

- **Copiado**: texto, enlaces, HTML, imágenes y audios, con buscador. Se maneja entero con el teclado o con el ratón.
- **Guardados**: carpetas y subcarpetas con su nombre, color e icono (Python, Rust, Docker…) para los comandos y
  textos que se olvidan. No caducan nunca.
- **Limpieza automática**: al apagar el equipo, cada día o cada varios días, hasta una semana. Lo fijado y lo
  guardado no se borra.
- **IA bajo demanda**: los modelos corren en un proceso aparte que arranca al usarlos y se cierra tras unos minutos,
  con lo que devuelve toda la memoria.
- **Conversor**: imágenes, audio y HTML a otros formatos con Filee, si está instalado.
- **Dos diseños**, Lista y Foco, en tema claro u oscuro y tres tamaños.
- **Win + V** o el atajo que elijas, sin permisos de administrador ni cambios en Windows: al cerrar Calco, Win + V
  vuelve a ser el de Windows.
- **Privado**: no registra lo que las aplicaciones marcan como confidencial y solo usa internet para descargar los
  modelos.

## Modelos

| Función | Modelo | Tamaño |
|---|---|---|
| Imagen a texto | [OCRia-nano 1.5](https://huggingface.co/llamaindex/OCRia-nano) | 99 MB |
| Audio a texto | [Whistle](https://huggingface.co/Cactus-Compute/whistle) | 17 MB |
| Audio a texto (opcional) | [Cohere Transcribe 2.0 Nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano) | unos 370 MB |
| Traducir | [VersorMT-EU10](https://huggingface.co/software-mansion/versorMT-EU10) | unos 140 MB |
| Texto a voz | Voces de Windows | 0 MB |
| Texto a voz (opcional) | [Supertonic 3](https://huggingface.co/Supertone/supertonic-3) | unos 400 MB |

Cada uno se descarga la primera vez que se usa, avisando antes del tamaño.

## Atajos

| Atajo | Qué hace |
|---|---|
| Win + V | Abrir Calco (configurable) |
| ↑ / ↓ | Moverse por la lista |
| Enter o doble clic | Pegar |
| Escribir | Buscar |
| Ctrl + P | Fijar |
| Supr | Borrar el elemento |
| Esc | Cerrar |

## Cómo está hecho

- **Rust** con [Slint](https://slint.dev) para la ventana: código nativo, sin navegador.
- Historial y guardados en **SQLite**.
- Modelos con [ONNX Runtime](https://onnxruntime.ai), [LiteParse](https://github.com/run-llama/liteparse) y el motor
  de [Needle](https://github.com/cactus-compute/needle).
- Iconos de [Lucide](https://lucide.dev) y [Simple Icons](https://simpleicons.org).

## Créditos

- Built with versorMT-EU10 by Software Mansion S.A. ([ai.swmansion.com](https://ai.swmansion.com)).
