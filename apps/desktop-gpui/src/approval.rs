//! Desktop confirmation for high-risk MCP calls.
//!
//! The GPUI app hosts the MCP server in its own process, so confirmations do
//! not go through the Tauri bridge HTTP port. The server's approver callback
//! runs on the core runtime and enqueues a request; a foreground task shows
//! the modal on the main window and returns the answer over a oneshot channel.
//! SQL approvals also mint the one-shot token the server consumes right
//! before execution.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use gpui_kit::{Global, WeakEntity};
use omdb_mcp::approval::{DesktopApprovers, ToolApprovalRequest};

use crate::*;

const APPROVAL_TIMEOUT: Duration = Duration::from_secs(90);
const TOKEN_LIFETIME: Duration = Duration::from_secs(300);

pub(crate) enum ApprovalDecision {
    Allow,
    Deny,
}

pub(crate) enum ApprovalKind {
    Sql {
        connection_id: String,
        database: String,
        sql: String,
    },
    Tool {
        request: ToolApprovalRequest,
    },
}

pub(crate) struct PendingApproval {
    pub(crate) id: u64,
    pub(crate) kind: ApprovalKind,
    responder: tokio::sync::oneshot::Sender<ApprovalDecision>,
}

impl PendingApproval {
    pub(crate) fn resolve(self, allow: bool) {
        let _ = self.responder.send(if allow {
            ApprovalDecision::Allow
        } else {
            ApprovalDecision::Deny
        });
    }
}

enum QueuedMessage {
    Show {
        id: u64,
        kind: ApprovalKind,
        response: tokio::sync::oneshot::Sender<ApprovalDecision>,
    },
    Cancel {
        id: u64,
    },
}

struct SqlToken {
    connection_id: String,
    database: String,
    sql: String,
    created: Instant,
}

struct ApprovalService {
    sender: tokio::sync::mpsc::UnboundedSender<QueuedMessage>,
    next_id: AtomicU64,
    tokens: Mutex<HashMap<String, SqlToken>>,
}

static SERVICE: OnceLock<Arc<ApprovalService>> = OnceLock::new();
static LISTENING: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The receiver half of the approval channel, handed to the foreground
    /// listener the first time an Omdb view is created.
    static RECEIVER: RefCell<Option<tokio::sync::mpsc::UnboundedReceiver<QueuedMessage>>> =
        const { RefCell::new(None) };
}

/// The view the modal belongs to. A GPUI global so the foreground listener
/// follows the current main window when it is closed and reopened.
struct ApprovalView {
    view: Option<WeakEntity<Omdb>>,
}

impl Global for ApprovalView {}

fn service() -> Option<Arc<ApprovalService>> {
    SERVICE.get().cloned()
}

/// Installs the approvers once and points them at the current main window.
/// Called whenever an Omdb view is created; the MCP service may already be
/// running and picks the handlers up on its next confirmation.
pub(crate) fn init(cx: &mut Context<Omdb>) {
    cx.set_global(ApprovalView {
        view: Some(cx.entity().downgrade()),
    });
    SERVICE.get_or_init(|| {
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        RECEIVER.with(|slot| *slot.borrow_mut() = Some(receiver));
        Arc::new(ApprovalService {
            sender,
            next_id: AtomicU64::new(1),
            tokens: Mutex::new(HashMap::new()),
        })
    });
    omdb_mcp::approval::set_desktop_approvers(Some(DesktopApprovers {
        sql: Arc::new(|connection_id, database, sql| {
            Box::pin(async move {
                let service = service().ok_or_else(|| {
                    "SQL_BLOCKED: Desktop confirmation is not available.".to_string()
                })?;
                service.approve_sql(connection_id, database, sql).await
            })
        }),
        tool: Arc::new(|request| {
            Box::pin(async move {
                let service = service().ok_or_else(|| {
                    "TOOL_BLOCKED: Desktop confirmation is not available.".to_string()
                })?;
                service.approve_tool(request).await
            })
        }),
        consume_sql: Arc::new(|token, connection_id, database, sql| {
            Box::pin(async move {
                let service = service().ok_or_else(|| {
                    "SQL_BLOCKED: Desktop confirmation is not available.".to_string()
                })?;
                service.consume_sql(&token, &connection_id, &database, &sql).await
            })
        }),
    }));
    start_listener(cx);
}

