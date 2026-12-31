# 來源與授權 · Source attribution and licensing

目前交付使用 Rust、Slint 及原生語音函式庫。原創程式採 MIT；第三方字典、介面工具、引擎及模型各自保留授權。下方 Python 相依項只屬歷史紀錄，不是目前套件的執行環境。

Current distributions use Rust, Slint, and native speech libraries. Original code uses MIT. Third-party data, UI tools, engines, and models retain their own terms. Python dependencies below are historical and are not the current runtime.


Original YueKey code is MIT-licensed; see LICENSE. This applies to original
code, documentation and artwork only. Generated dictionaries are not MIT.
GPL-3.0, LGPL-3.0 and CC-BY-4.0 texts are included in LICENSES/.
On Debian/Ubuntu, the GPL-3 and LGPL-3 texts are also available in
`/usr/share/common-licenses/GPL-3` and `/usr/share/common-licenses/LGPL-3`.
Data and vendored code retain their respective licenses; this file does not
relicense third-party material. Dictionary sources and their licenses are listed below.

| Input | Source | License / notice |
|---|---|---|
| Cangjie 5 base table | https://github.com/rime/rime-cangjie | Repository LGPL-3.0; base table carries its own GPL notice and credits 五倉世紀 / chinesecj.com. Preserve both notices. |
| Quick supplementary table | https://github.com/rime/rime-quick | LGPL-3.0, upstream LICENSE retained. |
| Cantonese vocabulary and frequencies | https://github.com/rime/rime-cantonese | CanCLID, CC-BY-4.0. Uses essay-cantonese.txt, jyut6ping3.words.dict.yaml, jyut6ping3.phrase.dict.yaml. The separately ODbL-licensed maps dataset is not used. |
| Hong Kong supplementary mappings | https://gitlab.freedesktop.org/cangjie/libcangjie | Upstream data/table.txt declared public domain; imported from the checksum-pinned Ubuntu libcangjie3-data package. Full package copyright included. |
| Prediction plugin | https://github.com/rime/librime-predict | BSD-3-Clause. Pinned revision in vendor/librime-predict/UPSTREAM, full license retained beside source. |
| Rime | https://github.com/rime/librime | BSD-3-Clause, installed separately by Ubuntu or Weasel. |
| Lua extension | https://github.com/hchunhui/librime-lua | BSD-3-Clause, installed separately by Ubuntu or Weasel. |
| SenseVoice Small Yue | https://huggingface.co/ASLP-lab/WSYue-ASR | Apache-2.0 model card; ASLP-lab Cantonese fine-tune of SenseVoice Small. |
| SenseVoice ONNX export | https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2025-09-09 | Export by sherpa-onnx maintainers; revision and SHA-256 pinned in speech setup. |
| sherpa-onnx native runtime | https://github.com/k2-fsa/sherpa-onnx | Apache-2.0; checksum-pinned 1.13.8 CPU shared libraries accessed through the C API. |
| ONNX Runtime | https://github.com/microsoft/onnxruntime | MIT; native runtime dependency. Text retained in LICENSES/ONNXRuntime-MIT.txt. |
| Slint 1.19.1 | https://slint.dev | Royalty-free Desktop, Mobile, and Web Applications License 2.0 for this desktop application. Full text in LICENSES/LicenseRef-Slint-Royalty-free-2.0.md. The Advanced page displays AboutSlint attribution. |
| opencc-fmmseg 0.8.0 | https://crates.io/crates/opencc-fmmseg | MIT according to the pinned crate manifest; native Rust conversion with embedded dictionaries. Crate license files accompany the runtime notices. |
| Silero VAD | https://github.com/snakers4/silero-vad | MIT; sherpa-compatible ONNX model pinned by SHA-256; MIT text retained in LICENSES/Silero-VAD-MIT.txt. |
| CT-Transformer punctuation | https://modelscope.cn/models/iic/punc_ct-transformer_zh-cn-common-vocab272727-pytorch | Apache-2.0 according to the ModelScope model metadata; sherpa-onnx INT8 export is checksum verified; Apache-2.0 text retained in LICENSES/Apache-2.0.txt. |
| Historic OpenCC Python implementation | https://github.com/yichen0831/opencc-python | Apache-2.0; installed from a pinned wheel with its conversion dictionaries. |
| Historic NumPy | https://numpy.org | BSD-3-Clause; installed from a pinned wheel with bundled dependency notices. |

