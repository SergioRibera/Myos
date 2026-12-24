"""Myos mannequins. Run with blender -b --factory-startup -P build.py."""

import json
from collections import defaultdict
from math import cos, exp, pi, sin
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Vector

OUT = Path(__file__).resolve().parent / "models"
SOURCE = np.load(OUT.parent / "surface.npz")
RIG = json.loads(str(SOURCE["rig"]))
BONES = SOURCE["bones"]
SIDES = (1, -1)
MUSCLES = [
    "neck",
    "trapezius",
    "front_deltoids",
    "lateral_deltoids",
    "rear_deltoids",
    "chest",
    "biceps",
    "triceps",
    "forearms",
    "abs",
    "obliques",
    "upper_back",
    "lower_back",
    "glutes",
    "abductors",
    "adductors",
    "quadriceps",
    "hamstrings",
    "calves",
    "soleus",
]


def side(s):
    return "_l" if s > 0 else "_r"


def v(x, h, z):
    """Design in millimetres (left, height, forward), Blender in Z-up metres."""
    return Vector((x, -z, h)) / 1000


def transition(t, a, b):
    u = min(1, max(0, (t - a) / (b - a)))
    return u * u * (3 - 2 * u)


def bell(x, w):
    return exp(-((x / w) ** 2))


def rig(collection, sex):
    data = bpy.data.armatures.new("Skeleton")
    obj = bpy.data.objects.new("RIG_" + sex, data)
    collection.objects.link(obj)
    bpy.context.view_layer.objects.active = obj
    data.display_type = "STICK"
    bpy.ops.object.mode_set(mode="EDIT")
    for name, (parent, head, tail) in RIG.items():
        b = data.edit_bones.new(name)
        b.head, b.tail = v(*head), v(*tail)
        if parent:
            b.parent = data.edit_bones[parent]
    bpy.ops.object.mode_set(mode="OBJECT")
    return obj


def borders(faces):
    edges = set()
    for face in faces:
        for a, b in zip(face, face[1:] + face[:1]):
            if (b, a) in edges:
                edges.remove((b, a))
            else:
                edges.add((a, b))
    link = dict(edges)
    assert len(link) == len(edges)
    while link:
        i = next(iter(link))
        loop = [i]
        while (i := link.pop(i)) != loop[0]:
            loop.append(i)
        yield loop


def muscle(center, weights):
    # Work in the common pose. Use skin membership at the armpit and hip
    # so regions on opposite sides of a crease never bleed into each other.
    x, h, z = center
    d = side(x)
    x = abs(x)

    def influence(*names):
        return sum(weights.get(n + d, 0) for n in names)

    if influence("hand", "thumb", "index", "middle", "ring", "pinky") > 0.28 or x > 490:
        return "body"
    arm = influence("upper_arm", "lower_arm")
    if arm > 0.43 or (x > 172 and h > 1260 and influence("shoulder") > 0.38):
        t = (x - 181) * 0.605 + (1408 - h) * 0.797
        outer = (x - 181) * 0.797 - (1408 - h) * 0.605
        if t < 118 + 0.44 * outer and h > 1260:
            if z > 22 + 0.22 * outer:
                return "front_deltoids" + d
            if z < -33 - 0.24 * outer:
                return "rear_deltoids" + d
            return "lateral_deltoids" + d
        if t > 307:
            return "forearms" + d
        if t > 270:
            return "body"
        return ("biceps" if z > -13 + 0.19 * outer else "triceps") + d
    if h > 1542:
        return "body"
    if h > 1480 and z > -18 and x < 72:
        return "neck" + d
    if h > 1000:
        if z < (-3 if h > 1290 else 18):
            if h > 1450 or (h > 1180 and x < (h - 1180) * 0.49):
                return "trapezius" + d
            if h > 1160 - 0.48 * x:
                return "upper_back" + d
            if x < 86:
                return "lower_back" + d
            return "obliques" + d
        if h > 1437 + 0.06 * x:
            return "neck" + d if x < 60 else "body"
        if h > 1262 + 0.0017 * (x - 76) ** 2:
            return "chest" + d if x < 169 else "front_deltoids" + d
        if x < 63 + 12 * transition(h, 1050, 1220) and h > 1020:
            return "abs" + d
        return "obliques" + d if h > 1030 or x > 100 else "body"
    if h > 520:
        u = x - (100 + (925 - h) * 0.044)
        if h > 817 + 0.0018 * (x - 85) ** 2 and z < -17 and x < 164:
            return "glutes" + d
        if u > 48 - 0.07 * (h - 700) and h > 677 + 0.4 * (u - 70) and z < 55:
            return "abductors" + d
        if h > 870 + 0.41 * u:
            return "body"
        if u < -27 and h > 628 - 0.65 * u and z < 0.38 * (h - 640) - 12:
            return "adductors" + d
        if z > 12 + 0.12 * u:
            return "quadriceps" + d if h > 532 + 0.014 * u * u else "body"
        return "hamstrings" + d if h > 552 else "body"
    if 165 < h < 477 and z < 10:
        u = x - 130
        if h > 270 + 0.025 * u * u and z < -12:
            return "calves" + d
        return "soleus" + d
    return "body"


