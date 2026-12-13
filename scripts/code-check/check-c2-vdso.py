#!/usr/bin/env python3
"""C2-11 审核：核对 wrapper 注册顺序和 ELF 导出，不加载或运行 vDSO。"""
from pathlib import Path
import re
import subprocess
import sys

output = Path(sys.argv[1]).resolve()
source = (output / "libvsched2/src/api.rs").read_text()
expected = [
    "state", "set_state", "set_action", "state_lock_acquire", "state_lock_release",
    "priority", "context_type", "is_kernel", "pid", "set_pid", "resched",
    "restore_thread_context", "restore_trap_context", "poll", "thread_stack",
    "set_return_value", "set_wake_data", "set_irq_state", "get_irq_state", "dealloc",
]
block = source.split("pub fn init_vtable_Task<T:Task>()", 1)[1].split("pub fn ", 1)[0]
actual = re.findall(r"T::(\w+) as usize", block)
assert actual == expected, (actual, expected)
symbols = subprocess.check_output(["readelf", "-Ws", str(output / "libvsched2.so")], text=True)
for symbol in ["init_vtable_Irq", "init_vtable_Task", "init_vtable_TrapInfo"]:
    match = re.search(r"\s([0-9a-f]+)\s+\d+\s+FUNC\s+GLOBAL[^\n]*\b" + symbol + r"(?:@@vdso)?\s*$", symbols, re.M)
    assert match, f"missing export: {symbol}"
    address = int(match.group(1), 16)
    section = source.split("// " + symbol + ":", 1)[1]
    offset = int(re.search(r"base \+ 0x([0-9a-f]+)", section).group(1), 16)
    assert address == offset, (symbol, address, offset)
print("C2 vDSO: Task 20 entries and IRQ/Task/TrapInfo offsets verified")
