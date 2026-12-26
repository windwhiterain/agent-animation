# agent-animation 架构改造设计

状态：M0–M4 已实现并通过测试；M5 是可选项，未做；{T, R} Catmull-Rom 样条求值见第 12 节，曲线渲染与节点控制器见第 13 节，time 曲线 remap 与 R1 controller 见第 14 节

本文档描述 `C:\resource\agent-animation` 工作区的一次架构改造：拆出独立的 USD importer、解除对 Rusd 求解路径的依赖、把静态数据从每帧工作里彻底移出、修正蒙皮正确性、把影响数从 4 扩展到 16，并改造 `agent-renderer` 的资源模型以支持"内容修订"而不重建 GPU 缓冲。

文中所有实测数字来自在本机对 `examples/HumanFemale.walk.usdc` 的测量，未标注数字的耗时/规模描述一律按定性处理。文中代码标识符、类型名、文件路径保持英文原文；标注"草案"的 API 不是既成事实，是可以改的提案。

参照的源码：本工作区三个 crate；`C:/resource/agent-renderer`（core / wgpu / ipc）；`C:/resource/agent-editor`（host 的 `LayerMount`）；`C:/resource/Rusd`（仅作参考实现，不是改造目标）。

## 0. 实施进度（2026-12-06）

| 阶段 | 状态 | 落点 |
|---|---|---|
| M0 `agent-renderer` 资源模型 | 完成 | `BufferResource.revision`、`Resources::write_buffer`、`RenderError::BufferLengthChanged`、wgpu 的 `BufferSync { recreated, rewritten }` 计数、`PROTOCOL_VERSION` 5；`agent-editor-host` 里一个硬编码 `protocol: 4` 的测试改成 `PROTOCOL_VERSION` |
| M0.1 版本号全进程唯一 | 完成 | `Resources` 的 version / revision / 纹理 version 改由全局 `AtomicU64` 发号（字段保留，线格式不变） |
| M0.2 bind group 缓存修剪 | 完成 | 插入时不再驱逐；`sync_resources` 之后按"buffer 仍在且 version 未变、pipeline generation 仍现役"修剪 |
| M0.3 `LayerMount` 原地写 | 完成 | `agent-editor-host` 的 `apply`：已注册、usage 与长度都相同就 `write_buffer`，否则 `insert_buffer` |
| M1a `agent-usd` 导入与求值 | 完成 | `crates/agent-usd`（`import.rs` / `evaluate.rs` / `math.rs` / `weights.rs` / `diagnostics.rs`） |
| M1b 写 key/save + `agent-animation` 切换 | 完成 | `author.rs`；`agent-animation` 去掉全部 `rusd-*`；render crate 4/8/16 三档；`examples/render_check.rs` |
| M2 缓存与廉价求值 | 完成 | 被 M1 覆盖：`evaluate()` 已是纯内存 |
| M3 静态/动态分离 + host 接线 | 完成 | `SkinRenderer::sync` / `update_pose`；`examples/profile.rs` |
| M4 host 脏标志、墙钟播放、诊断 | 完成 | `pose` / `editor` / `structure` / `camera` + 一个 `needs_frame`；`ViewportApp::wants_redraw()`；`Instant` 墙钟播放，按 clip 采样范围循环；导入诊断按种类聚合打印 |
| M5 可选项 | 未开始 | 裁剪空间 z 约定、与 editor 层共享深度纹理、法线变换统一 |

M3–M4 完成后实测（HumanFemale、960×720、release）：首帧 `render_surface` 约 35 ms；稳态每帧 `evaluate` 0.02 ms、`update_pose` 0.007 ms、`layer_frame` 0.03 ms、`render_surface` 约 0.8–1 ms。走真实 `AnimationApp` 的播放路径时，每帧 buffer 重建 0、原地重写 2（骨架 uniform 与 editor 的 shape buffer），bind group 数恒为 93。改造前是每帧约 525 ms、每帧重建 213 个 buffer。

M1b 相对 4.3 草案的偏差：`set_key` / `save` 多一个 `&Stage` 参数（授权必须有 stage，而 `CharacterScene` 保持纯数据）；`Evaluation.skeletons` 装全部骨架（render 按 `mesh.skin.skeleton` 取 pose）。

M1a 相对 4.3 草案的偏差与已知限制：

- `ClipDef` 多了 `tracks: Vec<JointTrack>`（每个采样时刻的 TRS 随导入落地），所以 `evaluate(&self, …)` 完全不读 USD；`CharacterScene` 多了 `clip_maps`（骨架 → clip 下标与每关节映射）。
- `Stage` 有 `inner()` / `source()`；`MaterialHint` 只有 `display_color`。
- `to_world` 取默认时间的 `XformCache`：骨架或祖先的 xform 若被动画驱动，本实现不逐帧跟随（本资产是静态的）。
- `bindTransforms` 按骨架空间处理，由 `to_world` 提升到世界。在本资产上可验证：bind 姿态下 `skinning[j] = S · bind[j] · inverse(bind[j]) = S`，正好等于网格的 world 变换，所以这个约定是对的。

## 1. 状态与决策摘要

### 1.1 四个已定决策

**D1 — 拆出独立的 USD importer crate，Rusd 只作参考。**
新 crate 名 `agent-usd`（成员 `crates/agent-usd`），直接基于 `openusd` 读写 USD。`agent-animation` 及以上不再依赖 `rusd-core` / `rusd-scene` / `rusd-ops-runtime`。importer 自己实现所需的那一小部分数学（`Mat4`、四元数、关节层级合成、蒙皮矩阵、权重提取），并修正"S 只乘一次"（见 2.1.1）。
影响面：新增 crate；`agent-animation` 的公开类型全部换成 `agent-usd` 的类型；`agent-animation-render` 的输入类型随之改变；`Cargo.toml` 的 `[workspace.dependencies]` 去掉三条 `rusd-*`。

**D2 — 影响数扩展，不做 top-4 截断。**
importer 保留全部影响，硬上限 `MAX_INFLUENCES = 16`。本资产 Body 网格是 10 个影响，扩到 8 仍会截断，所以上限必须到 16。renderer 按每个网格的影响数选 4 / 8 / 16 三档顶点格式与管线。只有超过 16 才截断（保留最大的 16 个并归一化）并给出诊断。
影响面：顶点格式、pipeline 数量、shader 生成方式、`SkinDef` 数据结构、诊断列表。

**D3 — 不合批。**
材质可能不同，保持每个网格一个 draw pass。每个网格一个材质 uniform（静态），每个骨架一个骨架 uniform（动态）。
影响面：draw pass 数量不变（89 个网格即 89 个 pass），但 buffer 数量、上传频率、bind group 失效频率大幅下降。

**D4 — 资源模型按最根本的改法。**
在 `agent-renderer-core` 的 `Resources` 里区分"身份版本"（version）与"内容修订"（revision）：`insert_buffer` 同时递增两者（后端重建 GPU buffer）；新增 `write_buffer(id, bytes)` 只递增内容修订（后端用 `queue.write_buffer` 原地写，不重建）。bind group 缓存键只用身份版本，所以动态 uniform 的写入不再让 bind group 失效。`WgpuRenderer::update_uniform` 保留为底层入口。这样 `Resources` 始终是 CPU 侧唯一真相，帧循环仍然是"改 `Resources` → `render_surface`"，没有旁路。
影响面：`agent-renderer-core/src/resources.rs`、`agent-renderer-wgpu/src/cache.rs`、`agent-renderer-wgpu/src/renderer.rs`、`agent-renderer-ipc/src/protocol.rs`（`PROTOCOL_VERSION` 4 → 5）。

### 1.2 目标

1. 正确的蒙皮：任意非单位骨架 world 变换下，求值出的关节世界位置与 rest 骨长一致；全部 89 个网格参与渲染。
2. 一次导入、一次上传：USD 只在打开时读一次；静态顶点/索引/权重/材质数据只上传一次。
3. 每帧只做：姿势求值（每骨架一次）+ 每骨架 uniform 写入（`write_buffer`），不分配、不换 buffer、不让 bind group 失效。
4. 失败可观测：单个网格/骨架的问题不拖垮整帧，诊断可见。
5. 依赖方向干净：`agent-usd` 只依赖 `openusd`（+ `openusd-schemas`）+ `glam` + `thiserror`。

### 1.3 不在本范围

- blendShape：不实现，只给诊断（见 2.1.5）。
- 材质/贴图：最初只留材质槽；2026-12-26 的第 2 层已实现 `UsdPreviewSurface` baseColor 贴图（见 6.3、11.5），roughness/metallic/normal/opacity 等其余 PBR 通道仍不在范围。
- 双四元数蒙皮：仍然显式拒绝。
- 编辑器（`agent-editor`）内部的实现：只在 host 接线处接触。
- GPU 侧的 skinning 算法本身：仍然是线性混合蒙皮，只是改为多档影响数与每骨架 uniform。

## 2. 现状与问题

### 2.1 正确性

#### 2.1.1 根因 A：Rusd 上游把骨架的 world 变换逐层重复应用（主因）

位置：
- `C:\resource\Rusd\crates\rusd-ops-runtime\src\skin.rs:168`，函数 `skinning_transforms`。
- `C:\resource\Rusd\crates\rusd-scene\src\skel.rs:453`，函数 `evaluate_skeleton`。

机制：两处都在同一个循环里写

```
world[j] = S · (world[parent] · local[j])
```

其中 `world[parent]` 自身已经含 S，于是 S 被连乘 depth+1 次。每深一层，关节位置就额外漂移 `(S − I) · parentPos`。`skinning_transforms` 又用这份 `world` 去算蒙皮矩阵，所以蒙皮矩阵同样错。

触发条件：骨架或它的祖先 prim 带非单位变换。HumanFemale 的 `/HumanFemale_Group` 带 `xformOp:transform`（约 8° 旋转 + 平移 `(−2.37, 12.14, −1.56)`）。`examples/skin_character.usda` 的 S 是单位阵，所以现有测试全绿——这正是问题被掩盖的原因。

证据（t = 0，单位 cm，骨长）：
- Torso：rest 0.00、t=0 的动画值 0.31 → Rusd 求值 7.91。
- LIndexMid：rest 2.90、t=0 的动画值 2.90 → Rusd 求值 8.92。
把 S 改成只在最后乘一次后独立重算，全部 66 个关节等于各自 t=0 的局部平移长度（容差 1e-3）。

影响：`evaluated.world`（供 editor gizmo 与相机取景）和 `evaluated.transforms`（供蒙皮）都错，角色散架。这不是"可以绕过的渲染瑕疵"，而是数据源头错误，所以 D1 选择不再使用这条求解路径。

顺带一个必须在新实现里锁死的约定：`skinning_transforms` 的文档注释写 `inverse(bind) * jointWorld`，代码算的是 `jointWorld · inverse(bind)`。两者是同一个式子：注释用行向量记法，代码用列向量记法（rusd 的 `Mat4` 是列主序，`multiply(a, b)` 即 `a · b`）。`read_skeleton` 存的 `bind` 是 `bindTransforms` 原值（骨架局部空间的 bind 矩阵，不是其逆），所以列向量记法下 `skinning[j] = jointWorld[j] · inverse(bind[j])`。`agent-usd` 按这个式子实现，并在单测里钉住（见 4.4、10）。

#### 2.1.2 根因 B：影响数 > 4 的网格被静默丢弃

位置：`crates/agent-animation/src/lib.rs`，`Character::direct_skinned_prim` 里的

```rust
if influences == 0 || influences > 4 {
    return None;
}
```

结果：89 个网格丢了 18 个（43,576 / 73,664 个点，59%）。其中包括 Body（10 个影响、32,890 个点）、衬衫（8）、裙子（5）、眉毛（5）、上排牙与上牙龈（6–7）。

`Evaluation.diagnostics` 恒为空，没有任何提示——丢了 59% 的顶点，界面上只有一行"少了些东西"的现象。

所以 D2 不是"性能优化"，而是让主体网格能画出来的前提；上限必须到 16，因为 Body 需要 10、8 档仍然不够。

#### 2.1.3 根因 C：geomBindTransform 读错属性名

位置：同上，`direct_skinned_prim` 里读 `skel:geomBindTransform`。

资产里写的是 `primvars:skel:geomBindTransform`，于是读出来恒为单位阵。鞋子（scale 0.69、z 平移 −1.47）尺寸和位置都不对。注意 `.dev/diagnostics/verify.rs` 已经两个名字都试过（`.or_else`），这是当时的临时验证路径，不是正式代码。

#### 2.1.4 根因 D：`SkinRenderer::update` 全有或全无