/// Pumps approval requests into the main window. Runs on the foreground
/// executor, so the queued message becomes a modal without cross-thread
/// entity access.
fn start_listener(cx: &mut Context<Omdb>) {
    if LISTENING.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(mut receiver) = RECEIVER.with(|slot| slot.borrow_mut().take()) else {
        LISTENING.store(false, Ordering::SeqCst);
        return;
    };
    cx.spawn(async move |_weak, cx| {
        while let Some(message) = receiver.recv().await {
            match message {
                QueuedMessage::Show { id, kind, response } => {
                    let _ = cx.update(|cx| {
                        let view = cx
                            .try_global::<ApprovalView>()
                            .and_then(|approval| approval.view.clone());
                        if let Some(view) = view {
                            let _ = view.update(cx, |omdb, cx| {
                                omdb.pending_approvals.push(PendingApproval {
                                    id,
                                    kind,
                                    responder: response,
                                });
                                cx.notify();
                            });
                        }
                        let _ = cx.activate(true);
                    });
                }
                QueuedMessage::Cancel { id } => {
                    let _ = cx.update(|cx| {
                        let view = cx
                            .try_global::<ApprovalView>()
                            .and_then(|approval| approval.view.clone());
                        if let Some(view) = view {
                            let _ = view.update(cx, |omdb, cx| {
                                omdb.pending_approvals.retain(|pending| pending.id != id);
                                cx.notify();
                            });
                        }
                    });
                }
            }
        }
    })
    .detach();
}

impl ApprovalService {
    async fn ask(&self, kind: ApprovalKind) -> Result<ApprovalDecision, String> {
        let (response, answer) = tokio::sync::oneshot::channel();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.sender
            .send(QueuedMessage::Show { id, kind, response })
            .map_err(|_| "The main window is unavailable for confirmation.".to_string())?;
        match tokio::time::timeout(APPROVAL_TIMEOUT, answer).await {
            Ok(Ok(decision)) => Ok(decision),
            Ok(Err(_)) => Err("Confirmation was dismissed without an answer.".to_string()),
            Err(_) => {
                let _ = self.sender.send(QueuedMessage::Cancel { id });
                Err("Confirmation timed out.".to_string())
            }
        }
    }

    async fn approve_sql(
        &self,
        connection_id: String,
        database: String,
        sql: String,
    ) -> Result<String, String> {
        match self
            .ask(ApprovalKind::Sql {
                connection_id: connection_id.clone(),
                database: database.clone(),
                sql: sql.clone(),
            })
            .await?
        {
            ApprovalDecision::Allow => {
                let token = uuid::Uuid::new_v4().to_string();
                self.tokens
                    .lock()
                    .map_err(|_| "approval state is unavailable".to_string())?
                    .insert(
                        token.clone(),
                        SqlToken {
                            connection_id,
                            database,
                            sql,
                            created: Instant::now(),
                        },
                    );
                Ok(token)
            }
            ApprovalDecision::Deny => {
                Err("SQL_BLOCKED: Desktop user denied the query.".to_string())
            }
        }
    }

    async fn approve_tool(&self, request: ToolApprovalRequest) -> Result<(), String> {
        match self.ask(ApprovalKind::Tool { request }).await? {
            ApprovalDecision::Allow => Ok(()),
            ApprovalDecision::Deny => {
                Err("TOOL_BLOCKED: Desktop user denied the call.".to_string())
            }
        }
    }

    async fn consume_sql(
        &self,
        token: &str,
        connection_id: &str,
        database: &str,
        sql: &str,
    ) -> Result<(), String> {
        let mut tokens = self
            .tokens
            .lock()
            .map_err(|_| "approval state is unavailable".to_string())?;
        let Some(saved) = tokens.remove(token) else {
            return Err(
                "SQL_BLOCKED: approval token is invalid or was already used.".to_string(),
            );
        };
        if saved.created.elapsed() > TOKEN_LIFETIME
            || saved.connection_id != connection_id
            || saved.database != database
            || saved.sql != sql
        {
            return Err("SQL_BLOCKED: approval does not match this query.".to_string());
        }
        Ok(())
    }
}
