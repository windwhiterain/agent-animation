"""Blender side of `fetch_open_assets.py`: one rigged asset in, one USD out.

Run inside Blender (headless):

    blender --background --factory-startup --python scripts/blender_export_usd.py -- \\
        source.glb out.usdc [--action Walk|none] [--units CENTIMETERS] \\
        [--append hair.gltf ...] [--keep-prefix Knight_ ...] [--drop-prefix NAME ...] \\
        [--rotate-z 90]

`--action none` clears the source's actions and exports the rest pose.

The import is a glTF binary (`glb`/`gltf`, or a VRM file, which is the same
binary glTF container), or an FBX; the export writes a UsdSkel scene this
repository's importer reads: a `Skeleton` with its `SkelAnimation` (joint
tracks, and `blendShapes` + `blendShapeWeights` when the source has shape keys)
and a skinned `Mesh` with `skel:blendShapes` / `skel:blendShapeTargets`
pointing at one `BlendShape` prim per target.

Materials, UV sets and their image maps are exported too: Blender writes a
`UsdPreviewSurface` under `/_materials/<name>` with a `UsdUVTexture` for the
base-colour map, copies the image into `textures/` beside the destination, and
writes a `GeomSubset` + `material:binding` per material on a multi-material
mesh. Shape keys are always kept (`export_shapekeys=True`); an asset whose
source carries no blendshapes simply gets none.

`--append` imports extra glTF files whose skinned meshes share the base
armature's joint names (e.g. Quaternius' separate hair files) and attaches
them to the base armature before export. `--keep-prefix` keeps only mesh
objects whose names start with one of the prefixes (e.g. `Knight_` drops the
weapons and shields bundled in a KayKit character glb).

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
    parser.add_argument("--append", action="append", default=[],
                        help="extra glTF/glb file whose skinned meshes share this armature's bones")
    parser.add_argument("--keep-prefix", action="append", default=[],
                        help="keep only mesh objects whose name starts with this prefix (repeatable)")
    parser.add_argument("--drop-prefix", action="append", default=[],
                        help="drop mesh objects whose name starts with this prefix (repeatable)")
    parser.add_argument("--rotate-z", type=float, default=0.0,
                        help="rotate the armature/root by this many degrees about +Z before export")
    parser.add_argument("--texture-dir", default=None,
                        help="re-point source images at files of the same basename in this directory "
                             "(e.g. an FBX that references an absolute path on its author's machine)")
    return parser.parse_args(argv)


def remap_images(texture_dir):
    """Point imported images at local files with the same basename.

    Binary FBX files keep the texture paths of the machine they were authored
    on (`D:\\temp\\...\\f019_body_color.tga`). `--texture-dir` is where the
    pinned upstream textures were downloaded; matching by basename makes the
    exporter's texture copy find them. Non-PNG/JPEG source maps (FBX's TGA
    textures) are converted to a PNG copy beside the source first: the USD
    exporter copies the file as-is, and this project's renderer reads PNG and
    JPEG.
    """
    if not texture_dir:
        return
    remapped = 0
    for image in bpy.data.images:
        if image.source != "FILE" or not image.filepath:
            continue
        basename = os.path.basename(image.filepath.replace("\\", "/"))
        stem, extension = os.path.splitext(basename)
        candidate = None
        for name in (basename, stem + ".png", stem + ".jpg", stem + ".jpeg"):
            path = os.path.abspath(os.path.join(texture_dir, name))
            if os.path.isfile(path):
                candidate = path
                break
        if candidate is None:
            continue
        if os.path.splitext(candidate)[1].lower() not in (".png", ".jpg", ".jpeg"):
            converted = os.path.abspath(os.path.join(texture_dir, stem + ".png"))
            if (
                not os.path.isfile(converted)
                or os.path.getmtime(converted) < os.path.getmtime(candidate)
            ):
                try:
                    loaded = bpy.data.images.load(candidate, check_existing=False)
                    _ = loaded.pixels[0]  # force the bitmap to be read
                    loaded.filepath_raw = converted
                    loaded.file_format = "PNG"
                    loaded.save()
                    bpy.data.images.remove(loaded)
                    print(f"converted {basename} to {os.path.basename(converted)}")
                except Exception as error:
                    print(f"could not convert {basename} to PNG: {error}")
                    converted = candidate
            candidate = converted
        image.filepath = candidate
        try:
            image.reload()
        except Exception:
            pass
        remapped += 1
    if remapped:
        print(f"remapped {remapped} image(s) to {texture_dir}")


def normalize_materials():
    """Give image-textured materials a Principled BSDF USD can export.

    Blender's USD exporter writes `UsdPreviewSurface` only for the Principled
    BSDF; VRM/MToon materials arrive as an Emission + Mix Shader tree whose
    Image Texture never reaches USD. When a material has no Principled base
    colour linked to an image, find its Image Texture and rebuild the tree as
    Image Texture -> Principled Base Color -> Material Output. Materials with a
    plain colour or no image are left alone.
    """
    converted = 0
    for material in bpy.data.materials:
        if not material.use_nodes or material.node_tree is None:
            continue
        nodes = material.node_tree.nodes
        links = material.node_tree.links
        already = False
        for node in nodes:
            if node.type != "BSDF_PRINCIPLED":
                continue
            base = node.inputs.get("Base Color")
            if base is not None and base.is_linked:
                source = base.links[0].from_node
                if source.type == "TEX_IMAGE" and source.image is not None:
                    already = True
                    break
        if already:
            continue
        image = None
        for node in nodes:
            if node.type == "TEX_IMAGE" and node.image is not None:
                image = node.image
                if any(
                    link.from_node == node and link.to_socket.name in ("Color", "Base Color")
                    for link in links
                ):
                    break
        if image is None:
            continue
        nodes.clear()
        texture = nodes.new("ShaderNodeTexImage")
        texture.image = image
        bsdf = nodes.new("ShaderNodeBsdfPrincipled")
        output = nodes.new("ShaderNodeOutputMaterial")
        links.new(texture.outputs["Color"], bsdf.inputs["Base Color"])
        links.new(bsdf.outputs["BSDF"], output.inputs["Surface"])
        converted += 1
    if converted:
        print(f"normalized {converted} image-textured material(s) to Principled BSDF")


def assign_action(armature, name):
    """Make `name` the armature's active action and set the scene's frame range to it.

    `name = "none"` clears any action (an asset that ships clips we do not want
    to export, e.g. KayKit's 76 clips) and resets the pose to rest.
    """
    scene = bpy.context.scene
    action = None
    if name == "none":
        if armature is not None:
            if armature.animation_data is not None:
                armature.animation_data.action = None
            for pose_bone in armature.pose.bones:
                pose_bone.location = (0.0, 0.0, 0.0)
                pose_bone.rotation_mode = "QUATERNION"
                pose_bone.rotation_quaternion = (1.0, 0.0, 0.0, 0.0)
                pose_bone.scale = (1.0, 1.0, 1.0)
        scene.frame_end = scene.frame_start
        return None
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


def bind_weightless_vertices(armature):
    """Bind stray vertices that no face uses and no bone weights to the root.

    Some Rocketbox FBX files carry a few leftover points no face references and
    no vertex group weights; the engine rejects a whole mesh whose influence
    weights sum to zero on any point. Binding those points to the armature's
    root bone keeps the mesh loadable and moves no drawn geometry. A drawn
    vertex with no weight is a real defect, so that is refused.
    """
    if armature is None:
        return
    root = next((bone.name for bone in armature.data.bones if bone.parent is None), None)
    if root is None:
        return
    fixed = 0
    for obj in bpy.data.objects:
        if obj.type != "MESH":
            continue
        skinned = any(
            modifier.type == "ARMATURE" and modifier.object == armature
            for modifier in obj.modifiers
        )
        if obj.parent != armature and not skinned:
            continue
        used = set()
        for polygon in obj.data.polygons:
            used.update(polygon.vertices)
        stray = [
            vertex.index
            for vertex in obj.data.vertices
            if sum(group.weight for group in vertex.groups) <= 1e-6
        ]
        if not stray:
            continue
        drawn = [index for index in stray if index in used]
        if drawn:
            raise SystemExit(f"{obj.name}: {len(drawn)} drawn vertices have zero skin weight")
        group = obj.vertex_groups.get(root) or obj.vertex_groups.new(name=root)
        group.add(stray, 1.0, "REPLACE")
        fixed += len(stray)
    if fixed:
        print(f"bound {fixed} weightless vertices to {root!r}")


def keep_only_prefixed_meshes(prefixes):
    """Drop mesh objects whose names match none of `prefixes`."""
    if not prefixes:
        return
    for obj in list(bpy.data.objects):
        if obj.type == "MESH" and not any(obj.name.startswith(p) for p in prefixes):
            print(f"dropping mesh {obj.name!r} (outside keep-prefix)")
            bpy.data.objects.remove(obj, do_unlink=True)


def drop_prefixed_meshes(prefixes):
    """Drop mesh objects whose names match any of `prefixes`."""
    if not prefixes:
        return
    for obj in list(bpy.data.objects):
        if obj.type == "MESH" and any(obj.name.startswith(p) for p in prefixes):
            print(f"dropping mesh {obj.name!r} (drop-prefix)")
            bpy.data.objects.remove(obj, do_unlink=True)


def import_source(path):
    ext = os.path.splitext(path)[1].lower()
    if ext in (".glb", ".gltf", ".vrm"):
        bpy.ops.import_scene.gltf(filepath=path)
    elif ext == ".fbx":
        bpy.ops.import_scene.fbx(filepath=path)
    else:
        raise SystemExit(f"unsupported source format: {ext}")


def rotate_scene(armature, degrees):
    """Rotate the character about +Z and bake the rotation into armature/mesh data.

    Rotating only the armature object is unreliable when the source glb also
    carries actions (KayKit): the USD exporter then drops the object transform.
    Applying the transform to the armature and its child meshes leaves identity
    object transforms and a clean, rotated skeleton/geometry.
    """
    if abs(degrees) < 1e-9:
        return
    from mathutils import Matrix

    rotation = Matrix.Rotation(degrees * 3.141592653589793 / 180.0, 4, "Z")
    if armature is None:
        for obj in bpy.data.objects:
            if obj.parent is None:
                obj.matrix_world = rotation @ obj.matrix_world
        bpy.context.view_layer.update()
        print(f"rotated scene by {degrees:g} degrees about +Z")
        return
    armature.matrix_world = rotation @ armature.matrix_world
    bpy.context.view_layer.update()
    bpy.ops.object.select_all(action="DESELECT")
    selected = [armature]
    for obj in bpy.data.objects:
        if obj.type == "MESH" and obj.parent == armature:
            selected.append(obj)
    for obj in selected:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = armature
    bpy.ops.object.transform_apply(location=False, rotation=True, scale=False)
    bpy.ops.object.select_all(action="DESELECT")
    bpy.context.view_layer.update()
    print(f"rotated scene by {degrees:g} degrees about +Z")


def skin_bone_parented_meshes(armature):
    """Turn rigid bone-parented meshes (helmets, capes) into skinned meshes.

    Blender's glTF importer parents some rigid attachments to a bone instead of
    an armature modifier. The USD importer skips meshes without joint
    influences (`MeshNotSkinned`), so bake the attachment's world transform
    into the mesh, bind every vertex to its bone at weight 1 and add the
    armature modifier. At rest pose the bind is the identity; when the bone
    moves the part follows rigidly, as it did when parented.
    """
    if armature is None:
        return
    from mathutils import Matrix

    arm_world = armature.matrix_world.copy()
    for obj in list(bpy.data.objects):
        if obj.type != "MESH" or obj.parent != armature or obj.parent_type != "BONE":
            continue
        if any(modifier.type == "ARMATURE" for modifier in obj.modifiers):
            continue
        bone = obj.parent_bone
        if not bone:
            continue
        world = obj.matrix_world.copy()
        local = arm_world.inverted() @ world
        obj.parent = None
        obj.matrix_world = Matrix.Identity(4)
        obj.data.transform(local)
        group = obj.vertex_groups.get(bone) or obj.vertex_groups.new(name=bone)
        group.add(list(range(len(obj.data.vertices))), 1.0, "REPLACE")
        modifier = obj.modifiers.new(name="Armature", type="ARMATURE")
        modifier.object = armature
        obj.parent = armature
        obj.parent_type = "OBJECT"
        obj.matrix_world = arm_world
        print(f"skinned rigid attachment {obj.name!r} -> bone {bone!r}")


def append_to_armature(base_armature, path):
    """Import `path` and attach its skinned meshes to `base_armature`.

    The appended file must carry an armature with the same joint names as the
    base (Quaternius' hair files do). Its meshes keep their vertex groups and
    are re-pointed at the base armature, then its duplicate armature is removed.
    """
    if base_armature is None:
        raise SystemExit(f"--append {path} needs a base armature")
    before = set(bpy.data.objects)
    import_source(path)
    added = [obj for obj in bpy.data.objects if obj not in before]
    extra_armatures = [obj for obj in added if obj.type == "ARMATURE"]
    base_bones = {bone.name for bone in base_armature.data.bones}
    for extra in extra_armatures:
        extra_bones = {bone.name for bone in extra.data.bones}
        if extra_bones != base_bones:
            raise SystemExit(
                f"--append {path}: armature {extra.name!r} bones do not match the base "
                f"({len(extra_bones)} vs {len(base_bones)} bones)")
        for obj in added:
            if obj.type != "MESH":
                continue
            for modifier in obj.modifiers:
                if modifier.type == "ARMATURE" and modifier.object == extra:
                    modifier.object = base_armature
            if obj.parent == extra:
                world = obj.matrix_world.copy()
                obj.parent = base_armature
                obj.parent_type = "OBJECT"
                obj.matrix_world = world
    for extra in extra_armatures:
        bpy.data.objects.remove(extra, do_unlink=True)
    print(f"appended {os.path.basename(path)}: {len(added)} objects, {len(extra_armatures)} armature(s) merged")


def main():
    args = parse_args()

    bpy.ops.wm.read_factory_settings(use_empty=True)
    import_source(args.source)
    remap_images(args.texture_dir)

    armature = next((obj for obj in bpy.data.objects if obj.type == "ARMATURE"), None)
    for extra in args.append:
        append_to_armature(armature, extra)
    normalize_materials()
    keep_only_prefixed_meshes(args.keep_prefix)
    drop_prefixed_meshes(args.drop_prefix)
    skin_bone_parented_meshes(armature)
    action = assign_action(armature, args.action)
    rotate_scene(armature, args.rotate_z)
    drop_unskinned_helpers()
    bind_weightless_vertices(armature)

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
        export_materials=True,
        export_normals=True,
        export_uvmaps=True,
        export_mesh_colors=False,
        export_cameras=False,
        export_lights=False,
        export_curves=False,
        export_points=False,
        export_volumes=False,
        export_hair=False,
        export_textures_mode="NEW",
        overwrite_textures=True,
        root_prim_path="/",
        convert_orientation=False,
        convert_scene_units=args.units,
        evaluation_mode="VIEWPORT",
    )
    print(f"exported {args.destination}")


if __name__ == "__main__":
    main()
