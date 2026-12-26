# 重构：controller 的 context 换成「世界帧」，edited 回到「相对 rest」

状态：设计已定，迁移分五步进行。`SPEC.md`（agent-editor）仍是唯一需求来源，本文件只记录这次
改动的形状与顺序；SPEC 里要改的只有 `Controller` 一节的类型与一句话。

## 一、要解决的是一类 bug，不是三个

最近连着修的三处，症状不同，根因同一个：**接口比数据窄。**

| 症状 | 实测 | 根因 |
|---|---|---|
| 镜像关节的 R3 手柄编辑反向 | 66 个关节里 27 个（右臂 23 + 右腿 4），`+0.05x` → 关节走 `-0.05x` | R3 的 data 在 rig 自己的坐标里，context 是编辑器坐标 |
| rest pose 的镜像关节箭头摆 180° | 无 clip 的镜像 rig：`frame` 与 `rotation(world)` 差 **180.0°** | `pose_from_matrix` 把镜折进 rotation，`Frames` 又加一次半转 |
| 镜像的 `to_world` 同样摆 180° | 同上 | 链的 base 取自 glam 的折叠约定，半转被数了两次 |

共同点：真实的变换是**世界里的仿射矩阵**（含镜像、缩放、甚至剪切），而接口里能装的是
`Isometry`（纯旋转 + 平移）。于是每一处边界都各自做一次损失性的降维，各有各的约定；约定之间
不一致时，症状就长成"看起来几乎对"的样子。

现在的代码里已经有两处止血（`Parent::show/hide`、`proper_rotation`），它们是对的，但**只是把
换算收敛到一处**；只要 data 还住在 proxy 空间里，这类 bug 就会以别的方式回来。这次是把形状改对。

## 二、原则

1. **局部 TRS，世界矩阵。** 缩放只在局部坐标里才有"三个轴"可言；一旦沿链组合，
   `L = R₁S₁R₂S₂…` 是一般 3×3（极分解 = 旋转 × 对称正定拉伸，含剪切）。任何以 `scale: Vec3`
   为字段的类型都表达不出它——所以世界侧交 `Mat3`，局部侧才允许 TRS。
2. **context = "data 所在坐标系 → 世界" 的那张映射。** 放错一侧，就是上面第一个 bug；
   放少了常量，就是"静止时不是零"的 bug。
3. **edited = 相对 rest 的量，两个 controller 同形。** 编辑器是给人（和 agent）编辑"离开静止态
   多少"的，不是复述文件里的绝对值，也不是画层级连线的地方。

## 三、目标形状

```
controller = { context, edited }
```

| | R3 | SO3 |
|---|---|---|
| `context` | `Frame { origin, linear }`<br>`origin` = 该关节的 **rest 世界位置**（当前父链）<br>`linear` = `L_parent` | `Frame { origin, linear }` + `axis`<br>`origin` 同上<br>`linear` = `L_parent · R0 · diag(S)` |
| `edited` | `local.translation − rest_t`（局部向量） | `R0⁻¹ · local.rotation` |
| 世界结果 | `origin + linear · edited` | `linear · edited`（当前世界线性） |
| 写回 | `t = rest_t + edited` | `R = R0 · edited` |
| 静止态 | `edited = 0`（线段长度 0） | `edited = I`（swing/twist = 0） |

两个 `context` 是**同一个类型**。`linear` 归属不同只有一处原因：R3 的 edited 是父帧里的向量，
SO3 的 edited 是这个关节自己的转角——同一条判据，不是不一致。

`linear` 的定义里含**当前父链**，所以它是随 pose 变化的量（refresh 时重算），不是资产里的静态
rest 帧；否则父关节一动，子关节的帧就留在原地。而 `edited` 与父级无关，这一点由

```
M(t) = L_parent(t)·R(t)·S = (L_parent(t)·R0·S) · (R0⁻¹R) = linear · edited
```

保证。

### 名次说明

- **rest** 只有一个意思：未驱动关节的回落姿势（`rest_local`）。
- **axis**（stick）是显式参数，来自轴规则（`axes.rs`，由 bind 的子骨方向推出）。以前 stick 借
  `bind` + `from_rotation_arc` 做 workaround，那段整��删除。
- twist 的分解绕 `axis`，在**局部**空间里做，因此镜像不需要任何符号：局部 +Z 就是局部 +Z，
  正负就是 rigger 的意思。

### context 的 `linear` 为什么不是 TRS

