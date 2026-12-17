use std::{ops::ControlFlow, time::Instant};

use pinlet_platform::web_ingress::RawWaitHandle;
use windows::{
    core::{Error, Result, PCWSTR},
    Win32::{
        Foundation::{HANDLE, WAIT_EVENT, WAIT_FAILED, WAIT_OBJECT_0},
        System::Threading::{
            CreateWaitableTimerExW, SetWaitableTimer, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            INFINITE, TIMER_ALL_ACCESS,
        },
        UI::WindowsAndMessaging::{
            DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW, PostQuitMessage,
            TranslateMessage, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, WM_QUIT,
        },
    },
};

use crate::win_util::raii::OwnedHandle;

pub(crate) fn run_with_ingress(
    mut drain_events: impl FnMut(bool) -> ControlFlow<i32, (Option<Instant>, Option<RawWaitHandle>)>,
) -> Result<i32> {
    let mut deadline = None;
    let mut ingress = None;
    let mut timer = None;
    loop {
        let ready = wait(deadline, ingress, &mut timer);
        if ready == WAIT_FAILED {
            return Err(Error::from_thread());
        }

        let mut message = MSG::default();
        // SAFETY: The current thread owns the queue and the output MSG is writable.
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            if message.message == WM_QUIT {
                return Ok(message.wParam.0 as i32);
            }
            // SAFETY: PeekMessageW supplied this MSG from the current thread's queue.
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }

        (deadline, ingress) = match drain_events(ingress.is_some() && ready == WAIT_OBJECT_0) {
            ControlFlow::Continue(wait) => wait,
            ControlFlow::Break(exit_code) => {
                // SAFETY: Posts a WM_QUIT to this same UI thread for normal shutdown.
                unsafe { PostQuitMessage(exit_code) };
                (None, None)
            }
        };
    }
}

fn wait(
    deadline: Option<Instant>,
    ingress: Option<RawWaitHandle>,
    timer: &mut Option<OwnedHandle>,
) -> WAIT_EVENT {
    let timeout = timeout_ms(deadline);
    let mut handles = [HANDLE::default(); 2];
    let mut count = 0;
    if let Some(ingress) = ingress {
        handles[count] = HANDLE(ingress.0 as _);
        count += 1;
    }
    if timeout == INFINITE {
        *timer = None;
    }
    if let Some(deadline) = deadline.filter(|_| timeout > 0) {
        if timer.is_none() {
            // SAFETY: The timer is unnamed, non-inheritable and owned by the loop on success.
            *timer = unsafe {
                CreateWaitableTimerExW(
                    None,
                    PCWSTR::null(),
                    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    TIMER_ALL_ACCESS.0,
                )
                .ok()
                .and_then(|handle| OwnedHandle::from_raw(handle))
            };
        }
        if let Some(handle) = timer.as_ref() {
            let ticks = deadline
                .saturating_duration_since(Instant::now())
                .as_nanos()
                .div_ceil(100);
            let relative = -(ticks.clamp(1, i64::MAX as u128) as i64);
            // SAFETY: This arms one relative, nonperiodic deadline. The timer and
            // ingress handle, when present, remain live for the subsequent wait.
            if unsafe { SetWaitableTimer(handle.as_raw(), &relative, 0, None, None, false) }.is_ok()
            {
                handles[count] = handle.as_raw();
                count += 1;
            }
        }
    }
    // SAFETY: The handle array is live; the UI thread owns the timer and ingress handle.
    unsafe {
        MsgWaitForMultipleObjectsEx(
            Some(&handles[..count]),
            timeout,
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        )
    }
}

fn timeout_ms(deadline: Option<Instant>) -> u32 {
    deadline.map_or(INFINITE, |deadline| {
        deadline
            .saturating_duration_since(Instant::now())
            .as_nanos()
            .div_ceil(1_000_000)
            .min(u128::from(INFINITE - 1)) as u32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_animation_or_other_deadline_waits_indefinitely() {
        assert_eq!(timeout_ms(None), INFINITE);
        assert_eq!(timeout_ms(Some(Instant::now())), 0);
    }

    #[test]
    fn finite_work_deadline_wakes_a_message_loop_without_input() {
        let mut timer = None;
        let start = Instant::now();
        let deadline = start + std::time::Duration::from_millis(32);
        while Instant::now() < deadline {
            assert_ne!(wait(Some(deadline), None, &mut timer), WAIT_FAILED);
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
    }
}
