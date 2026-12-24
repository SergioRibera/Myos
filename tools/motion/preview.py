"""Create editable Blender previews of the exported motion for local review."""

import sys
from math import pi, radians
from pathlib import Path

import bpy
from mathutils import Quaternion, Vector

sys.path.insert(0, str(Path(__file__).resolve().parent))
from audit import decode
from motion import FPS, PRESS, ROOT, ROW, SPEC, SQUAT, bind, props, timing

convert = Quaternion((1, 0, 0), pi / 2)


def preview(slug):
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / "models/myos.blend"))
    scene = bpy.context.scene
    seq = decode(slug)
    scene.render.fps = FPS
    scene.frame_start = 1
    scene.frame_end = len(seq) - 1
    scene.name = "Myos · " + slug
    height, depth, yaw = {SQUAT: (0.88, 0.14, 40), PRESS: (0.57, -0.1, 45), ROW: (0.67, 0.67, 64)}[slug]
    for phase in timing(slug)[0]:
        scene.timeline_markers.new(phase["name"], frame=round(phase["from_s"] * FPS) + 1)
    for sex, s in [("female", -1), ("male", 1)]:
        arm = bpy.data.objects["RIG_" + sex]
        arm.location.x = s * (0.65 if slug == SQUAT else 1.07)
        collection = arm.users_collection[0]
        gear = {}
        for item in props(slug):
            bpy.ops.object.select_all(action="DESELECT")
            bpy.ops.import_scene.gltf(filepath=str(ROOT / "props" / (item["prop"] + ".glb")))
            obj = next(o for o in bpy.context.selected_objects if o.type == "MESH")
            obj.name = item["node"] + "_" + sex
            for group in list(obj.users_collection):
                group.objects.unlink(obj)
            collection.objects.link(obj)
            gear[item["node"]] = obj
            obj.rotation_mode = "QUATERNION"
        for i, world in enumerate(seq, 1):
            for key, (parent, _, _) in SPEC.items():
                bone = arm.pose.bones[key]
                rotation = world[key].to_quaternion()
                if parent:
                    parent_pose = world[parent].to_quaternion()
                    local = bind[key].inverted() @ bind[parent] @ parent_pose.inverted() @ rotation
                else:
                    local = bind[key].inverted() @ rotation
                    bone.location = bind[key].inverted() @ (
                        world[key].translation - Vector(SPEC[key][1]) / 1000
                    )
                    bone.keyframe_insert("location", frame=i)
                if bone.rotation_quaternion.dot(local) < 0:
                    local.negate()
                bone.rotation_quaternion = local.normalized()
                bone.keyframe_insert("rotation_quaternion", frame=i)
            for name, obj in gear.items():
                obj.location = arm.location + convert @ world[name].translation
                obj.rotation_quaternion = convert @ world[name].to_quaternion() @ convert.inverted()
                if name not in ("prop_bench", "prop_cable_station"):
                    obj.keyframe_insert("location", frame=i)
                    obj.keyframe_insert("rotation_quaternion", frame=i)
    for area in bpy.context.screen.areas:
        if area.type == "VIEW_3D":
            space = area.spaces.active
            space.shading.color_type = "MATERIAL"
            space.overlay.show_overlays = False
            region = space.region_3d
            region.view_location = (0, -depth, height)
            region.view_distance = 4.7 if slug != SQUAT else 3.7
            region.view_rotation = Quaternion((0, 0, 1), radians(yaw)) @ Quaternion(
                (1, 0, 0), radians(76)
            )
    scene.frame_set(1)
    for sex in ["female", "male"]:
        arm = bpy.data.objects["RIG_" + sex]
        for key in SPEC:
            assert (arm.pose.bones[key].head - convert @ seq[0][key].translation).length < 0.0001, key
    bpy.ops.object.select_all(action="DESELECT")
    bpy.context.preferences.filepaths.save_version = 0
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / "review" / (slug + ".blend")), compress=True)


if __name__ == "__main__":
    assert bpy.app.background
    for slug in (SQUAT, ROW, PRESS):
        preview(slug)
