# NightRun

Four crates of [NightRun](https://github.com/hardrave/NIGHTRUN), MIT License,
see [LICENSE](LICENSE). Taken from revision
`cb1c2bbca1083a0029bb08c5596e80662a0338fb`:

- `nr-tensor`: arithmetic for quantized weights
- `nr-token`: splits text into tokens and back
- `nr-model`: file format, inference and sampling
- `nrconvert`: converts models from GGUF, runs on the development PC

Changes in EvolOS:

- The `Cargo.toml` files name version, edition and license themselves.
- `nr-tensor/src/parallel.rs`: threads without work sleep instead of spinning,
  and they no longer miss work that arrives while they start.
- `nr-tensor/tests/parallel.rs`: a test for that.
- `nr-model/src/sample.rs`: samples from the best 20 tokens, as Qwen3 recommends.
- `nr-model/src/infer.rs`: `required_bytes` counts the wider buffer of models
  whose attention is wider than their hidden state, such as Qwen3.

Some of its tests need model files that are not part of this repository. They
end early and count as passed. EvolOS tests the real model in
`services/model/src/engine.rs`.
