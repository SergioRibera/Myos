"""Bake the pilot clips in glTF coordinates with Blender's mathutils."""

import copy
import json
import struct
from math import cos, degrees, pi, radians, sin, sqrt
from pathlib import Path

import numpy as np
from mathutils import Matrix, Quaternion
from mathutils import Vector as V

ROOT = Path(__file__).resolve().parent
SQUAT = "bodyweight-squat"
ROW = "seated-cable-rows"
PRESS = "dumbbell-bench-press"
FPS = 30
X, Y, Z = V((1, 0, 0)), V((0, 1, 0)), V((0, 0, 1))
ZERO = V((0, 0, 0))
I = Quaternion()
SPEC = json.loads(str(np.load(ROOT / "surface.npz")["rig"]))
REST = {k: V(head) / 1000 for k, (_, head, _) in SPEC.items()}
END = {k: V(tail) / 1000 for k, (_, _, tail) in SPEC.items()}
HANDLE_Y = 0.755
ROW_SEAT = 0.4062
BENCH_HEIGHT = 0.425
BENCH_HIP = 0.5316
ROW_HIP = 0.49
PLATE_Z = 0.877
SIDES = [(1, "_l"), (-1, "_r")]


def load_glb(path):
    data = path.read_bytes()
    end = 20 + struct.unpack_from("<I", data, 12)[0]
    return json.loads(data[20:end]), data[end + 8 :]


def xyzw(q):
    return [q.x, q.y, q.z, q.w]


def quat(node):
    x, y, z, w = node.get("rotation", [0, 0, 0, 1])
    return Quaternion((w, x, y, z))


def frame(axis, pole):
    a = axis.normalized()
    c = a.cross(pole).normalized()
    return Matrix((a, c.cross(a), c)).transposed().to_quaternion()


def orient(axis, normal, goal, pole):
    return frame(goal, pole) @ frame(axis, normal).inverted()


def bend(a, b, c):
    return degrees((a - b).angle(c - b))


def solve(a, c, l1, l2, pole):
    delta = c - a
    d = delta.length
    if not abs(l1 - l2) < d < l1 + l2:
        raise ValueError(f"Unreachable wrist/ankle {d} vs {l1 + l2}")
    axis = delta.normalized()
    h = (l1 * l1 + d * d - l2 * l2) / (2 * d)
    return a + axis * h + (pole - axis * axis.dot(pole)).normalized() * sqrt(l1 * l1 - h * h)


def props(slug):
    if slug == SQUAT:
        return []
    if slug == ROW:
        return [
            {"prop": "cable_station", "node": "prop_cable_station", "held_by": []},
            {"prop": "v_handle", "node": "prop_v_handle", "held_by": ["hand_l", "hand_r"]},
        ]
    return [{"prop": "bench", "node": "prop_bench", "held_by": []}] + [
        {"prop": "dumbbell", "node": "prop_dumbbell" + d, "held_by": ["hand" + d]} for s, d in SIDES
    ]


def phase_data(slug):
    # Frame intervals, inclusive end key shared by neighbouring phases.
    return {
        SQUAT: [("down", 66), ("hold", 10), ("up", 44), ("reset", 6)],
        ROW: [("pull", 45), ("hold", 30), ("return", 69), ("reset", 6)],
        PRESS: [("up", 36), ("hold", 30), ("down", 72), ("reset", 6)],
    }[slug]


def timing(slug):
    start = 0
    phases = []
    samples = []
    for i, (name, count) in enumerate(phase_data(slug)):
        phases.append({"name": name, "from_s": start / FPS, "to_s": (start + count) / FPS})
        for k in range(count):
            t = (1 - cos(pi * k / count)) / 2
            samples.append([t, 1, 1 - t, 0][i])
        start += count
    return phases, samples + [0.0]


