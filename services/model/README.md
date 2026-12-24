# Model cell

Runs a language model on the processor. It reads a GGUF file (version 2 or 3) in place: dense models of the kinds `qwen3`, `llama` and `granite` with tensors of the types F32, Q8_0, Q4_K and Q6_K. It also still reads the older `MODEL.NRM`. It checks the structure of a GGUF file, but not its checksum, because the format has none.

## Tested models

All of them are Q4_K_M, have the license Apache-2.0 and can be downloaded without an account. The address is `https://huggingface.co/REPOSITORY/resolve/REVISION/FILE`.

| id | repository | revision | file |
| --- | --- | --- | --- |
| Qwen3-0.6B | unsloth/Qwen3-0.6B-GGUF | 50968a4468ef4233ed78cd7c3de230dd1d61a56b | Qwen3-0.6B-Q4_K_M.gguf |
| Qwen3-1.7B | unsloth/Qwen3-1.7B-GGUF | d7f544eead698dbd1f15126ef60b45a1e1933222 | Qwen3-1.7B-Q4_K_M.gguf |
| granite-4.1-3b | ibm-granite/granite-4.1-3b-GGUF | ab4701481089b58a082ef63cc1cee738887293ff | granite-4.1-3b-Q4_K_M.gguf |
| Qwen3-4B | unsloth/Qwen3-4B-GGUF | 22c9fc8a8c7700b76a1789366280a6a5a1ad1120 | Qwen3-4B-Q4_K_M.gguf |

| id | bytes | sha256 |
| --- | --- | --- |
| Qwen3-0.6B | 396705472 | ac2d97712095a558e31573f62f466a3f9d93990898b0ec79d7c974c1780d524a |
| Qwen3-1.7B | 1107409472 | b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897 |
| granite-4.1-3b | 2099501664 | 662b0626cd58f443baea23559b469df6576a81d349649c59413b36a9fb32eb29 |
| Qwen3-4B | 2497281312 | f6f851777709861056efcdad3af01da38b31223a3ba26e61a4f8bf3a2195813a |

| id | file, MiB | 4096 tokens, MiB | sum, MiB | memory of the PC, MiB | reads, tokens per second | writes, tokens per second |
| --- | --- | --- | --- | --- | --- | --- |
| Qwen3-0.6B | 379 | 453 | 1220 | 1280 | 47 | 28 |
| Qwen3-1.7B | 1057 | 455 | 1900 | 1920 | 20 | 13 |
| granite-4.1-3b | 2003 | 328 | 2719 | 5376 | 15 | 7 |
| Qwen3-4B | 2382 | 587 | 3357 | 5632 | 13 | 6 |

The sum adds 128 MiB that stay free, so that other cells can start again, and about 260 MiB for the rest of the system. With less memory, the cell remembers 2048 or 1024 tokens instead of 4096.

The two larger models need more than their sum, because the boot loader wants the file in one piece and the memory of a PC has gaps. The column shows sizes at which the model started in QEMU with 4096 tokens. The gaps of a real PC can be different.

The speed was measured on Windows with an Intel Core i7-11850H and 8 threads. Inside QEMU the two larger models wrote about 4 tokens per second.

## Test another model

```
cargo run --release --target x86_64-pc-windows-gnu -p evolos-model --example measure -- MODEL.gguf
```

It shows the memory, some answers and the speed. The file has to be smaller than 4 GiB, because the stick uses FAT32.
