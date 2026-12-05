---
status: draft
applies_to:
  - src/interface.rs
  - src/api.rs
  - src/main_loop.rs
  - src/schedule/trap_wait_queue.rs
---

# IRQ 接口

> 阶段 A1 的目标设计。Q-055 已决定方向；本文细化接口、状态和 vtable 初始化。当前代码尚未按此实现。

## 问题/目标/非目标

**问题**：vDSO 共享代码在用户态和内核态使用同一个二进制，不能按编译目标选择 `kernel_guard::IrqSave` 的实现；用 `IN_KERNEL` 判断又需要在开中断下读 per-CPU 数据，可能取到旧 CPU 的值。

**目标**：

- 用 `Irq` interface 替代共享代码中的 `kernel_guard::IrqSave`；
- 用户态实现为 no-op，内核态实现执行架构的关/开中断；
- 用 `usize` 保存和恢复中断状态；
- vtable 沿用现有“特权级 + 地址空间”选择机制；
- 让共享代码不再直接依赖 `kernel_guard`。

**非目标**：

- 不改变中断控制器、IPI 或硬件中断处理；
- 不设计无锁化；
- 不定义用户态信号/抢占模型；
- 不在本文写实现步骤或代码。

## 模型

```text
共享代码（用户态执行）
  Irq::disable() ──> 用户态 vtable（no-op）

共享代码（内核态执行）
  Irq::disable() ──> 内核态 vtable（kernel_guard / arch）
                         │
                         └──> 返回 usize
  Irq::restore(state) ──> 恢复该状态
```

### 接口

```rust
pub trait Irq {
    fn disable() -> usize;
    fn restore(state: usize);
}
```

- 中断状态直接用 `usize`；`kernel_guard::IrqSave::State` 当前也是 `usize`，不需要额外封装。
- 调用方只负责保存并原样传回，不解释内部位。
- 用户实现返回一个固定状态并忽略 `restore`。
- `Irq` 使用 `trait_interface!` 生成 vtable；接口函数是无 `self` 的关联函数。

## 规则与不变量

- **I-01 共享代码不依赖 `kernel_guard`**：`api`、`main_loop`、`trap_wait_queue` 只通过 `Irq` 接口开关中断；`kernel_guard` 只出现在内核实现内部。
- **I-02 用户态不执行特权指令**：用户态 vtable 的 `disable`/`restore` 不得访问 `sstatus`/`csr` 或执行 `cli`/`sti`。
- **I-03 状态原样恢复**：`restore` 只接受同一实现返回的 `usize`；不能把用户态状态传给内核实现。
- **I-04 vtable 隔离**：用户态和内核态各自初始化自己的 vtable；选择沿用现有特权级 + 地址空间机制，不新增运行时判断。
- **I-05 上下文一致**：`Task::set_irq_state/get_irq_state` 使用 `usize`，任务上下文保存/恢复时保持一致。
- **I-06 初始化顺序**：任何共享代码调用 `Irq` 前，当前特权级的 vtable 必须已初始化。

## 路径/时序

### 内核态

1. 内核实现调用 `kernel_guard::IrqSave::acquire()`；
2. 把其 `State` 作为 `usize` 返回；
3. 共享代码保存 `usize` 到任务/局部变量；
4. 恢复时调用 `Irq::restore(state)`；
5. 内核实现把 `usize` 转回 `IrqSave::State` 并恢复。

### 用户态

1. 用户态 vtable 的 `disable` 返回固定 `usize`；
2. `restore` 不做任何事；
3. 用户态不能借此屏蔽内核抢占；用户态临界区仍依赖调度器的交接协议。

## vtable 初始化

- `trait_interface!` 生成 `init_vtable_Irq(disable, restore)`；
- **内核态**：在调用 `kernel_init` 之前注册内核实现；
- **用户态**：在使用调度器的其它功能之前注册用户实现；
- 内核实现内部使用 `kernel_guard`，用户实现保持 no-op。

## `resched` 与 `take_current_stack`

- `take_current_stack` 保留“调用时内核态关中断”的约定。
- `Task::resched` 现有文档也要求调用时已关中断。
- 当前调度 API 中的 `resched` 调用点：
  - `yield_now`：先获取 IRQ guard，再调用；符合。
  - `block`：先获取 IRQ guard，再调用；符合。
  - `exit`：没有获取 IRQ guard 就调用；**当前不符合 `resched` 的关中断约定**。
- 因此不能直接断言“所有调用者都已关中断”。需要先处理 `exit`：在调用 `resched` 前获取 IRQ guard，或明确修改该 API 的约定。
- `exit` 修正后，`resched` 的实现可以直接调用 `take_current_stack`，不必再额外包一层关中断。
- 上文“关中断”均指内核态；用户态通过可重入设计保证正确性，不要求关中断。

## 接口影响

| 旧 | 新 | 理由 |
|---|---|---|
| `kernel_guard::IrqSave` 在共享代码中 | `Irq` interface | 共享代码不能按编译目标选择实现 |
| `<IrqSave as BaseGuard>::State`（`usize`） | `usize` | 接口没有多态，不需要额外状态类型 |
| `Task::set_irq_state/get_irq_state` 使用 `IrqSave::State` | 使用 `usize` | 与接口状态一致 |
| 用户态/内核态共用编译时实现 | 两套 vtable | 用户态 no-op，内核态执行特权指令 |
| 共享代码直接依赖 `kernel_guard` | 仅内核实现依赖 | 缩小共享代码的架构依赖 |

## 验证

- 用户态调用 `Irq` 不执行特权指令；
- 内核态 `disable/restore` 正确保存并恢复中断状态；
- 任务上下文保存/恢复时 `usize` 状态一致；
- 嵌套 disable/restore 不丢失状态；
- 共享代码中不再直接使用 `kernel_guard::IrqSave`；
- `exit` 修正后，所有 `resched` 调用点都在内核态关中断；
- 构建通过；无自动测试的部分用场景走查。

## 相关文档

- [Q-055](../questions.md)：IRQ 实现选择。
- [调度循环外 API 分析](../analysis/reentrancy/outside-loop-apis.md)：哪些 API 需要 IRQ guard。
- [共享调度器模块代码实现设计](<../draft/新版设计/共享调度器模块代码实现设计.md>)：vtable/私有数据机制。
- [interface.rs](../../src/interface.rs)：现有 `Task` 接口和 vtable 宏用法。