YueKey transforms full Cangjie codes to their first and last letters, adds HK
code alternatives, assigns Cantonese frequency weights, and builds continuation
predictions by splitting observed words into prefix/suffix pairs. These are
modified datasets with project-specific candidate ordering.
Legacy `zx` punctuation follows the traditional 75-position Big5 sequence
`A140`–`A1AC`, preserved as an explicit Unicode table in `xtask/src/data.rs` and reduced to first/last letters
(`zxab` → `zb`). It retains full-code order and distinct small/vertical Unicode
forms. This replaces libcangjie's incomplete 38-symbol subset. The other upstream
`z` category conventions are excluded, and symbols do not enter predictions.
References and mapping details are in [docs/PUNCTUATION.md](docs/PUNCTUATION.md).
`data/sources.lock.json` records exact revisions, package versions, URLs, and
SHA-256 hashes. `cargo xtask fetch` verifies all inputs before use. `cargo xtask data` transforms them, and `cargo xtask check-data` checks the pinned reference output.

The prediction plugin has project-specific module/component names and per-engine
mutable prediction state. The immutable mapping database remains shared. Original
notices and the modified source accompany its binary package.

GNOME and Fcitx5 integrations use their installed native candidate renderers.
Original theme SVGs and CSS are part of YueKey. Fonts are supplied by Ubuntu's
fonts-noto-cjk package and are not bundled or modified here.

YueKey is an independent open-source project.

## Windows distribution additions

| Input | Source | License / notice |
|---|---|---|
| Weasel frontend | https://github.com/rime/weasel | GPL-3.0; unmodified official 0.17.4 installer bundled as a separate prerequisite. Full license in LICENSES/GPL-3.0.txt; exact binary, upstream source and notices documented in [docs/WEASEL.md](docs/WEASEL.md). |
| Historic sounddevice | https://github.com/spatialaudio/python-sounddevice | MIT; includes PortAudio binaries and their notices. |
| PortAudio | https://github.com/PortAudio/portaudio | MIT-style license; native Windows DLL built from checksum-pinned v19.7.0 source. PORTAUDIO-LICENSE.txt accompanies the runtime. |
| Historic comtypes | https://github.com/enthought/comtypes | MIT; Windows UI Automation bindings. |
| Historic truststore | https://github.com/sethmlarson/truststore | MIT; native Windows certificate-chain validation for HTTPS downloads. |
| Historic Python, Tcl/Tk | https://www.python.org/ and https://www.tcl-lang.org/ | PSF and Tcl/Tk licenses; included with the portable executable. |
| Historic PyInstaller bootloader | https://github.com/pyinstaller/pyinstaller | GPL-2.0-or-later with bootloader exception permitting distribution of bundled applications under their own terms. |
| Historic PyYAML | https://github.com/yaml/pyyaml | MIT. |
| Historic CFFI | https://cffi.readthedocs.io/ | MIT. |

Rust 套件建置會從 `cargo metadata --locked` 收集目標依賴的授權欄位及原始授權檔案，寫入 `cargo-licenses.tsv` 及各套件通知目錄。Linux 位置為 `/usr/share/doc/yuekey/licenses`，Windows 為 `LICENSES/runtime`。原生語音函式庫的授權文字保留在根目錄 `LICENSES/`，並隨套件交付。

Rust package builders use `cargo metadata --locked` to collect target dependency license declarations and original notice files. `cargo-licenses.tsv` lists pinned crate versions and terms. Linux installs notices under `/usr/share/doc/yuekey/licenses`; Windows uses `LICENSES/runtime`. Native speech library license texts are retained under the root `LICENSES/` directory and accompany packages.

Python、Tcl/Tk、PyInstaller 及 wheel 通知只適用於舊版。現行套件 audit 拒絕 Python 原始碼、位元碼及 frozen-runtime 元件。Linux DEB 包含模型；Windows 另行下載模型。

Python, Tcl/Tk, PyInstaller, and wheel notices apply to older distributions only. Current package audits reject Python source, bytecode, and frozen-runtime components. Linux DEBs bundle speech models. Windows downloads model weights separately.

Model files retain their upstream names, authors and licenses listed above;
ONNX quantized exports are upstream transformations, not new YueKey models. The corresponding source archive includes all
checksum-pinned dictionary inputs under `build/sources/` and the transformation
scripts, alongside the full GPL, LGPL and CC-BY texts. The generated character
dictionary retains the upstream GPL table notice; its supplemental mappings and
frequency inputs retain the LGPL/CC-BY terms above. These datasets are distributed
separately from the MIT tool code and are not relicensed by the root LICENSE.

Bundled model license texts were obtained from the [Apache license](https://www.apache.org/licenses/LICENSE-2.0.txt) and [Silero VAD v6.2](https://github.com/snakers4/silero-vad/blob/v6.2/LICENSE). README illustrations were generated for YueKey; prompt records are in `docs/images/README.md`.
