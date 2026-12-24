"""Read back the actual GLBs. Test deformed surfaces with Blender BVH."""

import json
import sys
from collections import defaultdict
from pathlib import Path

import numpy as np
from mathutils import Matrix, Quaternion
from mathutils import Vector as V
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
from motion import (
    BENCH_HEIGHT,
    FPS,
    PLATE_Z,
    PRESS,
    REST,
    ROOT,
    ROW,
    ROW_SEAT,
    SIDES,
    SPEC,
    SQUAT,
    X,
    Y,
    Z,
    bend,
    load_glb,
    props,
    quat,
    timing,
)


def array(glb, index):
    doc, buf = glb
    a = doc["accessors"][index]
    view = doc["bufferViews"][a["bufferView"]]
    typ = {5121: "u1", 5123: "<u2", 5125: "<u4", 5126: "<f4"}[a["componentType"]]
    width = {"VEC3": 3, "VEC4": 4, "MAT4": 16, "SCALAR": 1}[a["type"]]
    return np.frombuffer(
        buf,
        dtype=typ,
        offset=view.get("byteOffset", 0) + a.get("byteOffset", 0),
        count=width * a["count"],
    ).reshape(-1, width)


def surface(glb):
    doc = glb[0]
    verts, faces, weights, joints = [], [], [], []
    offset = 0
    for prim in doc["meshes"][0]["primitives"]:
        attr = prim["attributes"]
        pts = array(glb, attr["POSITION"])
        verts.extend(pts)
        faces.extend(array(glb, prim["indices"]).astype(np.int32).reshape(-1, 3) + offset)
        offset += len(pts)
        if "JOINTS_0" in attr:
            joints.extend(array(glb, attr["JOINTS_0"]))
            weights.extend(array(glb, attr["WEIGHTS_0"]))
    if not joints:
        return np.array(verts), np.array(faces).tolist()
    skin = doc["skins"][0]
    inv = array(glb, skin["inverseBindMatrices"]).reshape(-1, 4, 4).transpose(0, 2, 1)
    names = [doc["nodes"][i]["name"] for i in skin["joints"]]
    local = np.einsum("vkij,vj->vki", inv[joints, :3, :], np.column_stack((verts, np.ones(len(verts)))))
    weighted = (
        np.concatenate((local, np.ones((*local.shape[:2], 1))), axis=2) * np.array(weights)[:, :, None]
    )
    indices = np.array(joints)
    main = np.array(names)[indices[np.arange(len(indices)), np.argmax(weights, axis=1)]]

    def deform(world):
        mats = np.array([world[n] for n in names])[:, :3, :]
        return np.einsum("vkij,vkj->vi", mats[indices], weighted)

    return deform, np.array(faces).tolist(), main


def decode(slug):
    data = load_glb(ROOT / "animations" / (slug + ".glb"))
    doc = data[0]
    assert not set(doc) & {"meshes", "materials", "textures", "skins", "images"}
    nodes = doc["nodes"]
    anim = doc["animations"][0]
    tracks = {}
    count = len(timing(slug)[1])
    for c in anim["channels"]:
        sampler = anim["samplers"][c["sampler"]]
        key = nodes[c["target"]["node"]]["name"]
        path = c["target"]["path"]
        assert path == "rotation" or (
            path == "translation" and (key == "hips" or key.startswith("prop_"))
        )
        vals = array(data, sampler["output"])
        times = array(data, sampler["input"]).ravel()
        assert np.allclose(times, np.linspace(0, (count - 1) / FPS, len(vals)))
        assert np.array_equal(vals[0], vals[-1])
        if len(vals) == 2:
            assert np.array_equal(vals[0], vals[1])
        tracks[key, path] = vals
    result = []
    for i in range(count):
        world = {}
        for node in reversed(nodes):
            key = node["name"]

            def value(path, node=node, key=key, i=i):
                a = tracks.get((key, path))
                return node.get(path) if a is None else a[i % len(a)]

            rot = value("rotation")
            q = Quaternion((rot[3], *rot[:3])) if rot is not None else Quaternion()
            tr = value("translation")
            mat = Matrix.LocRotScale(
                V(tr) if tr is not None else V((0, 0, 0)), q, V(node.get("scale", (1, 1, 1)))
            )
            parent = SPEC[key][0] if key in SPEC else None
            world[key] = world[parent] @ mat if parent else mat
        result.append(world)
    return result


