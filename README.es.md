<p align="center">
  <img src="assets/icono.png" width="112" alt="Logo de Calco">
</p>

<h1 align="center">Calco</h1>

<p align="center">Portapapeles nativo para Windows: ligero, al instante y con tus comandos siempre a mano.</p>

<p align="center"><a href="README.md">English</a> · <b>Español</b></p>

<p align="center">
  <a href="https://github.com/K31NER/calco/releases/latest"><img src="https://img.shields.io/github/v/release/K31NER/calco?style=flat" alt="Última versión"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licencia-MIT-blue?style=flat" alt="Licencia MIT"></a>
  <a href="#instalación"><img src="https://img.shields.io/badge/plataforma-Windows%2011-0078D4?style=flat" alt="Plataforma: Windows 11"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/hecho%20con-Rust-B7410E?style=flat" alt="Hecho con Rust"></a>
</p>

Calco reemplaza el portapapeles de **Win + V** en Windows 11 por una ventana pequeña con lo que has copiado, tus textos
guardados en carpetas y nada más. Sin emojis, GIF ni símbolos. Según lo que copies puede sacar el texto de una imagen,
transcribir un audio, traducir, leer en voz alta o convertir el archivo, **todo en tu equipo**.

![Calco: lo copiado, la captura de audio, una traducción y los guardados](assets/captura.png)

> **Estado:** Calco es joven y sigue cambiando. Todo lo que se describe aquí ya funciona, pero solo se ha probado en un
> equipo. La interfaz y el instalador están solo en español.

## Qué hace

- **Copiado**: texto, enlaces, HTML, imágenes y archivos, con buscador que no distingue tildes ni mayúsculas. Se maneja
  entero con el teclado o con el ratón, y se pueden fijar elementos.
- **Guardados**: carpetas y subcarpetas con su nombre, color e icono (Python, Rust, Docker…) para los comandos y textos
  que se olvidan. No caducan nunca.
- **Ver y oír**: al pulsar la miniatura, la imagen se abre en una ventana que se puede mover, y desde ahí a pantalla
  completa. Los audios suenan en la misma lista, y se puede saltar a cualquier punto.
- **De la web**: «Copiar imagen» funciona tal cual. Si copias la dirección de una imagen o de un audio, un botón (*Traer
  imagen* o *Traer audio*) lo guarda en la carpeta Calco de Descargas. Calco no abre esa dirección hasta que lo pulsas.
- **IA en tu equipo**: saca el texto de una imagen, transcribe un audio, traduce entre 10 idiomas y lee en voz alta.
  Corre en un proceso aparte que arranca al usarla y se cierra al terminar o a los 2, 5 o 15
  minutos, según elijas, con lo que devuelve toda la memoria.
- **Traducir como quieras**: Calco detecta el idioma y recuerda a cuál traduces. Si se equivoca, o quieres otro, cámbialo
  arriba del resultado y se traduce al momento. Español, inglés, alemán, francés, griego, italiano, neerlandés, polaco,
  portugués y rumano.
- **Capturar audio**: pasa a texto lo que suena en el PC, tu micrófono o los dos. En *Portapapeles*, con un tope de 1, 3
  o 5 minutos, el texto queda copiado al parar. En *Reunión* no hay tope, se puede pausar, y se va guardando en un archivo
  `.md` con la hora; si escuchas los dos, separa lo que dices tú de lo que dicen los demás. Mientras graba siempre se ve
  un indicador o un marcador. El sonido se procesa en tu equipo y no se guarda: solo queda el texto. **Avisa a los demás
  antes de transcribir una conversación**: en muchos sitios la ley exige su permiso.
- **Quitar el fondo** de una imagen, sin internet una vez descargado su modelo. Los logos y textos sobre fondo liso se
  recortan por color; las fotos, con un modelo pequeño que va bien si hay un motivo claro y falla en escenas confusas.