def pose(slug, t):
    # q is a world-space rotation relative to the A pose. Transform each
    # joint around its parent, then convert back to local tracks on export.
    q = {name: I for name in SPEC}
    p = {}
    gear = {g["node"]: (ZERO, I) for g in props(slug)}
    angles = {}
    anchors = {}
    if slug == SQUAT:
        # Follow the arc of the femur rather than sliding the feet.
        hip = V((0, 0.927 - 0.476 * t, -0.01 - 0.199 * sin(t * pi / 2)))
        torso = Quaternion(X, radians(33 * t**0.68))
        q["hips"] = torso
        q["spine"] = q["chest"] = torso
        q["neck"] = Quaternion(X, radians(16 * t))
        q["head"] = Quaternion(X, radians(5 * t))
    elif slug == ROW:
        hip = V((0, ROW_HIP, 0))
        reach = 0.599 - 0.403 * t
        gear["prop_v_handle"] = (V((0, HANDLE_Y, reach)), I)
    else:
        hip = V((0, BENCH_HIP, 0))
        for n in ("hips", "spine", "chest", "neck", "head"):
            q[n] = Quaternion(X, -pi / 2)
        q["spine"] = q["chest"] = Quaternion(X, radians(-91.28))
        q["neck"] = Quaternion(X, radians(-102.05))
    p["hips"] = hip

    def follow(name):
        par = SPEC[name][0]
        p[name] = p[par] + q[par] @ (REST[name] - REST[par])
        return p[name]

    for n in ("spine", "chest", "neck", "head"):
        follow(n)
    for s, d in SIDES:
        thigh, shin, foot, toes = [n + d for n in ("upper_leg", "lower_leg", "foot", "toes")]
        a = follow(thigh)
        if slug == SQUAT:
            ankle = V((s * 0.192, REST[foot].y, 0))
            pole = V((s * 0.28, 0, 1))
            q[foot] = Quaternion(Y, radians(s * 13))
        elif slug == ROW:
            ankle = V((s * 0.149, 0.394, PLATE_Z - REST[foot].y - 0.00008))
            pole = Y + 0.07 * s * X
            q[foot] = Quaternion(X, -pi / 2)
        else:
            ankle = V((s * 0.23, REST[foot].y, 0.474))
            pole = Y + s * 0.22 * X
            q[foot] = Quaternion(Y, radians(s * 12))
        knee = solve(a, ankle, (REST[shin] - REST[thigh]).length, (REST[foot] - REST[shin]).length, pole)
        p[shin], p[foot] = knee, ankle
        for n, b, e in ((thigh, a, knee), (shin, knee, ankle)):
            q[n] = orient(END[n] - REST[n], X, e - b, X)
        q[toes] = q[foot]
        follow(toes)
        anchors[foot] = ankle + q[foot] @ (-Y * REST[foot].y)
        angles["knee" + d] = bend(a, knee, ankle)
        angles["hip" + d] = degrees((q["spine"] @ Y).angle(knee - a))
        angles["ankle" + d] = degrees((knee - ankle).angle(q[foot] @ Z))

        shoulder, arm, fore, hand = [n + d for n in ("shoulder", "upper_arm", "lower_arm", "hand")]
        follow(shoulder)
        q[shoulder] = q["chest"]
        if slug == ROW:
            q[shoulder] = Quaternion(Y, s * radians(-9 + 14 * t))
        a = follow(arm)
        if slug == PRESS:
            wrist = V((s * (0.418 - 0.233 * t), a.y + 0.259 + 0.286 * t, -0.313 - 0.162 * t))
            long, thumb = Y, -s * X
            pole = V((s * 0.86, -0.72, 0.58))
        elif slug == ROW:
            wrist = V((s * 0.1533, HANDLE_Y, reach - 0.068))
            long, thumb = Z, Y
            pole = V((s * 0.46, -1, -0.66))
        else:
            wrist = a + V((s * (-0.05), -0.239 + 0.26 * t, 0.488 + 0.053 * t))
            long = (wrist - a).normalized()
            thumb = Y
            pole = V((s * 0.24, -1, 0))
        elbow = solve(a, wrist, (REST[fore] - REST[arm]).length, (REST[hand] - REST[fore]).length, pole)
        p[fore], p[hand] = elbow, wrist
        angles["elbow" + d] = bend(a, elbow, wrist)
        angles["shoulder" + d] = degrees((elbow - a).angle(q["chest"] @ (-Y)))
        q[arm] = orient(END[arm] - REST[arm], Z, elbow - a, wrist - elbow)
        axis = REST["middle" + d] - REST[hand]
        index = REST["index" + d] - REST["pinky" + d]
        q[hand] = orient(axis, index, long, thumb)
        # Split forearm twist between the elbow and wrist.
        q[fore] = orient(END[fore] - REST[fore], index, wrist - elbow, thumb)
        palm = s * long.cross(thumb).normalized()
        if slug != SQUAT:
            grip = wrist + 0.068 * long + 0.0363 * palm
            anchors[hand] = grip
            if slug == PRESS:
                gear["prop_dumbbell" + d] = (grip, I)
        for digit in ("thumb", "index", "middle", "ring", "pinky"):
            n = digit + d
            follow(n)
            q[n] = q[hand]
            if slug != SQUAT:
                # Each finger is one rigid segment on this mobile rig.
                ref = q[hand] @ (END[n] - REST[n])
                goal = (
                    (
                        palm
                        + {"index": -0.45, "middle": -0.39, "ring": -0.28, "pinky": -0.035}[digit] * long
                    )
                    if digit != "thumb"
                    else (0.046 * long + 0.33 * palm - 0.76 * thumb)
                )
                q[n] = ref.rotation_difference(goal) @ q[hand]
    return p, q, gear, angles, anchors


