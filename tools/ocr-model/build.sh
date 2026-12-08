#!/usr/bin/env bash
# Rebuilds models/pp-ocrv6/ from pinned PP-OCRv6 revisions on Hugging Face.
#
# Adapted from PlotTracer's tools/ocr-model/build.sh (same conversion; PlotTracer
# ships tiny det + tiny rec, PageLifter ships tiny det + SMALL rec — chosen
# 2026-12-04: tiny rec misread capital Å and several Latin letters on a real
# book page; small read the Swedish fixture perfectly at ~2x tiny's time;
# medium was no better on it and ~30x slower).
#
# Needs a Python with paddlepaddle, paddle2onnx and pyyaml (on the desktop:
# ~/ml/paddleocr/.venv) and the `hf` CLI (or uvx).
# Usage: PYTHON=/path/to/python tools/ocr-model/build.sh
set -euo pipefail
PY=${PYTHON:-python3}
P2O=$(dirname "$PY")/paddle2onnx
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=$(cd "$HERE/../.." && pwd)/models/pp-ocrv6
WORK=$(mktemp -d)
if command -v hf >/dev/null; then HF=(hf); else HF=(uvx --from huggingface_hub hf); fi
trap 'rm -rf "$WORK"' EXIT

# ⚑ Pinned: an upstream model update must be a deliberate, re-measured change.
DET_REV=d3177d4e5551463292a61e27cfca2b53e7c3fe9d   # PaddlePaddle/PP-OCRv6_tiny_det, 2026-06-12
REC_REV=bd619643acac4b9650c040234da8d944476ee3f1   # PaddlePaddle/PP-OCRv6_small_rec, 2026-06-12

for pair in "det:PP-OCRv6_tiny_det:$DET_REV" "rec:PP-OCRv6_small_rec:$REC_REV"; do
  IFS=: read -r kind repo rev <<<"$pair"
  "${HF[@]}" download "PaddlePaddle/$repo" --revision "$rev" --local-dir "$WORK/$kind" >/dev/null
  "$P2O" --model_dir "$WORK/$kind" --model_filename inference.json --params_filename inference.pdiparams \
    --save_file "$OUT/$kind.onnx" --opset_version 14 >/dev/null 2>&1
done

# Output classes: index 0 is the CTC blank, then the dictionary, then a space;
# written as code points.
"$PY" - "$WORK/rec/inference.yml" "$OUT/rec-chars.json" <<'PYEOF'
import json, sys, yaml
chars = yaml.safe_load(open(sys.argv[1]))['PostProcess']['character_dict'] + [' ']
assert all(len(c) == 1 for c in chars), 'a dictionary entry is not one code point'
json.dump([0] + [ord(c) for c in chars], open(sys.argv[2], 'w'))
PYEOF
sha256sum "$OUT"/det.onnx "$OUT"/rec.onnx "$OUT"/rec-chars.json