- **Conversor**: imágenes, audio, HTML y documentos a otros formatos con [Filee](https://github.com/KnifeLemon/Filee), que
  se instala aparte. Lo convertido queda copiado y se guarda en Calco (la lista y `Descargas\Calco`), en el Escritorio o en
  la carpeta que elijas. Si esa carpeta desaparece, se vuelve a guardar en Calco.
- **Limpieza automática**: al apagar el equipo, cada día o cada varios días, hasta una semana. Lo fijado no se borra.
- **Arranca con Windows**, solo para tu usuario y sin permisos de administrador. Se puede quitar en Ajustes.
- **Dos diseños**, Lista y Foco, en tema claro u oscuro, tres tamaños y el color que elijas: cinco listos, el de Windows o
  uno propio. Calco lo aclara u oscurece para que se lea.
- **Win + V** o Ctrl + Alt + V, sin tocar la configuración de Windows: al cerrar Calco, Win + V vuelve a ser el de Windows.
- **Privado**: no registra lo que las aplicaciones marcan como confidencial, como hacen los gestores de contraseñas.
  Lo demás se guarda sin cifrar en `%APPDATA%\Calco`.

## Instalación

1. Descarga `Calco-<versión>-instalador.exe` de la [última versión](https://github.com/K31NER/calco/releases/latest).
2. Ábrelo. Calco se instala solo para tu usuario, sin permisos de administrador, y aparece en el menú Inicio.
3. La primera vez, elige el atajo que lo abre: Win + V o Ctrl + Alt + V.

Necesita Windows 11 de 64 bits. El instalador no está firmado, así que SmartScreen puede avisar la primera vez: pulsa
**Más información** y luego **Ejecutar de todas formas** si confías en el origen.

Para actualizar, abre el instalador nuevo. Al desinstalarlo pregunta si borrar también tu historial y tus guardados.

Después, Calco vive en el icono junto al reloj: con el botón derecho se pausa el registro o se sale.

### Compilarlo

Necesitas [Rust](https://rustup.rs) con las herramientas de C++ de Visual Studio:

```powershell
cargo build --release --workspace
.\target\release\calco.exe
```

El instalador necesita además Python e [Inno Setup 7](https://jrsoftware.org/isinfo.php) (`ISCC.exe` en el `PATH`):

```powershell
python instalador\licencias.py target\LICENCIAS-DE-TERCEROS.txt
ISCC.exe instalador\calco.iss
```

`calco --muestra` abre la ventana con datos de ejemplo. Las pruebas se pasan con `cargo test --workspace`.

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

## Modelos

| Función | Modelo | Tamaño | Licencia |
|---|---|---|---|
| Imagen a texto | [OCRia-nano 1.5](https://huggingface.co/llamaindex/OCRia-nano) | 29 MB | [OCRia-nano](https://huggingface.co/llamaindex/OCRia-nano/blob/main/LICENSE) |
| Audio a texto | [TinyASR](https://huggingface.co/TelegramMessenger/TinyASR) | 34 MB por paquete de idiomas | GPL 3.0 |
| Audio a texto (opcional) | [Whistle](https://huggingface.co/Cactus-Compute/whistle) | 18 MB | Apache 2.0 |
| Audio a texto (opcional) | [Cohere Transcribe 2.0 Nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano) | unos 370 MB | Apache 2.0 |
| Traducir | [VersorMT-EU10](https://huggingface.co/software-mansion/versorMT-EU10) | unos 140 MB | [Software Mansion AI](https://huggingface.co/software-mansion/versorMT-EU10/blob/main/LICENSE) |
| Quitar el fondo | [U-2-Netp](https://huggingface.co/BritishWerewolf/U-2-Netp) | 5 MB | Apache 2.0 |
| Texto a voz | Voces de Windows | 0 MB | |
| Texto a voz (opcional) | [Supertonic 3](https://huggingface.co/Supertone/supertonic-3) | unos 400 MB | [OpenRAIL](https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE) |

Cada uno se descarga la primera vez que se usa, avisando antes del tamaño, o se copia si otro programa ya lo tenía. Todos
menos TinyASR, Whistle y las voces de Windows comparten ONNX Runtime, otros 15 MB.
ONNX Runtime necesita [Visual C++ Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe), que muchos equipos ya tienen. Si esas funciones fallan en un
Windows recién instalado, instálalo. El resto de Calco funciona sin él.

Se leen audios MP3, M4A, WAV, FLAC, AAC, WMA, OGG y OPUS (las notas de voz de WhatsApp). VersorMT traduce bien frases
normales, pero falla con palabras sueltas y jerga técnica: por eso el resultado se enseña antes de pegarlo, y los
comandos no se traducen.

## Cuánto ocupa y consume

| En disco | Tamaño |
|---|---|
| Calco (`calco.exe` y `calco-ia.exe`) | 35 MB |
| Con los modelos de leer imágenes, transcribir, traducir y quitar el fondo | unos 260 MB |
| Filee, aparte y opcional | 402 MB |

| Al usarlo | Memoria máxima | Tiempo |
|---|---|---|
| En reposo | 25 a 32 MB | sin gasto de procesador |
| Imagen abierta | 44 MB | |
| Oír un audio | 33 MB más | |
| Transcribir 10 s de audio | 98 MB más | 0,7 a 1,6 s |
| Sacar el texto de una captura | 204 MB más | 0,5 a 1,1 s |
| Quitar el fondo de una foto | 321 MB más | 0,2 a 0,4 s |
| Traducir una frase | 309 MB más | 0,1 a 1,7 s |

Medido el 22 de diciembre de 2026 en un solo equipo (transcribir, el 28). Lo que dice «más» es del proceso de la IA, que se cierra solo.

## Cómo está hecho

- **Rust** con [Slint](https://slint.dev) para la ventana: código nativo, sin navegador.
- Historial en **SQLite**; guardados en un JSON con copia diaria.
- En reposo gasta unos 30 MB, unos 7 de ellos propios, y nada de procesador. Al pulsar el atajo aparece en unos 50 ms;
  la primera vez, en unos 100.
- Modelos con [ONNX Runtime](https://onnxruntime.ai) y el motor de [Needle](https://github.com/cactus-compute/needle).

| Carpeta | Contenido |
|---|---|
| `crates/nucleo` | Guarda, busca y limpia, sin saber nada de ventanas |
| `crates/app` | `calco.exe`: la interfaz y todo lo que habla con Windows |
| `crates/ia` | `calco-ia.exe`: el proceso de los modelos |
| `crates/ocria` | El lector de imágenes de [LiteParse](https://github.com/run-llama/liteparse) (Apache 2.0), sin el resto |
| `crates/tinyasr` | El reconocedor de voz de [TinyASR](https://github.com/dkaraush/tinyasr) (GPL 3.0), sin cambios |
| `instalador` | Guion de Inno Setup y licencias de terceros |

## Créditos

- Built with versorMT-EU10 by Software Mansion S.A. ([ai.swmansion.com](https://ai.swmansion.com)). Calco usa la
  [conversión a ONNX](https://huggingface.co/onnx-community/versorMT-EU10-ONNX) de onnx-community, una versión modificada
  que Software Mansion no ofrece ni respalda.
- La lectura de imágenes usa [OCRia-nano](https://huggingface.co/llamaindex/OCRia-nano) y código de
  [LiteParse](https://github.com/run-llama/liteparse), los dos de LlamaIndex.
- Transcribe con [TinyASR](https://github.com/dkaraush/tinyasr), de dkaraush y Telegram, que detecta la voz con
  [Silero VAD](https://github.com/snakers4/silero-vad) (MIT).
- Iconos de [Lucide](https://lucide.dev) y [Simple Icons](https://simpleicons.org).

## Licencia

Calco es de código abierto con licencia [MIT](LICENSE). Lo que usa conserva la suya: `crates/ocria` es Apache 2.0 y
`crates/tinyasr`, GPL 3.0. Como `calco-ia.exe` lleva TinyASR dentro, **ese programa se distribuye con la
[GPL 3.0](crates/tinyasr/LICENSE)**; su código completo es este repositorio en la etiqueta de cada versión. `calco.exe` no
lo contiene y sigue siendo MIT. Los
modelos, que se descargan aparte, tienen sus propias condiciones. Revísalas antes de usar Calco en el trabajo: OCRia-nano
y VersorMT-EU10 limitan el uso comercial de las organizaciones que superan ciertos ingresos o financiación.

<a href="https://slint.dev"><img alt="#MadeWithSlint" src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" height="60"></a>
