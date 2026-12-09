---
status: concluded
applies_to:
  - src/interface.rs
  - src/main_loop.rs
  - src/arch/riscv.rs
---

# Q-064：K 恢复使用哪个上下文接口

> 本文分析 `run_shadow_task` 恢复 K 保存的用户 trap 上下文时使用哪个接口。最终决定：拆分线程/trap 上下文恢复接口，K 与内核任务被 trap 使用 trap 接口，删除 `Context::into_user_context`；Q-064 已关闭。

## 问题

目标设计中，用户任务 U 被 trap 后上下文保存在 per-CPU 影子任务 K 中；handler 完成后 `kschedule` 调用 `run_shadow_task`，要求：

1. 回收/切换调度器栈；
2. `current_stack = K` 的栈；
3. K 的 `TaskState = Running`；
4. `CURRENT_TASK = U`；
5. 恢复 K 保存的用户 trap 上下文；
6. 返回用户任务内部继续运行。

第 5 步需要从内核态回到用户态，同时恢复 K 中的 trap 上下文。候选接口有两个。

## 现行接口

| 接口 | 现行约定 | 现有调用点 |
|---|---|---|
| `Task::restore_context()` | 恢复寄存器上下文（可能为线程上下文或 trap 上下文）；不需切换地址空间，不需设置当前栈。[interface.rs:57](../../../src/interface.rs#L57) | `run_task` 的线程分支，恢复内核线程上下文。[main_loop.rs:888](../../../src/main_loop.rs#L888) |
| `Context::into_user_context(task)` | 在调度中进入用户态寄存器上下文；参数指向外部定义的 `Task`。[interface.rs:114](../../../src/interface.rs#L114) | `run_thread_into_user`，内核直接恢复用户线程。[main_loop.rs:905](../../../src/main_loop.rs#L905) |

补充：`doc/draft/新版设计/共享调度器模块代码实现设计.md` 把 `restore_context` 描述为“一定在与当前任务相同的特权级中调用”，把 `into_user_context` 描述为“切换到用户态的寄存器上下文”。这条旧描述对判断很关键：K 是内核任务，但保存的是用户 trap 上下文，恢复它需要特权级切换。

## 两个方案

### 方案 A：`K.restore_context()`

- 优点：K 是 `Task`，上下文在 K 中；接口单一，不需要 `Context::into_user_context`。
- 风险：
  - `restore_context` 现在用于内核线程，约定是“同特权级恢复”；让它对 K 执行 `sret`/`iret` 会把“恢复寄存器”和“特权级切换”混在一个方法里。
  - `restore_context` 的文档明确“不需切换地址空间，不需设置当前栈”；K 的地址空间/栈仍需 `run_shadow_task` 另外处理。
  - OS 的 `Task` 实现需要根据 TCB 中的上下文类型决定是否切换特权级；`is_coroutine()` 不足以表达“用户 trap 上下文”。
  - 若实现错误，可能在内核态恢复用户寄存器，造成特权级/栈错误。
- 适用条件：把 `restore_context` 的契约改成“恢复保存的上下文，并返回该上下文所属的特权级”；这样 `run_task` 和 `run_shadow_task` 都能调用，但语义变宽。

### 方案 B：`Context::into_user_context(K)`

- 优点：
  - 该接口本来就是“进入用户态寄存器上下文”，负责特权级切换；K 的上下文正是用户 trap 上下文。
  - `Task::restore_context` 保持“同特权级恢复”的窄语义，不需要按 TCB 类型猜是否 `sret`。
  - 与现行 `run_thread_into_user` 的机制一致：内核先切换地址空间、设置 `CURRENT_TASK`，再调用 `into_user_context` 恢复用户上下文。
- 风险/需要补的约定：
  - 参数当前文档写“在内核态调度到用户线程后使用”；K 不是用户线程，需要把契约改为“参数指向保存用户上下文的 `Task`（K 或用户线程）”。
  - 调用时 `CURRENT_TASK = U`，但传入的是 K；OS 实现必须使用参数中的 K，而不是重新读 `CURRENT_TASK`。
  - `into_user_context` 不切换地址空间；`run_shadow_task` 必须先确保 `CURRENT_VSPACE = K.pid` 并完成地址空间切换（可由 `kschedule` 的 K `Ready` 分支完成）。
  - `current_stack` 要设为 K 的栈；用户栈由 K 的 trap 上下文恢复。
- 适用条件：保留 `Context::into_user_context`，只删除“内核直接运行普通用户线程”的 `krun_utask`/`run_thread_into_user` 路径；K 是它唯一的调用者。

## 最终决定

采用“拆分恢复接口”的方案，而不是保留 `into_user_context` 或让 `restore_context` 猜类型：

- `Task::restore_thread_context()`：恢复线程上下文，同特权级。
- `Task::restore_trap_context()`：恢复 trap 上下文，执行 `sret`/`iret`；恢复后的特权级由保存的上下文决定。
- 新增 `ContextType { Thread, Coroutine, Trap }` 和 `Task::context_type() -> ContextType`，取代 `is_coroutine()`；`run_task` 据此选择协程分支、`restore_trap_context()` 或 `restore_thread_context()`，避免 OS 按 TCB 类型猜语义。
- `Context::into_user_context`：删除，其功能由 `Task::restore_trap_context()` 替代。
- K 恢复：`run_shadow_task` 调用 `K.restore_trap_context()`；K 固定是 trap 上下文，不需要查询。
- 内核任务被 trap：`run_task` 按 `context_type()` 分支：`Trap` 调用 `restore_trap_context()`，`Thread` 调用 `restore_thread_context()`，`Coroutine` 走 `poll`。
- 地址空间切换：K 的恢复路径在 `kschedule` 的 K `Ready` 分支中按 K.pid 切换地址空间并更新 `CURRENT_VSPACE`，与“内核任务选择后的地址空间切换”对应；`restore_trap_context` 本身不切换地址空间。
- `run_shadow_task` 顺序：回收空栈 → `current_stack = K` 的栈 → K `Running` → `CURRENT_TASK = U` → `K.restore_trap_context()`。

## 待确认

- `ContextType` 的枚举名/变体名（`Thread`/`Coroutine`/`Trap`）在实现时可微调；语义固定为三类上下文。
- `restore_trap_context` 的契约：不切换地址空间、不设置当前栈；调用前由 `kschedule`/`run_shadow_task` 设置 `CURRENT_VSPACE`、`CURRENT_TASK` 和 `current_stack`。
- K 的地址空间切换放在 `kschedule` 的 K `Ready` 分支；`switch_vspace(K.pid())` 与 `CURRENT_TASK` 的先后顺序按现有 `switch_vspace` 约定核对。
- `restore_trap_context` 在 32 位目标上的 `sret`/`iret` 差异需按架构实现。
- Q-003 原结论“保持 `restore_context` 不改名”被本决定部分覆盖：`restore_context` 拆为 `restore_thread_context`/`restore_trap_context`，其余 `Task` 接口不变。

## 相关文档

- [Q-064](../../questions.md)
- [B2·C-01/C-02](b2-interface-changes.md)
- [调度循环设计](../../design/scheduling-loop/design.md)
- [内核影子任务](../../design/kernel-shadow-task.md)