位置：`crates/agent-animation-render/src/lib.rs`，`SkinRenderer::update` 先建一个全新的 `Resources`，再 `for` 循环 `build_draw`，任一网格 `?` 返回错误，整帧皮肤不更新（首帧就什么都不画），只打一行 stderr。

后果：一个网格的坏数据可以把 88 个好网格一起挡掉。失败时 `self.resources` / `self.graph` 不会被替换，所以上一帧的结果还在（首帧则什么都不画），但皮肤从此停更，而且错误只出现在 stderr。

#### 2.1.5 次要问题（同批修，或明确留给后续）

1. **法线变换不一致**：shader 用 geom_bind 的逆转置变换 bind 空间法线，CPU 参考实现 `skin_normals` 用 geom_bind 本身；刚性时等价，带缩放时不一致。
2. **`skel:joints` 关节子集未处理**：本资产该属性为空，但 UsdSkel 允许网格只绑定骨架的一个关节子集，此时 `jointIndices` 是子集内的下标，需要重映射到骨架全局下标才能直接索引骨架 uniform。不处理会得到错误矩阵。
3. **blendShape 被忽略且无诊断**：本资产有 342 个 blendShape。
4. **裁剪空间 z 约定不匹配**：wgpu 要求 z ∈ [0, w]，而 `Mat4::perspective_rh` 给的是 [−w, w]；结果是相机 0.1 单位内的几何被裁掉、深度精度减半。editor 的 `ViewCamera::from_view` 只用投影矩阵第 0/1/3 行，所以在 host 里把 z 重映射成 wgpu 约定是安全的（列入 M5）。
5. **资产没有 normals 值**：只声明了 `normal3f[]` 却没有值，回退到计算法线——这个行为是正确的，新 importer 要保持（并给一条诊断说明"法线是算出来的"）。

### 2.2 性能

每帧实测（HumanFemale，960×720）：

| 阶段 | 耗时 |
|---|---|
| `character.evaluate()` | 418 ms |
| `skin.update()` | 77 ms |
| `render_surface()` | 23–33 ms（不重建任何 buffer 时约 10 ms） |
| `refresh_editor()` | 2.3 ms |
| `merge_skin_resources()` | 0.9 ms |
| `editor.layer_frame()` | 0.7 ms |
| 合计 | 约 525 ms，约 1.9 fps |

原因分解：

1. **`evaluate()` 每帧重读全部静态数据**：stage 遍历 63 ms + `animation::skeleton_poses` 68 ms + 71 次骨架求值（每次 1.36 ms）+ 权重与拓扑的读取和克隆（仅 Body 就是 328,900 × (i32 + f64)）。这些数据在打开文件后一秒都没变过。
2. **`skin.update()` 每帧从 USD 重读拓扑**：重展开权重、重打包 30,088 个顶点和 213 个 buffer（共 4.74 MB，其中 71 个 33,024 字节的 uniform）、重建并校验 graph。
3. **host 每帧把 skin 的 `Resources` 全量 clone 进自己的 `Resources`**：`merge_skin_resources` 用 `insert_buffer` / `insert_texture` / `insert_pipeline` 逐个拷，版本号每帧全部 +1（实测 3 帧涨 640）。后端因此每帧销毁重建 213 个 GPU buffer、71 个 bind group 和深度纹理；`render_surface` 的 24 ms 里约 14 ms 是重建。
4. **没有脏跟踪**：`runner.rs` 的 `about_to_wait` 无条件 `request_redraw`；播放按"每渲染帧 +1/24 s"推进（`prepare_frame` 里 `set_time(time + 1.0 / FPS)`），帧率低时变成慢动作。

结论：当前的 1.9 fps 主要是"每帧重新导入资产"造成的，不是 GPU 或蒙皮数学的开销。M1–M3 的目标就是把 1、2、3 三项从每帧里删掉。

## 3. 目标架构

### 3.1 crate 划分与依赖方向

```
agent-usd                    openusd, openusd-schemas, glam, thiserror
   ↑
agent-animation              agent-editor, agent-usd, glam
   ↑
agent-animation-render       agent-renderer-core, agent-animation, glam
   ↑
agent-animation-host         + agent-renderer, agent-editor-host, winit, wgpu, pollster
```

规则：

- 只有 `agent-usd` 知道 USD 的 API 形状（`openusd::usd::Stage`、`openusd::sdf::Value`、属性名、`SkelBindingAPI`）。
- `agent-animation` 只持有导入结果 + 缓存 + 每帧求值，不认识 `openusd`。
- `agent-animation-render` 只认识 `agent-animation` 的求值结果和 `agent-renderer-core` 的图/资源模型。
- host 只做接线、相机、输入、播放、诊断展示。
- 任何 `rusd-*` 依赖在上三层都不可见（D1）。

`!Send` 约束保留：`openusd::usd::Stage` 是 `Rc` 支撑的，所以 `agent-usd::Stage` 也是 `!Send`，host 保持单线程（`runner.rs` 的设计不动）。

### 3.2 数据流

```
打开文件
  └─ agent_usd::Stage::open
       └─ CharacterScene::import(&stage)        ← 一次
            ├─ skeletons: Vec<SkeletonDef>      关节名、父表、bind、rest_local、to_world
            ├─ clips:     Vec<ClipDef>          关节名 + sample_times
            ├─ meshes:    Vec<MeshDef>          点、法线、索引、SkinDef、材质槽
            └─ diagnostics: Vec<Diagnostic>

首帧 / 尺寸变化 / 网格集合变化
  └─ SkinRenderer::sync(&topology, size, &mut resources)
       ├─ 静态：每网格顶点/索引 buffer、材质 uniform        insert_buffer（version 递增）
       ├─ 动态：每骨架 uniform（按最大关节数分配一次）        insert_buffer（version 递增）
       └─ 重建 graph（pass 列表与尺寸相关）

每帧
  ├─ agent_usd::CharacterScene::evaluate(skeleton, time)   ← 每骨架一次，O(关节数)
  ├─ Character::refresh_editor(&mut editor)                ← 只在播放/求值结果变化时
  └─ SkinRenderer::update_pose(&evaluation, view_projection, &mut resources)
       └─ 每骨架一次 write_buffer                           revision 递增，不重建

render_surface
  └─ sync_resources：只有 version 变了的才重建；其余只 write_buffer
```

对照现状：`evaluate()` 的 418 ms 会降到"关节数 × 骨架数"的规模；`skin.update()` 的 77 ms 基本消失（只剩每骨架 uniform 打包）；`merge_skin_resources` 的全量 clone 消失（skin 直接写 host 的 `Resources`，或用同一份 `Resources`）。

### 3.3 关键不变量

1. **静态资源版本冻结**：一帧里没有任何 `insert_buffer` 被调用（除非显式结构变化）。可以断言：连续帧之间 `resources.buffers()` 的 `version` 集合不变。
2. **每帧只写每骨架 uniform**：一次 `update_pose` 最多写 `骨架数` 次 `write_buffer`，长度等于分配时的大小（D4 规定 `write_buffer` 长度必须一致）。
3. **USD 只读一次**：`import` 之后不再触碰 `Stage` 做批量读取；`evaluate` 只用内存里的 `SkeletonDef` / `ClipDef`。（唯一的例外是写 key 与 save，那本身就要求 `&mut Stage`，见 4.5。）
4. **不合批**：一个网格一个 draw pass（D3）。
5. **失败隔离**：单个网格构建失败 = 该网格缺席 + 一条诊断，其余照画；单个骨架求值失败 = 该骨架的诊断 + 依赖它的网格跳过。
6. **单一真相**：`Resources` 是 CPU 侧唯一真相，GPU 侧只是它的投影；没有第三条路径直接改 GPU buffer 而不经由 `Resources`。

## 4. `agent-usd`：USD importer crate

### 4.1 职责边界

做：

- 打开/保存 USD stage。
- 枚举 `Skeleton`、`SkelAnimation`（clip）、带 skinning 的 `Mesh`。
- 读关节层级（`joints`、`skeleton` / `skel:skeleton`）、bind 变换、rest 变换、骨架自身及其祖先的 world 变换。
- 读 clip 的采样时刻与每个关节的 TRS。
- 读网格 `points` / `normals`（可缺）/ `faceVertexCounts` / `faceVertexIndices`，三角化。
- 读皮肤绑定：`primvars:skel:jointIndices` / `primvars:skel:jointWeights`（含 `elementSize`、`interpolation`）、`primvars:skel:geomBindTransform`、`primvars:skel:skinningMethod`、`skel:joints` 子集。
- 每帧求值：关节层级合成、蒙皮矩阵。
- 作者：写关节 key 到 clip 所在 layer，保存 layer。

不做（明确划出，避免范围膨胀）：

- 不做渲染规划、不碰 `agent-renderer` 类型。
- 不做 blendShape 求解（只诊断）。
- 不解码贴图像素：只把 `UsdPreviewSurface` 的 baseColor/diffuseColor factor 与 `UsdUVTexture` 引用（file、st primvar、scale/bias、wrap、colorSpace）和 `primvars:st` 写进 `MaterialHint` / `MeshDef.uvs`，图像读取在 renderer 的 `sync`。
- 不做相机、编辑交互、编辑器 point 映射（那是 `agent-animation` 的活）。
- 不实现双四元数蒙皮。
- 不做异步/多线程加载（`Stage` 是 `!Send`）。

### 4.2 从 Rusd 里只取什么、丢什么

取（作为参考实现读，不复制依赖）：

- `evaluate_skeleton` 的调用顺序（读骨架 → 找 animation source → 求 local → 合成 world → 算 skinning）。
- `select_clip_layer` / `set_key` 的 layer 选择与 timeSamples 写法（思路，不是代码）。
- `world_xform_of` 的语义（局部到世界，含祖先链）。
- 属性名与 `elementSize` / `interpolation` 的解读方式。

丢：

- `rusd_ops_runtime::skin` 的 `skinning_transforms`：S 重复应用（D1、2.1.1）。
- 整个 `rusd_scene::skel` 的 `SkinnedPrim { binding, transforms }` 形状：它把"一帧的蒙皮矩阵"和"静态绑定"塞在一个结构里，正是每帧重读的根源。
- `rusd_core::Diagnostic` 的类型：换成 `agent-usd::Diagnostic`，只依赖 `thiserror`。
- 对 `Rusd` 仓库的 path 依赖。

### 4.3 公开类型与 API 草案

以下均为**草案**。

```rust
// 草案
pub struct Stage { /* 包 openusd::usd::Stage；Rc 支撑，!Send */ }

pub struct SkeletonDef {
    pub path: String,
    pub joints: Vec<String>,
    pub parents: Vec<i32>,
    pub bind: Vec<Mat4>,        // 骨架局部空间
    pub rest_local: Vec<Mat4>,
    pub to_world: Mat4,         // 骨架的 world 变换，只在最后乘一次
    pub clip: Option<String>,
}

pub struct ClipDef {
    pub path: String,
    pub joints: Vec<String>,
    pub sample_times: Vec<f64>,
}

pub struct MeshDef {
    pub path: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Option<Vec<[f32; 3]>>,   // None 表示资产没写，由渲染侧或导入侧计算
    pub indices: Vec<u32>,
    pub skin: SkinDef,
    pub material: Option<MaterialHint>,
}

pub struct SkinDef {
    pub skeleton: usize,        // SkeletonDef 下标
    pub geom_bind: Mat4,
    pub interpolation: Interpolation,     // Constant | Vertex
    pub influences: u8,         // 实际保留的影响数，≤ MAX_INFLUENCES
    pub joint_indices: Vec<u16>,          // 已重映射到骨架全局下标
    pub joint_weights: Vec<f32>,          // 已归一化
    pub method: SkinningMethod,
    pub truncated: Option<Truncation>,    // 超过 MAX_INFLUENCES 时记录丢弃的最大权重
}

pub struct JointPose {
    pub translation: [f64; 3],
    pub rotation: [f64; 4],     // wxyz
    pub scale: [f64; 3],
}

pub struct SkeletonPose {
    pub world: Vec<Mat4>,       // 关节世界矩阵（含骨架 to_world，只乘一次）
    pub skinning: Vec<Mat4>,    // jointWorld · inverse(bind)
    pub local: Vec<JointPose>,
}

pub struct CharacterScene {
    pub skeletons: Vec<SkeletonDef>,
    pub clips: Vec<ClipDef>,
    pub meshes: Vec<MeshDef>,
    pub diagnostics: Vec<Diagnostic>,
}

impl CharacterScene {
    pub fn import(stage: &Stage) -> Result<Self, ImportError>;                 // 一次
    pub fn evaluate(&self, skeleton: usize, time: f64) -> SkeletonPose;        // 每帧，每个骨架一次
    pub fn set_key(&mut self, skeleton: usize, time: f64,
                   updates: &BTreeMap<String, JointPose>) -> Result<LayerId, ImportError>;
    pub fn save(&mut self) -> Result<(), ImportError>;
}
```

