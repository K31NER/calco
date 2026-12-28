<p align="center">
  <img src="assets/icono.png" width="112" alt="Calco logo">
</p>

<h1 align="center">Calco</h1>

<p align="center">A native clipboard manager for Windows: light, instant, and with your commands always at hand.</p>

<p align="center"><b>English</b> · <a href="README.es.md">Español</a></p>

<p align="center">
  <a href="https://github.com/K31NER/calco/releases/latest"><img src="https://img.shields.io/github/v/release/K31NER/calco?style=flat" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue?style=flat" alt="MIT license"></a>
  <a href="#install"><img src="https://img.shields.io/badge/platform-Windows%2011-0078D4?style=flat" alt="Platform: Windows 11"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/made%20with-Rust-B7410E?style=flat" alt="Made with Rust"></a>
</p>

Calco replaces the **Win + V** clipboard on Windows 11 with a small window that shows what you have copied, the texts you
keep in folders, and nothing else. No emojis, GIFs or symbols. Depending on what you copy, it can pull the text out of an
image, transcribe audio, translate, read aloud or convert the file, **all on your own PC**.

![Calco: copied items, audio capture, a translation and saved folders](assets/captura.png)

> **Status:** Calco is young and still changing. Everything described here already works, but it has only been tested on
> one PC. The interface and the installer are in Spanish only.

## Features

- **Copied** (*Copiado*): text, links, HTML, images and files, with a search that ignores accents and case. You can do
  everything with the keyboard or with the mouse, and pin the items you want to keep.
- **Saved** (*Guardados*): folders and subfolders with their own name, color and icon (Python, Rust, Docker…) for the
  commands and texts you keep forgetting. They never expire.
- **View and listen**: click a thumbnail to open the image in a window you can move, and go full screen from there. Audio
  plays right in the list, and you can jump to any point.
- **From the web**: your browser's "Copy image" just works. If you copy the address of an image or an audio file, a button
  (*Traer imagen* or *Traer audio*) saves it to the Calco folder in Downloads. Calco does not open that address until you
  click it.
- **AI on your PC**: extracts the text from an image, transcribes audio, translates between 10 languages, and reads
  aloud. It runs in a separate process that starts when you use it and closes as soon as it finishes or after 2, 5 or 15
  minutes, as you choose, giving all of its memory back.
- **Translate your way**: Calco detects the language and remembers which one you translate into. If it gets it wrong, or
  you want another, change it above the result and it translates again right away. Spanish, English, German, French,
  Greek, Italian, Dutch, Polish, Portuguese and Romanian.
- **Audio capture** (*Capturar audio*): turns what your PC is playing, your microphone, or both into text. In
  *Portapapeles* (clipboard) mode, limited to 1, 3 or 5 minutes, the text is copied when you stop. *Reunión* (meeting)
  mode has no limit, can be paused, and keeps saving to a timestamped `.md` file; when listening to both, it separates what
  you say from what others say. An indicator or a bookmark is always visible while recording. Sound is processed on your
  PC and never saved: only the text is kept. **Tell the other people before you transcribe a conversation**: in many places
  the law requires their consent.
- **Background removal**, offline once its model is downloaded. Logos and text on a plain background are cut out by color;
  photos use a small model that does well with a clear subject and fails on cluttered scenes.
