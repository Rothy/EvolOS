# NightRun

Three crates of [NightRun](https://github.com/hardrave/NIGHTRUN), MIT License,
see [LICENSE](LICENSE). Taken from revision
`cb1c2bbca1083a0029bb08c5596e80662a0338fb`:

- `nr-tensor`: arithmetic for quantized weights
- `nr-token`: splits text into tokens and back
- `nr-model`: file formats, inference and sampling

Changes in EvolOS:

- EvolOS reads GGUF files itself, so the fourth crate `nrconvert` is gone. What it
  knew about GGUF moved into `nr-model/src/gguf.rs` and `nr-token/src/build.rs`,
  rewritten for untrusted files, without `std` and in little memory. For Qwen3 it
  gives the same tokenizer and the same tensors as the converter, byte for byte.
- The `Cargo.toml` files name version, edition and license themselves.
- `nr-tensor/src/parallel.rs`: threads without work sleep instead of spinning,
  and they no longer miss work that arrives while they start.
- `nr-tensor/tests/parallel.rs`: a test for that.
- `nr-model/src/sample.rs`: samples from the best 20 tokens, as Qwen3 recommends.
- `nr-model/src/infer.rs`: `required_bytes` counts the wider buffer of models
  whose attention is wider than their hidden state, such as Qwen3. All shapes are
  checked when the file is read, before memory for the conversation is taken.
- `nr-model/src/format.rs`: `Model::parse` reads both formats, refuses numbers
  that do not fit together and tensors that appear twice, and tells a damaged
  file from a kind of model that nothing here can run.
- `nr-token/src/blob.rs`: refuses tokens outside of the vocabulary.
- `nr-model/tests/gguf.rs`: small correct and broken GGUF files.

Some of its tests need model files that are not part of this repository. They
end early and count as passed. EvolOS tests the real model in
`services/model/src/engine.rs`.
