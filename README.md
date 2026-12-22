<p align="center">
  <img src="assets/icono.png" width="112" alt="Logo de Calco">
</p>

<h1 align="center">Calco</h1>

<p align="center">Portapapeles nativo para Windows: ligero, al instante y con tus comandos siempre a mano.</p>

Reemplazo del portapapeles de **Win + V** para Windows 11: una ventana pequeña con lo que has copiado, tus textos
guardados en carpetas y nada más. Sin emojis, GIF ni símbolos. Según lo que copies puede sacar el texto de una
imagen, transcribir un audio, traducir, leer en voz alta o convertir el archivo, **todo en tu equipo**.

> **En desarrollo.** Ya funciona todo lo de abajo.

![Calco: lo copiado, los guardados, una traducción y el conversor](assets/captura.png)

## Qué hace

- **Copiado**: texto, enlaces, HTML, imágenes y archivos, con buscador que no distingue tildes ni mayúsculas. Se maneja
  entero con el teclado o con el ratón, y se pueden fijar elementos.
- **Guardados**: carpetas y subcarpetas con su nombre, color e icono (Python, Rust, Docker…) para los comandos y textos
  que se olvidan. No caducan nunca.
- **Ver y oír**: al pulsar la miniatura, la imagen se abre en una ventana que se puede mover, y desde ahí a pantalla
  completa. Los audios suenan en la misma lista, y se puede saltar a cualquier punto.
- **De la web**: «Copiar imagen» funciona tal cual. Si copias la dirección de una imagen o de un audio, un botón lo trae
  a la carpeta Calco de Descargas. Calco no se conecta a nada hasta que lo pulsas.
- **IA en tu equipo**: saca el texto de una imagen, transcribe un audio, traduce entre español e inglés y lee en voz alta.
  Corre en un proceso aparte que arranca al usarla y se cierra a los 2, 5 o 15 minutos, con lo que devuelve toda la memoria.
- **Quitar el fondo** de una imagen, sin internet. Los logos y textos sobre fondo liso se recortan por color; las fotos, con
  un modelo pequeño que va bien si hay un motivo claro y falla en escenas confusas.
