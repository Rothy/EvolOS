# Licensing

**The operating system is free and stays free. What others build around it is up to them.**

| Part | License |
|---|---|
| Operating system: boot code, kernel, services, drivers, elements, views, EvolOS Embedded, build tools and tests | [GPL-3.0-or-later](LICENSE) |
| Interfaces for others: [`kernel-api/`](kernel-api) and [`sdk/`](sdk), later also `schemas/` and ability contracts | [Apache-2.0](LICENSES/Apache-2.0.txt) |
| Documentation and images | [CC-BY-4.0](LICENSES/CC-BY-4.0.txt) |

Unless a file or folder says otherwise, the GPL applies.

## Work of others

All texts come with each version, in the file `LICENSES.TXT` on the stick and in the release. [`licenses.py`](tools/licenses.py) collects them from this repository and from every package that is in a program. If a text is missing, the build ends.

| Part | License |
|---|---|
| [`vendor/nightrun/`](vendor/nightrun): engine for language models from [NightRun](https://github.com/hardrave/NIGHTRUN) | [MIT](vendor/nightrun/LICENSE) |
| [`vendor/bootstrap/`](vendor/bootstrap): styles of [Bootstrap](https://getbootstrap.com) 5.3.9 for the website, unchanged | [MIT](vendor/bootstrap/LICENSE) |
| [`elements/assets/`](elements/assets): the fonts Atkinson Hyperlegible Next and Mono, and symbols from the Noto fonts | [OFL-1.1](elements/assets/OFL.txt) |
| [`boot/assets/`](boot/assets): the font [Spleen](https://github.com/fcambus/spleen) | [BSD-2-Clause](boot/assets/SPLEEN-LICENSE) |
| [`drivers/net/e1000e/`](drivers/net/e1000e): steps and constants from [Intel's driver in FreeBSD](drivers/net/e1000e/SOURCES.md) | [BSD-3-Clause](drivers/net/e1000e/LICENSE-INTEL) |
| [`drivers/net/igc/`](drivers/net/igc): steps and constants from [Intel's driver in FreeBSD](drivers/net/igc/SOURCES.md) | [BSD-3-Clause](drivers/net/igc/LICENSE-INTEL) |
| [`drivers/net/iwm/`](drivers/net/iwm): steps and constants from [the driver of OpenBSD](drivers/net/iwm/SOURCES.md), parts of it from Intel | [ISC](drivers/net/iwm/LICENSE-OPENBSD) and [BSD-3-Clause](drivers/net/iwm/LICENSE-INTEL) |
| [`drivers/net/iwx/`](drivers/net/iwx): steps and constants from [the driver of OpenBSD](drivers/net/iwx/SOURCES.md), parts of it from Intel | [ISC](drivers/net/iwx/LICENSE-OPENBSD) and [BSD-3-Clause](drivers/net/iwx/LICENSE-INTEL) |
| [`drivers/net/intel-wifi/`](drivers/net/intel-wifi): what the drivers for the Wi-Fi cards of Intel share, from [the drivers of OpenBSD](drivers/net/intel-wifi/SOURCES.md), parts of it from Intel | [ISC](drivers/net/intel-wifi/LICENSE-OPENBSD) and [BSD-3-Clause](drivers/net/intel-wifi/LICENSE-INTEL) |
| [Programs of Intel for its Wi-Fi cards](https://gitlab.com/kernel-firmware/linux-firmware), fetched for the build and passed on packed and unchanged with their license, not in the repository | [License of Intel](https://gitlab.com/kernel-firmware/linux-firmware/-/blob/main/LICENSES/LICENCE.iwlwifi-firmware), without source code |
| [`abilities/time/zones/`](abilities/time/zones): rules from the [IANA time zone database](https://www.iana.org/time-zones) | Public domain |
| [`embedded/espressif/bootloader/`](embedded/espressif/bootloader): the bootloaders of ESP-IDF, built by Espressif | [Apache-2.0](LICENSES/Apache-2.0.txt) |
| [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md), adapted from the [Contributor Covenant](https://www.contributor-covenant.org/version/3/0/) | [CC-BY-SA-4.0](https://creativecommons.org/licenses/by-sa/4.0/) |
| Engine for web pages [Blitz](https://github.com/DioxusLabs/blitz), fetched for the build, not in the repository | MIT or Apache-2.0 |
| [Stylo](https://github.com/servo/stylo) for the styles of web pages, fetched for the build and [changed in four lines](tools/blitz.py), not in the repository | [MPL-2.0](LICENSES/MPL-2.0.txt) |
| [Symphonia](https://github.com/pdeljanov/Symphonia), which decodes music, fetched for the build and unchanged, not in the repository | [MPL-2.0](LICENSES/MPL-2.0.txt) |
| Rust packages named in [`Cargo.lock`](Cargo.lock) and [that of the page](views/page/Cargo.lock), not in the repository | See `LICENSES.TXT` |
| Wi-Fi for EvolOS Embedded: closed libraries of Espressif inside [`esp-wifi-sys`](https://github.com/esp-rs/esp-wifi-sys) and `esp-phy`, fetched for the build, not in the repository. They are in the firmware `ESP32C3.EFW` that EvolOS brings along, with the license as `ESP.TXT`. Espressif names it for its files of [Wi-Fi](https://github.com/espressif/esp32-wifi-lib) and [radio](https://github.com/espressif/esp-phy-lib) | [Apache-2.0](LICENSES/Apache-2.0.txt), without source code |
| Language model [Qwen3-1.7B](https://huggingface.co/Qwen/Qwen3-1.7B), [converted by Unsloth](https://huggingface.co/unsloth/Qwen3-1.7B-GGUF), not in the repository | Apache-2.0 |

## Why this combination

- **GPL for the system:** Nobody can turn EvolOS into a closed product. Whoever distributes a modified version must also provide its source code under the GPL. Selling copies is allowed, but every recipient may pass them on for free.
- **Apache for the interfaces:** Abilities, servers and apps can use them under any license, free or commercial.
- **No transfer of copyright:** Contributors keep their rights and license their work under the terms above. No single party, including the founder, can later close the shared code without the consent of the other rights holders.

## Programs running on EvolOS

It is our intent that programs which only use the published interfaces are independent works and do not have to use the GPL. The exact legal wording for this will be settled before the first stable interface is released.

## Names

Windows is a trademark of Microsoft, macOS is a trademark of Apple, Linux is a trademark of Linus Torvalds. EvolOS has no connection to any of them.

These licenses do not grant rights to the project name or future logos. "EvolOS" is a working title.

This page is a summary, not legal advice. The license texts are decisive.