def encode(slug, samples):
    original, _ = load_glb(ROOT / "models/character_female.glb")
    nodes = copy.deepcopy(original["nodes"][:31])
    ids = {o["name"]: i for i, o in enumerate(nodes)}
    assert set(ids) == set(SPEC)
    roots = [ids["hips"]]
    for item in props(slug):
        roots.append(len(nodes))
        ids[item["node"]] = len(nodes)
        nodes.append({"name": item["node"]})
    tracks = {}
    angles = []
    for t in samples:
        p, q, gear, measured, _ = pose(slug, t)
        angles.append(measured)
        for key, (parent, _, _) in SPEC.items():
            # World bind orientations, expressed in glTF, are constant.
            base = quat(nodes[ids[key]])
            local = (
                bind[parent].inverted() @ q[parent].inverted() @ q[key] @ bind[key]
                if parent
                else q[key] @ base
            )
            local.normalize()
            track = tracks.setdefault((key, "rotation"), [])
            if track and np.dot(track[-1], xyzw(local)) < 0:
                local.negate()
            track.append(xyzw(local))
        tracks.setdefault(("hips", "translation"), []).append(list(p["hips"]))
        for key, (pos, rot) in gear.items():
            if key in ("prop_bench", "prop_cable_station"):
                continue
            tracks.setdefault((key, "translation"), []).append(list(pos))
            tracks.setdefault((key, "rotation"), []).append(xyzw(rot))
    blob = bytearray()
    anim = {"name": slug, "channels": [], "samplers": []}
    doc = {
        "asset": {"version": "2.0", "generator": "Myos Motion"},
        "scene": 0,
        "scenes": [{"nodes": roots}],
        "nodes": nodes,
        "accessors": [],
        "bufferViews": [],
        "animations": [anim],
    }

    def add(data, kind):
        a = np.asarray(data, dtype="<f4")
        i = len(doc["accessors"])
        doc["bufferViews"].append({"buffer": 0, "byteOffset": len(blob), "byteLength": a.nbytes})
        acc = {"bufferView": i, "componentType": 5126, "count": len(a), "type": kind}
        if kind == "SCALAR":
            acc.update(min=[float(a.min())], max=[float(a.max())])
        doc["accessors"].append(acc)
        blob.extend(a.tobytes())
        return i

    full = add(np.arange(len(samples)) / FPS, "SCALAR")
    ends = add([0, (len(samples) - 1) / FPS], "SCALAR")
    for (name, path), values in tracks.items():
        values[-1] = values[0]
        constant = np.max(np.abs(np.array(values) - values[0])) < 1e-6
        acc = add(
            [values[0], values[-1]] if constant else values, "VEC4" if path == "rotation" else "VEC3"
        )
        anim["channels"].append(
            {"sampler": len(anim["samplers"]), "target": {"node": ids[name], "path": path}}
        )
        anim["samplers"].append(
            {"input": ends if constant else full, "output": acc, "interpolation": "LINEAR"}
        )
    doc["buffers"] = [{"byteLength": len(blob)}]
    header = json.dumps(doc, separators=(",", ":")).encode()
    header += b" " * (-len(header) % 4)
    path = ROOT / "animations" / f"{slug}.glb"
    path.write_bytes(
        struct.pack("<4s4I", b"glTF", 2, 28 + len(header) + len(blob), len(header), 0x4E4F534A)
        + header
        + struct.pack("<I4s", len(blob), b"BIN\0")
        + blob
    )
    return {
        joint + "_" + edge: round(fn(a[joint + d] for a in angles for _, d in SIDES), 2)
        for joint in ("knee", "elbow", "hip", "shoulder", "ankle")
        for fn, edge in [(min, "min"), (max, "max")]
    }