def bvh(vertices, triangles):
    return BVHTree.FromPolygons(vertices.tolist(), triangles, all_triangles=True)


def run(slug, sex, fast=False):
    deform, faces, main = surface(load_glb(ROOT / "models" / ("character_" + sex + ".glb")))
    equip = {g["node"]: surface(load_glb(ROOT / "props" / (g["prop"] + ".glb"))) for g in props(slug)}
    seq = decode(slug)
    checks = defaultdict(list)
    hits = defaultdict(list)
    angles = defaultdict(list)
    contacts = defaultdict(list)
    rest = load_glb(ROOT / "models/character_female.glb")[0]
    bind = {}
    for n in reversed(rest["nodes"][:31]):
        name = n["name"]
        bind[name] = bind.get(SPEC[name][0], Quaternion()) @ quat(n)
    regions = {}
    for i, name in enumerate(main):
        if name in ("head", "neck", "chest", "hips", "spine"):
            group = "torso"
        elif name.startswith(("lower_arm", "hand", "index", "middle", "thumb", "ring", "pinky")):
            group = "distal" + name[-2:]
        elif name.startswith(("upper_leg", "lower_leg", "foot", "toes")):
            group = "leg" + name[-2:]
        else:
            continue
        regions.setdefault(group, set()).add(i)
    groups = {
        name: [t for t in faces if all(v in vertices for v in t)] for name, vertices in regions.items()
    }
    self_pairs = [("leg_l", "leg_r"), ("distal_l", "distal_r")] + [
        ("distal" + d, b) for _, d in SIDES for b in ("torso", "leg_l", "leg_r")
    ]
    anchors = {}
    first = None
    for i, world in enumerate(seq):
        if fast and i not in (0, 20, 36, 45, 66, len(seq) - 1):
            continue
        pts = deform(world)
        if first is None:
            first = pts
        if i == len(seq) - 1:
            assert np.allclose(pts, first)
        checks["floor"].append(pts[:, 1].min())
        coords = pts.tolist()
        sections = {n: BVHTree.FromPolygons(coords, f, all_triangles=True) for n, f in groups.items()}
        for n, b in self_pairs:
            count = len(sections[n].overlap(sections[b]))
            if count:
                hits[n + "/" + b].append((i, [n, b], count))
        if slug != SQUAT:
            tree = BVHTree.FromPolygons(coords, faces, all_triangles=True)
        for key, (mesh, triangles) in equip.items():
            m = np.array(world[key])
            prop = bvh(mesh @ m[:3, :3].T + m[:3, 3], triangles)
            pairs = tree.overlap(prop)
            if pairs:
                labels = sorted({main[faces[a][0]] for a, b in pairs})
                hits[key].append((i, labels, len(pairs)))
        if slug == ROW:
            mask = (abs(pts[:, 2]) < 0.18) & (abs(pts[:, 0]) < 0.15)
            checks["seat"].append(pts[mask, 1].min() - ROW_SEAT)
            if not i:
                anchors["seat"] = mask & (pts[:, 1] < ROW_SEAT + 0.002)
            contacts["seat"].append(pts[anchors["seat"]])
        if slug == PRESS:
            for section, z0, z1 in [
                ("pelvis", -0.17, 0.13),
                ("back", -0.56, -0.28),
                ("head", -0.90, -0.62),
            ]:
                mask = (pts[:, 2] > z0) & (pts[:, 2] < z1) & (abs(pts[:, 0]) < 0.138)
                if not i:
                    anchors[section] = mask & (pts[:, 1] < BENCH_HEIGHT + 0.002)
                contacts[section].append(pts[anchors[section]])
                sample = pts[mask]
                checks[section].append(sample[:, 1].min() - BENCH_HEIGHT)
        pos = {n: m.translation for n, m in world.items()}
        rel = {n: world[n].to_quaternion() @ bind[n].inverted() for n in bind}
        for s, d in SIDES:
            hip, knee, foot, shoulder, elbow, wrist = [
                pos[k + d] for k in ("upper_leg", "lower_leg", "foot", "upper_arm", "lower_arm", "hand")
            ]
            angles["knee"].append(bend(hip, knee, foot))
            angles["elbow"].append(bend(shoulder, elbow, wrist))
            angles["hip"].append(bend(hip + rel["spine"] @ Y, hip, knee))
            angles["shoulder"].append(bend(shoulder - rel["chest"] @ Y, shoulder, elbow))
            angles["ankle"].append(bend(knee, foot, foot + rel["foot" + d] @ Z))
            feet = pts[(main == "foot" + d) | (main == "toes" + d)]
            gap = PLATE_Z - feet[:, 2].max() if slug == ROW else feet[:, 1].min()
            checks["foot" + d].append(gap)
            if not i:
                anchors["foot" + d] = (
                    (feet[:, 2] > PLATE_Z - 0.002) if slug == ROW else (feet[:, 1] < 0.002)
                )
            contacts["foot" + d].append(feet[anchors["foot" + d]])
            if slug != SQUAT:
                hand = "hand" + d
                direction = (REST["middle" + d] - REST[hand]).normalized()
                palm = s * direction.cross(REST["index" + d] - REST["pinky" + d]).normalized()
                grip = wrist + rel[hand] @ (0.068 * direction + 0.0363 * palm)
                expected = (
                    pos["prop_v_handle"] + X * (s * 0.117) if slug == ROW else pos["prop_dumbbell" + d]
                )
                checks[hand].append((grip - expected).length)
                contacts[hand].append(np.array([grip - expected]))

    assert all(mask.any() for mask in anchors.values()), "Missing contact surface"
    limits = {
        "knee": (45, 180),
        "hip": (40, 180),
        "elbow": (35, 180),
        "shoulder": (0, 155),
        "ankle": (50, 125),
    }
    stats = {k: [round(min(v), 2), round(max(v), 2)] for k, v in angles.items()}
    warnings = [k for k, (lo, hi) in stats.items() if lo < limits[k][0] or hi > limits[k][1]]
    return {
        "frames": len(seq),
        "loop": True,
        "angle_ranges_deg": stats,
        "screening_deg": limits,
        "outside_limits": warnings,
        "gaps_mm": {
            k: [round(float(min(v)) * 1000, 3), round(float(max(v)) * 1000, 3)]
            for k, v in checks.items()
        },
        "max_drift_mm": {
            k: round(float(np.linalg.norm(np.array(v) - v[0], axis=-1).max()) * 1000, 3)
            for k, v in contacts.items()
        },
        "intersections": {
            k: {
                "frames": len(hits[k]),
                "first": hits[k][0][0] if hits[k] else None,
                "bones": sorted({n for _, names, _ in hits[k] for n in names}),
                "max_pairs": max([n for _, _, n in hits[k]] or [0]),
            }
            for k in [*equip, *sorted(set(hits) - set(equip))]
        },
    }


if __name__ == "__main__":
    fast = "--fast" in sys.argv
    results = {}
    for slug in (SQUAT, ROW, PRESS):
        results[slug] = {}
        for sex in ("female", "male"):
            r = run(slug, sex, fast)
            print(slug, sex, r["gaps_mm"], r["max_drift_mm"], r["intersections"], flush=True)
            results[slug][sex] = r
    if not fast:
        (ROOT / "review/audit.json").write_text(json.dumps(results, indent=2) + "\n")