见第二节原则 1。此外 `Transform { T, R, S }` 在组合下不封闭（TRS ∘ TRS 一般带剪切），而这张映射
的构造过程恰恰是一路乘下来的——唯一忠实的载体是矩阵。

## 四、由此删除的东西

`agent-animation` 侧：

- `HALF_TURN_X`、`Frames`（`orientation` / `mirrored` / `frame()`）、`proper_rotation`
- `Rest`（`context` / `correction` / socket 拼接）
- `Parent`（`show` / `hide`）
- `edited_pose` 里的全部换算，塌成四行赋值
- 对"镜像"的全部知识（它退化成 `scale` 的三个符号，留在文件里）

`agent-editor` 侧：

- SO3 的 proxy 语义（data 是世界朝向、靠 context 里塞父级运动去抵消）
- `DataEnum` 共用一个 `data_frame` 的做法（R3 与 SO3 的 context 不再同构）

## 五、归属变化：骨架连线搬到 animation 侧

R3 相对化之后，"父→子"的骨骼连线不再是编辑器的线段（静止态长度为 0）。连线由 animation 侧
**自己单独画**（它的场景、它的 layer、不参与拾取）。

这是一段**新代码**，不是搬：仓库里目前只有蒙皮网格和 editor 的 gizmo，没有骨架线。
`agent_editor::layer` 与 `GeometryBuilder` 都是公开的，可以照 `Editor::layer_frame` 的样子
做一个 `BoneLines`：一个 shape buffer（每帧按 pose 重建）+ 一条 color pass + 自己的 namespace。

**顺序上这一步必须最先做**，否则 R3 相对化的那一刻画面会凭空掉东西。

## 六、迁移顺序（每一步都保持工作区可跑）

1. **骨架连线**（`agent-animation-render/src/bones.rs`）：新增 layer，不改变任何现有行为。
2. **测试先行**：三条（见第七节），其中两条在现状下必须是红的。
3. **host 侧**：`rest_frames` 塌成"每关节 `{Frame, axis}`"；删第四节列的 agent-animation 部分；
   `edited_pose` 变四行；`evaluate`/`commit` 的往返逐位可比。
4. **editor 侧**：`DataEnum` 的 context 换成 `Frame`（SO3 再加 `axis`）；`render_r3` / `render_so3` /
   `edit_drag` 跟着走；`FrameDelta` 带上 linear（"跟手"投影要用它）。
5. **SPEC**：把 `Controller` 一节的两个 `C` 改成 `{Frame, axis}`，并把"decompose E in C"改成
   "E 相对 C 分解"；`Isometry` 更名为 `Frame`。

## 进度

- [x] 0. 骨架连线（`agent-animation-render/src/bones.rs`，namespace 3，无 id pass）
- [x] 1. `Frame { origin, linear }` 进 `agent-editor`（`to_world`/`to_frame`/`vector`/`vector_back`），带镜像+非均匀缩放的往返测试
- [x] 2. `DataEnum::R3` 的 context 换成 `Frame`；gizmo 走 frame；所有调用点（含 `agent-editor-host`）
- [x] 3. R3 相对化：`edited = local.translation − rest_t`，`context = Frame{origin: 静止位置, linear: L_parent}`，写回是加法；删 `Parent`/`show`/`hide`/`parent_of`
- [x] 4. 拖动走 frame：新增 `screen_delta_to_frame_at(camera, origin, linear, ...)`，`edit_drag` 按 variant 取 `linear`；均匀缩放下 `FrameDelta` 不必改（两边同倍抵消）
- [x] 5. `linear · edited == 世界基` 的等价测试（human + 无 clip 镜像 rig，逐关节）
- [x] 6. SO3 相对化：`context = {linear, axis, scale}`、`edited = R0⁻¹·local.rotation`、写回 `R0·edited`；`decompose_in` 改成"常量 A 共轭到 axis + 局部分解"，`render_so3` 用 `linear·edited` 画当前基
- [x] 7. 清尾：`Frames`/`HALF_TURN_X`/`Rest`/`proper_rotation`/`rotation` 删除；`DataEnum::context_rotation()` 换成 `frame()`

## 6. SO3 这一刀要做的事（下一轮从这里开始）

目标形状（已写进 SPEC 与第三节）：

```
context = SO3Context { linear: Mat3, axis: Vec3 }
          linear = L_parent(t) · R0 · diag(S)
          axis   = 该关节局部空间里的 stick 方向（由轴规则的**世界**方向经 bind 线性逆映射而来）
edited  = R0⁻¹ · local.rotation
写回    = local.rotation = R0 · edited
```

