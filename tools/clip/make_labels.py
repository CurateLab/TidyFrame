"""Builds src/clip_labels.bin: CLIP text embeddings for tools/clip/labels.tsv.

Each label belongs to a broad topic (columns 4 and 5); TidyFrame groups images by topic and only
when the model is sure, so a group appears only if enough photos form it.
Needs: pip install onnxruntime tokenizers numpy, and the CLIP ViT-B/32 text model
(Xenova/clip-vit-base-patch32, MIT): onnx/text_model.onnx + tokenizer.json.
Usage: python tools/clip/make_labels.py <dir with text_model.onnx and tokenizer.json>
Output: little-endian f32, rows of 512 values, L2-normalised, in the order of labels.tsv.
"""
import pathlib
import sys

import numpy as np
import onnxruntime as ort
from tokenizers import Tokenizer

here = pathlib.Path(__file__).resolve().parent
src = pathlib.Path(sys.argv[1])
rows = [l.split("\t") for l in (here / "labels.tsv").read_text(encoding="utf-8").splitlines() if l and not l.startswith("#")]
prompts = [r[2] if len(r) > 2 and r[2] else f"a photo of {r[0]}" for r in rows]

tok = Tokenizer.from_file(str(src / "tokenizer.json"))
# Pad with the end token (49407) to 77: CLIP takes the first end token as the sentence embedding.
enc = [tok.encode(p).ids[:77] for p in prompts]
ids = np.array([e + [49407] * (77 - len(e)) for e in enc], dtype=np.int64)
mask = np.array([[1] * len(e) + [0] * (77 - len(e)) for e in enc], dtype=np.int64)

sess = ort.InferenceSession(str(src / "onnx_text_model.onnx" if (src / "onnx_text_model.onnx").exists() else src / "text_model.onnx"))
names = [i.name for i in sess.get_inputs()]
feeds = {"input_ids": ids}
if "attention_mask" in names:
    feeds["attention_mask"] = mask
outs = sess.run(None, feeds)
out_names = [o.name for o in sess.get_outputs()]
emb = outs[out_names.index("text_embeds")] if "text_embeds" in out_names else outs[0]
emb = emb / np.linalg.norm(emb, axis=1, keepdims=True)
dst = here.parent.parent / "src" / "clip_labels.bin"
dst.write_bytes(emb.astype("<f4").tobytes())
print(f"{len(rows)} labels -> {dst} ({emb.shape})")
