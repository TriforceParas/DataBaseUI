//! The bridge between GPUI views and `dbplus-core`.
//!
//! GPUI runs its own executor; database work needs tokio. A view asks for work with
//! [`BackendHandle::call`], awaits the returned [`BackendTask`] inside `cx.spawn`, and updates
//! itself with the result. Dropping the task (for example when the view closes) aborts the
//! tokio task, so abandoned queries do not keep running.
//!
//! No GPUI imports here, so this is covered by plain `cargo test`.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use dbplus_core::db::AppState;
use dbplus_core::CoreError;
use tokio::runtime::Runtime;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;

#[derive(Clone)]
pub struct BackendHandle {
    runtime: Arc<Runtime>,
    state: Arc<AppState>,
}

impl BackendHandle {
    pub fn new(runtime: Arc<Runtime>, state: Arc<AppState>) -> Self {
        Self { runtime, state }
    }

    /// Runs `future` on the backend runtime without waiting for it (used where nothing can wait,
    /// such as a panic hook).
    pub fn spawn_detached(&self, future: impl Future<Output = ()> + Send + 'static) {
        self.runtime.spawn(future);
    }

    /// Runs `future` to completion on the backend runtime, blocking the caller. For start-up work
    /// and tests only: never call this from a UI callback.
    pub fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.runtime.block_on(future)
    }

    pub fn state(&self) -> &Arc<AppState> {
        &self.state
    }

    /// Runs `work` on the tokio runtime. `dbplus-core` errors pass through unchanged (other
    /// errors convert into a [`CoreError`]); a panic or abort inside the work becomes a
    /// [`ErrorKind::Cancelled`](dbplus_core::ErrorKind::Cancelled) error instead of taking the UI
    /// down.
    pub fn call<T, E, F, Fut>(&self, work: F) -> BackendTask<T>
    where
        T: Send + 'static,
        E: Into<CoreError>,
        F: FnOnce(Arc<AppState>) -> Fut,
        Fut: Future<Output = Result<T, E>> + Send + 'static,
    {
        let (sender, receiver) = oneshot::channel();
        let future = work(self.state.clone());
        let handle = self.runtime.spawn(async move {
            let _ = sender.send(future.await.map_err(Into::into));
        });
        BackendTask {
            receiver,
            abort: handle.abort_handle(),
            finished: false,
        }
    }
}

/// A pending backend call. Await it from a GPUI task; dropping it cancels the work.
pub struct BackendTask<T> {
    receiver: oneshot::Receiver<Result<T, CoreError>>,
    abort: AbortHandle,
    finished: bool,
}

impl<T> Future for BackendTask<T> {
    type Output = Result<T, CoreError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match Pin::new(&mut self.receiver).poll(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(result) => {
                self.finished = true;
                Poll::Ready(result.unwrap_or_else(|_| {
                    Err(CoreError::cancelled(
                        "The operation was cancelled or stopped unexpectedly",
                    ))
                }))
            }
        }
    }
}

impl<T> Drop for BackendTask<T> {
    fn drop(&mut self) {
        if !self.finished {
            self.abort.abort();
        }
    }
}

pub fn build_runtime() -> Result<Arc<Runtime>, String> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .thread_name("dbplus-backend")
        .enable_all()
        .build()
        .map(Arc::new)
        .map_err(|e| format!("Could not start the background runtime: {e}"))
}

#[cfg(test)]
mod tests {
    use super::{build_runtime, BackendHandle};
    use dbplus_core::db::AppState;
    use dbplus_core::{CoreError, ErrorKind};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    fn handle() -> BackendHandle {
        let runtime = build_runtime().unwrap();
        let pool = runtime
            .block_on(sqlx::SqlitePool::connect("sqlite::memory:"))
            .unwrap();
        BackendHandle::new(runtime, Arc::new(AppState::new(pool)))
    }

    /// Drives a future on a plain thread, the way a GPUI task would await it.
    fn wait<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(future)
    }

    #[test]
    fn returns_the_value_from_the_backend_runtime() {
        let backend = handle();
        let task = backend.call(|state| async move {
            let row: (i64,) = sqlx::query_as("SELECT 41 + 1")
                .fetch_one(&state.db)
                .await
                .map_err(CoreError::from)?;
            Ok::<_, CoreError>(row.0)
        });
        assert_eq!(wait(task), Ok(42));
    }

    #[test]
    fn errors_pass_through_unchanged() {
        let backend = handle();
        let task = backend.call(|_| async { Err::<(), _>(CoreError::not_found("nope")) });
        assert_eq!(wait(task), Err(CoreError::not_found("nope")));
    }

    #[test]
    #[allow(unreachable_code)]
    fn a_panic_becomes_an_error_not_a_crash() {
        let backend = handle();
        let task = backend.call(|_| async {
            panic!("boom");
            Ok::<(), CoreError>(())
        });
        let error = wait(task).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Cancelled);
        assert!(error.message().contains("cancelled or stopped"));
    }

    struct SetOnDrop(Arc<AtomicBool>);
    impl Drop for SetOnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn dropping_the_task_aborts_the_work() {
        let dropped = Arc::new(AtomicBool::new(false));
        let guard = SetOnDrop(dropped.clone());
        let backend = handle();
        let task = backend.call(move |_| async move {
            let _guard = guard;
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok::<(), CoreError>(())
        });
        std::thread::sleep(Duration::from_millis(100));
        drop(task);
        for _ in 0..50 {
            if dropped.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the 30 s future was not aborted when its task was dropped");
    }
}