class Surface:
    def __init__(self, female):
        self.f = female
        points = SOURCE["female" if female else "male"].astype(float)
        self.weights = [
            {str(BONES[k]): float(w) for k, w in zip(ids, ws) if w > 0}
            for ids, ws in zip(SOURCE["indices"], SOURCE["weights"])
        ]
        self.faces = SOURCE["faces"].tolist()
        self.labels = []
        neutral = (SOURCE["female"] + SOURCE["male"]) / 2
        for face in self.faces:
            ws = defaultdict(float)
            for i in face:
                for k, w in self.weights[i].items():
                    ws[k] += w / len(face)
            self.labels.append(muscle(neutral[face].mean(axis=0), ws))
        for p, weights in zip(points, self.weights):
            x, h, z = p
            s = np.sign(x)
            x = abs(x)
            d = side(s)
            # Restore the line from pelvis to ankle after moving the joints.
            if h < 860 and x < 235:
                p[0] += (
                    s
                    * (17 * bell(h - 566, 128) + 12 * bell(h - 700, 130) - 6 * bell(h - 370, 90))
                    * transition(x, 0, 12)
                    * transition(h, 860, 756)
                )
                if h < 120:
                    p[1] = max(0, h - 1.4)
                if h < 190:
                    p[0] += s * (x - 138) * 0.104 * bell(h - 110, 70)
                if not female:
                    p[0] += s * (x - 108) * 0.095 * bell(h - 651, 93) * transition(x, 10, 75)
                    p[2] += (z - 18) * 0.072 * bell(h - 653, 100)
            # Broaden the shoulder girdle and wrap the deltoid around the humerus.
            if x > 125 and h > 930:
                t = (x - 181) * 0.605 + (1408 - h) * 0.797
                r = (x - 181) * 0.797 - (1408 - h) * 0.605
                arm = sum(weights.get(n + d, 0) for n in ("upper_arm", "lower_arm", "hand", "shoulder"))
                k = (
                    arm
                    * transition(x, 125, 193)
                    * transition(h, 930, 1000)
                    * (
                        (0.14 if female else 0.34) * bell(t - 144, 119)
                        + (0.08 if female else 0.18) * bell(t - 374, 74)
                        + 0.14 * bell(t - 531, 58)
                    )
                )
                p[0] += s * (
                    0.797 * r * k + (4 if female else 15) * bell(t - 106, 185) * transition(x, 125, 200)
                )
                p[1] += 0.605 * r * k
                p[2] += (z + 10 - 68 * transition(t, 290, 542)) * k
            if 920 < h < 1500 and x < 225:
                # Fitted chest panel. Soften landmarks and retain the sternum.
                span = 156 if female else 180
                ratio = min(1, x / span)
                if z > 0:
                    target = 106 * (1 - ratio**2) ** 0.53
                    target += (
                        (49 if female else 30)
                        * bell(x - 79, 72 if female else 84)
                        * bell(h - (1310 if female else 1335), 63 if female else 68)
                    )
                    target -= 6 * bell(x, 12) * bell(h - 1333, 83)
                    front = (
                        transition(x, span + 8, span - 37)
                        * transition(z, 12, 69)
                        * transition(h, 1220, 1280)
                        * transition(h, 1438, 1368)
                    )
                    p[2] += (target - z) * front
                    if not female:
                        p[2] += (
                            8 * bell(x - 36, 29) * sum(bell(h - y, 23) for y in (1095, 1146, 1198, 1248))
                        )
                        p[2] -= 5 * bell(x, 11) * bell(h - 1170, 108)
                if not female:
                    p[0] += (
                        s * 16 * bell(h - 1300, 118) * transition(x, 56, 152) * transition(x, 225, 174)
                    )
                    p[2] -= 10 * bell(h - 1320, 94) * bell(x - 95, 65) * transition(z, -40, -90)
        # Match the support surfaces on the two bodies for a shared bench and seat.
        # Only the posterior depth changes. Preserve lateral silhouettes and rig.
        for p, ref in zip(points, neutral):
            x, h, z = ref
            back = transition(-z, 48, 93) * transition(abs(x), 175, 119)
            region = max(
                transition(h, 729, 811) * transition(h, 1080, 978),
                transition(h, 1130, 1240) * transition(h, 1480, 1400),
            )
            p[2] += (z - p[2]) * back * region
            p[1] += (
                (h - p[1])
                * transition(-z, 0, 36)
                * transition(abs(x), 135, 84)
                * transition(h, 716, 798)
                * transition(h, 944, 876)
            )
        # Keep the scapular contact area with the thorax when the arms rotate.
        for i, p in enumerate(points):
            x, h, z = p
            lock = (
                transition(-z, 68, 94)
                * transition(abs(x), 143, 89)
                * transition(h, 1255, 1325)
                * transition(h, 1470, 1415)
            )
            if lock > 0 and "chest" in self.weights[i]:
                ws = self.weights[i]
                for key in ws:
                    ws[key] *= 1 - lock
                ws["chest"] += lock
            if not female:
                p[2] -= (
                    4.65 * bell(abs(x) - 65, 48) * bell(h - 845, 33) + 1.0 * bell(h - 922, 50)
                ) * transition(-z, 48, 83)
        self.points = [v(*p) for p in points]
        for ring in list(borders(self.faces)):
            if points[ring[0], 1] > 1400:
                self.head(ring, points)
            else:
                self.foot(ring, points)
        assert len(self.points) < 10000

    def join(self, old, coords, weights, neck=False):
        new = []
        for p in coords:
            new.append(len(self.points))
            self.points.append(v(*p))
            self.weights.append(weights)
        for i in range(len(old)):
            self.faces.append((old[i - 1], old[i], new[i], new[i - 1]))
            self.labels.append("neck" + side(coords[i][0]) if neck else "body")
        return new

    def cap(self, ring, point, weights):
        center = len(self.points)
        self.points.append(v(*point))
        self.weights.append(weights)
        for i in range(len(ring)):
            self.faces.append((ring[i - 1], ring[i], center))
            self.labels.append("body")

    def head(self, ring, points):
        # Wrap a blank face with a jaw, temporal planes and a rounded cranium.
        k = min(range(len(ring)), key=lambda i: abs(points[ring[i], 0]) + max(0, -points[ring[i], 2]))
        ring = ring[k:] + ring[:k]
        if points[ring[1], 0] < 0:
            ring = ring[:1] + ring[:0:-1]
        angles = np.unwrap(np.arctan2(points[ring, 0], points[ring, 2] - 5))
        for h, width, front, back in [
            (1540, 54, 64, -49),
            (1551, 53, 67, -52),
            (1556, 54, 80, -55),
            (1558, 55, 105, -58),
            (1564, 58, 116, -61),
            (1578, 64, 120, -64),
            (1594, 69, 121, -68),
            (1610, 72, 120, -72),
            (1627, 75, 118, -78),
            (1645, 77, 116, -81),
            (1662, 78, 118, -82),
            (1680, 78, 117, -82),
            (1696, 77, 113, -80),
            (1712, 74, 107, -76),
            (1727, 69, 99, -70),
            (1741, 61, 89, -62),
            (1752, 50, 76, -50),
            (1761, 36, 58, -33),
            (1767, 20, 40, -11),
        ]:
            coords = []
            for i, orig in enumerate(angles):
                t = transition(h, 1530, 1610)
                angle = orig * (1 - t) + 2 * pi * i / len(ring) * t
                a, b = sin(angle), cos(angle)
                x = width * a * (1 - 0.046 * self.f)
                y = h + 18 * (1 - max(0, b)) * bell(h - 1566, 33)
                z = (front + back) / 2 + b * (front - back) / 2
                if b > 0:
                    x *= 1 - 0.18 * bell(h - 1565, 29) * b
                    z += 9 * a * a * b * bell(h - 1630, 65)
                    z -= 10 * bell(h - 1574, 38) * b
                    z += 4 * bell(a, 0.26) * bell(h - 1622, 30)
                x += np.sign(a) * 4 * bell(b + 0.10, 0.17) * bell(h - 1622, 23)
                coords.append((x, y, z))
            ring = self.join(
                ring,
                coords,
                {"neck": 1 - transition(h, 1530, 1580), "head": transition(h, 1530, 1580)},
                h < 1555,
            )
        self.cap(ring, (0, 1770, 14), {"head": 1})

    def foot(self, ring, points):
        s = np.sign(points[ring[0], 0])
        d = side(s)
        # Smooth toe box joined directly to the metatarsal loop.
        angles = np.unwrap(np.arctan2((points[ring, 1] - 27) / 27, (s * points[ring, 0] - 142) / 51))
        direction = np.sign(angles[-1] - angles[0])
        circle = direction * np.arange(len(ring)) * 2 * pi / len(ring)
        circle += np.mean(angles - circle)
        for z, width, height, x0 in [
            (117, 50, 52, 143),
            (133, 51, 47, 143),
            (149, 50, 41, 142),
            (166, 46, 37, 139),
            (179, 38, 34, 133),
            (190, 27, 30, 126),
            (197, 15, 22, 121),
            (201, 8, 13, 119),
        ]:
            coords = []
            t = transition(z, 103, 163)
            for u in angles * (1 - t) + circle * t:
                a, b = cos(u), sin(u)
                x = x0 + width * a
                h = height / 2 * (1 + np.sign(b) * abs(b) ** 0.73)
                if z > 180:
                    h += (z - 180) * 0.52
                coords.append((s * x, h, z))
            w = transition(z, 107, 146)
            ring = self.join(ring, coords, {"foot" + d: 1 - w, "toes" + d: w})
        self.cap(ring, (s * 119, 17, 203), {"toes" + d: 1})

    def create(self, sex, collection, armature, materials):
        mesh = bpy.data.meshes.new("Surface_" + sex)
        mesh.from_pydata(self.points, [], self.faces)
        obj = bpy.data.objects.new("SK_" + sex, mesh)
        collection.objects.link(obj)
        for m in materials.values():
            mesh.materials.append(m)
        slots = {key: i for i, key in enumerate(materials)}
        assert set(slots) == set(self.labels), set(slots) ^ set(self.labels)
        for p, label in zip(mesh.polygons, self.labels):
            p.material_index = slots[label]
            p.use_smooth = True
        bm = bmesh.new()
        bm.from_mesh(mesh)
        assert all(e.is_manifold for e in bm.edges)
        bmesh.ops.recalc_face_normals(bm, faces=list(bm.faces))
        if bm.calc_volume(signed=True) < 0:
            bmesh.ops.reverse_faces(bm, faces=list(bm.faces))

        # Smooth the compression suit over surface details, preserving the silhouette.
        def smooth(vertices, passes, strength):
            for _ in range(passes):
                bmesh.ops.smooth_vert(
                    bm,
                    verts=vertices,
                    factor=strength,
                    use_axis_x=True,
                    use_axis_y=True,
                    use_axis_z=True,
                )

        neck = [p for p in bm.verts if 1.495 < p.co.z < 1.567]
        smooth(neck, 6, 0.45)
        smooth([p for p in bm.verts if 0.6 < p.co.z < 0.87 and abs(p.co.x) < 0.055], 5, 0.44)
        smooth([p for p in bm.verts if 0.918 < p.co.z < 1.065 and 0.440 < abs(p.co.x) < 0.526], 5, 0.37)
        smooth([p for p in bm.verts if 0.425 < p.co.z < 0.78 and abs(p.co.x) < 0.195], 2, 0.3)
        smooth([p for p in bm.verts if 1.26 < p.co.z < 1.48 and abs(p.co.x) > 0.155], 3, 0.39)
        smooth([p for p in bm.verts if 0.001 < p.co.z < 0.12 and -0.14 < p.co.y < -0.075], 4, 0.46)
        smooth(
            [
                p
                for p in bm.verts
                if (1.22 < p.co.z < 1.40 and p.co.y < -0.035 and abs(p.co.x) < 0.16)
                or (0.724 < p.co.z < 0.945 and abs(p.co.x) < 0.062)
            ],
            6,
            0.38,
        )
        smooth([p for p in bm.verts if p.co.z > 0.001], 1, 0.22)
        # Round stair-step borders without moving points across the surface.
        bm.normal_update()
        borders = []
        for p in bm.verts:
            adjacent = [
                edge.other_vert(p)
                for edge in p.link_edges
                if len({face.material_index for face in edge.link_faces}) > 1
            ]
            if len(adjacent) == 2:
                borders.append((p, *adjacent))
        for _ in range(4):
            offsets = []
            for p, left, right in borders:
                move = (left.co + right.co) / 2 - p.co
                move -= move.dot(p.normal) * p.normal
                offsets.append((p, move * 0.19))
            for p, move in offsets:
                p.co += move
        bm.to_mesh(mesh)
        bm.free()
        groups = {b.name: obj.vertex_groups.new(name=b.name) for b in armature.data.bones}
        for i, weights in enumerate(self.weights):
            for name, w in weights.items():
                if w > 0:
                    groups[name].add([i], w, "REPLACE")
        mod = obj.modifiers.new("Skeleton", "ARMATURE")
        mod.object = armature
        obj.parent = armature
        mesh.update()
        bpy.ops.object.select_all(action="DESELECT")
        obj.select_set(True)
        bpy.context.view_layer.objects.active = obj
        bpy.ops.object.mode_set(mode="EDIT")
        bpy.ops.mesh.select_all(action="SELECT")
        bpy.ops.uv.smart_project(angle_limit=0.70, island_margin=0.003)
        bpy.ops.object.mode_set(mode="OBJECT")
        return obj


