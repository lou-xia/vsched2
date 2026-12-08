---
status: draft
applies_to:
  - src/interface.rs
  - src/main_loop.rs
  - src/arch/riscv.rs
---

# Q-064：K 恢复使用哪个上下文接口

> 本文分析 `run_shadow_task` 恢复 K 保存的用户 trap 上下文时，应使用 `Task::restore_context` 还是 `Context::into_user_context`。结论是建议保留 `Context::into_user_context` 给 K 使用，但 Q-064 尚未关闭，需与 OS 实现确认。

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

## 建议

建议采用**方案 B**：

- `Context::into_user`：签名不变，语义改为进入 `uschedule` 第 1 步。
- `Context::into_user_context`：**保留**，契约改为“参数指向保存用户上下文的 `Task`；用于 K 的 trap 上下文恢复；不切换地址空间，调用前必须设置 `CURRENT_VSPACE` 和 `CURRENT_TASK`”。
- 删除 `run_thread_into_user`/`krun_utask`（普通用户线程不再由内核直接恢复），但保留 `into_user_context` 供 `run_shadow_task` 使用。
- `run_shadow_task`：`current_stack = K` 的栈 → K `Running` → `CURRENT_TASK = U` → 确保 `CURRENT_VSPACE = K.pid` → `Context::into_user_context(K)`。

这样 `Task::restore_context` 仍是“同特权级恢复”，`Context::into_user_context` 是“进入用户态”，两者职责不重叠。若 OS 侧希望只保留一个接口，则应明确选择方案 A，并把 `restore_context` 的契约改成“可跨特权级恢复”，同时删除 `into_user_context`；但这会扩大 `Task` 的语义，需单独评审。

## 待确认

- `into_user_context` 的 OS 实现是否确实使用传入的 `Task` 指针，而不是 `get_current_task()`；若不是，需修改实现或接口。
- `CURRENT_VSPACE`/地址空间切换由 `kschedule` 的 K `Ready` 分支还是 `run_shadow_task` 负责；两者只能选一个，且必须在 `into_user_context` 前完成。
- K 的栈与用户栈的切换边界：`current_stack = K` 的栈后，`into_user_context` 恢复用户 SP；需确认 K 的栈不会被用户上下文覆盖。

## 相关文档

- [Q-064](../../questions.md)
- [B2·C-01/C-02](b2-interface-changes.md)
- [调度循环设计](../../design/scheduling-loop/design.md)
- [内核影子任务](../../design/kernel-shadow-task.md)
