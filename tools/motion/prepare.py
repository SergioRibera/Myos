"""Prepare Myos source surfaces from the CC0 MPFB core assets, without add-on code."""

import gzip
import json
import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent
BASE = Path(sys.argv[-1])
GROUPS = json.loads((BASE / "basemesh_vertex_groups.json").read_text())
WEIGHTS = json.loads((BASE / "weights.game_engine.json").read_text())["weights"]
NAMES = {
    "pelvis": "hips",
    "spine_01": "spine",
    "spine_02": "chest",
    "spine_03": "chest",
    "neck_01": "neck",
    "head": "head",
}
for side in ["_l", "_r"]:
    for before, after in [
        ("clavicle", "shoulder"),
        ("upperarm", "upper_arm"),
        ("lowerarm", "lower_arm"),
        ("hand", "hand"),
        ("thigh", "upper_leg"),
        ("calf", "lower_leg"),
        ("foot", "foot"),
        ("ball", "toes"),
    ]:
        NAMES[before + side] = after + side
    for name in ["thumb", "index", "middle", "ring", "pinky"]:
        for i in [1, 2, 3]:
            NAMES[f"{name}_0{i}{side}"] = name + side
BONES = list(dict.fromkeys(NAMES.values()))


def load():
    coords = []
    faces = []
    for line in (BASE / "base.obj").read_text().splitlines():
        if line.startswith("v "):
            coords.append([float(i) for i in line.split()[1:]])
        if line.startswith("g "):
            group = line[2:].strip()
        if line.startswith("f ") and group == "body":
            faces.append([int(i.split("/")[0]) - 1 for i in line.split()[1:]])
    weights = np.zeros((len(coords), len(BONES)))
    for k, v in NAMES.items():
        for i, w in WEIGHTS[k]:
            weights[i, BONES.index(v)] += w
    return np.array(coords), faces, weights


def shape(coords, sex, muscle):
    points = coords.copy()
    targets = {k + "-" + sex + "-young": 1 / 3 for k in ["african", "asian", "caucasian"]}
    targets["universal-" + sex + "-young-maxmuscle-averageweight"] = muscle
    for key, factor in targets.items():
        with gzip.open(BASE / (key + ".target.gz")) as f:
            data = np.loadtxt(f)
        points[data[:, 0].astype(int)] += factor * data[:, 1:]
    # Coordinates in mm: left, up, forward.
    points *= 100
    points[:, 1] -= points[:13380, 1].min()
    points *= 1770 / points[:13380, 1].max()
    joints = {}
    for k, ranges in GROUPS.items():
        if k.startswith("joint-"):
            i, j = ranges[0]
            joints[k[6:]] = points[i : j + 1].mean(axis=0)
    points[:, 2] -= joints["l-ankle"][2]
    offset = joints["l-ankle"][2]
    for p in joints.values():
        p[2] -= offset
    return points, joints


def bones():
    spec = {
        "hips": ("", "pelvis", "spine-4"),
        "spine": ("hips", "spine-4", "spine-2"),
        "chest": ("spine", "spine-2", "neck"),
        "neck": ("chest", "neck", "head"),
        "head": ("neck", "head", "head-2"),
    }
    for s in "lr":
        end = "_" + s
        for n, parent, start, stop in [
            ("shoulder", "chest", "clavicle", "shoulder"),
            ("upper_arm", "shoulder", "shoulder", "elbow"),
            ("lower_arm", "upper_arm", "elbow", "hand"),
            ("hand", "lower_arm", "hand", "finger-3-1"),
            ("upper_leg", "hips", "upper-leg", "knee"),
            ("lower_leg", "upper_leg", "knee", "ankle"),
            ("foot", "lower_leg", "ankle", "foot-1"),
            ("toes", "foot", "foot-1", "toe-2-4"),
        ]:
            spec[n + end] = (
                parent if parent in ("hips", "chest") else parent + end,
                s + "-" + start,
                s + "-" + stop,
            )
        for i, name in enumerate(["thumb", "index", "middle", "ring", "pinky"], 1):
            spec[name + end] = ("hand" + end, f"{s}-finger-{i}-1", f"{s}-finger-{i}-4")
    return spec


def turn(a, b):
    # Shortest arc taking the reference forearm into the A pose.
    x, y, z = np.cross(a / np.linalg.norm(a), b / np.linalg.norm(b))
    skew = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
    return np.eye(3) + skew + skew @ skew / (1 + np.dot(a, b) / np.linalg.norm(a) / np.linalg.norm(b))