配套草案：

```rust
// 草案
pub const MAX_INFLUENCES: u8 = 16;

pub struct Truncation { pub original: u8, pub dropped_max_weight: f32 }

pub struct MaterialHint { /* 草案：留槽，默认值沿用现状 */ }

pub enum Diagnostic {
    MeshSkipped { path: String, reason: String },
    InfluenceTruncated { path: String, original: u8, kept: u8, dropped_max_weight: f32 },
    NormalsComputed { path: String },
    BlendShapesIgnored { path: String, count: usize },
    JointSubsetRemapped { mesh: String, subset: usize },
    SkeletonEvalFailed { path: String, reason: String },
}
```

`MaterialHint` 有 `display_color: Option<[f32; 3]>`（`primvars:displayColor` 的第一个颜色）、`base_color_factor: Option<[f32; 3]>`（`UsdPreviewSurface` 的常量 `diffuseColor`/`baseColor`）和 `base_color_texture: Option<MaterialTexture>`（`UsdUVTexture` 的 file/path、UV primvar、scale/bias、wrapS/T、sRGB）。`MeshDef.uvs` 是逐点的 `primvars:st`（faceVarying 时共享点取第一个角的值）。多材质网格按 `GeomSubset` 的面分组拆成多个渲染子 mesh，各自只带被其使用的点、skin 行和 blend shape offsets。

### 4.4 关键实现点

1. **S 只乘一次**（修 2.1.1）。合成只算局部链，最后一次性左乘：

   ```
   world[j] = S · chain[j]，chain[j] = parent == -1 ? local[j] : chain[parent] · local[j]
   skinning[j] = world[j] · inverse(bind[j])
   ```

   回归测试必须能在旧实现下失败、在新实现下通过：t = 0 时每个关节与其父关节的距离等于该关节 t=0 的局部平移长度（Torso 0.3056、LIndexMid 2.8972 这类具体值；Torso 的 rest 是 0）。

2. **geomBindTransform 两个属性名都读**：先 `primvars:skel:geomBindTransform`，没有则 `skel:geomBindTransform`，都没有才用单位阵（并给诊断，因为单位阵通常是错的）。修 2.1.3。

3. **`skel:joints` 子集重映射**：若网格声明了关节子集，`jointIndices` 是子集内下标；导入时按 `subset[local_index] → 骨架全局下标` 重映射，重映射后 `joint_indices` 永远是骨架全局下标。子集里出现未知关节 = 该网格跳过 + 诊断。修 2.1.5-2。

4. **影响数硬上限 16，不 top-4**（D2）：读 `elementSize`；`influences ≤ 16` 原样保留（只做归一化）；`> 16` 时按权重降序保留 16 个，再归一化，并记 `Truncation { original, dropped_max_weight }` → 诊断。权重出现负值/非有限值 = 该网格跳过 + 诊断。

5. **无 normals 时计算**：`normals` 缺失或长度与点数不符时，用三角面法线累加再归一化，输出 `Some(..)`，同时给 `NormalsComputed` 诊断。保留现状行为的正确部分（2.1.5-5）。

6. **三角化**：`faceVertexCounts` 不是全 3 时按扇形三角化（凸面网格的 USD 惯例）。退化面跳过并计数。

7. **诊断不吞**：任何 `return None` / `continue` 都要变成一条 `Diagnostic`。这是修 2.1.2 与 2.1.4 的一半——问题可以存在，但必须可见。

8. **关节数上限**：`MAX_JOINTS = 256`（现 renderer 的 uniform 常量）。超出时该骨架对应网格跳过 + 诊断，而不是整帧失败。

### 4.5 写 key 与 save

参考 `rusd_scene::animation` 的思路（`select_clip_layer`、`set_key`），但只用 `openusd` 实现：

1. `select_clip_layer(stage, clip)`：找到 clip prim 所在的 layer（编辑目标），返回 `LayerId` 之类的句柄。
2. `set_key(stage, clip, time, updates)`：对每个关节，在 clip 的 TRS 属性（`translations` / `rotations` / `scales`）上写 `timeSamples[time]`。保持未编辑的分量（例如只改旋转时不动 scale）。
3. 记录脏 layer 集合。
4. `save()`：对每个脏 layer 调 `layer.save()`。

注意事项：

- 编辑目标必须显式设置（edit target 指向 clip 所在 layer），否则 USD 会把 opinion 写到 root layer。
- `timeSamples` 的时间对齐要按 clip 的 `sample_times`；不落在采样时刻时，先插入采样再写值（或者写最近的采样时刻，行为要定死并在测试里固定）。
- 这一块是 M1 里风险最高的部分（见 11），必须 round-trip 测试：写 key → save → 关文件 → 重开 → `evaluate` 得到写进去的值。

### 4.6 依赖与待验证

草案依赖：`openusd`、`openusd-schemas`、`glam`、`thiserror`。

待验证（也见 11）：

- `openusd` 现在通过 `[patch.crates-io]` 指向 `../Rusd/vendor/openusd`。要确认它与 crates.io 的 `openusd 0.8` 是否一致；一致就去掉 patch，彻底断开对 Rusd 仓库的路径依赖。
- `openusd-schemas`（`SkelAnimQuery`）与 patched `openusd` 的兼容性：M1a 已验证可编译并跑通。

## 5. `agent-animation`：缓存与每帧求值

改完之后的职责变薄：

- 持有 `agent_usd::CharacterScene` + `Stage`。
- 持有"当前选中的 clip / skeleton / time"。
- 缓存：`editor_tree()` 的来源数据（每关节 world 位置、R3/SO3 上下文所需的父关节 isometry 与 bind 旋转）、上次求值的 `SkeletonPose`。
- 每帧：`evaluate` → 得到一个 `Evaluation`（骨架 pose + 网格列表引用），**不含 USD 读取**。

关键改动：

1. `Character::evaluate()` 不再遍历 stage、不再调 `animation::skeleton_poses`、不再为每个网格求一次骨架。改为对每个选中的骨架调一次 `scene.evaluate(skeleton_index, time)`，网格列表直接引用导入结果（`&[MeshDef]` 或构造一次后缓存的轻量视图）。
2. `Evaluation` 的结构按"静态 / 动态"拆开：静态部分（网格拓扑、SkinDef、材质槽）只在导入时产生一次；`Evaluation` 只装每帧会变的（`SkeletonPose` 列表 + 时间 + 诊断）。
3. `refresh_editor` 保留现有语义（复用 `controller_indices` / `restore_controller_indices`），但只在"求值结果变化"时调用（播放、拖动提交后、选骨架变化），不再每帧。
4. `commit_editor` 保留现有语义，改为调 `scene.set_key(...)`；`save` 改为调 `scene.save()`。
5. `AnimationError` 里去掉 `rusd_core::Diagnostic` 相关分支，换成 `agent_usd::ImportError` 的 `#[from]`。

`SCHEMA_ID`、point 结构（关节的 point id = 关节下标 + 1）、R3/SO3 控制器上下文这些对外契约不变，`agent-editor` 侧无感。

## 6. `agent-animation-render`：静态/动态分离

### 6.1 资源表

| 资源 | 静态/动态 | 何时写 | 写入方式 |
|---|---|---|---|
| 每网格顶点 buffer（position/normal/joints/weights） | 静态 | `sync` | `insert_buffer` |
| 每网格索引 buffer | 静态 | `sync` | `insert_buffer` |
| 每网格材质 uniform（`geom_bind`、`geom_normal`、`base_color`、`morph`、`tex_scale`、`tex_bias`、`tex_wrap`，208 字节） | 静态 | `sync` | `insert_buffer` |
| 每张唯一 baseColor 贴图（RGBA8，解码后按 u32 打包成 storage buffer；相同路径在 `sync` 内复用） | 静态 | `sync` | `insert_buffer` |
| 每网格 blend shape storage（entries / per-vertex ranges+positions / incident triangles） | 静态 | `sync` | `insert_buffer`（`BufferUsage::STORAGE`） |
| 每骨架 uniform（`view_proj`、`key`、`eye`、`skins[256]`，96 + 256 × 128 = 32,864 字节） | 动态 | `sync` 分配一次；`update_pose` 每帧 | 首次 `insert_buffer`，之后 `write_buffer` |
| 每骨架 blend shape weights storage（clip 的 channels 个 f32） | 动态 | `sync` 分配一次；权重变化时 `update_pose` | 首次 `insert_buffer`，之后 `write_buffer` |
| 深度纹理 | 静态（随尺寸） | 尺寸变化时 | `insert_texture` |
| pipeline（3 档影响数 × 可能的多档 blend） | 静态 | 构造时 | `insert_pipeline` |
| graph | 结构变化时重建 | `sync` | 直接替换 |

一个网格一个 draw pass（D3）。pass 的 `bind_groups` 里：`binding 0` = 该骨架 uniform（动态），`binding 1` = 该网格材质 uniform（静态）。这样骨架 uniform 的一份写入服务于该骨架下所有网格。

实现选择：`view_proj` 放在骨架 uniform 里，所以相机变化也只写每骨架一次；材质 uniform 因此是纯静态的，`sync` 之后不再写。

### 6.2 顶点格式与 4/8/16 三档管线

每顶点布局：position f32x3、normal f32x3、uv f32x2、joints f32x4 × k、weights f32x4 × k（k = 1 / 2 / 4）。

| 影响数 | k | 每顶点字节 |
|---|---|---|
| 4 | 1 | 64 |
| 8 | 2 | 96 |
| 16 | 4 | 160 |

location 分配：position 0、normal 1、uv 2、joints 3..3+k、weights 3+k..3+2k；16 档共 11 个 location。wgpu 30 的 `Limits::default()` 是 `max_vertex_attributes = 16`、`max_vertex_buffers = 8`、`max_bind_groups = 4`，都够用。

三档各一个 `PipelineId`，shader 由同一模板替换 `const INFLUENCES` 生成（避免三份手写 WGSL 漂移）。选档规则：按该网格 `SkinDef.influences` 向上取档（≤4 → 4 档，≤8 → 8 档，其余 16 档）。

现状是单档：`VERTEX_STRIDE = 14 * 4`（56 字节），shader 里 `array<i32, 4>` 与 `for (var slot = 0u; slot < 4u; ...)` 硬编码 4，超 4 直接报 `TooManyInfluences` 并整帧失败。

### 6.3 每个网格一个 draw pass；材质 uniform 每网格一个；骨架 uniform 每骨架一个

三件事同时满足才拿到收益：

1. 材质 uniform 每网格一个（静态）→ `geom_bind` / `geom_normal` / `base_color` 不进骨架 uniform，写入量按骨架而不是按网格。
2. 骨架 uniform 每骨架一个（动态）→ 71 个 33,024 字节 uniform 变成"每骨架一个 32,864 字节"，每帧写入次数从 71 降到骨架数。
3. 不合批 → 89 个 pass 的 draw 调用数不变，但每帧不再重建任何 buffer / bind group / 纹理。

材质：有可读 baseColor 贴图时，片元着色器用 storage buffer 里的 RGBA8 像素（双线性、wrap、sRGB 解码、scale/bias）采样并乘 `baseColorFactor`（无显式 factor 时乘白）；没有贴图（无材质、无 UV、文件缺失/解码失败）时退回 `base_color`：先取 `base_color_factor`，再取 `display_color`，最后是常量 `[0.68, 0.5, 1.0]`。缺失贴图在 `sync` 的诊断里报告。骨架 uniform 的 `key` / `eye` 两个 `vec4` 是光照里唯一逐帧变化的部分，见 6.6。

### 6.4 API 草案

```rust
// 草案
impl SkinRenderer {
    /// 结构变化时（首帧、尺寸变化、网格集合变化）：上传静态 buffer、写入初始 uniform、重建 graph
    pub fn sync(&mut self, topology: &SkinTopology, size: (u32, u32),
                resources: &mut Resources) -> Result<SyncReport, SkinRenderError>;

    /// 每帧：只把每个骨架的 uniform 写进 Resources（write_buffer），不分配、不换 buffer
    pub fn update_pose(&mut self, evaluation: &Evaluation, view_projection: Mat4,
                       resources: &mut Resources) -> Result<(), SkinRenderError>;

    pub fn graph(&self) -> &Graph;
    pub fn diagnostics(&self) -> &[String];
}
```

要点：

