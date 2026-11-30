"""Sionna RT engine service (ADR-0006).

A thin, stateless HTTP wrapper around Sionna RT's RadioMapSolver. The orchestrator (Rust) owns
the world: it writes the scene (Mitsuba XML + PLY meshes) and the measurement surface into the
shared /scenes directory, then asks for radio maps. This process never touches the network
beyond answering on its port, and never decides anything about the plan (A22, A23).

Contract (v1):
  GET  /health    -> engine, versions, Mitsuba variant (cuda or llvm)
  POST /radiomap  -> path gain [dB] per transmitter per measurement cell
"""

from __future__ import annotations

import base64
import inspect
import os
import threading
import time
from pathlib import Path
from typing import Literal

import numpy as np
from fastapi import FastAPI, HTTPException
from pydantic import BaseModel, Field

import mitsuba as mi  # noqa: E402  (variant is chosen by sionna.rt on import)
import drjit as dr  # noqa: E402
import sionna.rt as rt  # noqa: E402

CONTRACT_VERSION = 1
SCENES = Path(os.environ.get("BP_SCENES_DIR", "/scenes")).resolve()

# Match Dr.Jit's worker threads to the container's CPU allowance (it defaults to every host core).
dr.set_thread_count(int(os.environ.get("BP_ENGINE_THREADS", "6")))

app = FastAPI(title="bullet-proof sionna engine", version=str(CONTRACT_VERSION))
# Dr.Jit and Mitsuba scene state are not thread-safe: one solve at a time.
_lock = threading.Lock()
_scene_cache: dict[str, tuple[float, object]] = {}


def _versions() -> dict:
    import importlib.metadata as md

    return {
        "sionna_rt": md.version("sionna-rt"),
        "mitsuba": mi.__version__,
        "drjit": dr.__version__,
        "variant": mi.variant(),
        "threads": dr.thread_count(),
        "backend": "gpu" if mi.variant().startswith("cuda") else "cpu",
    }


@app.get("/health")
def health() -> dict:
    return {"engine": "sionna-rt", "contract": CONTRACT_VERSION, **_versions()}


class Tx(BaseModel):
    name: str
    position: tuple[float, float, float]  # local ENU metres (x east, y north, z up)
    yaw_deg: float = 0.0  # boresight, counter-clockwise from +x (east), Sionna convention
    power_dbm: float


class Solver(BaseModel):
    max_depth: int = Field(3, ge=0, le=10)
    samples_per_tx: int = Field(1_000_000, ge=1_000, le=100_000_000)
    seed: int = 42
    los: bool = True
    specular_reflection: bool = True
    diffuse_reflection: bool = False
    refraction: bool = True
    diffraction: bool = True
    edge_diffraction: bool = False


class Planar(BaseModel):
    center: tuple[float, float, float]
    size: tuple[float, float]
    cell_size: tuple[float, float]


class RadioMapRequest(BaseModel):
    scene: str  # path to scene.xml relative to /scenes
    frequency_hz: float = Field(gt=0)
    pattern: Literal["iso", "dipole", "hw_dipole", "tr38901"] = "iso"
    transmitters: list[Tx] = Field(min_length=1)
    # Either a measurement mesh (one cell per triangle, e.g. terrain offset to receiver height)
    # or a planar grid.
    measurement_mesh: str | None = None
    planar: Planar | None = None
    solver: Solver = Solver()


def _safe(rel: str) -> Path:
    p = (SCENES / rel).resolve()
    if SCENES not in p.parents and p != SCENES:
        raise HTTPException(400, f"path escapes the scenes directory: {rel}")
    if not p.exists():
        raise HTTPException(404, f"not found: {rel}")
    return p


def _load(path: Path):
    """Load a scene, reusing it while the file is unchanged."""
    mtime = path.stat().st_mtime
    hit = _scene_cache.get(str(path))
    if hit and hit[0] == mtime:
        return hit[1]
    scene = rt.load_scene(str(path))
    _scene_cache.clear()
    _scene_cache[str(path)] = (mtime, scene)
    return scene


@app.post("/radiomap")
def radiomap(req: RadioMapRequest) -> dict:
    if (req.measurement_mesh is None) == (req.planar is None):
        raise HTTPException(400, "give exactly one of measurement_mesh or planar")
    scene_path = _safe(req.scene)
    with _lock:
        t0 = time.perf_counter()
        scene = _load(scene_path)
        for name in list(scene.transmitters):
            scene.remove(name)
        scene.frequency = req.frequency_hz
        arr = rt.PlanarArray(num_rows=1, num_cols=1, vertical_spacing=0.5, horizontal_spacing=0.5,
                             pattern=req.pattern, polarization="V")
        scene.tx_array = arr
        scene.rx_array = arr
        for t in req.transmitters:
            scene.add(rt.Transmitter(name=t.name, position=mi.Point3f(*map(float, t.position)),
                                     orientation=mi.Point3f(float(np.radians(t.yaw_deg)), 0.0, 0.0),
                                     power_dbm=t.power_dbm))
        t_scene = time.perf_counter() - t0

        solver = rt.RadioMapSolver()
        accepted = set(inspect.signature(solver.__call__).parameters)
        kwargs = {k: v for k, v in req.solver.model_dump().items() if k in accepted}
        record = dict(kwargs)  # JSON-safe copy for provenance
        ignored = sorted(set(req.solver.model_dump()) - accepted)
        if req.measurement_mesh is not None:
            kwargs["measurement_surface"] = mi.load_dict({"type": "ply", "filename": str(_safe(req.measurement_mesh))})
        else:
            p = req.planar
            kwargs.update(center=mi.Point3f(*p.center), orientation=mi.Point3f(0, 0, 0),
                          size=mi.Point2f(*p.size), cell_size=mi.Point2f(*p.cell_size))
        try:
            rm = solver(scene, **kwargs)
        except Exception as e:  # report engine failures, do not crash (A23)
            raise HTTPException(500, f"radio map solver failed: {e}") from e
        gain = np.asarray(rm.path_gain, dtype=np.float32)  # linear, [tx, ...cells]
        elapsed = time.perf_counter() - t0

    with np.errstate(divide="ignore"):
        gain_db = np.where(gain > 0, 10.0 * np.log10(gain), np.float32(-300.0)).astype(np.float32)
    return {
        "contract": CONTRACT_VERSION,
        "shape": list(gain_db.shape),
        "path_gain_db": base64.b64encode(gain_db.tobytes()).decode(),
        "engine": _versions(),
        "solver": record | {"measurement": req.measurement_mesh or "planar"},
        "ignored_solver_options": ignored,
        "timing_s": {"scene": round(t_scene, 3), "total": round(elapsed, 3)},
    }
