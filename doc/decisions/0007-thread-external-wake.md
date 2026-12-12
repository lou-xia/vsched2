---
status: accepted
applies_to:
  - src/api.rs
  - src/main_loop.rs
  - src/block_and_wake/waker.rs
---

# D-007：线程外部等待采用 Waker + park_current

## 背景

async-os 适配中发现，无法把所有阻塞队列都替换为 vsched2 的 block queue（async-os Q-011）：外部等待队列可能带有自己的对象键、超时和生命周期语义，vsched2 也无意提供通用的对象等待机制。

协程可以通过 `poll(cx)` 获得调度器 Waker，外部等待队列保存 Waker 后即可在事件到达时唤醒。线程没有 `poll`，缺少等价的登记/唤醒入口；如果直接保存裸任务指针并公开 `wakeup_task`，生命周期和重复唤醒难以约束。

需要决定：线程的外部等待是否复用 Waker 模型，以及是否引入具有所有权的 `unpark_task(Arc<Task>)` 形式。

## 决策

- 新增 `current_task_waker() -> Waker`：为当前线程或协程创建 Waker。
- 新增 `park_current()`：当前线程使用 `SchedAction::JustBlock` 停车，等待 Waker 唤醒。
- 外部等待队列保存 Waker，事件到达时直接调用 `Waker::wake()`。
- 线程和协程共用既有的 Waker 唤醒路径：`Blocked -> Ready` 入队；`Running -> SchedAction::Yield`。
- 不公开裸 `wakeup_task(*const Task)`；`wakeup_task` 继续作为 Waker 的内部实现。
- 不引入 `unpark_task(Arc<Task>)` 所有权模型，也不要求外部保存裸任务指针。
- Waker 保持非拥有型：不持有 Task 强引用；外部等待队列负责在任务退出或队列销毁前注销 Waker。
- 同一阻塞周期只支持一个 Waker；多个唤醒源需要额外的生命周期/取消协议。
- `JustBlock` 对线程有效，表示等待外部 Waker，而不是进入 block queue。

## 替代方案

- **公开 `wakeup_task(*const Task)`**：调用简单，但外部需要保存裸任务指针，生命周期和重复唤醒风险高；否决。
- **`unpark_task(Arc<Task>)` 消费所有权**：所有权更明确，但需要调度器/就绪队列接管强引用，且与现有 Waker 和 async-os 的非拥有模型不一致；否决。
- **线程继续只使用 block queue**：无法覆盖 async-os 的外部等待队列；否决。
- **外部等待队列自行轮询线程状态并 `push_task`**：绕过状态锁和调度器状态机，容易重复入队；否决。

## 后果

- 新增 `current_task_waker`/`park_current` 接口；C2 需要实现并验证。
- 线程停车使用 `JustBlock`，`thread_entry` 不再把 `JustBlock` 视为错误。
- 外部等待队列必须配合 Waker 生命周期：注销、单 Waker、提前唤醒。
- 仍不解决多个唤醒源/超时与 Waker 并存的完整协议；需要时另行设计。
- async-os Q-011 可按“协程和线程都使用 Waker；线程额外使用 park_current”收敛。

## 相关 Q/设计

- Q-077：本决定的问题与关闭结论。
- Q-011（async-os）：OS 等待队列与调度器阻塞队列的边界。
- [调度循环设计](../design/scheduling-loop/design.md)：`thread_entry` 的 `JustBlock` 路径。
- [OS 契约](../analysis/scheduler-refactor/os-contract.md)：`current_task_waker`/`park_current` 的调用约定。
- [Waker 实现](../../src/block_and_wake/waker.rs)：非拥有型 Waker 和状态转换。
