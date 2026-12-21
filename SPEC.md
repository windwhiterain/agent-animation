## Animation Graph

### Node
Input:
- animation
- config
- previous controllers (none if initial)

Output:
- animation delta (sparse)
- next controllers

### Compose Stack
Layer:
- animation delta
- controllers

## Node

### Blendshape

### IK-2Bone

### IK-General
Aptimize all configured animation parameter to minimize certain loss with constraint.

Loss:
- weighted delta to target value.

### Dynamics