- `sync` 接收 `&mut Resources`（host 的同一份），不再自己持有一整套再让 host clone（去掉 `merge_skin_resources`）。
- `update_pose` 只调 `resources.write_buffer(skeleton_uniform, &bytes)`；`view_projection` 在骨架 uniform 里，所以相机变化也只写每骨架一次。
- `SyncReport` 草案：`{ meshes_uploaded: usize, meshes_skipped: usize, skeletons: usize, diagnostics: Vec<String> }`。
- `SkinTopology` 草案：`agent-animation` 侧的静态视图（网格 `SkinDef` + 顶点数据 + 骨架关节数 + 影响数分档），由 `CharacterScene` 一次构造。

### 6.5 错误隔离与诊断

- `sync` 里每个网格独立 `Result`：失败记录 `meshes_skipped` + 诊断，继续下一个网格。首帧不再"什么都不画"（修 2.1.4）。
- 影响数超 16（importer 已截断）不在这里处理，只透传诊断。
- 权重数量与顶点数不匹配、关节下标越界、`geom_bind` 奇异：该网格跳过 + 诊断。
- 骨架 uniform 打包失败（`skinning.len() != joints.len()`、关节数 > 256）：该骨架跳过，其下网格一起跳过 + 一条诊断。
- 诊断同时进 `diagnostics()` 与 stderr（走 host 的 `report`），并考虑在 host 的 HUD 上显示条数（M4）。

### 6.6 光照：跟随相机的三点光

旧版只有一个固定在世界空间的主光 `[0.4, 0.7, 1.0]`、环境项 `0.35`、漫反射系数 `0.82`，即 `color = base * (0.35 + 0.82 * max(N·L, 0))`。三个后果——画面暗、暗面平、光不跟相机——都是同一个原因：环境项是常数（暗面被压成一个值），而主光是世界的（绕到背面就只剩那点常数）。

现在的模型：

- **主光跟着相机**。方向不是世界的，而是相机坐标系里的 `KEY_IN_VIEW = (-0.42, 0.55, 0.72)`：左上、略在眼后（经典的三分之四主光）。绕轨时它跟着转，任何 yaw 下脸都是同一个受光关系；正在眼位上会变成headlight，把表面压平，所以留了偏移。
- **相机从 clip 矩阵里恢复**。`update_pose` 拿到的只有 `view_projection`，而光必须跟相机，所以相机就从矩阵里算出来：`inverse(projection · view) = inverse(view) · inverse(projection)`，其前两列是相机的 right / up 乘上投影的两个缩放，归一化就得到世界旋转；右手基下 `right × up` 是看向来的一侧，视线方向取反。这样 host 不需要额外传相机，也就不可能忘了在相机动时挪灯。矩阵奇异或退化时回退到看向 `-Z` 的单位相机。
- **暗面靠半球环境项出层次**。`mix(GROUND, SKY, N.z * 0.5 + 0.5)`：朝上的面吃天空色，朝下的面吃地面色。暗面因此是梯度而不是一个常数。
- **相机侧补光 + 边缘光**。`FILL * max(N·V, 0)` 保证"相机能看见的面总有点光"，背面不再读成剪影；`RIM * pow(1 - N·V, 3)` 给轮廓一条掠射亮边。
- **主光项用 wrap 软化**：`max((N·L + 0.35) / 1.35, 0)`，明暗交界是渐变，不会拉出一条硬边。
- **收尾是曝光 + 软肩**：`1 - exp(-c * 1.5)`，中间调被抬起、高光滚降而不截断；sRGB 编码交给 target（`Rgba8UnormSrgb`），所以窗口必须也是 sRGB 格式，见 8.2。

只有 `key`、`eye` 两个 `vec4` 逐帧变化（方向 + 强度），其余全是 fragment shader 里的常量，和用它们的算式写在一起。

实测（`cargo run -p agent-animation-host --example orbit_check`，同一个 t = 0 姿势、8 个 yaw、400×560，输出 `.dev/orbit_*.png`）：角色像素平均亮度 78–102 → 120–137（+45%），绕一整圈的变化幅度从 24 降到 17；暗半区亮度的标准差（"暗面平不平"）从 21–42 变成 44–52，背面那几个角度原来塌到 21–23，现在和其它角度一样。旧版最暗的是 yaw 180°（平均 78.4、中位 75），正是"转过背面就一片黑"的那个位置。对照图：`.dev/lighting_before_after.png`。

## 7. `agent-renderer`：资源模型修改

### 7.1 现状为什么不够

`agent-renderer-core/src/resources.rs`：

- `BufferResource { bytes, usage, version }`，`Resources::insert_buffer` 只递增 `next_buffer_version`。**没有"内容变了但身份没变"的表达**。
- `agent-renderer-wgpu/src/cache.rs` 的 `sync_buffers` 按 `version` 判断：变了就 `create_buffer`（新建 `wgpu::Buffer` 并 `write_buffer` 初始内容），旧 buffer 被 drop。
- `agent-renderer-wgpu/src/renderer.rs:587` 的 `BindGroupKey { pipeline, generation, index, entries }`，`entries` 是 `UniformKey { binding, buffer, version, offset, size }`：**buffer version 一变，bind group 就失效重建**。
- `WgpuRenderer::update_uniform`（`renderer.rs:229`）直接 `queue.write_buffer`：GPU 变了、`Resources` 里的 `bytes` 没变，**CPU 镜像失真**——之后这个 buffer 若因任何原因被重建（该 id 曾从 `Resources` 里消失、换了 renderer、版本被别的调用改过），写回的是旧字节。这是"旁路"，D4 明确要消除它作为帧循环手段。

实测后果（2.2-3）：host 每帧全量 clone 导致版本全变 → 每帧重建 213 个 buffer、71 个 bind group、深度纹理；`render_surface` 的 24 ms 里约 14 ms 是重建。

### 7.2 改动

#### (a) `agent-renderer-core/src/resources.rs`

```rust
// 草案
pub struct BufferResource {
    pub bytes: Vec<u8>,
    pub usage: BufferUsage,
    pub version: u64,    // 身份版本：变化 = GPU buffer 必须重建
    pub revision: u64,   // 内容修订：变化 = 只需原地重写内容
}

impl Resources {
    pub fn insert_buffer(&mut self, id: BufferId, bytes: Vec<u8>, usage: BufferUsage) -> u64;
    // version 与 revision 都 +1；返回 version（保持现有签名语义）

    pub fn write_buffer(&mut self, id: BufferId, bytes: &[u8]) -> Result<u64, RenderError>;
    // 只 revision +1；长度必须与现有 buffer 一致（不一致返回 RenderError）
}
```

`Resources` 需要新增 `next_buffer_revision: u64` 计数（与现有 `next_buffer_version` 并存）。`buffer()` 访问器不变。

语义定死：

- 长度变化 = 结构变化 = 必须走 `insert_buffer`（`write_buffer` 明确拒绝）。
- `write_buffer` 只对已存在的 id 有效；不存在返回 `RenderError::MissingResource { kind: "buffer", id }`。
- 序列化：`revision` 跟随 `BufferResource` 一起走 postcard（见 (c)）。

#### (b) `agent-renderer-wgpu/src/cache.rs` 与 `renderer.rs`

```rust
// 草案
pub struct CachedBuffer {
    pub version: u64,
    pub revision: u64,
    pub buffer: wgpu::Buffer,
}
```

`sync_buffers` 的判断改成两段：

```
version 变了            → create_buffer（重建），插入缓存，revision 记下
version 未变、revision 变了 → queue.write_buffer(&cached.buffer, 0, &resource.bytes)，更新缓存的 revision
两者都没变              → 什么都不做
```

`RenderError` 里新增一个"内容长度与既有 buffer 不符"的变体（或用现有 `IncompatibleResource { kind, id }`）。

bind group 键只用身份版本：`UniformKey` 里的 `version` 字段语义明确为 `BufferResource::version`，`revision` 不进键。因为 `revision` 变化时 `wgpu::Buffer` 句柄不变，bind group 里的绑定依然有效。

`WgpuRenderer::update_uniform` **保留**，文档改成"底层入口：跳过 `Resources` 直接写 GPU，调用方负责保持 CPU 镜像一致；帧循环请用 `Resources::write_buffer`"。`agent-animation-render` 不再调用它。

#### (c) `agent-renderer-ipc/src/protocol.rs`

`BufferResource` 多一个字段，`Command::SetState { graph, resources }` 的 postcard 线格式随之变化（postcard 是紧凑位置编码，加字段即不兼容）。所以 `PROTOCOL_VERSION` 4 → 5，`Response::Hello { protocol }` 的协商逻辑按既有方式拒绝旧客户端。

同时考虑（M0 可选）：是否给 `Command` 增加一个 `WriteBuffer { buffer, bytes }`，让 IPC 客户端也能享受"原地写"。若加，同样在 5 里。

### 7.3 兼容性与测试

- core：`insert_buffer` 递增 version 与 revision 各一次；`write_buffer` 只递增 revision、返回新 revision；长度不符返回错误；对不存在的 id 返回 `MissingResource`。
- wgpu：同一 id 连续两次 `write_buffer` 后，`sync_resources` **不重建** `wgpu::Buffer`（用一个能观察到重建次数的测试钩子，或在缓存里比较句柄地址/自增计数器）。
- bind group：`write_buffer` 之后同一 graph 仍复用原 bind group（缓存命中）。
- 现有 `mount_applies_only_changed_revisions` 这类测试必须继续通过（`agent-editor` 的 `LayerMount` 依赖 `insert_buffer` 的版本语义不变）。
- IPC：版本号对不上时客户端拿到明确错误，而不是解码失败。

## 8. `agent-animation-host`：脏标志与帧调度

现状（`app.rs` + `runner.rs`）：

- `runner.rs::about_to_wait` 无条件 `request_redraw`：空闲时也满速重绘（每帧 525 ms 的账单）。
- `prepare_frame` 里 `if self.playing { set_time(time + 1.0 / FPS) }`：按渲染帧推进时间，帧率低即慢动作。
- `prepare_frame` 每帧无条件 `skin.update` + `refresh_editor`（后者只在播放时）+ `merge_skin_resources`。

改造：

1. **脏标志**（草案）：

   ```rust
   // 草案
   struct Dirty {
       pose: bool,      // 时间变了 / 拖动提交了 / 换了 clip 或骨架 → 需要 evaluate + update_pose
       editor: bool,    // 求值结果变了 → 需要 refresh_editor
       structure: bool, // 首帧 / 尺寸变了 / 网格集合变了 → 需要 sync
       camera: bool,    // 相机变了 → 只改 view_proj（write_buffer）
   }
   ```

   `about_to_wait` 只有在 `dirty.any()` 或播放中才 `request_redraw`。全部为假时窗口空闲、0 GPU 工作。

2. **墙钟播放**：用 `Instant` 记录播放起点与起点时间，每帧 `time = start_time + (now - start_instant)`；暂停/拖动时重置基准。帧率不再影响动画速度。

3. **顶点/索引只上传一次**：`sync` 只在 `structure` 时调用；尺寸变化时只重建深度纹理与 graph（顶点数据不动）。

4. **去掉 `merge_skin_resources`**：`SkinRenderer::sync` / `update_pose` 直接写 host 的 `Resources`（6.4）。

5. **诊断展示**：`sync` 的 `SyncReport` 与 `diagnostics()` 在启动时打一遍，之后有新诊断才打；smoke 模式下把 `meshes_uploaded` / `meshes_skipped` 打进 summary（现有 smoke 输出已有 `skinned meshes` / `editor groups` 两个数字）。

6. `Esc` / 关闭 / `Ctrl+S` / `Tab` 的语义保持不变；`Ctrl+S` 后清脏标记。`Space` 变成"按住即 scrub"：点按（按下后不拖就松开）仍是播放/暂停；按住时指针变成时间拖拽——竖直拖动按 `0.25` 个时间码/像素改时间，夹在播放区间内，拖动期间暂停播放，且不触发相机或控制器手势（`on_space_key` / `scrub_time`）。

### 8.1 相机手势（两个不变量）

host 自己拥有 `Camera`，`agent-editor` 只管控制器，所以相机手势的三条不变量写在 host 里：