- **Converter**: images, audio, HTML and documents to other formats with [Filee](https://github.com/KnifeLemon/Filee),
  which is installed separately. The result is copied for you and saved in Calco (the list and `Downloads\Calco`), on the
  Desktop or in a folder of your choice. If that folder disappears, files go back to Calco.
- **Automatic cleanup**: when you shut down, every day or every few days, up to a week. Pinned items are never deleted.
- **Starts with Windows**, for your user only and without administrator rights. You can turn it off in Settings (*Ajustes*).
- **Two layouts**, List (*Lista*) and Focus (*Foco*), in light or dark theme, three sizes and the color you choose: five
  presets, the Windows accent or your own. Calco lightens or darkens it so it stays readable.
- **Win + V** or Ctrl + Alt + V, without touching your Windows settings: when you close Calco, Win + V goes back to
  Windows.
- **Private**: it does not record what apps mark as confidential, as password managers do. Everything else is stored
  unencrypted in `%APPDATA%\Calco`.

## Install

1. Download `Calco-<version>-instalador.exe` from the [latest release](https://github.com/K31NER/calco/releases/latest).
2. Open it. Calco is installed for your user only, without administrator rights, and appears in the Start menu.
3. The first time, choose which shortcut opens it: Win + V or Ctrl + Alt + V.

It needs 64-bit Windows 11. The installer is not signed, so SmartScreen may warn you the first time: click **More info**
and then **Run anyway** if you trust the source.

To update, open the new installer. When you uninstall, it asks whether to delete your history and saved texts too.

After that, Calco lives in the icon next to the clock. Right-click it to pause recording (*Pausar el registro*) or to quit
(*Salir*).

### Build from source

You need [Rust](https://rustup.rs) with the Visual Studio C++ build tools:

```powershell
cargo build --release --workspace
.\target\release\calco.exe
```

The installer also needs Python and [Inno Setup 7](https://jrsoftware.org/isinfo.php) (`ISCC.exe` in your `PATH`):

```powershell
python instalador\licencias.py target\LICENCIAS-DE-TERCEROS.txt
ISCC.exe instalador\calco.iss
```

`calco --muestra` opens the window with sample data. Run the tests with `cargo test --workspace`.

## Shortcuts

| Shortcut | Action |
|---|---|
| Win + V | Open or close Calco (configurable) |
| ↑ / ↓ | Move through the list |
| Enter or double-click | Paste |
| Type | Search |
| Tab | Go to the buttons |
| Ctrl + P | Pin |
| Delete | Delete the item |
| Enter or F11, with an image open | Full screen |
| Esc | Close |

## Models

| Task | Model | Size | License |
|---|---|---|---|
| Image to text | [OCRia-nano 1.5](https://huggingface.co/llamaindex/OCRia-nano) | 29 MB | [OCRia-nano](https://huggingface.co/llamaindex/OCRia-nano/blob/main/LICENSE) |
| Audio to text | [TinyASR](https://huggingface.co/TelegramMessenger/TinyASR) | 34 MB per language pack | GPL 3.0 |
| Audio to text (optional) | [Whistle](https://huggingface.co/Cactus-Compute/whistle) | 18 MB | Apache 2.0 |
| Audio to text (optional) | [Cohere Transcribe 2.0 Nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano) | about 370 MB | Apache 2.0 |
| Translation | [VersorMT-EU10](https://huggingface.co/software-mansion/versorMT-EU10) | about 140 MB | [Software Mansion AI](https://huggingface.co/software-mansion/versorMT-EU10/blob/main/LICENSE) |
| Background removal | [U-2-Netp](https://huggingface.co/BritishWerewolf/U-2-Netp) | 5 MB | Apache 2.0 |
| Text to speech | Windows voices | 0 MB | |
| Text to speech (optional) | [Supertonic 3](https://huggingface.co/Supertone/supertonic-3) | about 400 MB | [OpenRAIL](https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE) |

Each one is downloaded the first time you use it, after telling you its size, or copied if another program already had it.
All of them except TinyASR, Whistle and the Windows voices share ONNX Runtime, another 15 MB.
ONNX Runtime needs the [Visual C++ Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe), which many PCs already have. If those functions fail on a fresh
Windows install, install it. The rest of Calco works without it.

Calco reads MP3, M4A, WAV, FLAC, AAC, WMA, OGG and OPUS audio (WhatsApp voice notes). VersorMT translates ordinary
sentences well but struggles with single words and technical jargon. That is why you see the result before pasting it, and
why commands are not translated.

## Size and resource use

| On disk | Size |
|---|---|
| Calco (`calco.exe` and `calco-ia.exe`) | 35 MB |
| With the models for reading images, transcribing, translating and removing backgrounds | about 260 MB |
| Filee, separate and optional | 402 MB |

| In use | Peak memory | Time |
|---|---|---|
| Idle | 25 to 32 MB | no CPU use |
| Image open | 44 MB | |
| Playing audio | 33 MB more | |
| Transcribing 10 s of audio | 98 MB more | 0.7 to 1.6 s |
| Extracting the text from a screenshot | 204 MB more | 0.5 to 1.1 s |
| Removing the background from a photo | 321 MB more | 0.2 to 0.4 s |
| Translating a sentence | 309 MB more | 0.1 to 1.7 s |

Measured on December 22, 2026 on a single PC (transcription, on December 28). Figures marked "more" belong to the AI process, which closes on its own.

## How it is built

- **Rust** with [Slint](https://slint.dev) for the window: native code, no browser.
- History in **SQLite**; saved texts in a JSON file with a daily backup.
- When idle it uses about 30 MB, some 7 of them its own, and no CPU. The window appears about 50 ms after you press the
  shortcut, or about 100 the first time.
- Models run on [ONNX Runtime](https://onnxruntime.ai) and the [Needle](https://github.com/cactus-compute/needle) engine.

| Folder | Contents |
|---|---|
| `crates/nucleo` | Storing, searching and cleaning up, with no knowledge of windows |
| `crates/app` | `calco.exe`: the interface and everything that talks to Windows |
| `crates/ia` | `calco-ia.exe`: the process that runs the models |
| `crates/ocria` | The image reader from [LiteParse](https://github.com/run-llama/liteparse) (Apache 2.0), without the rest |
| `crates/tinyasr` | The speech recognizer from [TinyASR](https://github.com/dkaraush/tinyasr) (GPL 3.0), unmodified |
| `instalador` | Inno Setup script and third-party licenses |

## Credits

- Built with versorMT-EU10 by Software Mansion S.A. ([ai.swmansion.com](https://ai.swmansion.com)). Calco uses the
  [ONNX conversion](https://huggingface.co/onnx-community/versorMT-EU10-ONNX) by onnx-community, a modified version that
  Software Mansion neither provides nor endorses.
- Image reading uses [OCRia-nano](https://huggingface.co/llamaindex/OCRia-nano) and code from
  [LiteParse](https://github.com/run-llama/liteparse), both by LlamaIndex.
- Transcription with [TinyASR](https://github.com/dkaraush/tinyasr) by dkaraush and Telegram, which detects speech with
  [Silero VAD](https://github.com/snakers4/silero-vad) (MIT).
- Icons from [Lucide](https://lucide.dev) and [Simple Icons](https://simpleicons.org).

## License

Calco is open source under the [MIT](LICENSE) license. What it uses keeps its own: `crates/ocria` is Apache 2.0 and
`crates/tinyasr` is GPL 3.0. Because `calco-ia.exe` includes TinyASR, **that program is distributed under the
[GPL 3.0](crates/tinyasr/LICENSE)**; its complete source is this repository at the tag of each release. `calco.exe` does
not contain it and stays MIT. The
models, which are downloaded separately, have their own terms. Check them before using Calco at work: OCRia-nano and
VersorMT-EU10 restrict commercial use by organizations above certain revenue or funding limits.

<a href="https://slint.dev"><img alt="#MadeWithSlint" src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" height="60"></a>
