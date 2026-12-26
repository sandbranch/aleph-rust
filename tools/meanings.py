#!/usr/bin/env python3
"""What the model says before it is packed: `meanings.py MODEL.onnx TOKENIZER.json OUT`, the
answers `crates/aleph-meaning/tests/meanings.rs` holds the Rust to."""

# Needs onnxruntime, numpy and tokenizers under 1.0.
import json
import sys

import numpy as np
import onnxruntime as ort
from tokenizers import Tokenizer

TEXTS = [
    "Harbour ledger",
    "The boat needs new varnish before winter",
    "Båten behöver ny fernissa före vintern",
    "O barco precisa de verniz novo antes do inverno",
    "Das Boot braucht vor dem Winter neuen Lack",
    "How to sharpen a chisel",
    "Que hacer con las sobras de arroz",
    "昨日、友だちと港まで歩いた。",
    "В гавани стоял туман",
    "كان الضباب في الميناء",
    "बंदरगाह में कोहरा था",
    "ท่าเรือมีหมอก",
    "Notebook › Boats\nVarnish\n#errand #boat\nstatus: Todo",
    "def f(x):\n    return x + 1.5  # it's 12345678\n\n",
    "don't we'll I'M CamelCaseWord naïve café e\u0301",
    "  three   spaces\t and tabs \r\n\r\n end  ",
    "emoji 🛶🧑‍🔧 and ½ №5 ™",
    "a/b/c https://example.org/x?y=1&z=2 $%^&*",
    "x",
    "",
    "An <eos> in a text, a  <mask> and a <0x41>",
    "hahahahahaha aaaaaaaaaaa ======== ..........",
    "Räksmörgås på bryggan\n\n\n\tmed citron",
]


def main(model, tokenizer, out):
    tok = Tokenizer.from_file(tokenizer)
    tok.no_padding()
    tok.no_truncation()
    run = ort.InferenceSession(model)
    rows = []
    for text in TEXTS:
        ids = tok.encode(text).ids
        feed = {"input_ids": np.array([ids], np.int64), "attention_mask": np.ones((1, len(ids)), np.int64)}
        v = run.run(None, feed)[0][0].mean(0)
        rows.append({"text": text, "ids": ids, "vector": [round(float(x), 5) for x in v / np.linalg.norm(v)]})
    json.dump(rows, open(out, "w"), ensure_ascii=False)


if __name__ == "__main__":
    main(*sys.argv[1:])
