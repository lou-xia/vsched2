//! 指示当前状态的全局变量
//!

use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};

use lazyinit::LazyInit;
use spin::mutex::SpinMutex;
use vdso_helper::{get_vvar_data, log::warn, vvar_data};

use crate::block_and_wake::block_queue::BlockQueues;
// C5-08 审核：共享数组只含内联锁、计数和不透明等待条目；不引用本地 BlockQueues。
use crate::block_and_wake::shared_queue::SharedBlockQueues;
use crate::{
    interface::{SMPVirtImpl, TaskVirtImpl, UserData, UserDataVirtImpl, CPU_NUM, SMP},
    schedule::{
        process_info::ProcessInfoTable, receive_queue::ReceiveQueues, scheduler::Scheduler,
        trap_wait_queue::TrapWaitQueue,
    },
    stack::StackHandler,
};

// / 当前栈变量以栈底指针形式存储，实现为perCPU的私有数据。
// /
// / 通过每个地址空间提供的`Stack::alloc`和`Stack::dealloc`管理。
// /
// / 通过比较栈顶寄存器与当前变量中存储的栈底指针，可以得知调度器当前在空栈还是非空栈上运行。进而决定是否回收/切换栈。
// pub(crate) static CURRENT_STACK: [AtomicPtr<()>; CPU_NUM] = [AtomicPtr::new(null_mut()); CPU_NUM];

vvar_data! {
    /// 当前任务以指针形式存储，且使用已初始化的虚函数表调用当前任务的方法。
    ///
    /// 实现为perCPU的共享数据。
    ///
    /// 虽然该变量跨地址空间共享，但当前任务相关的方法只会在任务所在的地址空间（可能为用户态或内核态）中调用。
    CURRENT_TASK: [AtomicPtr<()>; CPU_NUM],
    /// C7-02 审核：旧等待槽暂留给 C9 清理，现已不创建对象，不是 trap handler。
    /// C9 登记 idle 前旧 WFI 路径明确拒绝，不允许使用空指针构造任务。
    SCHEDULER_WAIT_CONTEXT: [AtomicPtr<()>; CPU_NUM],
    /// 指示每个核心是否将要或正在休眠，实现为perCPU的共享数据。
    ///
    /// 在`wait_for_runnable_task`进入休眠前的第二次调度器检查之前设置为`true`；
    /// 若第二次检查发现有任务而无需休眠，则在返回前清除为`false`。
    ///
    /// 唤醒核心的IPI逻辑根据该变量判断哪些核心在睡眠（尚未实现）；
    /// `trap_entry`也通过检查该变量判断中断上下文是否在调度器中，并在检查后将其清除。
    IS_SLEEPING: [AtomicBool; CPU_NUM],
    /// 当前位于用户态或内核态，实现为perCPU的共享数据。
    ///
    /// ## 设置`IN_KERNEL`的时机
    ///
    /// - 调度器入口
    ///     - `trap_entry`：根据当前所处特权级设置。
    ///     - `thread_entry`：线程让出时的特权级一定等于线程的特权级，在调度器出口时已经设置了，因此无需设置。
    ///     - `run_task`（协程让出）：无需设置，理由同线程让出。
    /// - 调度器出口
    ///     - `run_task`：任务的特权级一定等于当前特权级，因此无需设置。
    ///     - `krun_utask`：设置为`false`。
    ///
    /// ## 两种特权级
    ///
    /// - 若需获取当前所处的特权级，使用`IN_KERNEL`，也可以使用`schedule_loop`中设置的特定寄存器。
    /// - 若需获取`current_task`的特权级，使用`get_current_task().is_kernel()`。
    ///
    /// 两者不一定相同，例如从用户态任务trap到内核的情况，`IN_KERNEL = true`，`get_current_task().is_kernel() = false`。
    IN_KERNEL: [AtomicBool; CPU_NUM],
    /// 以进程号表示的当前地址空间，实现为perCPU的共享数据。
    ///
    /// 进程号即为全局进程表中的索引。
    ///
    /// 若位于内核，则进程号为当前地址空间所属进程的进程号。
    /// （这一点与调度器中不同，因为同一个调度器可以包含属于多个地址空间的内核态任务。）
    ///
    /// 该变量同时指示了当前地址空间和当前调度器，因此当两者产生分歧时，该变量的行为如下：
    ///
    /// 1. 当前在内核，下一任务为用户任务时，当前地址空间和当前调度器统一。在修改CURRENT_VSPACE后立刻切换地址空间，
    /// 之后从地址空间中获取用户调度器，并取出用户任务。
    /// 2. 当前在内核，下一任务为内核任务时，CURRENT_VSPACE设置为内核任务所在的地址空间所属进程的进程号后立刻切换地址空间。
    /// 仅在该内核任务所在的地址空间也为内核空间时，CURRENT_VSPACE为0。
    /// 3. 当前在用户态，由于其它调度器优先级更高而即将陷入内核时：先将CURRENT_VSPACE设置为下一个任务所在调度器的pid，
    /// 进入内核后，再参照第1、2条的情况，进行CURRENT_VSPACE的修正和地址空间的实际切换，
    /// 之后CURRENT_VSPACE即代表当前的地址空间。
    CURRENT_VSPACE: [AtomicUsize; CPU_NUM],
    /// 全局进程表，实现为非perCPU的共享数据。
    ///
    /// 存储了进程的最高优先级（全局共享）和地址空间（仅内核态访问），且承担了分配进程号的功能。
    PROCESS_INFO_TABLE: ProcessInfoTable,
    /// C5-03 审核：Q-065 的独立接收队列数组；元素指针只由目标域解释，队列本体不含堆指针。
    /// Default 必须初始化槽序号；OS 重建 VVAR 后按新大小映射，不能只清零或复用旧布局。
    RECEIVE_QUEUES: ReceiveQueues,
    /// C5-08 审核：通信 I-09 的共享批处理等待；必须随新版 VvarData Default 构造。
    SHARED_BLOCK_QUEUES: SharedBlockQueues,
}