1. **滚轮加减距离的指数**：`Camera` 存的是距离的对数（`log_distance`），滚轮直接加减指数，实际距离由 `exp(指数)` 在用时算出来（`Camera::distance()`，渲染的 `eye` / `view_proj` 都用它）。一格滚轮给指数加减 `0.12`，即约 11%；因为存在指数上，同一个手势在远近占的比例一致（否则近处一格太猛、远处一格近乎不动），并且往外一格再加回一格能精确抵消。夹逼也只夹指数（`MIN_LOG_DISTANCE` = −3 → 近平面 0.05 m；`MAX_LOG_DISTANCE` = 7.6 → 约 2 km），`frame_skeleton` 的取景距离先取对数再夹进同一区间 —— 之前用固定单位步进 + `clamp(1.5, 30)`，大模型的取景距离本来就超过 30，第一格就把相机跳到 30 并再也拉不回去（“卡住”）。
2. **轨道手势归 host 所有**：`AnimationApp::orbit` 只由副键的按下/松开改写，每次输入后再把它同步给 `Interaction::orbiting`。副键按下时结束任何进行中的拖动（一次只有一个手势拥有指针），主键按下时取消轨道（否则一个丢失的松开事件会让相机在之后每次拖控制器时一起转）；`FocusLost` 同时清掉手势与 `last_cursor`。
3. **平移按目标处的像素尺度**：中键拖动走 `Camera::pan`，只改 `target`，沿相机自己的屏幕平面（`Camera::screen_axes`：`right` 不随俯仰倾斜，`up = cross(right, forward)`）。位移按目标深度的 `world_per_pixel` 折算，并且方向与拖动相反 —— 模型跟着光标走，目标平面上的点一像素拖动正好走一像素画面（测试 `a_pan_keeps_the_picture_under_the_cursor_under_it` 用投影逐像素验收）；`yaw` / `pitch` / `log_distance` 一点不动，所以平移前后轨道绕的还是同一个取景，缩放也还是同一个距离。`AnimationApp::pan` 与 `orbit` 同一套所有权规则：中键按下时取消轨道并结束拖动，副键按下时取消平移，主键按下时两者都取消，`FocusLost` 一起清；同步给 `Interaction::orbiting` 的是 `orbit || pan`，所以相机移动期间 editor 一律不拾取、不拖动。

三个手势各自只置自己的脏标志：轨道/缩放/平移到 `camera`，拖动置 `pose` + `editor`（即本节第 1 条的脏标志表），所以动相机永远不会重传蒙皮。

### 8.2 窗口必须是 sRGB 格式

shader 写的是线性颜色，sRGB 编码交给 target 做（离屏检查用 `Rgba8UnormSrgb`，两者才可比）。窗口那条路的格式由 `Surface::get_default_config` 取 `capabilities.formats` 的**第一个**，不保证带 sRGB —— 换到一张 `Bgra8Unorm` 的交换链上，线性值会被当成已编码值直接显示，整张图的中调子会暗下去大约一档，看起来就是"黑黢黢"。`runner` 因此在 `get_capabilities` 里优先挑 `is_srgb()` 的格式，挑不到才用默认值。

## 9. 迁移阶段 M0–M5

每个阶段可独立编译、独立验收；箭头表示依赖。

### M0 — `agent-renderer` 资源模型

改什么：core 的 `BufferResource`/`Resources::write_buffer`；wgpu 的 `CachedBuffer`/`sync_buffers`/bind group 键；IPC `PROTOCOL_VERSION` 4 → 5。

验收标准：
1. 新增单测：`write_buffer` 后 `revision` +1、`version` 不变；长度不符报错；未知名报 `MissingResource`。
2. 新增 wgpu 侧测试或计数：同一 buffer 连续 `write_buffer` 若干次，`sync_resources` 不重建 `wgpu::Buffer`。
3. `agent-renderer` 现有测试全绿；`agent-editor-host` 的 `mount_applies_only_changed_revisions` 仍通过。
4. IPC 版本不匹配时报明确错误。

依赖：无。后续所有阶段都依赖 M0。

### M1 — `agent-usd`（导入、求值、写 key/save）

改什么：新建 `crates/agent-usd`；实现 `Stage`、`CharacterScene::import`、`evaluate`、`set_key`、`save`、`Diagnostic`；`agent-animation` 切到新 crate，删掉 `rusd-core` / `rusd-scene` / `rusd-ops-runtime` 依赖与 `SkinnedPrim` 相关代码；`agent-animation-render` 的类型跟着换（此阶段可以仍保持"每帧全量更新"的行为，只求正确性）。

验收标准：
1. **S 只乘一次的回归测试**：`HumanFemale.walk.usdc` 在 t = 0 时每个关节与父关节距离等于该关节 t=0 的局部平移长度（Torso 0.3056、LIndexMid 2.8972 逐个比对；容差定死在测试里）。该测试在旧实现（Rusd 路径）下必须失败。
2. **网格覆盖**：导入 89 个网格，无 `influences > 4` 丢弃；Body 的 `influences == 10`、关节下标在骨架范围内、权重和为 1。
3. **geomBindTransform**：鞋子网格的 `geom_bind` 不是单位阵，其 scale/平移与资产声明一致。
4. **诊断**：`skel:joints` 子集、blendShape（342 个）、法线计算各自产生诊断项；没有任何静默 `return None`（用小型 USD 夹具逐项触发）。
5. **写 key round-trip**：改一个关节旋转 → `set_key` → `save` → 重新 `open` → `evaluate` 读回新值；且未被编辑的 scale 分量不变。
6. `grep rusd` 在 `crates/` 下除注释外无命中；`Cargo.toml` 无 `rusd-*` 与 `[patch.crates-io]`（若 4.6 的验证通过）。

依赖：M0（不必要，但同批做完可以让 M3 立刻见效）；可与 M2 并行开始设计，但不能跳过。

### M2 — `agent-animation` 缓存与廉价求值

改什么：`Evaluation` 拆静态/动态；`evaluate()` 只做每骨架姿势合成；`refresh_editor` 按需调用；`editor_tree` 依赖的缓存建起来。

验收标准：
1. 首帧之后，连续 10 帧的 `evaluate()` 不再遍历 stage、不再读资产（用一个计数器/日志断言，或直接看耗时量级）。
2. `evaluate()` 的耗时与网格数量解耦（本资产 89 个网格，不再出现 71 次骨架求值）。
3. `refresh_editor` 不改变 editor 的 group 结构（现有单测 `editor_and_skin_resources_survive_multiple_frames` 仍通过）。
4. 在 t = 0 与某个中间时刻，求值得到的关节位置与 M1 的独立重算一致。

依赖：M1。

### M3 — render crate 静态/动态分离 + 三档影响 + 材质槽 + host 接线

改什么：`SkinRenderer::sync` / `update_pose`；4/8/16 三档顶点格式与 pipeline；每网格材质 uniform、每骨架骨架 uniform；host 去掉 `merge_skin_resources`，改为 `sync` 一次 + `update_pose` 每帧。

验收标准：
1. 首帧后连续帧之间，`Resources` 的 `version` 集合不变（3.3 不变量 1 的自动化断言）。
2. 每帧 `write_buffer` 调用次数 == 骨架数，字节数 == 分配时的大小。
3. 89 个网格全部进入 graph（`mesh_count` / `pass` 数对得上），Body 走 16 档（10 影响 → 16 档）。
4. 单网格失败隔离测试：构造一个坏网格（权重长度不符），`sync` 返回 `meshes_skipped == 1`，其余网格仍被渲染。
5. 三档 pipeline 各自通过 `graph.validate`；`Examples/skin_character.usda`（8 点 2 关节）在 4 档下与改造前像素级接近。

依赖：M0、M1、M2。

### M4 — host 脏标志、墙钟播放、诊断展示

改什么：第 8 节的四项（脏标志、`Instant` 播放、诊断输出、空闲不重绘）。

验收标准：
1. 静止不拖动、不播放时，`about_to_wait` 不再 `request_redraw`（日志/计数断言）。
2. 播放 2 秒的推进时间与墙钟差在容差内（与帧率无关）。用"时间差 / 预期时间差"的比值断言，不预设 fps。
3. `Ctrl+S` 之后脏标记清零，再次无输入时不重绘。
4. smoke 模式仍然成功（`--smoke` 走一遍 pick 并打印 summary）。

依赖：M3。

### M5 — 可选项

1. 裁剪空间 z 约定（2.1.5-4）：在 host 里把投影改成 wgpu 的 `[0, w]` 约定；确认 editor 的 `ViewCamera::from_view` 只用第 0/1/3 行所以不受影响；验证 `perspective_rh` 改成对应构造后 0.1 单位内几何不再被裁。
2. 与 editor 层共享深度纹理（现在 editor 与 skin 各有一个深度目标，`Pass` 列表里深度顺序靠 `LoadOp` 串起来；共享可以省一次 clear 与一份显存）。
3. 法线变换统一（2.1.5-1）：CPU 参考实现与 shader 都用 geom_bind 的逆转置。

验收标准：每项独立可回退，有对应单测或黄金图；不与 M0–M4 的正确性断言冲突。

依赖：M3（M5-1 可与 M4 并行）。

## 10. 验证方案

### 10.1 单测

`agent-usd`：骨架合成（单位 S 与非单位 S 下关节间距离等于 rest；`HumanFemale.walk.usdc` t = 0，`skin_character.usda` 全覆盖）；`skinning = jointWorld · inverse(bind)` 对单个关节手工验算；geomBindTransform 两种属性名（各一个小夹具）与都缺失时的诊断；`skel:joints` 子集下标重映射为骨架全局下标；影响数 4 / 8 / 10 / 16 / 17 五个用例（17 时截断为 16、归一化、`Truncation.dropped_max_weight` 正确）；权重异常（负权重、NaN、和为零 → 网格跳过 + 诊断）；法线（缺失时计算、长度不符时计算，两者都给 `NormalsComputed`）；写 key / save round-trip（写 → save → 重开 → 读回，未编辑分量不变）。

`agent-animation`：`evaluate()` 不读 stage（计数器）；`refresh_editor` 保持 controller 索引；`commit_editor` 只改被编辑的分量。

`agent-animation-render`：三档顶点格式的 stride（64 / 96 / 160）与 attribute offset；每骨架/材质 uniform 的字节布局（与 WGSL `struct` 对齐一致）；单网格失败隔离；贴图解码与缺失回退。

`agent-renderer`：见 7.3。

### 10.2 黄金图

`--smoke` 路径扩大到：正视 + 侧视两个固定相机，固定 t = 0 与一个中间时刻，输出 PNG 对比（用 `WgpuRenderer::render_png`，`.dev/diagnostics/verify.rs` 已在用）。对比阈值要给（像素差异比例），不能"肉眼看起来一样"。至少覆盖：单位 S 资产（`skin_character.usda`）、非单位 S 资产（HumanFemale）、10 影响网格（Body）、geomBindTransform 非单位的鞋子。

### 10.3 性能预算

用 2.2 的基线，验收时只测结构性指标，不预设绝对 fps：`evaluate()` 不含 stage 遍历、不含按网格的骨架求值（M2 的断言）；连续帧之间 `version` 集合不变（M3 的断言）；每帧 `write_buffer` 次数 == 骨架数（M3 的断言）；`render_surface` 的耗时回到"不重建"区间（对照 2.2 里"不重建任何 buffer 时约 10 ms"的观察）。绝对数字在 M3 完成后实测并写回本文档。

### 10.4 诊断工具

导入摘要（网格数、跳过数、每网格影响数分布、每骨架关节数、clip 采样时刻范围）；`--smoke` 输出追加 `meshes_uploaded` / `meshes_skipped` / 诊断条数；帧统计（可选）：每帧 `write_buffer` 次数与总字节数、`sync_resources` 的重建次数。

## 11. 风险与未决项

