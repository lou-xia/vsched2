---
status: decided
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
- 跨地址空间的用户 trap 由在该目标地址空间创建的子服务任务处理，handler 不切换地址空间；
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
        └── 每核心一个 handler（内核初始化时创建，循环取 TrapInfo）

handler（每 CPU 一个，不阻塞）
  ├── 简单 trap：直接处理
  ├── 耗时/可能阻塞/目标 vspace 不同：创建子服务任务
  └── 同一时间只处理一条 TrapInfo；不创建新 handler

子服务任务（不属于 handler 池）
  ├── 只处理一条 TrapInfo
  ├── 不访问 TrapWaitQueue
  ├── 可阻塞/中断；从创建起属于目标 vspace，不切换 vspace
  └── 完成后唤醒原任务（K -> Ready；普通内核任务 -> 入队）
```

- **队列**：每个 CPU 一条 `TrapWaitQueue`，位于内核私有 per-CPU 状态，不属于 `Scheduler`；队列条目为 `TrapInfo`、可选任务指针和 `is_shadow`（Q-071）。
  - `is_shadow`：用户态发生的内核态 trap 创建/取得 K 时置 `true`，普通内核任务置 `false`。`privilege == 1` 的用户态中断不在本轮范围。用于 handler 的判断逻辑。
- **K 的取得**：OS 创建每 CPU K 并调用 `register_shadow_task(cpu_id, task) -> bool` 登记；用户态发生的内核态 trap 入口通过 `current_shadow_task()` 取得当前 CPU 已登记的 K 并保存 trap 上下文；K 在内核私有数据中，用户态不可访问（Q-058/Q-072）。
- **handler**：每个 CPU 一个，OS 在内核初始化时创建；OS 调用 `register_trap_handler(cpu_id, task) -> bool` 把它交给调度器，调度器校验唯一并阻塞到对应 trap 队列；循环从 `TrapWaitQueue` 取 TrapInfo；不阻塞；数量固定为 `CPU_NUM`，之后不再创建。`TrapInfo::new_handler` 删除（Q-070）。
- **子服务任务**：handler 在耗时、可能阻塞或目标 vspace 不同时，通过 `TrapInfo::handle` 创建；只处理一条 TrapInfo，不访问 `TrapWaitQueue`，不属于 handler 池；可阻塞/中断，但从创建起属于目标 vspace，不在任务内切换 vspace。可以在一个 vspace 中创建属于另一个 vspace 的子服务任务。
- **完成发布**：`TrapInfo::handle` 返回 `1` 时，子服务任务持有 `task` 和 `is_shadow`，完成后调用 `complete_trap(task, is_shadow) -> bool`。`is_shadow = true` 时只把 K 置 `Ready`，不放入就绪队列；`false` 时置 `Ready` 并放回内核调度器。`task`/参数按本次完成发布的所有权转移使用：调用后子服务任务不得再次使用该指针或重复调用；TrapInfo 生命周期仍按 Q-056。
- **任务指针**：`TrapInfo` 关联的任务一定是内核任务（普通内核任务或影子任务 K），因此任务字段可跨地址空间访问；需要访问目标用户内存时，在目标 vspace 的子服务任务中进行。
- **异步系统调用**：当前不实现，因此没有第二条异步队列。

### vspace 规则

- handler 内部不调用 `switch_vspace`；
- 唤醒一个**未运行**的 handler 前，把它的 pid 设置为当前 K 的 vspace；
- handler 正在运行时，不允许调度循环修改它的 vspace；
- 影子任务 K 的 trap 用 K 的 pid 判断目标 vspace：
  - 与 `CURRENT_VSPACE` 相同：handler 直接处理；
  - 不同：handler 不切换 vspace；创建一个属于目标 vspace 的子服务任务来处理该 trap（该任务在创建后始终在该 vspace 中运行，不在任务内切换 vspace）；
- 中断和普通内核任务的 trap 可由任意地址空间处理，不需要切换；
- 子服务任务可以在目标 vspace 运行、阻塞和恢复原任务；它不切换 vspace。

## 规则与不变量

### handler

- **I-01 per-CPU 队列/每核 handler**：每个 CPU 一条队列、一个 handler；handler 只在初始化时创建。
- **I-02 不阻塞**：handler 处理 trap 时不阻塞；只允许阻塞在“等待 trap 队列”上。
- **I-02a 唤醒责任**：handler 调用 `TrapInfo::handle(task, is_shadow)`；返回 `0` 表示未委派、处理成功，handler 负责唤醒原任务；返回 `1` 表示已委派给子服务任务，handler 不再唤醒，由子服务任务在完成后调用 `complete_trap(task, is_shadow)` 完成发布；返回 `-1` 表示失败，handler 暂时 panic（Q-075/Q-078）。

### handler 的 vspace

- **I-03 handler 不切换 vspace**：处理路径中不调用 `switch_vspace`。
- **I-04 `vspace`设置规则**：只有 handler 阻塞时，才把它的 pid 设置为 `CURRENT_VSPACE` 并唤醒；handler 正在运行时不修改其 vspace。
- **I-05 任意 vspace 处理**：中断，或关联任务不是影子任务时，handler 可在任意 vspace 处理。
- **I-06 影子任务 K**：用 K 的 pid 与 `CURRENT_VSPACE` 比较；不同则说明该 trap 需要在目标 vspace 处理，由 handler 创建属于目标 vspace 的子服务任务；handler 不切换 vspace，也不新建 handler；子服务任务本身也不在任务内切换 vspace。

### `TrapInfo`与被trap任务

- **I-07 生命周期**：TrapInfo 中的任务在 trap 完成前保持有效；任务所属进程表项在仍有引用时不能被清理（Q-056）。
- **I-08 同步顺序**：同步 trap 处理完成后才恢复 K；K 的 `Ready` 由 handler 或子服务任务设置。

### 队列与清理

- **I-09 队列满**：`TrapWaitQueue` 满时直接 panic（Q-057）。
- **I-10 任务清理**：`Task::dealloc` 只在任务按状态机到达 `Exited` 后调用；OS 也按状态机维护时，任务不在其它队列，也不持有调度器锁（Q-032）。
- **I-11 栈池**：`Context::into_user` 的接口不变；用户栈池由调度模块管理，调度模块按 per-CPU 获取栈后传入 `into_user`（Q-035）。内核栈池同样按 CPU 隔离并改为内核私有数据，删除 VVAR 中的 `KERNEL_STACKS`（Q-019）。
- **I-12 上下文恢复接口**：`Task::context_type()` 返回 `Thread`/`Coroutine`/`Trap`；K 和内核任务被 trap（`Trap`）使用 `Task::restore_trap_context()`（执行 `sret`，特权级由保存的上下文决定）；`Thread` 使用 `restore_thread_context()`；`Context::into_user_context` 删除（Q-064）。
- **I-13 子服务任务**：子服务任务只处理一条 TrapInfo，不访问 `TrapWaitQueue`，不属于 handler 池；可阻塞/中断，但从创建起属于目标 vspace，不在任务内切换 vspace；可以在一个 vspace 中创建属于另一个 vspace 的子服务任务；**完成后调用 `complete_trap(task, is_shadow)` 发布原任务：K 置 `Ready`（不入队），普通内核任务置 `Ready` 并入队；随后释放自己，handler 不重复唤醒**。

### idle 的 trap

- idle 是内核任务（pid = 0），不进入 `TrapWaitQueue` 的 `TrapItem.task`（idle 自身被中断时，`is_shadow = false`）。
- idle 被中断时，trap 上下文保存在 idle 自己的 TCB，不保存到 K；`trap_entry` 参数 1 且 `IN_KERNEL == true` 时，idle 状态置 `Ready`，但不放回就绪队列，由内核调度器在无任务时重新选择。
- **I-14 idle 不入队**：idle 不进就绪/阻塞队列，不贡献最高优先级；K 为 `Ready` 时优先恢复 K。只有就绪队列和接收队列都取不到任务时才选 idle。

栈池的同步前提：

- 栈池及其同步结构必须按 CPU 隔离；只有数据按 CPU 分槽、但所有 CPU 共用一把锁，不满足“无多核并发”。
- 内核只会在 K 不存在时调用 `Context::into_user`；K 存在时先恢复 K，不进入用户调度器，因此同一核心不会出现内核 `into_user` 与用户调度器同时操作同一栈池。
- 用户栈池和内核栈池都按 CPU 隔离；内核栈池改为内核私有数据，删除 VVAR 中的 `KERNEL_STACKS`（Q-019）。若上述条件成立，用户态和内核态对栈池的访问没有额外同步问题。

## 路径/时序

### 1. trap 入队

见scheduling-loop/design.md的[trap入口](scheduling-loop/design.md#trap入口os-约定)与[`trap_entry`](scheduling-loop/design.md#trap_entry)。

### 2. handler 处理

见scheduling-loop/design.md的[trap_handler](scheduling-loop/design.md#trap_handler独立任务非调度循环)。

## 优先级与唤醒

- （与现有实现不同）`TrapWaitQueue` 不计入优先级，只有唤醒其对应的 trap_handler 后，trap_handler 的优先级才会计入就绪队列的优先级。
- 休眠的 CPU 由时钟中断唤醒；不发送主动 IPI（Q-017）。空闲等待/idle 任务由 OS 实现，调度模块不管理（Q-063）。

## 接口影响

| 旧 | 新 | 理由 |
|---|---|---|
| 共享 handler 池，池空时 `new_handler` 新建 | OS 每 CPU 创建一个 handler，调用 `register_trap_handler(cpu_id, task) -> bool` 登记；调度器不再创建 handler | 去掉动态创建路径，统一 OS 创建/调度器登记（Q-070） |
| handler 内部 `switch_vspace(pid)` | handler 不切换；跨 vspace 时创建属于目标 vspace 的子服务任务 | 简化 handler 性质；子服务任务在目标 vspace 中创建并运行 |
| `TrapInfo::handle` 返回 `()` | 返回 `isize`：`0` 未委派/由 handler 唤醒，`1` 已委派/由子服务任务唤醒，`-1` 失败 | 明确委派后的唤醒责任，避免 handler 重复唤醒 |
| `TrapItem` 只有 `(TrapInfo, Task)` | 增加 `is_shadow` | 区分 K 与普通内核任务 |
| 只有 handler | handler + 子服务任务两种角色 | 处理耗时/阻塞/跨 vspace 的 trap，不让 handler 阻塞 |
| `TrapWaitQueue` 接入事件源 | 取消事件源，trap_handler通过放入就绪队列来唤醒 | D-0003 |
| 异步系统调用队列 | 当前不实现 | Q-022 暂不实现 |

## 实现约束

- Q-016 已关闭：沿用临时设计；多核情况下 `thread_entry` 进入调度器时切换到空栈。
- Q-057/Q-035/Q-032/Q-061/Q-063/Q-064/Q-070 已关闭，结论见 I-09–I-12、handler 预创建规则和“idle 由 OS 实现”。

## 验证

- 用户 trap：K 入队、handler 唤醒、K `Ready`、`run_shadow_task` 恢复；
- 内核 trap：不经过 K，使用当前内核任务；
- handler 运行在其它 CPU/其它 vspace：不修改其 vspace；跨 vspace trap 由属于目标 vspace 的子服务任务处理；
- handler 队列空时阻塞，队列非空时唤醒；
- 不动态创建 handler；耗时/阻塞/跨 vspace 只创建子服务任务；
- TrapInfo/任务生命周期覆盖处理；
- 队列满时 panic；
- 无自动测试；实现时用场景走查 + 外部测例。

## 未决 Q

暂无。

## 相关文档

- [调度循环设计](scheduling-loop/design.md)
- [内核影子任务](kernel-shadow-task.md)
- [通信设计](communication.md)
- [问题台账](../questions.md)：Q-017/Q-022/Q-024/Q-056。