// C4-02 审核：Q-019/B2 S-04～S-05 要求删除 VVAR 槽，改用内核映射私有数据。
// 用户映射可能有同名静态副本，但不发布内核指针，也不初始化内核栈池。
pub(crate) static KERNEL_SCHEDULER: AtomicPtr<Scheduler> = AtomicPtr::new(core::ptr::null_mut());
pub(crate) static KERNEL_STACKS: [LazyInit<SpinMutex<StackHandler>>; CPU_NUM] =
    [const { LazyInit::new() }; CPU_NUM];

// C6-03 审核：Q-058/Q-072；仅内核映射初始化，不进入 vvar_data!，用户副本始终为空。
#[cfg(any(feature = "vdso_only", test))]
pub(crate) static SHADOW_TASKS: crate::shadow::ShadowTasks<CPU_NUM> =
    crate::shadow::ShadowTasks::new();

// C7-01 审核：Q-070；每 CPU 一项的内核私有登记，不向 VVAR 发布 handler 指针。
#[cfg(any(feature = "vdso_only", test))]
pub(crate) static TRAP_HANDLERS: crate::trap_handler::TrapHandlers<CPU_NUM> =
    crate::trap_handler::TrapHandlers::new();

// C4-02 审核：旧路由在 C8 前仍有降级分支；空指针应明确拒绝，不能构造无效引用。
pub(crate) fn get_kernel_scheduler() -> &'static Scheduler {
    let ptr = KERNEL_SCHEDULER.load(Ordering::Acquire);
    assert!(
        !ptr.is_null(),
        "kernel scheduler is not initialized in this mapping"
    );
    unsafe { &*ptr }
}

pub(crate) fn get_current_task() -> &'static TaskVirtImpl {
    let cpu_id = SMPVirtImpl::cpu_id();
    // warn!("get_current_task: cpu_id: {}", cpu_id);
    let mut_ptr = get_vvar_data!(CURRENT_TASK)[cpu_id].load(Ordering::Acquire);
    unsafe { TaskVirtImpl::from_mut(mut_ptr) }
}

pub(crate) fn set_current_task(task: &'static TaskVirtImpl) {
    let cpu_id = SMPVirtImpl::cpu_id();
    // warn!("set_current_task: cpu_id: {}", cpu_id);
    let current_task = &get_vvar_data!(CURRENT_TASK)[cpu_id];
    current_task.store(task.to_ptr() as *mut (), Ordering::Release);
}

