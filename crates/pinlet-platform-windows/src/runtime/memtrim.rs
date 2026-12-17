use windows::{
    core::Result,
    Win32::System::{
        Memory::{GetProcessHeap, HeapCompact, HEAP_FLAGS},
        ProcessStatus::K32EmptyWorkingSet,
        Threading::GetCurrentProcess,
    },
};

/// Compacts the process heap and asks Windows to trim its working set.
pub fn trim() -> Result<()> {
    // SAFETY: The process heap and current-process pseudohandle are valid borrowed handles.
    // HeapCompact retains heap serialization, and neither call takes handle ownership.
    unsafe {
        let heap = GetProcessHeap()?;
        HeapCompact(heap, HEAP_FLAGS(0));
        K32EmptyWorkingSet(GetCurrentProcess()).ok()
    }
}
