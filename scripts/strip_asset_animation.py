"""Strip the built-in motion from a UsdSkel asset while keeping its clip.

The benchmark gives candidates static characters and asks them to author every
motion themselves. A UsdSkel asset's clip still has to exist (the tool bakes
its answer into the clip the skeleton is bound to), so the clip is kept with
one constant rest pose and one constant blend-shape weight sample; only the
motion keys are removed.
"""

import argparse
import os

from pxr import Usd, UsdSkel, Vt


def _set_constant(attribute, value):
    """Set one time-invariant value, removing every authored time sample."""
    for time in attribute.GetTimeSamples():
        attribute.ClearAtTime(time)
    attribute.Set(value)


def _sample(attribute):
    if attribute is None:
        return None
    times = attribute.GetTimeSamples()
    return attribute.Get(times[0]) if times else attribute.Get()


def _skeleton_for(anim_prim, skeletons):
    for skeleton in skeletons:
        rel = skeleton.GetPrim().GetRelationship("skel:animationSource")
        if rel and anim_prim.GetPath() in rel.GetTargets():
            return skeleton
    anim_joints = list(UsdSkel.Animation(anim_prim).GetJointsAttr().Get() or [])
    if anim_joints:
        for skeleton in skeletons:
            joints = list(skeleton.GetJointsAttr().Get() or [])
            if joints == anim_joints:
                return skeleton
    if len(skeletons) == 1:
        return skeletons[0]
    return None


def strip_stage(stage, rest_time=1.0):
    skeletons = [UsdSkel.Skeleton(p) for p in stage.Traverse() if p.GetTypeName() == "Skeleton"]
    for prim in stage.Traverse():
        if prim.GetTypeName() != "SkelAnimation":
            continue
        skeleton = _skeleton_for(prim, skeletons)
        if skeleton is None:
            continue
        rest = skeleton.GetRestTransformsAttr().Get()
        joints = list(skeleton.GetJointsAttr().Get() or [])
        if not rest or not joints:
            continue
        anim = UsdSkel.Animation(prim)
        anim_joints = list(anim.GetJointsAttr().Get() or []) or joints
        rest_t, rest_r, rest_s = UsdSkel.DecomposeTransforms(Vt.Matrix4dArray(rest))
        rest_pose = {
            str(joint): (rest_t[i], rest_r[i], rest_s[i])
            for i, joint in enumerate(joints)
        }
        original = {name: _sample(prim.GetAttribute(name)) for name in ("translations", "rotations", "scales")}
        components = []
        for index, (name, default) in enumerate(
            (("translations", (0.0, 0.0, 0.0)), ("rotations", (1.0, 0.0, 0.0, 0.0)), ("scales", (1.0, 1.0, 1.0)))
        ):
            source = original[name]
            values = []
            for slot, joint in enumerate(anim_joints):
                pose = rest_pose.get(str(joint))
                if pose is not None:
                    values.append(pose[index])
                elif source is not None and slot < len(source):
                    values.append(source[slot])
                else:
                    values.append(default)
            components.append(values)
        _set_constant(prim.GetAttribute("translations"), Vt.Vec3fArray(components[0]))
        _set_constant(prim.GetAttribute("rotations"), Vt.QuatfArray(components[1]))
        _set_constant(prim.GetAttribute("scales"), Vt.Vec3hArray(components[2]))

        channels_attr = prim.GetAttribute("blendShapeChannels")
        if not channels_attr:
            channels_attr = prim.GetAttribute("blendShapes")
        channels = channels_attr.Get() if channels_attr else None
        if channels:
            weights_attr = prim.GetAttribute("blendShapeWeights")
            if weights_attr:
                value = _sample(weights_attr)
                if value is None:
                    value = Vt.FloatArray([0.0] * len(channels))
                values = list(value)
                if len(values) < len(channels):
                    values += [0.0] * (len(channels) - len(values))
                _set_constant(weights_attr, Vt.FloatArray(values[:len(channels)]))
    stage.SetStartTimeCode(rest_time)
    stage.SetEndTimeCode(rest_time)


def strip_animation(path, output=None):
    stage = Usd.Stage.Open(str(path))
    if stage is None:
        raise SystemExit(f"could not open {path}")
    strip_stage(stage)
    if output is not None:
        temporary = str(output) + ".tmp.usdc"
        stage.GetRootLayer().Export(temporary)
        os.replace(temporary, str(output))
    else:
        stage.Save()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", nargs="+")
    parser.add_argument("--output", default=None, help="only valid with one input path")
    args = parser.parse_args()
    if args.output and len(args.paths) != 1:
        parser.error("--output takes exactly one input path")
    for path in args.paths:
        strip_animation(path, args.output)
        print(f"stripped motion from {args.output or path}")


if __name__ == "__main__":
    main()
