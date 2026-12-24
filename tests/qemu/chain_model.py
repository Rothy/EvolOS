"""Builds a tiny model whose answer is known, so a test needs no download.

It goes through the same cell as a real one. Every token has a place of its own
in the hidden state, the layers add nothing, and the output names the token that
follows. So each token leads to exactly one other.
"""

import struct
from pathlib import Path
from string import ascii_lowercase

LAST_OF_PROMPT = "\n\n"
END = "<|im_end|>"
CONTROL = ["<|im_start|>", END, "<|endoftext|>"]
THOUGHTS = ["<think>", "</think>", LAST_OF_PROMPT]
CONTROL_TYPE, NORMAL_TYPE = 3, 1
F32, Q8_0 = 0, 8
BLOCK = 32
ALIGNMENT = 32


def letters_of_bytes() -> list[str]:
    """The letters that stand for the bytes 0 to 255 in GPT-2 vocabularies."""
    visible = {*range(0x21, 0x7F), *range(0xA1, 0xAD), *range(0xAE, 0x100)}
    hidden = iter(range(256, 512))
    return [chr(byte if byte in visible else next(hidden)) for byte in range(256)]


def text(value: str) -> bytes:
    data = value.encode()
    return struct.pack("<Q", len(data)) + data


def pair(key: str, value: object) -> bytes:
    match value:
        case str():
            kind, data = 8, text(value)
        case int():
            kind, data = 4, struct.pack("<I", value)
        case float():
            kind, data = 6, struct.pack("<f", value)
        case [int(), *_]:
            kind, data = 9, struct.pack(f"<IQ{len(value)}i", 5, len(value), *value)
        case list():
            kind, data = 9, struct.pack("<IQ", 8, len(value)) + b"".join(map(text, value))
        case _:
            raise TypeError(key)
    return text(key) + struct.pack("<I", kind) + data


def matrix(width: int, rows: list[list[int]]) -> bytes:
    """Zeros, with ones at the places named for each row."""
    data = bytearray()
    for places in rows:
        values = bytearray(width)
        for place in places:
            values[place] = 127
        for start in range(0, width, BLOCK):
            data += struct.pack("<e", 1 / 127) + values[start : start + BLOCK]
    return bytes(data)


def write_gguf(
    target: Path,
    answer: list[str],
    endless: bool = False,
    effort: int = BLOCK,
    knows_pairs: bool = False,
) -> None:
    """The parts of the answer must differ. A larger effort makes it slower.

    Every letter of a question is a token, or every two letters if it knows
    pairs. A long prompt needs that.
    """
    letters = letters_of_bytes()
    encode = lambda part: "".join(letters[byte] for byte in part.encode())  # noqa: E731
    pairs_of_letters = [(a, b) for a in " " + ascii_lowercase for b in ascii_lowercase if knows_pairs]
    phrases = [*THOUGHTS, *answer, *map("".join, pairs_of_letters)]
    names = [*letters, *map(encode, phrases), *CONTROL]
    number = {name: index for index, name in enumerate([*letters, *phrases, *CONTROL])}
    before: list[list[int]] = [[] for _ in names]
    for part, after in zip([LAST_OF_PROMPT, *answer], [*answer, answer[0] if endless else END]):
        before[number[after]].append(number[part])

    vocabulary = len(names)
    width = -(-vocabulary // BLOCK) * BLOCK
    ones = lambda count: struct.pack(f"<{count}f", *[1.0] * count)  # noqa: E731
    empty = lambda columns, rows: ([columns, rows], Q8_0, bytes(columns * rows // BLOCK * 34))  # noqa: E731
    layer = {
        "attn_norm": ([width], F32, ones(width)),
        "attn_q_norm": ([BLOCK], F32, ones(BLOCK)),
        "attn_k_norm": ([BLOCK], F32, ones(BLOCK)),
        "attn_q": empty(width, BLOCK),
        "attn_k": empty(width, BLOCK),
        "attn_v": empty(width, BLOCK),
        "attn_output": empty(BLOCK, width),
        "ffn_norm": ([width], F32, ones(width)),
        "ffn_gate": empty(width, effort),
        "ffn_up": empty(width, effort),
        "ffn_down": empty(effort, width),
    }
    tensors = {
        "token_embd": ([width, vocabulary], Q8_0, matrix(width, [[token] for token in range(vocabulary)])),
        **{f"blk.0.{name}": tensor for name, tensor in layer.items()},
        "output_norm": ([width], F32, ones(width)),
        "output": ([width, vocabulary], Q8_0, matrix(width, before)),
    }
    pairs = {
        "general.architecture": "qwen3",
        "general.name": "Test chain",
        "general.file_type": 7,
        "qwen3.embedding_length": width,
        "qwen3.block_count": 1,
        "qwen3.attention.head_count": 1,
        "qwen3.attention.head_count_kv": 1,
        "qwen3.attention.key_length": BLOCK,
        "qwen3.attention.layer_norm_rms_epsilon": 1e-6,
        "qwen3.feed_forward_length": effort,
        "qwen3.context_length": 4096,
        "qwen3.rope.freq_base": 10000.0,
        "tokenizer.ggml.model": "gpt2",
        "tokenizer.ggml.pre": "qwen2",
        "tokenizer.ggml.tokens": names,
        "tokenizer.ggml.token_type": [NORMAL_TYPE] * (vocabulary - len(CONTROL))
        + [CONTROL_TYPE] * len(CONTROL),
        "tokenizer.ggml.merges": [" ".join(map(encode, pair)) for pair in pairs_of_letters],
        "tokenizer.ggml.eos_token_id": number[END],
    }

    head = b"GGUF" + struct.pack("<IQQ", 3, len(tensors), len(pairs))
    head += b"".join(pair(key, value) for key, value in pairs.items())
    data = bytearray()
    for name, (shape, kind, content) in tensors.items():
        head += text(f"{name}.weight") + struct.pack(f"<I{len(shape)}Q", len(shape), *shape)
        head += struct.pack("<IQ", kind, len(data))
        data += content + bytes(-len(content) % ALIGNMENT)
    target.write_bytes(head + bytes(-len(head) % ALIGNMENT) + data)