def build():
    if not bpy.app.background:
        raise RuntimeError("Build in a dedicated background session")
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.unit_settings.system = "METRIC"
    scene.unit_settings.length_unit = "METERS"
    scene.render.fps = 30
    OUT.mkdir(exist_ok=True)
    materials = {}
    for key in ["body"] + [m + side(s) for m in MUSCLES for s in SIDES]:
        mat = bpy.data.materials.new(key)
        mat.diffuse_color = (0.60, 0.63, 0.66, 1)
        mat.roughness = 0.64
        mat.use_backface_culling = True
        shader = mat.node_tree.nodes.get("Principled BSDF")
        shader.inputs["Base Color"].default_value = mat.diffuse_color
        shader.inputs["Roughness"].default_value = mat.roughness
        materials[key] = mat
    for sex in ("female", "male"):
        collection = bpy.data.collections.new("ASSET_" + sex)
        scene.collection.children.link(collection)
        armature = rig(collection, sex)
        obj = Surface(sex == "female").create(sex, collection, armature, materials)
        bpy.ops.object.select_all(action="DESELECT")
        obj.select_set(True)
        armature.select_set(True)
        bpy.context.view_layer.objects.active = obj
        bpy.ops.export_scene.gltf(
            filepath=str(OUT / f"character_{sex}.glb"),
            export_format="GLB",
            use_selection=True,
            export_yup=True,
            export_animations=False,
            export_texcoords=False,
            export_armature_object_remove=True,
            export_skins=True,
            export_def_bones=True,
            export_apply=False,
        )
        bpy.ops.object.select_all(action="DESELECT")
        # Comparison layout lives only in the working scene, after origin-zero export.
        armature.location.x = -0.66 if sex == "female" else 0.66
    bpy.data.orphans_purge(do_recursive=True)
    bpy.context.preferences.filepaths.save_version = 0
    for area in bpy.context.screen.areas:
        if area.type == "VIEW_3D":
            view = area.spaces.active
            view.overlay.show_overlays = False
            view.region_3d.view_distance = 3.35
            view.region_3d.view_location = (0, 0, 0.88)
            view.region_3d.view_rotation = (2**-0.5, 2**-0.5, 0, 0)
            view.region_3d.view_perspective = "ORTHO"
    bpy.ops.wm.save_as_mainfile(filepath=str(OUT / "myos.blend"), compress=True)


if __name__ == "__main__":
    build()