1. **`openusd` 的 patch**：现在通过 `[patch.crates-io]` 指向 `../Rusd/vendor/openusd`。要确认它与 crates.io 的 `openusd 0.8` 是否一致；一致就可以去掉 patch，彻底断开对 Rusd 仓库的路径依赖。**待验证**。若不一致，`agent-usd` 仍需指向 vendor 路径，D1 的"彻底断开"要降级为"逻辑上断开"。
2. **动画采样来源**：建议用 crates.io 的 `openusd-schemas`（`SkelAnimQuery`，只依赖 openusd）读 clip 的 TRS，它处理 `quatf` / `quath`、`half3` 和 slerp；蒙皮绑定直接读原始属性（现有代码注释已指出有些文件的 `BindingAPI` 视图不可用）。`openusd-schemas` 与 patched `openusd` 的兼容性：M1a 已验证可编译并跑通，不需要退回手写属性读取。
3. **写 key 与 save 的风险最高**：选 layer、设 edit target、写 `timeSamples`、`layer.save()` 全要用 openusd 直接做，任何一处语义偏差都会静默写到错误的 layer。必须在 M1 内完成 round-trip 测试，且测试要覆盖"clip 在子 layer / 引用 layer 里"的情况。
4. **blendShape 校正不在范围内**：目标位移与法线重算已由 GPU vertex shader 处理（见 `docs/facial-animation.md`），但 `inbetweens:IBT_0`、`normalOffsets` 与 `Auto*` 通道仍未做；不要用"和参考渲染一致"作为验收标准。
5. **材质到 baseColor 贴图为止**：importer 读 `UsdPreviewSurface` 的 `diffuseColor`/`baseColor`（常量 factor 或连到 `UsdUVTexture`）以及 `UsdUVTexture` 的 file、`st` reader 的 primvar、scale/bias、wrapS/T、`sourceColorSpace`；`primvars:st`（含 Blender 写的时间采样 `primvars:st:indices`）进入 `MeshDef.uvs`。renderer 用 PNG/JPEG 解码（PNG 用 `png`，JPEG 用 vendored `zune-jpeg`）成 RGBA8 storage buffer，片元 shader 双线性采样、sRGB 解码、scale/bias 后乘 factor；贴图缺失或无 UV 时退回 `base_color_factor`/`display_color` 并在诊断里报告。`primvars:displayColor` 仍是 fallback，`scripts/set_asset_display_color.py` 继续写它。**限制**：只支持 baseColor 贴图；roughness/metallic/normal/opacity 贴图、UV transform（`UsdTransform2d`）、indexed UV 的 faceVarying 每角多值（共享点取第一个角值，不拆分顶点）与 PBR 都未做；`examples/HumanFemale.static.usdc` 引用的 `../textures/*.png` 文件不在仓库里（受许可限制），因此本机渲染该示例仍显示 displayColor fallback，放入对应 textures 目录即会被加载。
6. **资产单位与朝向**：单位是 cm、Z 轴向上；骨架 world 变换非单位。相机取景（`frame_skeleton`）与 gizmo 尺寸都依赖这些假设，M1 改完求值后要复查一次取景结果。
7. **`MAX_JOINTS = 256` 与 uniform 上限**：wgpu 30 的 `Limits::default()` 里 `max_uniform_buffer_binding_size = 64 << 10`（65,536 字节），`WgpuRenderer::new` 用的就是这个默认值。骨架 uniform 是 96 + 256 × 128 = 32,864 字节，在限制内，约占一半，没有余量翻倍（65,728 > 65,536）。若引入关节更多的资产，要改 storage buffer 或分块，而不是加大 uniform。
8. **三档 pipeline 的维护成本**：shader 由模板生成，但三档意味着三条 `PipelineSpec`；`agent-renderer` 的 `graph.validate` 与 backend 的 pipeline cache 都要能容纳。若以后再加一档，要保证不重蹈"手写三份 shader"的覆辙。
9. **`write_buffer` 的失败语义**：长度不符必须报错而不是静默重分配——否则动态 uniform 的"每帧只写"不变量会被结构变化悄悄破坏。这条要在 code review 里明确。
10. **IPC 兼容**：`PROTOCOL_VERSION` 4 → 5 是破坏性变更；如果有外部客户端（`agent-renderer-ipc` 的使用方），需要同步升级，或加一个"旧客户端拒绝连接"的明确提示。
11. **IPC 跨进程版本号**：进程内已靠全局发号（M0.1）堵住"两个 `Resources` 撞版本号"。跨进程还剩一个口子：version 由发送进程发号，长寿 daemon 先后接待两个不同进程的客户端时，理论上会出现"同 id、同 version、不同字节"。要堵得在 `Command::SetState` 里重新盖章，或在键里加进程 nonce。
12. **`to_world` 只取默认时间**：骨架或祖先的 xform 若被动画驱动，本实现不逐帧跟随（本资产是静态的）。
13. **bind group 缓存没有容量上限**（M0.2 之后）：条目数上界是"当前在用键数"，不随帧数增长；但如果某一帧出现过大量不同的 buffer 组合，之后不再使用，它们要到下一次 `sync_resources` 才被修剪。

## 12. {T, R} Catmull-Rom 样条曲线（2026-12-08）

### 12.1 落点

| 文件 | 内容 |
|---|---|
| `crates/agent-usd/src/lib.rs` | 数据模型改成按分量存 key：`Keys<V>`（`times` + `values`，无 times 即常量）、`JointTrack { translations, rotations, scales }`；`ClipDef::sample_times()` 是三者时刻的并集，`time_range()` 给播放区间 |
| `crates/agent-usd/src/spline.rs` | `pose` / `rate`、`translation` / `rotation` / `scale`；T 的 Hermite 段、R 的乘积段、S 线性 |
| `crates/agent-usd/src/evaluate.rs` | 每个有动画轨的关节都走 `spline::pose(track, time)` |
| `crates/agent-usd/src/import.rs` | 三个属性各自在**自己的** `timeSamples` 上读（非 time-sampled 的属性读一次）；长度不符给 `Diagnostic::ClipComponentLength` |
| `crates/agent-usd/src/author.rs` | `set_key` 不问 USD：未编辑关节取内存里样条在该时刻的值，只写被编辑改动的那个分量 |
| `crates/agent-animation/src/lib.rs` | 无改动：`Character::evaluate` 就是 `scene.evaluate` |

### 12.2 做法

**T** — 非均匀 Catmull-Rom：每段是三次 Hermite，关键帧 i 的切向量取过两侧邻居的弦的斜率 `(P[i+1] − P[i−1]) / (t[i+1] − t[i−1])`；首尾只有一个邻居，取那一侧的斜率。两个关键帧时两端切向量都等于弦的斜率，曲线退化成直线。

**R** — 不用"把线性插值换成 slerp"的递归构造（de Casteljau 型）。Kim, Kim & Shin, *A General Construction Scheme for Unit Quaternion Curves with Simple High Order Derivatives*（SIGGRAPH 1995）指出：递归 slerp 构造的三次 B-spline 四元数曲线会丢掉 C²，而且没有闭式表达式可供求导。改用代数构造，把曲线写成基本曲线 `exp(ωk βk(u))` 的乘积：

```
Q(u) = Q0 · exp(ω1 β1(u)) · exp(ω2 β2(u)) · exp(ω3 β3(u))
β1 = 1 − (1−u)³    β2 = 3u² − 2u³    β3 = u³          (三次 Bézier 的累积 Bernstein 基)
ωk = log(Q(k−1)⁻¹ · Qk)
```

每个 `exp(ω β(u))` 绕一根固定轴转一个由标量基函数给出的角度，所以标量函数的微分性质直接落到球面上，求导就是乘积法则。Hermite 段等价于控制四元数取

```
Q0 = q0    Q1 = exp(v0 h / 3) · q0    Q2 = exp(−v1 h / 3) · q1    Q3 = q1
```

其中 h 是这一段的时长，v 是纯四元数形式的切向量（`Q' = v · Q`，即父关节系下角速度的一半）。于是 `Q'(0) = v0 · q0`、`Q'(1) = v1 · q1`，与 ω2 的 log 取哪个分支无关；相邻段在关键帧处速度相同，曲线整体 C¹。

SO(3) 上的 Catmull-Rom 切向量是欧氏情形的直接提升：过两侧邻居的测地线的角速度，`v = q[i−1] · log(q[i−1]⁻¹ · q[i+1]) · q[i−1]⁻¹ / (t[i+1] − t[i−1])`。测地线一般不经过 q[i] 本身（R³ 里弦经过 P[i]），但构造是同一个：过邻居的最简单曲线在关键帧时刻的速度。

**S** — 保持线性。

USD 在这里是文件格式，不是求值器：导入时每个分量只在自己的采样时刻上读原始属性，求值只读内存里的 key，`agent-animation` 里没有"线性插值"这条路径。

### 12.3 要定死的细节

1. **符号**：q 与 −q 是同一个旋转。相邻样本点积为负时取反（与 slerp 一致走短弧）；段起点还要与前一段的终点同号，这样四元数曲线本身（不只是旋转）连续。
2. **端点**：时间在首帧之前、或在末帧及之后，姿势保持首/末帧。落在首帧时刻本身时速率按"保持"取 0。
3. **数据模型按分量**：USD 的三个属性各有自己的 `timeSamples`，内存里也按分量存：`Keys<V> { times, values }`，`times` 为空表示整个 clip 一个值。`ClipDef` 不再共享一个 `sample_times` 字段；需要网格时调 `sample_times()`。这既是"每个分量只看自己的时刻"的前提，也把原先"在三个分量时刻的并集上问 USD"的插值消掉了。
4. **写 key**：`set_key` 不问 `SkelAnimQuery`，取内存里样条在该时刻的值——所见即所写。只写被编辑改动的那个分量：三个属性各有自己的时刻，给旋转多一个 key 不会给平移造出 key。
5. **分量长度不符**：某个属性的数组长度不等于关节数时，该分量取 USD 的 identity（和对齐前的 `array_at` 一致），并给一条 `ClipComponentLength` 诊断。
6. **ω2 的分支**：log 取主值（短弧）。插值与 C¹ 对任何分支都成立；只有相邻两个 key 接近半圈时，中间两个控制四元数之间的走向可能与切向量方向相反。
7. **退化输入**：key 时刻重复、四元数为零或非有限、`times` 与 `values` 长度不一致、NaN 时间，都不产生 NaN（见 `locate` 与 `unit`）。
8. **常量分量**：无 timeSamples 的属性（如大多数资产的 `scales`）在内存里是 `Keys::constant`，不造 key；对它写 key 后 USD 与内存都只剩一个采样，即整段常量（USD 对单采样属性就是这么求值的）。

### 12.4 验证

- `spline.rs` 单测 20 个：过每个 key；每个分量保留自己的时刻（平移 3 个、旋转 2 个、scale 常量时，t=1 的平移在 key 上、旋转是两 key 测地线的一半）；常量分量；两个 key 退化成线性 / slerp；T 与独立写的 Bézier 形式一致；绕固定轴的 R 与角度的欧氏样条一致；R 与独立写的乘积形式一致；始终在单位球面上；key 两侧速度连续；解析速率与姿势的中心差分一致；key 处的切向量等于邻居弦；符号翻转不改变旋转且四元数连续；范围外保持；scale 线性；无 key 的分量无姿势；退化输入；`exp` / `log` 互逆。
- `evaluate.rs`：scene 级 1 个，`evaluate` 把 clip 接到样条上。
- `tests/assets.rs`：真实 walk clip（109 条关节轨道，并集 30 个时刻；各分量保留自己的采样数，如 track 0 的 scale 只有 2 个）上验证 C¹——key 两侧 `1e-6` 处的速度差最大 `4.4e-6`，最高速度约 `1.05`；并在 key 之间（每段 4 个时刻）验证骨长不变。另两个测试：在 key 之间写一个关节的 key，未点名的关节写进去的是样条的值（`0.625` / `56.25°`，线性插值是 `0.5` / `45°`），且只有被改动的分量多出 key，save 后重开读回一致；一个平移 5 个时刻、旋转 3 个时刻、scale 无时刻的资产，导入后各分量保留自己的时刻，t=1 的旋转是 3 key 样条的 `56.25°` 而不是插出来的 `45°`。
- `agent-animation`：key 之间是样条的值而不是直线（1 个）。

## 13. {T, R} 曲线的渲染与节点控制器（2026-12-08）

第 12 节让每个分量的 key 连成了曲线；这一节把曲线画进视口，并让曲线上的每个节点成为一个可拖拽的控制器。

### 13.1 落点

| 文件 | 内容 |
|---|---|
| `crates/agent-usd/src/evaluate.rs` | `local_pose`（单关节的局部姿势）；`joint_world`（只合成"根 → 该关节"这一条链） |
| `crates/agent-usd/src/lib.rs` | `CharacterScene::joint_world`；`ClipDef::stage_range` / `playback_range` |
| `crates/agent-usd/src/import.rs` | 读 stage 自己的 `startTimeCode` / `endTimeCode` |
| `crates/agent-animation/src/curve.rs` | 两条曲线的采样、节点分组、节点 id 编码、`stick` 的单关节版本 |
| `crates/agent-animation/src/lib.rs` | `curve_joint` / `set_curve_joint` / `curves` / `curve_revision`；`commit_editor` 认节点；`editor_tree` 把节点分组挂到关节上 |
| `crates/agent-animation-render/src/curves.rs` | 折线图层（namespace 4，无 id pass，不参与拾取） |
| `crates/agent-animation-host/src/app.rs` | 两个节点 schema、点击选中、`C` 开关、点击半径 |
| `crates/agent-animation-host/examples/curve_check.rs` | 离屏渲染宿主自己的帧：`.dev/curve_<joint>.png` |

### 13.2 画的是什么

