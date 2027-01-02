"""Run in the converter process only. Do not execute scripts in the source file."""
import bpy
import json
import os
import sys
from mathutils import Vector

source, output = sys.argv[-2:]
print("Using Blender", bpy.app.version_string, flush=True)
if not bpy.data.filepath or not os.path.samefile(bpy.data.filepath, source):
    raise RuntimeError("Blender did not load the requested scene")

op = bpy.ops.export_scene.gltf
props = op.get_rna_type().properties
options = dict(filepath=output, export_format="GLB", export_lights=True,
               export_cameras=True, export_animations=True)
for key in options:
    if key not in props.keys():
        raise RuntimeError("Blender glTF exporter lacks " + key)
if "export_animation_mode" in props.keys():
    modes = props["export_animation_mode"].enum_items.keys()
    if "SCENE" in modes:
        options["export_animation_mode"] = "SCENE"
for key in ("export_force_sampling", "export_frame_range", "export_current_frame",
            "use_active_scene", "export_yup"):
    if key in props.keys():
        options[key] = True

scene = bpy.context.scene
start, end = scene.frame_start, scene.frame_end
fps = scene.render.fps / scene.render.fps_base
scene.frame_set(start)
# This process never saves the .blend. Keep collection membership in glTF
# extras, independent of the transform hierarchy (including linked objects).
if "export_extras" in props.keys():
    options["export_extras"] = True
    paths = {}
    def collect(collection, prefix):
        for obj in collection.objects:
            paths.setdefault(obj, []).append(prefix)
        for sub in collection.children:
            collect(sub, prefix + [sub.name])
    collect(scene.collection, [])
    for obj, members in paths.items():
        if obj.library is None:
            obj["rim_collections"] = json.dumps(members)
if "FINISHED" not in op(**options):
    raise RuntimeError("Blender cancelled glTF export")

# The viewer consumes glTF meshes. Keep the evaluated Blender camera and
# light settings separately: glTF does not retain lens/sensor or lamp watts.
def axes(v):
    return [v.x, -v.z, v.y]


def sample(item, frame):
    world = item.matrix_world
    data = item.data
    rotation = world.to_quaternion()
    result = dict(seconds=(frame - start) / fps, position=axes(world.translation),
                  forward=axes(rotation @ Vector((0, 0, -1))))
    if item.type == "CAMERA":
        result.update(lens=data.lens, sensor_width=data.sensor_width,
                      sensor_height=data.sensor_height, fit=data.sensor_fit)
    else:
        result.update(energy=data.energy, color=list(data.color))
        if data.type == "SPOT":
            result.update(cone=data.spot_size, feather=data.spot_blend)
    return result


def moves(item):
    while item:
        if item.animation_data or item.constraints or getattr(item.data, "animation_data", None):
            return True
        item = item.parent
    return False


objects = [o for o in bpy.context.view_layer.objects if o.type in {"LIGHT", "CAMERA"}]
# The layer at the top is the active camera.
objects.sort(key=lambda o: o == scene.camera)
rig = [dict(name=o.name, kind=o.data.type, samples=[]) for o in objects]
moving = [moves(o) for o in objects]
# Bound very long bakes while retaining both endpoints and their true timing.
stride = max(1, (end - start + 4094) // 4095)
frames = [start]
if any(moving) and end > start:
    frames = list(range(start, end, stride)) + [end]
for frame in frames:
    scene.frame_set(frame)
    graph = bpy.context.evaluated_depsgraph_get()
    for obj, record, animated in zip(objects, rig, moving):
        if frame == start or animated:
            record["samples"].append(sample(obj.evaluated_get(graph), frame))
with open(output + ".json", "w", encoding="utf-8") as file:
    json.dump(dict(fps=fps, duration=(end - start + 1) / fps, rig=rig,
                   step=stride if any(moving) else 1), file, allow_nan=False)