def bind_rotations():
    nodes = load_glb(ROOT / "models/character_female.glb")[0]["nodes"]
    result = {}
    for name, (parent, _, _) in SPEC.items():
        result[name] = result.get(parent, I) @ quat(next(o for o in nodes if o["name"] == name))
    return result


def metadata(slug, phases, samples, angles):
    duration = (len(samples) - 1) / FPS
    contacts = []

    def contact(part, support):
        contacts.append(dict(part=part, **{"with": support}, from_s=0, to_s=duration))

    for s, d in SIDES:
        contact("foot" + d, "prop_cable_station" if slug == ROW else "floor")
    for prop in props(slug):
        for hand in prop["held_by"]:
            contact(hand, prop["node"])
    if slug == ROW:
        contact("hips", "prop_cable_station")
    if slug == PRESS:
        for region in ("hips", "chest", "head"):
            contact(region, "prop_bench")
    assumptions = {
        SQUAT: [
            "Pies a 38,4 cm entre tobillos, con 13° de apertura por lado.",
            "Brazos al frente para equilibrar. La posición detrás de la cabeza se indica como opcional.",
            "Profundidad cercana al paralelo. El ritmo sigue el pedido de animación pausada.",
        ],
        ROW: [
            "La toma del agarre queda fuera del bucle. El torso permanece erguido.",
            "Agarre neutro en V, manos a 23,4 cm entre centros. La polea recoge el cable dentro de la carcasa.",
            "El tirón termina delante del abdomen, con holgura para los dedos. Rodillas flexionadas unos 32°.",
        ],
        PRESS: [
            "La subida inicial de las mancuernas desde los muslos queda fuera de la repetición.",
            "Banco plano de 42,5 cm. Palmas hacia los pies. Los brazos se acercan a la extensión sin hiperextender los codos.",
            "Los centros de las mancuernas quedan a 37 cm arriba. La bajada dura el doble de la subida.",
        ],
    }[slug]
    sources = {
        SQUAT: "https://www.acefitness.org/resources/everyone/exercise-library/135/bodyweight-squat/",
        ROW: "https://cdn.muscleandstrength.com/exercises/seated-row.html",
        PRESS: "https://www.acefitness.org/resources/everyone/exercise-library/19/chest-press/",
    }
    data = {
        "slug": slug,
        "duration_s": duration,
        "fps": FPS,
        "loop": True,
        "phases": phases,
        "camera": {
            "yaw_deg": {SQUAT: 40, ROW: 64, PRESS: 39}[slug],
            "pitch_deg": 10 if slug != PRESS else 23,
            "framing": "full_body",
        },
        "mirror": False,
        "props": props(slug),
        "contacts": contacts,
        "key_angles_deg": angles,
        "reused_from": None,
        "assumptions": assumptions,
        "sources": ["ejercicios.json#" + slug, sources[slug]],
    }
    (ROOT / "animations" / (slug + ".json")).write_text(
        json.dumps(data, ensure_ascii=False, indent=2) + "\n"
    )


bind = bind_rotations()

if __name__ == "__main__":
    for slug in (SQUAT, ROW, PRESS):
        phases, samples = timing(slug)
        metadata(slug, phases, samples, encode(slug, samples))
