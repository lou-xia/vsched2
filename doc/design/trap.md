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
- 跨地址空间的用户 trap 由同一 per-CPU handler 在目标地址空间处理；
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
  ├── 同步 trap：直接处理；耗时/可能阻塞时新建普通任务
  ├── 跨 vspace：同一 handler 在唤醒前设置 pid，不新建 handler
  └── 完成后：K -> Ready；普通内核任务 -> 入队
```

- **队列**：每个 CPU 一条 `TrapWaitQueue`；队列条目为 `TrapInfo`、可选任务指针和 `is_shadow`。
  - `is_shadow`：用户态入口创建/取得 K 时置 `true`，普通内核任务置 `false`。用于handler的判断逻辑。
- **K 的取得**：OS trap 入口通过 `current_shadow_task()` 取得当前 CPU 的 K 并保存 trap 上下文；K 在内核私有数据中，用户态不可访问（Q-058）。
- **handler**：每个 CPU 一个，内核初始化时由 `TrapInfo::new_handler` 预创建并阻塞；数量固定为 `CPU_NUM`，之后只唤醒，不再创建。handler 属于预创建池，跨 vspace trap 也复用同一个 handler（Q-061）。
- **任务指针**：`TrapInfo` 关联的任务一定是内核任务（普通内核任务或影子任务 K），因此任务字段可跨地址空间访问；需要访问目标用户内存时，必须在目标地址空间的 trap 处理任务中进行。
- **异步系统调用**：当前不实现，因此没有第二条异步队列。

### vspace 规则

- handler 内部不调用 `switch_vspace`；
- 唤醒一个**未运行**的 handler 前，把它的 vspace 设置为当前 K 的 vspace；
- handler 正在运行时，不允许调度循环修改它的 vspace；
- 影子任务 K 的 trap 用 K 的 pid 判断目标 vspace；跨 vspace 时不新建任务：handler 未运行时，在唤醒前把它的 pid 设为 K.pid；handler 正在运行时，不修改其 vspace，trap 留在队列中，等它返回队列后再按目标 vspace 唤醒。
- 中断和普通内核任务的 trap 可由任意地址空间处理，不需要切换。

## 规则与不变量

### handler

- **I-01 per-CPU 队列/每核 handler**：每个 CPU 一条队列、一个 handler；handler 只在初始化时创建。
- **I-02 不阻塞**：handler 处理 trap 时不阻塞；只允许阻塞在“等待 trap 队列”上。

### handler的vspace

- **I-03 handler 不切换 vspace**：处理路径中不调用 `switch_vspace`。
- **I-04 `vspace`设置规则**：只有 handler 阻塞时，才把它的 pid 设置为 `CURRENT_VSPACE` 并唤醒；handler 正在运行时不修改其 vspace。
- **I-05 任意 vspace 处理**：中断，或关联任务不是影子任务时，handler 可在任意 vspace 处理。
- **I-06 影子任务 K**：用 K 的 pid 与 `CURRENT_VSPACE` 比较；不同则说明该 trap 需要在目标 vspace 处理，由同一 handler 在下次唤醒到目标 vspace 时处理，不新建 handler。

### `TrapInfo`与被trap任务

- **I-07 生命周期**：TrapInfo 中的任务在 trap 完成前保持有效；任务所属进程表项在仍有引用时不能被清理（Q-056）。
- **I-08 同步顺序**：同步 trap 处理完成后才恢复 K；K 的 `Ready` 由 handler 设置。

### 队列与清理

- **I-09 队列满**：`TrapWaitQueue` 满时直接 panic（Q-057）。
- **I-10 任务清理**：`Task::dealloc` 只在任务按状态机到达 `Exited` 后调用；OS 也按状态机维护时，任务不在其它队列，也不持有调度器锁（Q-032）。
- **I-11 用户栈**：`Context::into_user` 的接口不变；用户态栈池由调度模块管理，调度模块按 per-CPU 获取栈后传入 `into_user`（Q-035）。
- **I-12 上下文恢复接口**：`Task::context_type()` 返回 `Thread`/`Coroutine`/`Trap`；K 和内核任务被 trap（`Trap`）使用 `Task::restore_trap_context()`（执行 `sret`，特权级由保存的上下文决定）；`Thread` 使用 `restore_thread_context()`；`Context::into_user_context` 删除（Q-064）。

用户栈池的同步前提：

- 栈池及其同步结构必须按 CPU 隔离；只有数据按 CPU 分槽、但所有 CPU 共用一把锁，不满足“无多核并发”。
- 内核只会在 K 不存在时调用 `Context::into_user`；K 存在时先恢复 K，不进入用户调度器，因此同一核心不会出现内核 `into_user` 与用户调度器同时操作同一栈池。
- 若上述条件成立，用户态和内核态对用户栈池的访问没有额外同步问题。

## 路径/时序

### 1. trap 入队

见scheduling-loop/design.md的[trap入口](scheduling-loop/design.md#trap入口os-约定)与[`trap_entry`](scheduling-loop/design.md#trap_entry)。

### 2. handler 处理

见scheduling-loop/design.md的[trap_handler](scheduling-loop/design.md#trap_handler独立任务非调度循环)。

## 优先级与唤醒

- （与现有实现不同）`TrapWaitQueue` 不计入优先级，只有唤醒其对应的trap_handler后，trap_handler的优先级才会计入就绪队列的优先级。
- 休眠的 CPU 由时钟中断唤醒；不发送主动 IPI（Q-017）。空闲等待/idle 任务由 OS 实现，调度模块不管理（Q-063）。

## 接口影响

| 旧 | 新 | 理由 |
|---|---|---|
| 共享 handler 池，池空时 `new_handler` 新建 | 每 CPU 一个预创建 handler | 去掉动态创建路径 |
| handler 内部 `switch_vspace(pid)` | handler 不切换；跨 vspace 复用同一 handler，在阻塞/唤醒时设置 pid | 简化 handler 性质；handler 数量固定 |
| `TrapItem` 只有 `(TrapInfo, Task)` | 增加 `is_shadow` | 区分 K 与普通内核任务 |
| `TrapWaitQueue` 接入事件源 | 取消事件源，trap_handler通过放入就绪队列来唤醒 | D-0003 |
| 异步系统调用队列 | 当前不实现 | Q-022 暂不实现 |

## 实现约束

- Q-016 已关闭：沿用临时设计；多核情况下 `thread_entry` 进入调度器时切换到空栈。
- Q-057/Q-035/Q-032/Q-061/Q-063/Q-064 已关闭，结论见 I-09–I-12、handler 预创建规则和“idle 由 OS 实现”。

## 验证

- 用户 trap：K 入队、handler 唤醒、K `Ready`、`run_shadow_task` 恢复；
- 内核 trap：不经过 K，使用当前内核任务；
- handler 运行在其它 CPU/其它 vspace：不修改其 vspace；跨 vspace trap 由同一 handler 在返回队列后处理；
- handler 队列空时阻塞，队列非空时唤醒；
- 不动态创建 handler；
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
