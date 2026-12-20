//! Cooperative coroutine state. Scheduling lives in `Engine`.

use crate::engine::Engine;

/// What a running coroutine wants to do next.
pub enum CoroutineAction {
    /// Run again on the next frame.
    Continue,
    /// Suspend for the given scaled seconds (values <= 0 resume next frame).
    WaitSeconds(f32),
    /// Suspend for the given number of frames (0 resumes next frame).
    WaitFrames(u32),
    /// Suspend until the predicate returns true. The predicate is polled once per frame.
    WaitUntil(Box<dyn FnMut(&Engine) -> bool>),
    /// Stop the coroutine. The closure is dropped.
    Stop,
}

/// Internal wait state of a coroutine.
#[derive(Clone, Debug, Default)]
pub enum CoroutineState {
    /// Ready to run; the default state before any wait is applied.
    #[default]
    Ready,
    /// Remaining scaled seconds to wait. Values `<= 0` resume on the next frame.
    WaitSeconds(f32),
    /// Remaining frames to wait. Zero resumes on the next frame.
    WaitFrames(u32),
    /// The coroutine has stopped and will not resume.
    Finished,
}

/// Handle returned by `Engine::start_coroutine`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CoroutineHandle(pub u64);
