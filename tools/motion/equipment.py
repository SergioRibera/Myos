"""Build reusable equipment in metres. Coordinates below are glTF X/Y/Z."""

import sys
from pathlib import Path

import bpy
from mathutils import Vector

sys.path.insert(0, str(Path(__file__).parent))
from motion import BENCH_HEIGHT, HANDLE_Y, PLATE_Z, ROOT, ROW_SEAT


def coord(pt):
    x, y, z = pt
    return Vector((x, -z, y))


def finish(o, mat, bevel):
    o.data.materials.append(materials[mat])
    if bevel:
        mod = o.modifiers.new("Soft edges", "BEVEL")
        mod.width = bevel
        mod.segments = 3
        mod.harden_normals = True
        bpy.ops.object.modifier_apply(modifier=mod.name)
        o.modifiers.new("Normals", "WEIGHTED_NORMAL")
        bpy.ops.object.modifier_apply(modifier="Normals")
    parts.append(o)


def box(pos, dims, mat="frame", bevel=0.007):
    bpy.ops.mesh.primitive_cube_add(size=1, location=coord(pos))
    o = bpy.context.object
    o.dimensions = tuple(abs(n) for n in coord(dims))
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    finish(o, mat, bevel)


def bar(a, b, r, mat="steel", bevel=0.001, n=32):
    a, b = coord(a), coord(b)
    bpy.ops.mesh.primitive_cylinder_add(vertices=n, radius=r, depth=(b - a).length, location=(a + b) / 2)
    o = bpy.context.object
    o.rotation_mode = "QUATERNION"
    o.rotation_quaternion = Vector((0, 0, 1)).rotation_difference(b - a)
    for face in o.data.polygons:
        face.use_smooth = len(face.vertices) == 4 and n > 8
    bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)
    finish(o, mat, bevel)


def dumbbell():
    bar((-0.091, 0, 0), (0.091, 0, 0), 0.013)
    for s in (1, -1):

        def disk(start, end, r, mat, n=32, bevel=0.001, s=s):
            bar((s * start, 0, 0), (s * end, 0, 0), r, mat, bevel, n)

        disk(0.066, 0.08, 0.023, "steel")
        disk(0.08, 0.154, 0.081, "rubber", 8, 0.006)
        disk(0.086, 0.093, 0.0818, "accent", 8)
        disk(0.154, 0.156, 0.048, "frame")
        disk(0.156, 0.16, 0.022, "steel")
        disk(0.16, 0.162, 0.013, "rubber")


def pad(y, z, length, width):
    box((0, y - 0.036, z), (width, 0.072, length), "pad", 0.023)
    box((0, y - 0.069, z), (width - 0.019, 0.009, length - 0.025), "accent", 0.004)
    box((0, y - 0.081, z), (width - 0.024, 0.016, length - 0.028), "frame", 0.004)


def base(z, y):
    box((0, 0.037, z), (0.51, 0.055, 0.076))
    for s in (1, -1):
        box((s * 0.246, 0.035, z), (0.07, 0.07, 0.094), "rubber")
        bar((s * 0.269, 0.036, z - 0.048), (s * 0.269, 0.036, z - 0.05), 0.011)
    box((0, (y + 0.06) / 2, z), (0.072, y - 0.06, 0.074))


def bench():
    h = BENCH_HEIGHT
    pad(h, -0.35, 1.18, 0.279)
    box((0, h - 0.116, -0.35), (0.084, 0.057, 1.13))
    for z in (-0.803, 0.10):
        base(z, h - 0.14)
        for s in (1, -1):
            bar((s * 0.037, h - 0.18, z), (s * 0.042, h - 0.18, z), 0.011)


