"""Values from CPython's random.Random for tests/pyrandom.rs (run: python -X utf8 tools/dump_random.py)."""

import json
import random
from pathlib import Path

SEEDS = [0, 1, 42, 1234, 123456, 2**32 - 1, 2**32, 2**40 + 5, 10**20 + 7]
out = {}
for seed in SEEDS:
    r = random.Random(seed)
    entry = {"random": [r.random() for _ in range(12)]}
    r = random.Random(seed)
    entry["randrange15"] = [r.randrange(15) for _ in range(40)]
    r = random.Random(seed)
    entry["randrange165_240"] = [r.randrange(165, 240) for _ in range(40)]
    r = random.Random(seed)
    entry["randint"] = [r.randint(0, 1079) for _ in range(40)] + [r.randint(40, 250) for _ in range(20)]
    r = random.Random(seed)
    entry["choice"] = [r.choice([20, 25, 30, 35, 40]) for _ in range(40)]
    r = random.Random(seed)
    entry["randrange_big"] = [r.randrange(2**31 + 11) for _ in range(10)] + [r.randrange(1) for _ in range(3)]
    out[str(seed)] = entry
global_rng = random
global_rng.seed(42)
out["global42"] = [global_rng.randint(0, 1079) for _ in range(10)]
Path(__file__).resolve().parent.parent.joinpath("tests", "data", "random.json").write_text(
    json.dumps(out), encoding="utf-8"
)
print("ok")
