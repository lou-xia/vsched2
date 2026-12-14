//! C3-03 审核：trap 队列是内核私有 per-CPU 资源，不是事件源，也不属于 Scheduler。
//! 依据：trap 设计 Q-071、C0 C3；handler 登记及唤醒在 C7 接入。

use heapless::Deque;
use spin::mutex::Mutex;

use crate::{TaskVirtImpl, TrapInfoVirtImpl, TRAP_WAIT_QUEUE_SIZE};

// C3-03 审核：只迁移存储位置；C6/C7 再增加 is_shadow，不提前实现完成/委派协议。
pub(crate) type TrapItem = (&'static TrapInfoVirtImpl, Option<&'static TaskVirtImpl>);

pub(crate) struct TrapWaitQueue {
    queue: Mutex<Deque<TrapItem, TRAP_WAIT_QUEUE_SIZE>>,
}

impl TrapWaitQueue {
    pub(crate) const fn new() -> Self {
        Self {
            queue: Mutex::new(Deque::new()),
        }
    }

    pub(crate) fn push_trap(
        &self,
        trap_info: &'static TrapInfoVirtImpl,
        task: Option<&'static TaskVirtImpl>,
    ) -> Result<(), TrapItem> {
        // C3-03 审核：不操作 Task/优先级；失败归还原条目，trap 入口按既定契约 panic。
        self.queue.lock().push_back((trap_info, task))
    }

    pub(crate) fn pop_trap(&self) -> Option<TrapItem> {
        // 消费者在解锁后处理请求，不持队列锁调用 handle 或任务状态接口。
        self.queue.lock().pop_front()
    }
}