def cable_station():
    z = PLATE_Z
    pad(ROW_SEAT, 0, 0.40, 0.32)
    base(-0.097, ROW_SEAT - 0.083)
    base(z + 0.207, 0.15)
    box((0, 0.119, 0.698), (0.096, 0.096, 1.78))
    for s in (1, -1):
        box((s * 0.15, 0.447, z + 0.019), (0.18, 0.34, 0.038), "rubber")
        box((s * 0.15, 0.447, z + 0.05), (0.192, 0.35, 0.024))
        box((s * 0.15, 0.338, z + 0.094), (0.061, 0.414, 0.064))
        box((s * 0.15, 0.596, z + 0.003), (0.164, 0.012, 0.005), "accent", 0.002)
    box((0, 0.418, 1.101), (0.104, 0.55, 0.11))
    box((0, 0.47, 1.40), (0.20, 0.681, 0.32), "frame", 0.016)
    for i in range(9):
        box((0, 0.20 + i * 0.048, 1.4), (0.213, 0.042, 0.26), "rubber", 0.005)
    for s in (1, -1):
        bar((s * 0.115, 0.146, 1.46), (s * 0.115, 0.795, 1.46), 0.013)
    box((0, 0.793, 1.402), (0.239, 0.05, 0.36), "frame")
    box((0, 0.78, 1.241), (0.241, 0.017, 0.024), "accent", 0.003)
    # The straight cable slides into a covered guide.
    box((0, HANDLE_Y, 1.167), (0.132, 0.109, 0.329), "rubber", 0.013)
    bar((-0.076, HANDLE_Y, 1.088), (0.076, HANDLE_Y, 1.088), 0.062, "steel")
    for s in (1, -1):
        bar((s * 0.077, HANDLE_Y, 1.088), (s * 0.084, HANDLE_Y, 1.088), 0.037, "frame")
        bar((s * 0.085, HANDLE_Y, 1.088), (s * 0.089, HANDLE_Y, 1.088), 0.013, "accent")
    bar((0, HANDLE_Y, 1.528), (0, HANDLE_Y, 1.708), 0.021, "frame")


def v_handle():
    for s in (1, -1):
        x = s * 0.117
        bar((x, -0.078, 0), (x, 0.078, 0), 0.013, "rubber")
        for u in (-1, 1):
            bar((x, u * 0.07, 0), (x, u * 0.081, 0), 0.018, "accent")
            bar((x, u * 0.08, 0), (0, 0, 0.115), 0.011)
    bar((0, 0, 0.106), (0, 0, 0.158), 0.019, "frame")
    bar((0, 0, 0.158), (0, 0, 0.891), 0.0045, "steel", 0, 12)


def export(fn):
    parts.clear()
    fn()
    bpy.ops.object.select_all(action="DESELECT")
    for o in parts:
        o.select_set(True)
    bpy.context.view_layer.objects.active = parts[0]
    bpy.ops.object.join()
    o = bpy.context.object
    bpy.ops.object.origin_set(type="ORIGIN_CURSOR")
    o.name = "prop_" + fn.__name__
    o.data.name = o.name
    bpy.ops.export_scene.gltf(
        filepath=str(ROOT / "props" / (fn.__name__ + ".glb")),
        use_selection=True,
        export_yup=True,
        export_animations=False,
        export_texcoords=False,
        export_format="GLB",
    )


if __name__ == "__main__":
    assert bpy.app.background
    bpy.ops.wm.read_factory_settings(use_empty=True)
    parts = []
    materials = {}
    for key, color, metal in [
        ("frame", (0.095, 0.122, 0.168), 0.42),
        ("pad", (0.062, 0.08, 0.11), 0),
        ("rubber", (0.023, 0.029, 0.042), 0),
        ("steel", (0.56, 0.64, 0.74), 0.53),
        ("accent", (0.91, 0.184, 0.06), 0.1),
    ]:
        mat = bpy.data.materials.new(key)
        shader = mat.node_tree.nodes.get("Principled BSDF")
        shader.inputs["Base Color"].default_value = (*color, 1)
        shader.inputs["Metallic"].default_value = metal
        shader.inputs["Roughness"].default_value = 0.38 if metal else 0.69
        materials[key] = mat
    for fn in (dumbbell, bench, cable_station, v_handle):
        export(fn)