控制器只能在一个地方被拖：世界里。所以两条曲线都画成世界空间里的轨迹，数值全部来自场景自己的求值。

- **T** — 关节的世界位置随时间的变化：它自己走过的路。
- **R** — 方向图：`agent-editor` 已经用一根箭头画 stick（SO3 gizmo：从关节沿 `C.axis`、长度 `GizmoStyle::arrow_length`，host 按像素换算），R 曲线就是**那根箭头的轨迹**：任意时刻的点 = 该时刻关节位置 + 箭头沿 stick 的终点；当前时刻它正好穿过被选中关节那根箭头的尖端。绕 stick 的 twist 不移动尖端，所以 R 曲线只显示 swing，T 曲线显示行程。半径不是骨头长度——那会画到骨头末端、正好坐在子关节上，点一个关节看起来像画了另一个关节的曲线；它也不是一个拍出来的比例：`Character::set_gizmo_lengths` 拿的就是 host 每帧喂进来的 `arrow_length` 与 `dial_radius`，所以缩放时曲线、swing 连线、twist 拨盘和 gizmo 一起变，不可能对不上（变化时重采样一次，`curve_revision` 加一）。
- **twist** — 绕 stick 滚了多少。twist 不移动箭头尖端，所以它画在 gizmo 画它的地方：拨盘上，离关节 `GizmoStyle::dial_radius`，角度是 twist 角。**twist 点的轨迹也画成一条曲线**，和 swing 在同一批时刻上采样，每个采样带着角度，图层按 `twist_color` 逐段上色（0 白、正红、负蓝）。

两条曲线各自在**自己分量**的 key 时刻上采样（"每个分量只看自己的时刻"），key 之间的点由 `CharacterScene::joint_world` 给出：它只合成从根到该关节的链，与 `evaluate(...).world[joint]` 逐位相等（测试钉住），所以采样整条 clip 的代价与关节深度成正比、与关节总数无关。平移段切 8 步；旋转段按两端 stick 的夹角切，每步 0.1 弧度（8–64 步），大摆动也是弧而不是折线。

**画哪一段：文件说它在播的那一段。** `ClipDef` 从 stage 的 `startTimeCode` / `endTimeCode` 拿到 `stage_range`，`playback_range()` = 它与 key 范围的交（stage 没写范围就用 key 范围）；曲线只画这个区间：区间内的 key 是节点，区间外的 key 不上屏，区间端点落在两个 key 中间时曲线也从那里开始 / 结束。本资产正是这个坑：`translations` / `rotations` 的采样时刻是 `0` 和 `101..129`，而 stage 的动画是 `101..129`——那个 frame 0 的采样是走路开始前 101 帧的一个 rest 姿势，它在 clip 里（`evaluate` 在区间外仍然取到它），但不播、也不画。没有这条规则，圆环会多出一截飞到那个 rest 姿势的尾巴。播放区间（host 的 `Playback::whole_clip`）用同一个 `playback_range()`，所以 `Space` 也不再先花 101 帧从不那个 rest 姿势扫进走路循环。

折线画在独立的一层里（namespace 4，不参与拾取）；key 是普通的 editor point，由 editor 自己画、被 ID 纹理拾取。

### 13.3 每个 key 一个位置点，swing/twist 挂在它上面

一个关节的两个分量各有自己的 key 时刻；同一个时刻两个分量都有 key 时那是**一个**点，不是两个（`key_times` 取两边的并集）。每个 key 时刻一个 point，放在**关节自己的位置**上，带关节自己的两个 controller，context 在**该 key 的时刻**求值：

| 点 | controller | 拖它写什么 |
|---|---|---|
| 位置点 | R3（默认） | 该时刻的平移 key |
| 位置点 `Tab` 后 | SO3 | 该时刻的旋转 key |

`commit_editor` 对点写**该 key 的时刻**，不写当前时刻；`set_key` 只写被改动的那个分量。**没被拖动的 controller 不写**：R3 的数据与 build 放进去的 f32 逐位比较，SO3 比 `q` 与 `-q`——否则一个分量的 f32 往返会在拖另一个分量时顺手改写它（1 ulp，仍会造 key）。

旋转的**取向**不另设点，而是照 SO3 gizmo 的画法挂在位置点上，两条线：

- **swing**：stick 箭头的末端，也就是 R 曲线上的那个点，黄色；
- **twist**：拨盘上的标记，白→红/蓝按 twist 正负上色（`twist_color`），长度是 `GizmoStyle::dial_radius`。

这两个端点是**画**，不是手柄：`agent-animation` 只把它们交给图层（`KeyMarkers { position, swing, twist, twist_angle }`），不生成 point，所以点不到——能被点的只有位置点。

点的 id 自带它指的东西：`node | joint << 16 | key`（node 是 bit 30，joint 14 位、key 16 位——整串都低于 `agent_editor::SWITCH_BASE`，那一位留给开关），所以 editor 还回来的 point 即使周围插了 key 也仍然指向同一个 key；时间不编码在 id 里，提交时从当前的 key 表里读。关节自己的 point 是 `joint + 1`，与 key 点不重叠（`curve_node_of` / `joint_of`）。

### 13.4 谁在屏幕上：点击选中

- **点击关节的开关**（主键按下开关）→ 该关节的两条曲线与它的 key 点上屏，直到开了另一个开关。开关是 `agent-editor` 的：它画在 point 旁边、有自己的拾取 ID，按下只翻转 `Group::open`；`Character::refresh_editor` 读它、把 `curve_joint` 指过去再重写一遍树。悬停**不**切换：光标在去某个节点的路上会经过别的关节的手柄，悬停切换会把节点拿走。
- **点击节点**不切换：节点指的就是屏幕上的那个关节。
- **关节从来不是手柄**：`agent-editor` 把它画成只剩开关（开着关着都是），没有自己的点、controller 和拾取 ID。所以轨迹上只有 key 点可编辑：拖一个 key 点写那个 key 的时刻，而当前时刻的节点不会在同一个像素上和它抢。`commit_editor` 也只写 key 点：关节自己的 point 什么也不写（返回 `false`），所以当前时刻从来不会被写出一个 key。
- **每个关节都有一个开关**（关着、group 是空的，位置就是关节）；开着的那个的 group 里填它的 key 点。开关彼此独立：开第二个不会关掉第一个，所以可以同时看好几个关节的曲线，`Character::open_joints()` 就是那份名单，曲线层按名单一次画完。
- **`C`** 收起曲线，再按一次恢复上一个关节的；收起时点关节本身不会把曲线叫回来。
- **点击半径**：按下后光标没离开按下点 4 像素就松开算点击，editor 不收到这段移动，什么都不改。手不会完全静止，没有这个半径，"点一下选中"会顺手把关节挪走并写一个 key。

### 13.5 什么时候重采样

曲线只依赖 key、clip、骨架与轴规则，不依赖当前时刻。`Character` 在每个会改动它们的 `&mut` 方法末尾重采样一次，并计数（`curve_revision`）；播放时每帧只重建 editor 树，曲线不动。host 每帧把曲线交给图层，图层比较几何，变了才上传。

### 13.6 验证

- `agent-usd`：`joint_world` 与 `evaluate` 的世界矩阵在两个资产、全部关节、key 上与 key 之间（含 NaN 时刻）逐位相等；真实 walk clip 的 `stage_range` 是 `101..129`、`time_range` 是 `0..129`、`playback_range` 是 `101..129`（30 个采样里 29 个在播）；没写范围的 stage 用 key 范围；合成夹具里 range 落在 key 中间时 `playback_range` 是区间本身而采样时刻不变。
- `agent-animation`：曲线过每个 key；一个 key 时刻一个位置点（两个分量的并集，时刻重合时是一个点），点上是 R3 + SO3、context 在该时刻，R3 的手柄端点落在点上、SO3 的 stick 与 swing 标记同向；拖位置点的 R3 只动那一个平移 key、不动旋转，拖 SO3 只动那一个旋转 key、不动平移；点挂在被 key 的关节下、收起后消失；时间移动不重采样、提交后重采样；key 不存在的点被拒绝；真实 walk clip 的脚是 29 个位置点 + 29 个旋转 key，T 与 R 首尾闭合，twist 轨迹与 R 同样多采样点、角度逐点有限，swing 半径就是 `set_gizmo_lengths` 给的长度且仍在脚趾骨内，twist 半径是拨盘半径；播放区间落在两个 key 中间时曲线从区间端点开始、只有区间内的 key 成点。
- `agent-animation-host`：点击上屏与悬停不切换；`C` 收起与恢复；点击不写 key、越过半径才是拖拽；拖位置点写的是该点的时刻；R 的 stick 长度与 twist 的拨盘半径就是本帧 `GizmoStyle` 的 `arrow_length` / `dial_radius`，缩放后一起变；图层画三条曲线（T、swing、twist）和每个旋转 key 的两条连线，只在曲线变化时上传，不可拾取；twist 轨迹按 `twist_color` 逐段上色。
- `curve_check`：`Hips/LLeg/LKnee` 与 `.../LElbow/LHand` 的 T 225 点、R 225 点、29 个位置点、29 个旋转 key，95 个 editor point，离屏出图；并在真实 ID 纹理上拾取开关所在的那个像素，断言它回的是 `Hit::Switch` 而不是关节本身，再按一下把关节的 key 点叫出来。

## 14. time 曲线 remap 与 R1 controller（2026-12-08）

第 13 节把每条曲线画进视口、让每个 key 成为控制器；这一节在每条曲线之上加一层 time 曲线，把 clip 的时间映射到原曲线的参数空间。为此 `agent-editor` 先多了一个 R1 controller。

### 14.1 落点

| 文件 | 内容 |
|---|---|
| `agent-editor/src/controller.rs` | `R1 { value }`、`R1Context { min, max }`；`DataEnum::R1`、`Controller::r1`、`as_r1` / `as_r1_mut` |
| `agent-editor/src/input.rs` | `apply_controller_drag` / `apply_point_drag` 多收光标自己的 `ScreenDelta` 与 `r1_sweep`；R1 只看 `drag.y` |
| `agent-editor/src/gizmo.rs` | `GizmoStyle::clock_radius` / `r1_sweep`；`build_geometry` 收 `View`（不只是高度）；`render_r1` 画朝向相机的钟表 |
| `agent-editor/src/editor.rs` | `r1_sweep` 按视口高度缩放后传给拖动 |
| `agent-usd/src/spline.rs` | `pose_at(track, translation, rotation, scale)`：三个分量各读各的时刻 |
| `agent-usd/src/evaluate.rs` / `lib.rs` | `ComponentTimes`、`CharacterScene::evaluate_with(skeleton, time, remap)` |
| `agent-animation/src/time.rs` | `TimeKey`、`TimeCurve`（R→R Catmull-Rom）、`TimeComponent`、`TimeCurves`、`NEIGHBOURHOOD`、`project`（投到采样折线上）、sidecar 的 `time.clips` 段读写（`from_sidecar` / `write_into`） |
| `agent-animation/src/curve.rs` | `Curve::parameters`、`TimeNode`、`time_point_id` / `time_node_of`、`TIME_SCHEMA`、time 控制点的构建、remapped 曲线的采样、`project_parameter`（在曲线上细化）、`swing_at` |
| `agent-animation/src/axes.rs` | `AxesFile` 读 past `time` 段；`MainAxes::sidecar`（没有 sidecar 时写哪个名字） |
| `agent-animation/src/lib.rs` | `Character::time_curves`、`commit_time_node`、`evaluate` / `selected` 走 remap、group 的第二组 points、刷新时保留 `Group::current`、`save` 写 sidecar |
| `agent-animation-host/src/app.rs` | `TIME_SCHEMA` 的两种颜色、`GizmoStyle::clock_radius` 按像素给 |
| `agent-animation-render/src/curves.rs` | remapped 曲线画在变淡的原曲线上 |

### 14.2 做法

**time 曲线是 R→R 的 Catmull-Rom。** 控制点是 `(time, parameter)`：clip 在 `time` 时，曲线按 `parameter` 读。切向量取过两侧邻居的弦的斜率（两端取一侧），与 `spline` 里平移分量的做法相同——测试里把控制点当成 x 方向的平移 key，与 `spline::translation` 逐点比较（1e-12）。控制点之外参数保持（与 clip 分量在 key 之外保持一致）。没有控制点就是恒等。

**每个分量一条。** T 与 R 各有自己的 time 曲线，平移与旋转可以分开改时间；twist 跟着 R 的参数走。scale 不 remap。

