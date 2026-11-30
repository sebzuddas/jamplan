"""Engine contract test (V-2/V-3 on the engine): flat ground, one isotropic transmitter.

Sionna RT radio maps sum path powers incoherently, so the reference is the *incoherent*
two-ray model with the ground's Fresnel coefficient (vertical polarisation, ITU-R P.527 medium
dry ground). Passes if the ring-averaged path gain at 450-550 m is within 1 dB.
Run against a live engine:  python3 engines/sionna/tests/test_flat_ground.py
"""
import base64, cmath, json, math, os, shutil, struct, sys, urllib.request
from pathlib import Path

URL = os.environ.get("BP_SIONNA_URL", "http://127.0.0.1:8601")
SCENES = Path(os.environ.get("BP_SCENES_DIR", Path.home() / ".local/share/bullet-proof/scenes"))
F, HT, HR, ER, SIGMA = 900e6, 10.0, 1.5, 15.0, 0.001

(SCENES / "_test").mkdir(parents=True, exist_ok=True)
shutil.copy(Path(__file__).with_name("flat.xml"), SCENES / "_test/flat.xml")
req = {"scene": "_test/flat.xml", "frequency_hz": F, "pattern": "iso",
       "transmitters": [{"name": "tx", "position": [0, 0, HT], "power_dbm": 30}],
       "planar": {"center": [0, 0, HR], "size": [2000, 2000], "cell_size": [20, 20]},
       "solver": {"max_depth": 1, "samples_per_tx": 2_000_000, "seed": 7}}
d = json.load(urllib.request.urlopen(urllib.request.Request(
    f"{URL}/radiomap", json.dumps(req).encode(), {"content-type": "application/json"}), timeout=900))
raw = base64.b64decode(d["path_gain_db"])
v = struct.unpack(f"<{len(raw)//4}f", raw)
_, ny, nx = d["shape"]

lam = 3e8 / F
er = complex(ER, -60 * lam * SIGMA)
sim, ref = [], []
for j in range(ny):
    for i in range(nx):
        x, y = -1000 + 20 * (i + .5), -1000 + 20 * (j + .5)
        r = math.hypot(x, y)
        if not 450 <= r <= 550 or v[j * nx + i] <= -299:
            continue
        d1, d2 = math.hypot(r, HT - HR), math.hypot(r, HT + HR)
        s = (HT + HR) / d2
        c = math.sqrt(1 - s * s)
        g = (er * s - cmath.sqrt(er - c * c)) / (er * s + cmath.sqrt(er - c * c))
        sim.append(10 ** (v[j * nx + i] / 10))
        ref.append((lam / (4 * math.pi)) ** 2 * (1 / d1 ** 2 + abs(g) ** 2 / d2 ** 2))
a, b = 10 * math.log10(sum(sim) / len(sim)), 10 * math.log10(sum(ref) / len(ref))
print(f"engine {d['engine']['sionna_rt']} ({d['engine']['backend']}): {a:.2f} dB, reference {b:.2f} dB, "
      f"diff {a - b:+.2f} dB, {d['timing_s']['total']} s")
sys.exit(0 if abs(a - b) <= 1.0 else 1)
