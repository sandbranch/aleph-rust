#!/usr/bin/env python3
"""Packs Aleph's embedding model into one file that is read in place.

    slim_model.py MODEL_DIR OUT

MODEL_DIR holds `onnx/model_w8e4.onnx` and `tokenizer.json` as Aleph ships them.
Nothing is trained or rounded but the table's scales, 32-bit to 16-bit floats:

- The word table (43 of the model's 75 MB) leaves the ONNX file, which then takes
  the words' vectors as its input. A text's few rows are read from the file.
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
from onnx import TensorProto, helper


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
    model = onnx.load(path)
    graph = model.graph
    held = {t.name: t for t in graph.initializer}
    gather = next(n for n in graph.node if n.op_type == "GatherBlockQuantized")
    table, _, scales = (held.get(n) for n in gather.input[:3])
    block = next(a.i for a in gather.attribute if a.name == "block_size")
    vectors = gather.output[0]
    width = table.dims[1]
    graph.node.remove(gather)
    graph.initializer.remove(table)
    graph.initializer.remove(scales)
    graph.input.append(helper.make_tensor_value_info(vectors, TensorProto.FLOAT, ["batch", "words", width]))
    graph.input[-1].name = "vectors"
    for node in graph.node:
        for i, name in enumerate(node.input):
            if name == vectors:
                node.input[i] = "vectors"
    if not any("input_ids" in n.input for n in graph.node):
        graph.input.remove(next(i for i in graph.input if i.name == "input_ids"))
    onnx.checker.check_model(model)
    half = np.frombuffer(scales.raw_data, np.float32).astype(np.float16)
    return model.SerializeToString(), table.raw_data, half.tobytes(), width, block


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


def main(folder, out):
    graph, table, scales, width, block = split_graph(f"{folder}/onnx/model_w8e4.onnx")
    (keys, values), meta = tokenizer_parts(f"{folder}/tokenizer.json")
    # Both numbers are under 2^40: five bytes each.
    five = lambda v: v.view(np.uint8).reshape(-1, 8)[:, :5].tobytes()
    parts = {"graph": graph, "table": table, "scales": scales, "pairs": five(keys), "merged": five(values)}
    header = {"model": "granite-embedding-97m-multilingual-r2@w8e4", "license": "Apache-2.0", "width": width, "block": block, "pairs": len(keys), "tokenizer": meta, "parts": {}}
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
