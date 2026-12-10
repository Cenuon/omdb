//! Bridges blocking omdb-core calls onto GPUI's background executor.
//!
//! `main.rs` owns the protocol and keeps its helpers synchronous so they stay
//! easy to test and reuse. Nothing in a view may call one of them directly:
//! every request is scheduled here and its result is applied back on the UI
//! thread with a weak entity handle.

use gpui_kit::{Context, Task, WeakEntity};

use crate::Omdb;

/// Run a blocking omdb-core call on the blocking pool. GPUI's background
/// executor is where the rest of our off-thread work lives; `unblock` keeps a
/// slow request from taking one of its async worker threads.
pub(crate) fn spawn<T, F>(cx: &Context<Omdb>, work: F) -> Task<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    #[cfg(test)]
    {
        cx.background_executor().spawn(async move { work() })
    }
    #[cfg(not(test))]
    cx.background_executor()
        .spawn(async move { blocking::unblock(work).await })
}

/// Apply a finished request to the app on the UI thread. The weak handle keeps
/// a request that lands after the app is gone harmless.
pub(crate) fn after<T, F>(cx: &mut Context<Omdb>, task: Task<T>, apply: F)
where
    T: Send + 'static,
    F: FnOnce(&mut Omdb, &mut Context<Omdb>, T) + 'static,
{
    let weak: WeakEntity<Omdb> = cx.entity().downgrade();
    cx.spawn(async move |_, cx| {
        let value = task.await;
        let _ = weak.update(cx, |this, cx| apply(this, cx, value));
    })
    .detach();
}

/// One-shot DDL/DML statement from a context menu or a table action.
pub(crate) fn run_sql<F>(
    cx: &mut Context<Omdb>,
    connection: crate::Connection,
    database: String,
    schema: String,
    sql: String,
    done: F,
) where
    F: FnOnce(&mut Omdb, &mut Context<Omdb>, Result<crate::TableData, String>) + 'static,
{
    let task = spawn(cx, move || {
        crate::run_sql(&connection, &database, &schema, &sql, 0, None)
    });
    after(cx, task, done);
}
