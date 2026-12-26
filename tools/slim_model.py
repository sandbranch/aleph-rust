#!/usr/bin/env python3
"""Packs an embedding model into one small file that is read in place.

    slim_model.py MODEL.onnx TOKENIZER.json OUT

MODEL.onnx is IBM's granite-embedding-97m-multilingual-r2 in 32-bit floats, its
word table cut to the words of TOKENIZER.json, as Aleph ships both. Nothing is
trained; it is rounded:

- The word table leaves the graph, which then takes the words' vectors as its
  input. Each word's row is scaled to one size and cut in pieces, and each piece
  is written as the number of the nearest of 256 that stand for all of them
  there (product quantization). The first words, the commonest, are cut finer.
- The network's weights are 4-bit, 32 of them to a scale.
- The tokenizer's 25 MB of JSON become its merges as sorted numbers, and the few
  whole words the merges alone wouldn't give.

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
TIERS = [(40_000, 2), (None, 4)]


def byte_letters():
    """The letter GPT-2's byte-level alphabet writes for each byte."""
    plain = [*range(33, 127), *range(161, 173), *range(174, 256)]
    out = {b: chr(b) for b in plain}
    n = 0
    for b in range(256):
        if b not in out:
            out[b] = chr(256 + n)
            n += 1
    return out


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


def merged(word, ranks):
    """The ids a word's letters merge to: the lowest-ranked pair first, leftmost first."""
    while len(word) > 1:
        best = min(range(len(word) - 1), key=lambda i: (ranks.get((word[i], word[i + 1]), (1 << 30, 0))[0], i))
        hit = ranks.get((word[best], word[best + 1]))
        if hit is None:
            break
        word[best : best + 2] = [hit[1]]
    return word


def tokenizer_parts(path):
    t = json.load(open(path, encoding="utf-8"))
    vocab = t["model"]["vocab"]
    ranks = {}
    for rank, (a, b) in enumerate(t["model"]["merges"]):
        ranks[vocab[a], vocab[b]] = (rank, vocab[a + b])
    letters = byte_letters()
    by_letter = {c: b for b, c in letters.items()}
    # A byte with no word of its own is left out of a text, as the tokenizer does.
    first = [vocab.get(letters[b], -1) for b in range(256)]
    # `ignore_merges`: a word that is whole in the vocabulary is taken as it is.
    whole = []
    for word, i in vocab.items():
        if all(c in by_letter and c in vocab for c in word) and merged([vocab[c] for c in word], ranks) != [i]:
            whole.append([bytes(by_letter[c] for c in word).hex(), i])
    rows = sorted((a, b, rank, i) for (a, b), (rank, i) in ranks.items())
    a, b, rank, i = (np.array(c, np.uint64) for c in zip(*rows))
    keys = (a << np.uint64(18) | b).astype("<u8")
    split = next(p["pattern"]["Regex"] for p in t["pre_tokenizer"]["pretokenizers"] if p["type"] == "Split")
    ends = [t["post_processor"]["special_tokens"][s["SpecialToken"]["id"]]["ids"][0] for s in t["post_processor"]["single"] if "SpecialToken" in s]
    special = [[x["content"], x["id"]] for x in t["added_tokens"]]
    packed = (keys, (rank << np.uint64(18) | i).astype("<u8"))
    meta = {"split": split, "bytes": first, "whole": whole, "ends": ends, "special": special}
    return packed, meta


def main(model, tokenizer, out):
    graph, table = split_graph(model)
    codes, books, sizes, tiers = pack_table(table)
    (keys, values), meta = tokenizer_parts(tokenizer)
    # Both numbers are under 2^40: five bytes each.
    five = lambda v: v.view(np.uint8).reshape(-1, 8)[:, :5].tobytes()
    parts = {"graph": graph, "table": codes, "books": books, "scales": sizes, "pairs": five(keys), "merged": five(values)}
    header = {"model": "granite-embedding-97m-multilingual-r2", "license": "Apache-2.0", "width": table.shape[1], "tiers": tiers, "pairs": len(keys), "tokenizer": meta, "parts": {}}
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
    print({k: f"{len(v) / 1e6:.1f} MB" for k, v in parts.items()}, len(meta["whole"]), "whole words")


if __name__ == "__main__":
    main(*sys.argv[1:])
