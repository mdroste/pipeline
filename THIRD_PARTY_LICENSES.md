# Third-party software notices

Pipeline is released under the [MIT License](LICENSE). Its installers also
contain Rust and JavaScript libraries and the Poppler PDF tools, which keep
their own licenses as described below. The optional Windows graphics card
download contains llama.cpp.

Every installer includes this notice, Pipeline's MIT license,
`THIRD_PARTY_LIBRARIES.txt`, and the Poppler license text that came with that
platform's Poppler build.

## Bundled Poppler

Pipeline runs Poppler's `pdftoppm` and `pdftotext` as separate programs.
Poppler is licensed under the GPL. Its license text is bundled beside these
tools.

| Platform | Source of the bundled tools |
| --- | --- |
| macOS | The Homebrew Poppler installed on the build machine |
| Linux | The Ubuntu Poppler packages installed on the build machine |
| Windows | The archive pinned by URL and SHA-256 in `scripts/release/poppler-lock.json`, including its libraries |

The macOS and Linux builds aren't pinned to an exact Homebrew formula or
Ubuntu package snapshot. `resources/poppler/BUNDLE_INVENTORY.json` in each
build records the Poppler version and the SHA-256 of every bundled file.

Source code for Poppler and its distributions is available from:

- the [Poppler project](https://poppler.freedesktop.org/);
- the [Homebrew formula repository](https://github.com/Homebrew/homebrew-core);
- the [Ubuntu source archive](https://launchpad.net/ubuntu/+source/poppler); and
- the [Windows distribution](https://github.com/oschwartz10612/poppler-windows).

The installed app doesn't include these source archives.

## Optional llama.cpp on Windows

The engine installer downloads `llama-server` and the libraries it loads from
llama.cpp's Vulkan release for graphics card recognition. These files are not
included in the desktop installer. The upstream archive
is pinned by URL and SHA-256 in `scripts/release/llama-vulkan-lock.json`, and
Pipeline signs these files. llama.cpp is licensed under the MIT license, and its
license text is included in the downloaded runtime's `runtime/licenses` directory.
The archive also contains
Microsoft's `libomp140.x86_64.dll`, distributed under its Visual Studio
redistribution terms.

## Rust and JavaScript libraries

The app includes compiled Rust crates and a compiled JavaScript interface.
`THIRD_PARTY_LIBRARIES.txt` lists each one with its stated license and the
license text it publishes. `Cargo.lock` and `package-lock.json` record their
exact versions and checksums. Each library's own license applies. PDF highlight
export uses the `lopdf` crate (MIT). Its dependencies use the MIT or Apache-2.0
licenses, and `unicode-normalization` also carries the Unicode-3.0 data license.

The interface also includes these fonts and components. Their license texts are
in `THIRD_PARTY_LIBRARIES.txt`, under `katex` and `pdfjs-dist`.

| Component | Used for | License |
| --- | --- | --- |
| KaTeX and its math fonts | Math in reports and print export | MIT |
| pdf.js | The PDF reader | Apache-2.0 |
| Foxit fonts, in pdf.js | Standard PDF fonts | BSD-style |
| Liberation fonts, in pdf.js | Standard PDF fonts | GPL-2.0 with a font exception |
| JBIG2 decoder, in pdf.js | Scanned PDF images | BSD-style |
| OpenJPEG decoder, in pdf.js | JPEG 2000 images in PDFs | BSD-2-Clause |
| qcms, in pdf.js | PDF color management | MIT |
| QuickJS, in pdf.js | Scripts in PDF forms | Distributed with pdf.js |

## Bundled interface and report fonts

Pipeline bundles these fonts as local WOFF2 files under the SIL Open Font
License 1.1. Full copyright notices and license texts are included with the
frontend assets in `fonts/licenses/`. The source URLs and SHA-256 checksums
for the font files and licenses are recorded in `fonts/manifest.json`.

| Family | Upstream source |
| --- | --- |
| Inter | [Inter](https://github.com/rsms/inter) |
| Instrument Sans | [Instrument Sans](https://github.com/Instrument/instrument-sans) |
| IBM Plex Sans | [IBM Plex](https://github.com/IBM/plex) |
| Source Sans 3 | [Adobe Source Sans](https://github.com/adobe-fonts/source-sans) |
| Source Serif 4 | [Adobe Source Serif](https://github.com/adobe-fonts/source-serif) |

The app includes upright and italic variable fonts and each family's available
script subsets. The typeface preference changes display within Pipeline; it
does not install fonts on the operating system.

## Optional PDF parser

These components aren't in the installer. Pipeline downloads them only when
you install or update the parser in Settings, stores them in `~/.pipeline/`, and removes
them when you uninstall the parser.

| Component | Version | License |
| --- | --- | --- |
| PaddleOCR-VL 1.8 GGUF model and vision projector | Model revision `160d75aebaf1c56c6bd3b8b195e14d2a2b9b52a2` | Apache-2.0 |
| PaddleOCR-VL 1.8 model, on new Windows installs | Model revision `104b2c073daf3dd0fa96d2f1eca46c5002f0e6f5` | Apache-2.0 |
| `llama.cpp` runtime, including optional signed Vulkan support on Windows | 1.2.0 (b13368) | MIT |
| uv | 0.11.26 | MIT or Apache-2.0 |
| CPython | 3.12.13 | Python Software Foundation License |
| `paddleocr` and `paddlepaddle`, with their locked dependencies | 3.8.0 and 3.2.1 | Apache-2.0 |
| PP-DocLayoutV4 layout model | Fixed Paddle model artifact | Apache-2.0 |

Pipeline checks the SHA-256 of every download before using it. The Python
packages are pinned by URL and hash in a PEP 751 lock file in this
repository.

## Native conversation commands

Pipeline includes the MIT-licensed Microsoft MXC Rust SDK for operating-system
sandboxing. Its license and those of its Rust dependencies are included in the
bundled library notices. Linux uses separately installed Bubblewrap,
slirp4netns, iproute2, iptables, and util-linux. Its private filesystem view uses
the kernel FUSE interface and the compiled `fuse-backend-rs` library, under its
Apache-2.0 and BSD-3-Clause licenses. These license texts are included in the
bundled library notices.

Operating-system components, such as WebView2, WebKit, and macOS frameworks,
aren't redistributed with Pipeline.
