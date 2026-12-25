"""Blender side of `fetch_open_assets.py`: one rigged asset in, one USD out.

Run inside Blender (headless):

    blender --background --factory-startup --python scripts/blender_export_usd.py -- \\
        source.glb out.usdc [--action Walk] [--units CENTIMETERS]

The import is either a glTF binary (`glb`) or an FBX; the export writes a
UsdSkel scene this repository's importer reads: a `Skeleton` with its
`SkelAnimation` (joint tracks, and `blendShapes` + `blendShapeWeights` when the
source has shape keys) and a skinned `Mesh` with `skel:blendShapes` /
`skel:blendShapeTargets` pointing at one `BlendShape` prim per target.

Blender exports one animation per armature (the selected action); an asset
whose source carries several clips is exported once per action.
"""

import argparse
import os
import sys

import bpy


def parse_args():
    argv = sys.argv
    argv = argv[argv.index("--") + 1:] if "--" in argv else []
    parser = argparse.ArgumentParser()
    parser.add_argument("source")
    parser.add_argument("destination")
    parser.add_argument("--action", default=None,
                        help="action to export; default is the armature's active action")
    parser.add_argument("--units", default="METERS",
                        choices=["METERS", "CENTIMETERS", "MILLIMETERS"],
                        help="meters per unit of the USD stage (does not scale the data)")
    return parser.parse_args(argv)


def assign_action(armature, name):
    """Make `name` the armature's active action and set the scene's frame range to it."""
    scene = bpy.context.scene
    action = None
    if name is not None:
        action = bpy.data.actions.get(name)
        if action is None:
            raise SystemExit(
                f"no action {name!r}; the file has {[a.name for a in bpy.data.actions]}")
    elif armature is not None and armature.animation_data is not None:
        action = armature.animation_data.action

    if action is None:
        scene.frame_end = scene.frame_start
        return None

    if armature.animation_data is None:
        armature.animation_data_create()
    armature.animation_data.action = action
    # Blender 4.4+/5.x actions are slotted; bind the first slot explicitly.
    try:
        if hasattr(armature.animation_data, "action_slot") and len(action.slots):
            armature.animation_data.action_slot = action.slots[0]
    except Exception:
        pass

    start, end = action.frame_range
    scene.frame_start = int(round(start))
    scene.frame_end = int(round(end))
    return action


def drop_unskinned_helpers():
    """Remove meshes that no armature deforms.

    Blender's glTF importer adds an `Icosphere` object as a bone-shape helper;
    it is not part of the character and would be reported as an unskinned mesh.
    """
    for obj in list(bpy.data.objects):
        if obj.type != "MESH":
            continue
        deformed = any(mod.type == "ARMATURE" for mod in obj.modifiers)
        parented_to_armature = obj.parent is not None and obj.parent.type == "ARMATURE"
        if not (deformed or parented_to_armature):
            print(f"dropping unskinned helper {obj.name!r}")
            bpy.data.objects.remove(obj, do_unlink=True)


def main():
    args = parse_args()
    ext = os.path.splitext(args.source)[1].lower()

    bpy.ops.wm.read_factory_settings(use_empty=True)
    if ext in (".glb", ".gltf"):
        bpy.ops.import_scene.gltf(filepath=args.source)
    elif ext == ".fbx":
        bpy.ops.import_scene.fbx(filepath=args.source)
    else:
        raise SystemExit(f"unsupported source format: {ext}")

    armature = next((obj for obj in bpy.data.objects if obj.type == "ARMATURE"), None)
    action = assign_action(armature, args.action)
    drop_unskinned_helpers()

    for obj in bpy.data.objects:
        if obj.type == "ARMATURE":
            print(f"armature {obj.name!r}: {len(obj.data.bones)} bones")
        elif obj.type == "MESH":
            keys = obj.data.shape_keys
            count = len(keys.key_blocks) - 1 if keys else 0
            print(f"mesh {obj.name!r}: {len(obj.data.vertices)} points, {count} shape keys")
    scene = bpy.context.scene
    print(f"action {action.name if action else None!r}, frames {scene.frame_start}..{scene.frame_end}")

    os.makedirs(os.path.dirname(os.path.abspath(args.destination)), exist_ok=True)
    bpy.ops.wm.usd_export(
        filepath=args.destination,
        export_animation=True,
        export_armatures=True,
        export_shapekeys=True,
        export_materials=False,
        export_normals=True,
        export_uvmaps=False,
        export_mesh_colors=False,
        export_cameras=False,
        export_lights=False,
        export_curves=False,
        export_points=False,
        export_volumes=False,
        export_hair=False,
        export_textures_mode="NEW",
        root_prim_path="/",
        convert_orientation=False,
        convert_scene_units=args.units,
        evaluation_mode="VIEWPORT",
    )
    print(f"exported {args.destination}")


if __name__ == "__main__":
    main()
