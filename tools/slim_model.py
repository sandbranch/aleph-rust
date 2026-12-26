#!/usr/bin/env python3
"""Packs an embedding model into one small file that is read in place.

    slim_model.py MODEL.onnx TOKENIZER.json OUT

MODEL.onnx is hotchpotch's bekko-embedding-v1-a25m in 32-bit floats, and
TOKENIZER.json the one beside it. Nothing is trained; it is rounded:

- The word table leaves the graph, which then takes the words' vectors as its
  input. Each word's row is scaled to one size and cut in pieces, and each piece
  is written as the number of the nearest of 256 that stand for all of them
  there (product quantization). The first words, the commonest, are cut finer.
- The network's weights are 4-bit, 32 of them to a scale.
- The tokenizer's 34 MB of JSON become its words in the order of their bytes.
  Its list of which two pieces join isn't needed: any two do whose text is a
  word, the word with the lowest id first. `tokenizer_parts` checks that.

The file: `ALEPHEMB`, a u32 for the header's length, a JSON header naming each
part's place, then the parts, each starting at a multiple of 64.
"""

import json
import struct
import sys

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper
from onnxruntime.quantization.matmul_nbits_quantizer import DefaultWeightOnlyQuantConfig, MatMulNBitsQuantizer

# How many words, and the numbers in a piece of their rows; the last is for the rest.
TIERS = [(60_000, 3), (None, 6)]


def split_graph(path):
    """The network in 4 bits with `vectors` for its input, and the word table."""
    model = onnx.load(path)
    graph = model.graph
    gather = next(n for n in graph.node if n.op_type == "Gather" and n.input[1] == "input_ids")
    held = next(t for t in graph.initializer if t.name == gather.input[0])
    table = numpy_helper.to_array(held).astype(np.float32)
    graph.node.remove(gather)
    graph.initializer.remove(held)
    graph.input.append(helper.make_tensor_value_info("vectors", TensorProto.FLOAT, ["batch", "words", table.shape[1]]))
    for node in graph.node:
        for i, name in enumerate(node.input):
            if name == gather.output[0]:
                node.input[i] = "vectors"
    if not any("input_ids" in n.input for n in graph.node):
        graph.input.remove(next(i for i in graph.input if i.name == "input_ids"))
    del graph.value_info[:]
    how = DefaultWeightOnlyQuantConfig(block_size=32, is_symmetric=False, bits=4, op_types_to_quantize=("MatMul",), quant_axes=(("MatMul", 0),))
    q = MatMulNBitsQuantizer(model, algo_config=how)
    q.process()
    return q.model.model.SerializeToString(), table


def pieces(rows, size, rng, rounds=14):
    """Each piece's 256 stand-ins, and which of them each row has there."""
    n, width = rows.shape
    books = np.empty((width // size, 256, size), np.float32)
    codes = np.empty((n, width // size), np.uint8)
    near = lambda x, c: ((c**2).sum(1) - 2 * x @ c.T).argmin(1)
    for j in range(width // size):
        x = rows[:, j * size : (j + 1) * size]
        some = x[rng.choice(n, min(n, 50_000), False)]
        c = x[rng.choice(n, 256, False)].copy()
        for _ in range(rounds):
            to = near(some, c)
            count = np.bincount(to, minlength=256)[:, None]
            total = np.stack([np.bincount(to, some[:, q], 256) for q in range(size)], 1)
            c = np.where(count > 0, total / np.maximum(count, 1), c).astype(np.float32)
        # Rounded as it is written, so the nearest is the nearest of what is read.
        books[j] = c.astype(np.float16)
        codes[:, j] = near(x, books[j])
    return books, codes


def pack_table(table):
    rng = np.random.default_rng(1)
    sizes = np.sqrt((table**2).mean(1, keepdims=True)) + 1e-9
    rows = table / sizes
    codes, books, tiers, at = [], [], [], 0
    for words, size in TIERS:
        end = len(rows) if words is None else at + words
        b, c = pieces(rows[at:end], size, rng)
        codes.append(c.tobytes())
        books.append(b.astype("<f2").tobytes())
        tiers.append([end - at, size])
        at = end
    return b"".join(codes), b"".join(books), sizes.astype("<f2").tobytes(), tiers


def tokenizer_parts(path):
    t = json.load(open(path, encoding="utf-8"))
    vocab = t["model"]["vocab"]
    # A mark, as a run of new lines, is taken out of a text before anything joins.
    marks = {x["content"]: x for x in t["added_tokens"]}
    merges = [(a, b) for a, b in t["model"]["merges"] if a + b not in marks]
    made = [vocab[a + b] for a, b in merges]
    assert made == sorted(made), "a pair joins before one whose word has a lower id"
    kept = {w for w in vocab if len(w) == 1 and w not in marks} | {a + b for a, b in merges}
    known = set(merges)
    for w in kept:
        for i in range(1, len(w)):
            assert not (w[:i] in kept and w[i:] in kept) or (w[:i], w[i:]) in known, f"{w[:i]!r} and {w[i:]!r} don't join"
    words = sorted((w.encode(), vocab[w]) for w in kept)
    three = lambda v: np.asarray(v, "<u4").view(np.uint8).reshape(-1, 4)[:, :3].tobytes()
    parts = {"words": b"".join(w for w, _ in words), "starts": three(np.cumsum([0] + [len(w) for w, _ in words])), "ids": three([i for _, i in words])}
    ends = [t["post_processor"]["special_tokens"][s["SpecialToken"]["id"]]["ids"][0] for s in t["post_processor"]["single"] if "SpecialToken" in s]
    assert not any(m["rstrip"] or m["single_word"] or m["normalized"] for m in marks.values())
    meta = {"bytes": [vocab[f"<0x{b:02X}>"] if f"<0x{b:02X}>" in vocab else vocab[chr(b)] for b in range(256)], "ends": ends, "marks": [[w, m["id"], m["lstrip"]] for w, m in marks.items()]}
    return parts, meta


def main(model, tokenizer, out):
    words, meta = tokenizer_parts(tokenizer)
    graph, table = split_graph(model)
    codes, books, sizes, tiers = pack_table(table)
    parts = {"graph": graph, "table": codes, "books": books, "scales": sizes, **words}
    header = {"model": "bekko-embedding-v1-a25m", "license": "MIT", "width": table.shape[1], "tiers": tiers, "tokenizer": meta, "parts": {}}
    # The places depend on the header's length, so it is padded to a fixed one.
    room = len(json.dumps(header, ensure_ascii=False).encode()) + 600
    at = -(-(12 + room) // 64) * 64
    for name, data in parts.items():
        header["parts"][name] = [at, len(data)]
        at = -(-(at + len(data)) // 64) * 64
    text = json.dumps(header, ensure_ascii=False).encode().ljust(room)
    with open(out, "wb") as f:
        f.write(b"ALEPHEMB" + struct.pack("<I", room) + text)
        for name, data in parts.items():
            f.seek(header["parts"][name][0])
            f.write(data)
    print({k: f"{len(v) / 1e6:.1f} MB" for k, v in parts.items()})


if __name__ == "__main__":
    main(*sys.argv[1:])