def shared_pose(j):
    target = {name: p.copy() for name, p in j.items()}
    for side, s in [("l", 1), ("r", -1)]:
        prefix = side + "-"
        target[prefix + "upper-leg"][0] = s * 99
        target[prefix + "knee"][0] = s * 116
        for name, coord in target.items():
            if name.startswith((prefix + "ankle", prefix + "foot", prefix + "toe")):
                coord[0] += s * 135 - j[prefix + "ankle"][0]
        elbow, hand = prefix + "elbow", prefix + "hand"
        target[elbow] = np.array([s * 355.0, 1178.0, -17.0])
        target[hand] = np.array([s * 509.0, 981.0, 53.0])
        rotation = turn(j[hand] - j[elbow], target[hand] - target[elbow])
        for name in target:
            if name.startswith(prefix + "finger"):
                target[name] = target[hand] + rotation @ (j[name] - j[hand])
    return target


def align(pts, j, target, w):
    result = np.zeros_like(pts)
    for i, name in enumerate(BONES):
        _, a, b = bones()[name]
        ids = np.flatnonzero(w[:, i])
        vector = j[b] - j[a]
        goal = target[b] - target[a]
        p = pts[ids] - j[a]
        u = np.clip((p @ vector) / np.dot(vector, vector), 0, 1)
        if name.startswith(("upper_arm", "lower_arm", "lower_leg", "upper_leg")):
            rot = turn(vector, goal)
            p = p @ rot.T + np.outer(u, goal - rot @ vector)
        elif name.endswith(("_l", "_r")) and name.split("_")[0] in (
            "thumb",
            "hand",
            "index",
            "middle",
            "ring",
            "pinky",
        ):
            s = name[-1] + "-"
            p = p @ turn(j[s + "hand"] - j[s + "elbow"], target[s + "hand"] - target[s + "elbow"]).T
        else:
            p += np.outer(u, goal - vector)
        result[ids] += (p + target[a]) * w[ids, i, None]
    return result


def main():
    base, quads, w = load()
    female, f = shape(base, "female", 0.70)
    male, m = shape(base, "male", 1.0)
    avg = (female + male) / 2
    # Retain the closed torso and limbs, omitting face and individual toes.
    valid = (avg[:, 1] < 1535) & ((avg[:, 1] > 140) | (avg[:, 2] < 110))
    faces = np.array([face for face in quads if valid[face].all()])
    used, remapped = np.unique(faces.ravel(), return_inverse=True)
    w = w[used]
    w /= w.sum(axis=1, keepdims=True)
    j = {k: (f[k] + m[k]) / 2 for k in f}
    target = shared_pose(j)
    result = {}
    for sex, points, markers in [("female", female, f), ("male", male, m)]:
        result[sex] = align(points[used], markers, target, w)
    # Identical grips and soles, with a gradual blend into forearms and calves.
    average = align(avg[used], j, target, w)
    factor = np.maximum(
        np.clip((abs(average[:, 0]) - 429) / 74, 0, 1), np.clip((285 - average[:, 1]) / 120, 0, 1)
    )
    factor[
        w[
            :,
            [
                i
                for i, n in enumerate(BONES)
                if n.startswith(("hand", "thumb", "index", "middle", "ring", "pinky"))
            ],
        ].sum(axis=1)
        > 0.35
    ] = 1
    for surface in result.values():
        surface += factor[:, None] * (average - surface)
    # Discard tiny extra influences and normalize explicitly.
    indices = np.argsort(-w, axis=1)[:, :4]
    weights = np.take_along_axis(w, indices, axis=1)
    weights /= weights.sum(axis=1, keepdims=True)
    rig = {
        key: [parent, target[a].round(3).tolist(), target[b].round(3).tolist()]
        for key, (parent, a, b) in bones().items()
    }
    np.savez_compressed(
        ROOT / "surface.npz",
        faces=remapped.reshape(-1, 4).astype("uint16"),
        indices=indices.astype("uint8"),
        weights=weights.astype("float32"),
        bones=BONES,
        rig=json.dumps(rig),
        female=result["female"].astype("float32"),
        male=result["male"].astype("float32"),
    )


if __name__ == "__main__":
    main()
