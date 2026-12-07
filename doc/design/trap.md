---
status: draft
applies_to:
  - src/interface.rs
  - src/main_loop.rs
  - src/schedule/trap_wait_queue.rs
---

# trap 处理

> 阶段 A4 的目标设计。同步 trap 使用 per-CPU `TrapWaitQueue` 和每核心一个预创建 handler；异步系统调用模块当前不实现。尚未实现代码。

## 问题/目标/非目标

**问题**：trap 可能发生在用户任务、内核任务或中断上下文；handler 可能在不同地址空间运行。需要明确 trap 入队、handler 唤醒、地址空间选择、原任务唤醒和生命周期。

**目标**：

- 每个核心一条 `TrapWaitQueue`，每核心一个预创建 `trap_handler`；
- handler 内部不切换地址空间；
- 跨地址空间的用户 trap 由目标地址空间的新任务处理；
- 保留同步 trap 的“先处理 trap，再恢复 K”顺序；
- 明确 TrapInfo/任务生命周期。

**非目标**：

- 不实现异步系统调用模块（Q-022 已关闭：当前暂不实现）；
- 不设计无锁化；
- 不展开 trap 原因对应的业务处理；
- 不实现抢占。

## 模型

```text
trap 入口
  └── TrapWaitQueue[cpu]（per-CPU）
        ├── TrapItem { trap_info, task: Option<Task>, is_shadow }
        └── 每核心一个 trap_handler（内核初始化时预创建，阻塞等待）

trap_handler
  ├── 同步 trap：处理/新建目标地址空间任务
  └── 完成后：K -> Ready；普通内核任务 -> 入队
```

- **队列**：每个 CPU 一条 `TrapWaitQueue`；队列条目为 `TrapInfo`、可选任务指针和 `is_shadow`。
- **handler**：每个 CPU 一个，内核初始化时预创建并阻塞；之后只唤醒，不新建。
- **任务指针**：`TrapInfo` 关联的任务一定是内核任务（普通内核任务或影子任务 K），因此任务字段可跨地址空间访问；需要访问目标用户内存时，必须在目标地址空间的新任务中进行。
- **异步系统调用**：当前不实现，因此没有第二条异步队列。

## 规则与不变量

- **I-01 per-CPU 队列/每核 handler**：每个 CPU 一条队列、一个 handler；handler 只在初始化时创建。
- **I-02 handler 不切换 vspace**：处理路径中不调用 `switch_vspace`。
- **I-03 唤醒规则**：只有 handler 阻塞时，才把它的 pid 设置为 `CURRENT_VSPACE` 并唤醒；handler 正在运行时不修改其 vspace。
- **I-04 任意 vspace 处理**：中断，或关联任务不是影子任务时，handler 可在任意 vspace 处理。
- **I-05 影子任务 K**：用 K 的 pid 与 `CURRENT_VSPACE` 比较；不同则新建目标地址空间任务，handler 不切换。
- **I-06 用户内存**：`TrapInfo::handle` 需要访问目标用户内存/栈/数据时，在目标地址空间的新任务中访问。
- **I-07 不阻塞**：handler 处理 trap 时不阻塞；只允许阻塞在“等待 trap 队列”上。
- **I-08 生命周期**：TrapInfo 中的任务在 trap 完成前保持有效；任务所属进程表项在仍有引用时不能被清理（Q-056）。
- **I-09 同步顺序**：同步 trap 处理完成后才恢复 K；K 的 `Ready` 由 handler 或新建任务设置。

## 路径/时序

### 1. trap 入队

1. `trap_entry` 保存上下文；
2. 用户态入口取得/复用 K，设置 `is_shadow = true`；
3. 普通内核任务设置 `is_shadow = false`；
4. 把 `TrapItem` 放入当前 CPU 的 `TrapWaitQueue`；
5. 若 handler 阻塞：设置其 pid 为 `CURRENT_VSPACE`，唤醒；不创建新 handler；
6. 进入 `push_prev_task`/`kschedule`。

### 2. handler 处理

1. handler 从当前 CPU 队列取 `TrapItem`；队列为空则阻塞等待；
2. 判断是否耗时/可能阻塞：
   - 不耗时：继续；
   - 耗时：新建任务处理，原任务唤醒由新任务负责；
3. 判断地址空间：
   - trap 是中断，或 `is_shadow == false`：可在当前 vspace 处理；
   - `is_shadow == true`：比较 K 的 pid 与 `CURRENT_VSPACE`；
     - 相同：直接处理；
     - 不同：新建目标地址空间任务处理，handler 不切换；
4. 若 `handle` 需要用户内存：在目标地址空间的新任务中访问；
5. 若原任务阻塞：置 `Ready`；
6. 原任务是普通内核任务：放回对应就绪队列；
7. 返回第 1 步。

## 优先级与唤醒

- `TrapWaitQueue` 非空时 handler 处于 active 优先级；队列空时降为 inactive，允许其它任务运行。
- 休眠的 CPU 由时钟中断唤醒；不发送主动 IPI（Q-017）。
- 同步 trap 的队列优先于普通任务；异步系统调用队列当前不存在。

## 生命周期

- handler 不会在处理 trap 期间阻塞，也不会被取消；
- K/被 trap 的内核任务在暂停期间保持有效；
- TrapInfo 引用任务/进程表项时，进程清理必须等待这些引用完成（Q-056）。

## 接口影响

| 旧 | 新 | 理由 |
|---|---|---|
| 共享 handler 池，池空时 `new_handler` 新建 | 每 CPU 一个预创建 handler | 去掉动态创建路径 |
| handler 内部 `switch_vspace(pid)` | handler 不切换；必要时新建目标地址空间任务 | 简化 handler 性质 |
| `TrapItem` 只有 `(TrapInfo, Task)` | 增加 `is_shadow` | 区分 K 与普通内核任务 |
| 异步系统调用队列 | 当前不实现 | Q-022 暂不实现 |

## 未决/待补

- Q-057：`TrapWaitQueue` 满时的处理策略（当前 `push_trap` 返回错误，入口侧处理待定）。
- Q-035：目标地址空间任务的用户栈分配/回收。
- Q-032：handler 任务/TrapInfo 的 dealloc 清理。
- Q-016：handler/任务栈的最终同步方案（A5）。

## 验证

- 用户 trap：K 入队、handler 唤醒、K `Ready`、`run_shadow_task` 恢复；
- 内核 trap：不经过 K，使用当前内核任务；
- handler 运行在其它 CPU/其它 vspace：不修改其 vspace，跨 vspace trap 新建目标任务；
- handler 队列空时阻塞，队列非空时唤醒；
- 不动态创建 handler；
- TrapInfo/任务生命周期覆盖处理；
- 队列满路径按待定策略验证；
- 无自动测试；实现时用场景走查 + 外部测例。

## 相关文档

- [调度循环设计](scheduling-loop/design.md)
- [内核影子任务](kernel-shadow-task.md)
- [通信设计](communication.md)
- [问题台账](../questions.md)：Q-017/Q-022/Q-024/Q-056。
