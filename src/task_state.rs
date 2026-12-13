//! C2-03 审核：集中状态锁的成对获取/释放，依据 OS 契约「状态/action 同步约定」。
//! 调用方先保护本核 IRQ；此 guard 不跨 poll/resched/恢复/非局部跳转。

use core::marker::PhantomData;

use crate::{SchedAction, Task, TaskState, TaskVirtImpl};

/// 短状态临界区；仅持有 OS 提供的锁 token，不解释其布局。
#[must_use]
pub(crate) struct TaskStateGuard<'a> {
    task: &'a TaskVirtImpl,
    token: *const (),
    _local: PhantomData<*mut ()>,
}

impl<'a> TaskStateGuard<'a> {
    pub(crate) fn new(task: &'a TaskVirtImpl) -> Self {
        Self {
            task,
            token: task.state_lock_acquire(),
            _local: PhantomData,
        }
    }

    pub(crate) fn state(&self) -> TaskState {
        self.task.state()
    }

    pub(crate) fn assert_task(&self, task: &TaskVirtImpl) {
        assert!(
            core::ptr::eq(self.task, task),
            "state guard belongs to another task"
        );
    }

    // C2-08 审核：提前通知只设置 Yield；已 Ready/Exited 不重复入队，也不覆盖退出意图。
    // 依据：通信设计的一对一唤醒流程、Q-076。
    pub(crate) fn notify(&self) -> bool {
        match self.state() {
            TaskState::Blocked => {
                self.set_action(SchedAction::JustBlock);
                self.set_state(TaskState::Ready);
                true
            }
            TaskState::Running => {
                if self.set_action(SchedAction::Yield) == SchedAction::Exit {
                    self.set_action(SchedAction::Exit);
                }
                false
            }
            TaskState::Ready | TaskState::Exited => false,
        }
    }

    pub(crate) fn set_state(&self, state: TaskState) -> TaskState {
        self.task.set_state(state)
    }

    pub(crate) fn set_action(&self, action: SchedAction) -> SchedAction {
        self.task.set_action(action)
    }

    // C2-06 审核：调用前已保存上下文；读取并清空 action 与最终状态决策使用同一锁。
    // 依据 run_task/thread_entry 时序；Blocked 的真正可观察发布点是 guard 解锁。
    // 返回队列号只供本次已保存上下文的交接使用，不持锁跨下一任务执行。
    pub(crate) fn finish(
        &self,
        result: Option<isize>,
        coroutine: bool,
    ) -> (TaskState, Option<u32>) {
        let action = self.set_action(SchedAction::JustBlock);
        let (state, queue) = if let Some(value) = result {
            self.task.set_return_value(value);
            (TaskState::Exited, None)
        } else {
            match action {
                SchedAction::Yield => (TaskState::Ready, None),
                SchedAction::Block(id) => (TaskState::Blocked, Some(id)),
                SchedAction::Exit => (TaskState::Exited, None),
                SchedAction::JustBlock if coroutine => (TaskState::Blocked, None),
                SchedAction::JustBlock => panic!("thread handoff requires an action"),
            }
        };
        self.set_state(state);
        (state, queue)
    }
}

impl Drop for TaskStateGuard<'_> {
    fn drop(&mut self) {
        self.task.state_lock_release(self.token);
    }
}