/// 当前进程的调度器，实现为非perCPU的私有数据
///
/// 使用映射到用户态的vDSO时，该变量为用户态调度器；
/// 使用映射到内核态的vDSO时，该变量为内核态调度器。
pub(crate) static USER_SCHEDULER: LazyInit<Scheduler> = LazyInit::new();

// C3-03 审核：不进 VVAR，也不挂到用户 Scheduler；每 CPU 独立队列及锁，生命周期到 CPU 停止。
// 依据 trap 设计 Q-071；只有内核映射的 trap 路径访问，handler 由 C7 登记。
pub(crate) static TRAP_WAIT_QUEUES: [TrapWaitQueue; CPU_NUM] =
    [const { TrapWaitQueue::new() }; CPU_NUM];

/// 当前进程的阻塞队列组（以及阻塞队列号的分配器），实现为非perCPU的私有数据。
///
/// 阻塞队列不需要初始化：其字段为原子变量和自旋锁，全零即为“没有任务阻塞、
/// 所有队列号空闲”的初始状态。因此只需一个静态变量。
///
/// 与`USER_SCHEDULER`一样，该变量在用户态和内核态各有一份拷贝，
/// 且每个用户进程各有一份，因此阻塞队列是进程（地址空间）、特权级私有的。
pub(crate) static BLOCK_QUEUES: BlockQueues = BlockQueues::new();

/// 当前进程的栈池；每 CPU 独立的数据和锁，不进入 VVAR。
// C4-01 审核：trap I-11；选定 CPU 槽后才加锁，避免其它 CPU 被同一把锁阻塞。
pub(crate) static STACK_HANDLER: [LazyInit<SpinMutex<StackHandler>>; CPU_NUM] =
    [const { LazyInit::new() }; CPU_NUM];

/// 从内核中访问用户空间的用户态vDSO私有数据
///
/// 若vspace为None，则访问当前地址空间的用户态vDSO私有数据；否则访问指定地址空间的用户态vDSO私有数据。
///
/// 因为即使在一个地址空间中，用户态和内核态的vDSO私有数据也是分开的，因此需要借助这个函数进行地址运算，获得用户态对应数据的引用。
///
/// # Safety
///
/// - 调用此函数前，目标用户空间需要已经映射和加载vDSO。
/// - 因为访问的是用户态子空间的数据，因此不能在切换地址空间前后访问该函数返回的同一份引用。
pub(crate) unsafe fn get_user_data<T>(data: &T, vspace: Option<*mut ()>) -> &T {
    let kernel_addr = data as *const T as usize;
    let len = core::mem::size_of::<T>();

    // R-003 审核：按 interface.rs 的 UserData 契约原样传递目标；None 表示当前地址空间，
    // Some 必须是调用方提供的真实 vspace 对象，不能把 CURRENT_VSPACE 的 pid 伪装成指针。
    // 初始化调用点已有 Some(vspace)，旧循环中的 None 保持当前地址空间语义；不改接口/映射策略。
    let user_ptr = UserDataVirtImpl::get_user_data(kernel_addr, len, vspace);
    assert!(
        !user_ptr.is_null(),
        "UserData::get_user_data returned a null pointer"
    );

    unsafe { &*(user_ptr as *const T) }
}

// C3-04 审核：事件源地址表已删除，get_user_addr 应该没有用了，暂时保留。
// TODO：后续检查确实不需要后再删除
// OS 的 UserData trait 签名不在本片删改；get_user_data 仍用于进程初始化和用户栈访问。

/// 获取内核地址在目标用户地址空间中的对应地址。
///
/// 返回的地址只用于写入用户调度器中的地址表，内核不能直接解引用。
pub(crate) unsafe fn get_user_addr<T>(data: &T, vspace: Option<*mut ()>) -> *const T {
    let kernel_addr = data as *const T as usize;
    let len = core::mem::size_of::<T>();
    let user_ptr = UserDataVirtImpl::get_user_addr(kernel_addr, len, vspace);
    assert!(
        !user_ptr.is_null(),
        "UserData::get_user_addr returned a null pointer"
    );
    user_ptr as *const T
}