- **Conversor**: imágenes, audio, HTML y documentos a otros formatos con [Filee](https://github.com/KnifeLemon/Filee), que
  se instala aparte. Lo convertido queda copiado y se guarda en Calco (la lista y `Descargas\Calco`), en el Escritorio o en
  la carpeta que elijas. Si esa carpeta desaparece, se vuelve a guardar en Calco.
- **Limpieza automática**: al apagar el equipo, cada día o cada varios días, hasta una semana. Lo fijado no se borra.
- **Arranca con Windows**, solo para tu usuario y sin permisos de administrador. Se puede quitar en Ajustes.
- **Dos diseños**, Lista y Foco, en tema claro u oscuro y tres tamaños.
- **Win + V** o Ctrl + Alt + V, sin tocar la configuración de Windows: al cerrar Calco, Win + V vuelve a
  ser el de Windows.
- **Privado**: no registra lo que las aplicaciones marcan como confidencial, como hacen los gestores de contraseñas.
  Lo demás se guarda sin cifrar en `%APPDATA%\Calco`.

## Modelos

| Función | Modelo | Tamaño |
|---|---|---|
| Imagen a texto | [OCRia-nano 1.5](https://huggingface.co/llamaindex/OCRia-nano) | 29 MB |
| Audio a texto | [Whistle](https://huggingface.co/Cactus-Compute/whistle) | 18 MB |
| Audio a texto (opcional) | [Cohere Transcribe 2.0 Nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano) | unos 370 MB |
| Traducir | [VersorMT-EU10](https://huggingface.co/software-mansion/versorMT-EU10) | unos 140 MB |
| Quitar el fondo | [U-2-Netp](https://huggingface.co/BritishWerewolf/U-2-Netp) | 5 MB |
| Texto a voz | Voces de Windows | 0 MB |
| Texto a voz (opcional) | [Supertonic 3](https://huggingface.co/Supertone/supertonic-3) | unos 400 MB |

Cada uno se descarga la primera vez que se usa, avisando antes del tamaño, o se copia si otro programa ya lo tenía. Todos
menos Whistle y las voces de Windows comparten ONNX Runtime, otros 15 MB.

Se leen audios MP3, M4A, WAV, FLAC, AAC, WMA, OGG y OPUS (las notas de voz de WhatsApp). VersorMT traduce bien frases
normales, pero falla con palabras sueltas y jerga técnica: por eso el resultado se enseña antes de pegarlo, y los
comandos no se traducen.

## Cuánto ocupa y consume

| En disco | Tamaño |
|---|---|
| Calco (`calco.exe` y `calco-ia.exe`) | 31 MB |
| Con los modelos de leer imágenes, transcribir, traducir y quitar el fondo | unos 240 MB |
| Filee, aparte y opcional | 402 MB |

| Al usarlo | Memoria máxima | Tiempo |
|---|---|---|
| En reposo | 25 a 32 MB | sin gasto de procesador |
| Imagen abierta | 44 MB | |
| Oír un audio | 33 MB más | |
| Transcribir 10 s de audio | 66 MB más | 1,9 s |
| Sacar el texto de una captura | 204 MB más | 0,5 a 1,1 s |
| Quitar el fondo de una foto | 321 MB más | 0,2 a 0,4 s |
| Traducir una frase | 309 MB más | 0,1 a 1,7 s |

Medido el 22 de diciembre de 2026 en un solo equipo. Lo que dice «más» es del proceso de la IA, que se cierra solo.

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
| Enter o F11, con una imagen abierta | Pantalla completa |
| Esc | Cerrar |

## Instalar

Descarga `Calco-0.2.1-instalador.exe` de [Releases](https://github.com/K31NER/calco/releases) y ábrelo. Se instala solo para
tu usuario, sin permisos de administrador, y aparece en el menú Inicio; para actualizar, se abre el instalador nuevo. Al
desinstalarlo pregunta si borrar también tu historial y tus guardados. No está firmado, así que Windows puede avisar la
primera vez.

## Compilarlo

```powershell
cargo build --release --workspace
.\target\release\calco.exe
```

El instalador se hace con [Inno Setup](https://jrsoftware.org/isinfo.php): ver `instalador/calco.iss`.

La primera vez pregunta qué atajo usar. Después vive en el icono junto al reloj: con el botón derecho se pausa el
registro o se sale. `calco --muestra` abre la ventana con datos de ejemplo.

## Cómo está hecho

- **Rust** con [Slint](https://slint.dev) para la ventana: código nativo, sin navegador.
- Historial en **SQLite**; guardados en un JSON con copia diaria.
- `crates/nucleo` guarda, busca y limpia, sin saber nada de ventanas; `crates/app` habla con Windows; `crates/ia` es el
  proceso de los modelos.
- En reposo gasta unos 30 MB, unos 7 de ellos propios, y nada de procesador. Al pulsar el atajo aparece en unos 50 ms;
  la primera vez, en unos 100.
- Modelos con [ONNX Runtime](https://onnxruntime.ai) y el motor de [Needle](https://github.com/cactus-compute/needle).
  `crates/ocria` es el lector de imágenes de [LiteParse](https://github.com/run-llama/liteparse) (Apache 2.0), sin el resto.
- Iconos de [Lucide](https://lucide.dev) y [Simple Icons](https://simpleicons.org).

## Créditos

- Built with versorMT-EU10 by Software Mansion S.A. ([ai.swmansion.com](https://ai.swmansion.com)).

Pruebas: `cargo test --workspace`.

## Licencia

Calco es de código abierto con licencia [MIT](LICENSE). Lo que usa conserva la suya: `crates/ocria` es Apache 2.0, y los
modelos, que se descargan aparte, tienen sus propias condiciones.

<a href="https://slint.dev"><img alt="#MadeWithSlint" src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" height="60"></a>
