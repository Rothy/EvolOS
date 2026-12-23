# ADR 0003: A local model before the network

- **Status:** Accepted
- **Date:** 2026-12-23

## Context

The plan put the network and a remote model (phases 2 and 3) before a local model (phase 4). That needs drivers for network cards, a network stack and encryption before the first answer appears.

## Decision

The local model comes first. A language model only calculates: it needs memory and processor time, but no driver. It also shows the idea best, because it works in a cell without any way out.

- **Model:** Qwen3-1.7B with 4 bit weights, Apache-2.0. It fits on PCs with 4 GB of memory. Qwen3-0.6B with 8 bit weights was tried first. It is half as large, but its answers were too weak. Qwen itself only offers 8 bit files of the larger model, so the file comes from Unsloth.
- **Engine:** Parts of [NightRun](../../vendor/nightrun/README.md), which runs without an operating system. `llama.cpp` would need a C++ library and much of POSIX.
- **File format:** The model is converted on the development PC, so the cell reads a simple file instead of parsing GGUF.
- The model file is not part of the repository. `tools/model.py` downloads it and checks its hash.

## Consequences

- A chat works without a network.
- Speed depends on the processor, because there is no graphics driver.
- Larger models can be converted with the same tool. Which one becomes the default will be decided after measurements on real PCs.
- Network and models in the home network follow next.