**从 key 播种，之后控制点就是它自己的。** 某条曲线第一次上屏时，它那个分量在播放区间内的每个 key（以及落在两个 key 之间的区间端点）成为一个控制点 `(u_k, u_k)`，即恒等。控制点的个数此后不变：之后 clip 里多出一个 key 不会重排它们；每个 clip 独立播种、独立保留，换 clip / 骨架时按路径换用对应的表。

**求值。** `Character::evaluate` 调 `scene.evaluate_with(index, time, remap)`，`remap(joint, time)` 给出该关节的 `ComponentTimes { translation: τ_T(time), rotation: τ_R(time), scale: time }`；没有 time 曲线的关节是 `ComponentTimes::same(time)`，与 `evaluate` 逐位相同。

**控制点站在原曲线上、它参数对应的位置。** `TimeNode { component, index, time, parameter, position, point }`：T 的控制点在关节的世界位置，R 的在 stick 箭头的尖端；位置由原曲线在该参数处精确求值，不取折线上的采样。两个 controller：

| controller | 拖它写什么 |
|---|---|
| R3（默认） | **参数**。build 把 handle 放在曲线上（context 的 origin 就是控制点的位置，data 为零）；拖动时 handle 在世界里自由移动，`commit_time_node` 把它投到曲线邻域上得到新的参数，下一帧重建时点回到曲面上 |
| R1（`Tab` 后） | **时间**。context 是播放区间 `[start, end]`，钟表画的就是这个区间，`drag.y` 向上增大；提交时夹在左右两个控制点之间（留千分之一的间隔），time 曲线因此始终是函数 |

**邻域。** 投影只在当前参数两侧各 10% 的参数跨度内找（`NEIGHBOURHOOD`），所以 handle 是沿曲线滑而不是跳——走路的脚半周期后会回到它经过的地方，摆动的 stick 回来时几乎贴着去时的弧。窗口边界处把线段截到窗口内，结果永远在邻域里。

**在曲线上细化，不在弦上。** 采样折线是弦，垂足落在弦上与落在曲线上差到采样的百分之一量级，足以让一个静止在曲线上的 handle 沿曲线蠕动。所以先在折线上找垂足（`time::project`），再在曲线上做 32 步黄金分割细化（`curve::project_parameter`）；距离用 f64 算——handle 离曲线远时，f32 的平方距离分不出垂足与旁边千分之一处的点。参数变化不超过跨度的 1e-6 视为没变。

**画。** 原曲线照旧画（key 点与 time 控制点都站在它上面）；time 曲线不是恒等时，原曲线变淡（alpha 0.3），remapped 曲线按控制点时刻分段采样、以原色画在它上面。time 曲线是恒等时 remapped 曲线为空，不重复画。

**两组 points。** 关节的 group 现在是两组 points：`Tab` 在开关上在 key 点与 time 控制点之间转，`refresh_editor` 重建时保留 `Group::current`（和保留 point 的 `current_controller` 一样）。

**id。** `node | time | rotation | joint << 16 | index`：bit 30 曲线点、bit 29 time 控制点、bit 28 R 曲线、bits 16–27 关节（4095 个）、bits 0–15 序号。key 点与 time 控制点互不误读，全部低于 `SWITCH_BASE`。

**持久化。** time 曲线写在资产自己的 sidecar 里——就是存 axis 规则的那个 `name.axes.json`——`time.clips` 下按 clip 路径再按关节路径分别保存：

```json
{ "version": 1,
  "default": { "bone": "child" },
  "joints": { "Hips/Torso": { "bone": "parent" } },
  "time": { "clips": {
    "/Character/Walk": {
      "Hips/LLeg/LKnee/LFoot": {
        "translation": [[101, 101], [102, 102.5], [103, 103]],
        "rotation": [[101, 101], [102, 102]]
      }
    },
    "/Character/Run": {
      "Hips/LLeg/LKnee/LFoot": {
        "translation": [[101, 101], [102, 101.5], [103, 103]]
      }
    }
  } }
}
```

关节按**路径**写（和 axis 规则一样），clip 也按路径写，每个控制点是 `[time, parameter]`；恒等的曲线不写。切换 clip 时换用该 clip 自己的表，不再清空；内存与文件都按 clip 隔离。打开时读进来，按路径对到关节下标上，对不上的名字进 `notes()`（和 axis 表里不存在的关节一样）。旧格式的单张 `time` 表仍可读取，视为最初选中的 clip 的表，第一次保存时迁移到 `time.clips`。`Ctrl+S`（`Character::save`）先存 USD layer，再写 sidecar：**只改写本次会话上过屏的 (clip, 关节)**（`time_touched`），其余 clip、其余关节的条目和 axis 规则原样保留；没有 sidecar 的资产在它旁边建一个（`version: 1`）。写之前比较 JSON，语义没变就不落盘；落盘是先写临时文件再改名。`is_dirty()` 现在也看 time 曲线有没有改过。

### 14.3 要定死的细节

1. key 点仍然在**原曲线**的世界里：它们编辑的是 clip 自己的 key，不随 remap 移动；remap 改的是"什么时候读到哪个参数"。
2. 拖动只改被拖的那个 controller：R3 的 data 为零（build 的值）表示没拖，R1 的值与 build 放进去的 f32 逐位相等表示没拖；没拖就什么都不写。
3. time 曲线的控制点不是 key：clip 里 key 的增删不会重排或丢弃它们。
4. 控制点的时间严格上升；不上升或含非有限值的 time 曲线读作恒等（`is_well_formed`），坏数据进不了姿势。
5. 关节的曲线收起（`C`）不丢 time 曲线，再打开时控制点还在。
6. sidecar 的 `time.clips` 段不是 key 的镜像：它按 clip、关节路径存控制点，clip 里 key 变了它也不变；换 clip / 骨架时按路径换用对应的表，不再清空其它 clip 的条目。
7. 只改写本次会话上过屏的 (clip, 关节)；没上过屏的关节、其它 clip 的条目、以及 axis 规则，不碰。
8. R1 还没有写进 `agent-editor/SPEC.md`（spec 只由用户改）；它的 context（一个区间）、区间上的钟表与 `drag.y` 的语义来自这一节的需求。

### 14.4 验证

- `agent-editor`：R1 的值被夹在区间里、NaN 拖动不改值；区间读成分数（空区间 / 反区间 / 非有限）；拖动只看 `drag.y`（上增下减、横向不算、frame delta 与 Q/W/E 不算、`r1_sweep` 像素扫完区间）；钟表画在相机的 right/up 平面里——区间起点在 12 点、四分之一在 3 点、一半在 6 点，区间外停在近端，刻度在 12 点，所有形状带 point 自己的 id，未 snap 的点不画钟表；`Editor` 层 24 像素的拖动改 100 区间里的 10。
- `agent-usd`：`pose_at` 每个分量各读各的时刻；`evaluate_with` 的 remap 读出"平移取 t、旋转取 2t"的姿势，下游关节跟着它走；恒等 remap 与 `evaluate` 逐位相等（含 NaN 时刻）。
- `agent-animation`：`time.rs` 12 个（空 / 播种 / 与 `spline::translation` 一致 / 区间外保持 / 坏控制点读作恒等 / 投影的邻域与边界 / 退化输入 / sidecar 的读、拒、写）；`axes.rs` 带 `time` 段的 sidecar 仍读出 axis 规则；`curve.rs` 的 id（key 与 time 互不误读、两条曲线的控制点不共 id）；lib 12 个（播种与恒等、handle 沿曲线滑且受邻域限制、侧向拖动不改参数、R1 改时间且不越过邻居、未拖不写、姿势按 time 曲线读、旋转走自己的 time 曲线、time 点是开关的第二组且刷新后仍在、失效的 time 点被拒绝、收起曲线不丢 time 曲线、真实 walk clip 的脚是 29+29 个控制点且都在曲线上；保存后重开读回同一组 time 曲线且姿势随之改变、资产自带的 `time` 段在打开时读入、不存在的关节名进 `notes()`、不是函数的控制点与未知版本被拒绝、没上屏时保存不改 sidecar、上屏后保存只改自己的关节、每个 clip 的 time remap 在切换与重开后互相独立）。
- `agent-animation-host`：remapped 曲线画在变淡的原曲线上，未 remap 的曲线仍是原色；`TIME_SCHEMA` 注册。

## 15. 第 2 层材质：UsdPreviewSurface baseColor 贴图（2026-12-26）

### 15.1 数据流

- `agent-usd`：每个 Mesh（按继承的 `material:binding` / 预览绑定，以及 `GeomSubset` 的子集绑定）解析 `UsdPreviewSurface` 的 `diffuseColor`/`baseColor`：常量写 `MaterialHint.base_color_factor`，连到 `UsdUVTexture` 时读 file、`st` reader 的 primvar 名、`inputs:scale`/`bias`、`wrapS`/`wrapT`、`sourceColorSpace` 写 `MaterialHint.base_color_texture`（`file` 保留 authored 路径，`path` 解析为相对 stage 目录的路径）。贴图的 UV 从对应 `primvars:<name>` 读取（`vertex` / `faceVarying` / constant；含 `primvars:st:indices`，Blender 导出把 indices 写成 time sample，也按首个样本读）。`GeomSubset` 多材质网格按面分组拆成多个 `MeshDef`，各自保留自己的 material、UV、点、skin 行与 blend shape offsets；`skel:blendShapes` 通道列表和 clip 权重不变。
- `agent-animation-render`：顶点格式加入 location 2 的 `uv: vec2`，三档 stride 变为 64 / 96 / 160；材质 uniform 208 字节（geom_bind/geom_normal/base_color/morph 标志 + tex_scale/tex_bias/tex_wrap）。`sync` 按唯一贴图路径解码 PNG（`png`）或 JPEG（vendored `zune-jpeg`）为 RGBA8，打包成 storage buffer（bind group 1 binding 1），同路径共享；解码失败、缺 UV 或缺文件时退回 `base_color_factor`/`display_color` 并写诊断。片元 shader 在 storage buffer 上做 bilinear 采样（repeat/clamp/mirror）、sRGB→linear（`sourceColorSpace=raw` 时不转）、然后 `sampled * scale + bias`，再乘 factor。
- 资产管线：`scripts/blender_export_usd.py` 开 `export_materials=True, export_uvmaps=True, export_textures_mode="NEW"`，`export_shapekeys=True` 保持不变；VRM/MToon 的 Emission 材质在导出前规范成 Image Texture → Principled BSDF；FBX 的绝对 TGA 贴图由 `--texture-dir` 重映射并转 PNG。`fetch_open_assets.py` 下载并校验 Rocketbox 的 color TGA 贴图，导出后仍调用 `strip_asset_animation.py` 与 `set_asset_display_color.py`（displayColor 作为 fallback）。
- 可移植贴图：`agent-usd` 的 `textures` 模块在 `copy_asset`（含跨扩展名 flatten）、`append_asset`（多角色 merge）和 `units::convert`（flatten 与同格式副本）时把被引用的现有 PNG/JPEG 复制到输出目录的 `textures/` 下（合并时按前缀去重），并把 asset path 改写成相对输出目录的路径；这样换工作目录打开输出仍能找到贴图。

### 15.2 支持范围与限制

- 支持：`UsdPreviewSurface` 的 baseColor/diffuseColor 常量 factor，以及其 `UsdUVTexture` 的 PNG/JPEG 贴图（st primvar、scale/bias、repeat/clamp/mirror、sRGB/raw）；`primvars:displayColor` 作为 fallback；无 UV/无贴图/缺文件的资产照常渲染平涂色。
- 不支持：normal/roughness/metallic/opacity 贴图与 PBR 光照（仍用 6.6 的固定三点光）、`UsdTransform2d` UV 变换、faceVarying UV 多角共享点拆分（共享点取第一个角的值）、TGA/BMP/EXR、mipmap/anisotropic 采样、alpha 混合。
- 材质 uniform 大小 208 仍在 uniform 限制内；每张贴图的 RGBA8 解码内存按 4 bytes/texel 计，2k² 一张约 16 MB，单模型多张 2k 贴图会明显占内存；同路径已去重。
- `examples/HumanFemale.static.usdc` 引用的 `../textures/*.png` 不在仓库中（资产许可限制），本环境渲染时全部走 displayColor fallback，并在 renderer 诊断里报告缺失；放入对应 `textures/` 目录即可显示贴图。
- 验证：`agent-usd` 的 `open_assets` 测试检查 Fox/CesiumMan/Quaternius/KayKit/Seed-san/Rocketbox 的贴图路径存在、UV 长度与材质参数；`units` 测试检查转换/合并后的贴图可达；Rocketbox 175 通道与 Seed-san 43 通道在重新导出后仍可导入与 bake；casting-sheet 与 `clip_video` 目视确认贴图方向与颜色。