改动清单（按依赖顺序，每步保持两边可编译）：

1. `agent-editor/src/controller.rs`：`SO3Context` 新类型；`DataEnum::SO3` 的 context 换掉；`decompose_in`/
   `swing_towards_in`/`twist_towards_in`/`drag_in` 改成"常量 A 共轭到 axis + 在局部空间分解"
   （`A = rotation_from_to(Z, axis)`，分解 `A⁻¹·edited·A`）。
2. `agent-editor/src/gizmo.rs::render_so3`：当前基 `M = context.linear · Mat3::from_quat(edited)`；
   静止箭头 `linear·axis`；当前 stick `M·axis`；拨盘平面垂直于 stick。
3. `agent-editor/src/input.rs::apply_controller_drag`：SO3 分支改收 `SO3Context`（不再只收四元数）。
4. `agent-editor/src/editor.rs::edit_drag`：SO3 分支的 `linear` 就是 `context.linear`。
5. `agent-animation/src/lib.rs`：`rest_frames` 塌成"每关节 `{linear, axis}`"；`build_group` 用新 context/edited；
   `edited_pose` 的 SO3 分支变成 `R0 · edited`；删 `Frames`/`HALF_TURN_X`/`Rest`/`proper_rotation`。
6. 测试：把 `a_swing_drag_keeps_the_twist_even_on_a_mirrored_joint` 与"镜像上骨头顺光标"扩到**全部 66 个关节**再动类型；
   新增 `edited == R0⁻¹ · local.rotation`。

安全网：`linear·edited == 世界基` 已对全部关节绿（第三步）；SO3 的拖动与 twist 两条既有测试也绿——
换类型前先把它们扩到全关节，换完再跑。

## 七、测试

| 测试 | 现状 | 钉住什么 |
|---|---|---|
| `edited == rest⁻¹ · local.rotation`（刷新后逐关节） | 红 | data 是 rig 自己的数，不是 proxy |
| 镜像关节上拖 SO3，骨头必须**顺着**光标（`dot > 0.9`） | 绿 | 改形状的过程中不能把它弄坏 |
| 镜像关节画出的关节 X 轴 == rig 的 X 轴（`linear·X`） | 红 | 呈现用的是真基，不是折叠后的旋转 |
| 逐一 commit 全部 group 后 `local` 逐位相等且 `!is_dirty()` | 红 | build 与 writeback 是互逆的（需要 `set_key` 早退） |
| R3 端点 == 关节世界位置（两套 rig） | 绿 | 已有，保留 |

注意：只做 round-trip 不够——旧代码的 build/writeback 天然互逆却整体错位。必须有一条**对着世界
对账**的测试。

## 八、风险

1. `FrameDelta::on_screen` 的"跟手"投影：`linear` 非正交后必须走 linear，漏了只在带缩放的关节上
   表现为拖拽过冲。
2. `linear` 奇异（某轴缩放为 0）→ `M⁻¹` 出 NaN 直通 key 值，需要 `is_finite` 拦截并给出**准确**
   的错误（不要复用 `ImportError::Influences`）。
3. `context.linear` 随父链变化 → refresh 时效；"父链在 refresh 与 commit 之间动过"必须拒绝提交
   （staleness guard），不是静默写。
4. 拾取不受影响（group 的世界位置不变），但 R3 在静止态长度为 0，不要再拿它当拾取目标。

## 九、被否决的方案（留档，避免回头再走一遍）

- **`Isometry` 加 `mirror: Bool3`**：镜像在世界侧不是轴对齐的符号，是矩阵的一部分；`Bool3`
  在组合后既表达不出剪切，也没有一处负责换算。它解决"记录"，不解决"一致"。
- **`Isometry` → `Transform { T, R, S }` 全局替换**：TRS 在组合下不封闭；让 SO3 的分解去吃一个
  带缩放的 context，只会把换算藏进类型的方法里，grep 不到、测不到。
- **SO3 的 context 只给 `linear`**：还缺 `axis`（局部 stick 方向）与 rest 的零点；现在由
  `linear`（含 `R0·S`）+ `axis` 两项构成，`edited` 自带零点。
- **SO3 的 data 保持世界朝向**：那样它必须靠 context 里的 socket 抵消父级运动（今天的做法），
  data 就成了 proxy——这正是本次要消除的东西。
