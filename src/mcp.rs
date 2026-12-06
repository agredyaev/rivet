//! MCP tool request routing for the native tunnel runtime.
use crate::{
    commands::CommandRequest,
    config::{
        self, DEFAULT_TIMEOUT_MS, MAX_PROCESS_OUTPUT_BYTES, MAX_RUNNING_PROCESSES, MAX_TEXT_BYTES,
    },
    context, filesystem, process, profile,
};
use rivet::mcp_wire::{decode_client_message, session_id};
use rmcp::{
    RoleServer,
    handler::server::router::tool::ToolRouter,
    handler::server::wrapper::Parameters,
    model::{
        CallToolResult, ClientJsonRpcMessage, ContentBlock, Implementation, RequestMetaObject,
        ServerCapabilities, ServerConfig,
    },
    schemars::JsonSchema,
    service::serve_directly,
    tool, tool_handler, tool_router,
    transport::OneshotTransport,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    sync::{LazyLock, Mutex},
    time::Instant,
};

#[derive(Debug, Serialize)]
pub struct Fault {
    code: &'static str,
    message: String,
    details: Value,
}
impl Fault {
    pub fn new(code: &'static str, message: &str) -> Self {
        Self {
            code,
            message: message.into(),
            details: json!({}),
        }
    }
    pub fn with(code: &'static str, message: &str, details: Value) -> Self {
        Self {
            code,
            message: message.into(),
            details,
        }
    }
}

fn result(value: Result<Value, Fault>) -> CallToolResult {
    match value {
        Ok(value) => {
            let mut output = CallToolResult::success(vec![ContentBlock::text(value.to_string())]);
            output.structured_content = Some(value);
            output
        }
        Err(error) => {
            let value = serde_json::to_value(error).expect("serializable error");
            let mut output = CallToolResult::error(vec![ContentBlock::text(value.to_string())]);
            output.structured_content = Some(value);
            output
        }
    }
}

fn context_result(value: Result<String, context::ContextError>) -> CallToolResult {
    match value {
        Ok(value) => CallToolResult::success(vec![ContentBlock::text(value)]),
        Err(error) => CallToolResult::error(vec![ContentBlock::text(format!(
            "{}\t{}",
            error.code, error.message
        ))]),
    }
}

static FILE_MUTATION: Mutex<()> = Mutex::new(());

fn project_storage(
    project: &str,
) -> Result<(cap_std::fs::Dir, &'static str), context::ContextError> {
    let path = std::path::Path::new(project);
    let config = config::session();
    let (root, relative) = config::root_for(config, path).ok_or_else(|| context::ContextError {
        code: "INVALID_CONTEXT",
        message: "project must be an absolute path inside the workspace".into(),
    })?;
    let relative = if relative.as_os_str().is_empty() {
        std::path::Path::new(".")
    } else {
        relative
    };
    let project = root
        .dir
        .canonicalize(relative)
        .map_err(|_| context::ContextError {
            code: "INVALID_CONTEXT",
            message: "project directory is unavailable or escapes the workspace".into(),
        })?;
    root.dir
        .open_dir(&project)
        .map_err(|_| context::ContextError {
            code: "INVALID_CONTEXT",
            message: "project directory is unavailable or escapes the workspace".into(),
        })?;
    let has_git_marker =
        |path: &std::path::Path| root.dir.symlink_metadata(path.join(".git")).is_ok();
    if !has_git_marker(&project) {
        let mut ancestor = project.parent();
        while let Some(path) = ancestor {
            if has_git_marker(path) {
                return Err(context::ContextError {
                    code: "INVALID_CONTEXT",
                    message: "Git project must point to the repository root".into(),
                });
            }
            ancestor = path.parent();
        }
    }

    context::resolve(
        &root.dir,
        &root.path,
        &project,
        config.git_common.as_ref().map(|root| &root.dir),
    )
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Rivet;

pub(crate) enum Dispatch {
    Response(Vec<u8>),
    NotificationAck,
}

impl Rivet {
    pub(crate) const fn new() -> Self {
        Self
    }

    #[cfg(test)]
    pub(crate) async fn dispatch_jsonrpc(&self, input: &[u8]) -> Result<Dispatch, String> {
        self.dispatch_jsonrpc_profiled(input, None).await
    }

    pub(crate) async fn dispatch_jsonrpc_profiled(
        &self,
        input: &[u8],
        profile_seq: Option<u64>,
    ) -> Result<Dispatch, String> {
        let profiling = profile::enabled();
        let total_started = profiling.then(Instant::now);
        let rss_before_bytes = profile::self_current_rss_bytes();
        let decode_started = profiling.then(Instant::now);
        let message: ClientJsonRpcMessage = decode_client_message(input)
            .map_err(|error| format!("invalid MCP JSON-RPC: {error}"))?;
        let decode_us = decode_started
            .as_ref()
            .map(|started| started.elapsed().as_micros());

        match message {
            ClientJsonRpcMessage::Request(request) => {
                let setup_started = profiling.then(Instant::now);
                let (transport, mut receiver) =
                    OneshotTransport::<RoleServer>::new(ClientJsonRpcMessage::Request(request));
                let service = serve_directly::<RoleServer, _, _, _, _>(*self, transport, None);
                let service_setup_us = setup_started
                    .as_ref()
                    .map(|started| started.elapsed().as_micros());

                let response_wait_started = profiling.then(Instant::now);
                let response = receiver
                    .recv()
                    .await
                    .ok_or("MCP service closed without a response")?;
                let response_wait_us = response_wait_started
                    .as_ref()
                    .map(|started| started.elapsed().as_micros());

                let serialize_started = profiling.then(Instant::now);
                let raw = serde_json::to_vec(&response).map_err(|error| error.to_string())?;
                let serialize_us = serialize_started
                    .as_ref()
                    .map(|started| started.elapsed().as_micros());

                let service_wait_started = profiling.then(Instant::now);
                let _ = service.waiting().await;
                let service_wait_us = service_wait_started
                    .as_ref()
                    .map(|started| started.elapsed().as_micros());

                profile::event(|| {
                    json!({
                        "event": "mcp_dispatch",
                        "seq": profile_seq,
                        "request_bytes": input.len(),
                        "response_bytes": raw.len(),
                        "decode_us": decode_us,
                        "service_setup_us": service_setup_us,
                        "response_wait_us": response_wait_us,
                        "serialize_us": serialize_us,
                        "service_wait_us": service_wait_us,
                        "total_us": total_started
                            .as_ref()
                            .map(|started| started.elapsed().as_micros()),
                        "self_rss_before_bytes": rss_before_bytes,
                        "self_rss_after_bytes": profile::self_current_rss_bytes(),
                        "self_peak_rss_bytes": profile::self_peak_rss_bytes(),
                        "children_peak_rss_bytes": profile::children_peak_rss_bytes()
                    })
                });
                Ok(Dispatch::Response(raw))
            }
            ClientJsonRpcMessage::Notification(_) => {
                profile::event(|| {
                    json!({
                        "event": "mcp_dispatch",
                        "seq": profile_seq,
                        "request_bytes": input.len(),
                        "response_bytes": 0,
                        "decode_us": decode_us,
                        "total_us": total_started
                            .as_ref()
                            .map(|started| started.elapsed().as_micros()),
                        "kind": "notification",
                        "self_peak_rss_bytes": profile::self_peak_rss_bytes()
                    })
                });
                Ok(Dispatch::NotificationAck)
            }
            _ => Err("unsupported inbound MCP JSON-RPC message".into()),
        }
    }

    pub(crate) async fn shutdown(&self) {
        process::shutdown().await;
    }
}

// Build the route table once instead of reconstructing it for each request.
static ROUTER: LazyLock<ToolRouter<Rivet>> = LazyLock::new(Rivet::tool_router);

const SERVER_INSTRUCTIONS: &str = "When multiple operations do not depend on each other's output, submit them in one batch. After submitting commands, continue any work that does not require their output instead of repeatedly polling. Use list_processes to read process state and read_process_output to read captured output. Do not build readiness queues, completion cursors, or custom polling protocols on top of Rivet. Before the first workspace file operation or registered command execution for a project in a task, call project_context with that project's absolute root path and generation omitted. Keep context separate for separate projects under the workspace. Before finishing the task, call project_checkpoint for each project only if at least one context record for that project must be added, removed, or changed. Do not checkpoint if the context snapshot is unchanged.";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RunCommandsRequest {
    commands: Vec<CommandRequest>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadFilesRequest {
    files: Vec<filesystem::ReadRequest>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProcessOutputRequest {
    process_id: u64,
    stdout_offset: Option<u64>,
    stderr_offset: Option<u64>,
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProcessInputRequest {
    process_id: u64,
    text: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProcessStopRequest {
    process_id: u64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProjectContextRequest {
    project: String,
    generation: Option<u64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProjectCheckpointRequest {
    project: String,
    snapshot: String,
}

#[tool_router]
impl Rivet {
    #[tool(description = "List effective allowed roots for file paths and command cwd")]
    fn list_roots(&self) -> CallToolResult {
        result(Ok(
            json!({"roots": [config::session().root.path.display().to_string()]}),
        ))
    }

    #[tool(description = "List registered command names and resolved executables")]
    fn list_commands(&self) -> CallToolResult {
        let config = config::session();
        let mut commands = Vec::with_capacity(config.command_name.len());
        for index in 0..config.command_name.len() {
            commands.push(json!({
                "name": config.command_name[index],
                "executable": config.command_executable[index].display().to_string()
            }));
        }
        result(Ok(json!({"commands": commands})))
    }

    #[tool(description = "Submit a registered command and return its managed process ID")]
    async fn run_command(
        &self,
        Parameters(request): Parameters<CommandRequest>,
        meta: RequestMetaObject,
    ) -> CallToolResult {
        let session_id = session_id(meta.get("openai/session"));
        result(process::submit(config::session(), request, &session_id).await)
    }

    #[tool(
        description = "Submit 1 to 20 registered commands in one MCP request. Results preserve input order."
    )]
    async fn run_commands(
        &self,
        Parameters(request): Parameters<RunCommandsRequest>,
        meta: RequestMetaObject,
    ) -> CallToolResult {
        if request.commands.is_empty() || request.commands.len() > MAX_RUNNING_PROCESSES {
            return result(Err(Fault::new(
                "INVALID_REQUEST",
                "commands must contain between 1 and 20 entries",
            )));
        }

        let batch_started = profile::enabled().then(Instant::now);
        let rss_before_bytes = profile::self_current_rss_bytes();
        let session_id = session_id(meta.get("openai/session"));
        let mut rows = Vec::with_capacity(request.commands.len());
        for command in request.commands {
            rows.push(
                match process::submit(config::session(), command, &session_id).await {
                    Ok(value) => json!({"ok": true, "result": value}),
                    Err(error) => json!({
                        "ok": false,
                        "error": serde_json::to_value(error).expect("serializable error")
                    }),
                },
            );
        }

        profile::event(|| {
            json!({
                "event": "run_commands",
                "count": rows.len(),
                "total_us": batch_started.map(|started| started.elapsed().as_micros()),
                "self_rss_before_bytes": rss_before_bytes,
                "self_rss_after_bytes": profile::self_current_rss_bytes(),
                "self_peak_rss_bytes": profile::self_peak_rss_bytes(),
                "children_peak_rss_bytes": profile::children_peak_rss_bytes()
            })
        });
        result(Ok(json!({"results": rows})))
    }

    #[tool(description = "Start a registered interactive process and return its process ID")]
    async fn start_process(
        &self,
        Parameters(request): Parameters<CommandRequest>,
        meta: RequestMetaObject,
    ) -> CallToolResult {
        let session_id = session_id(meta.get("openai/session"));
        result(process::start(config::session(), request, &session_id).await)
    }

    #[tool(
        description = "Return one snapshot of all retained running and completed processes. Match session_id to current_session_id to identify processes started by the current chat; null means unknown."
    )]
    fn list_processes(&self, meta: RequestMetaObject) -> CallToolResult {
        let session_id = session_id(meta.get("openai/session"));
        result(Ok(process::list(config::session(), &session_id)))
    }

    #[tool(description = "Read bounded captured stdout and stderr for one process")]
    fn read_process_output(
        &self,
        Parameters(request): Parameters<ProcessOutputRequest>,
    ) -> CallToolResult {
        let max = MAX_PROCESS_OUTPUT_BYTES;
        result(process::read(
            request.process_id,
            request.stdout_offset.unwrap_or(0),
            request.stderr_offset.unwrap_or(0),
            request.limit.unwrap_or(max),
            max,
        ))
    }

    #[tool(description = "Send bounded UTF-8 text to process stdin")]
    async fn send_process_input(
        &self,
        Parameters(request): Parameters<ProcessInputRequest>,
    ) -> CallToolResult {
        result(
            process::input(
                request.process_id,
                &request.text,
                MAX_TEXT_BYTES,
                DEFAULT_TIMEOUT_MS,
            )
            .await,
        )
    }

    #[tool(description = "Stop a process and its process group")]
    async fn stop_process(
        &self,
        Parameters(request): Parameters<ProcessStopRequest>,
    ) -> CallToolResult {
        result(process::stop(request.process_id).await)
    }

    #[tool(description = "List a bounded number of directory entries within allowed roots")]
    async fn list_directory(
        &self,
        Parameters(request): Parameters<filesystem::ListRequest>,
    ) -> CallToolResult {
        result(
            tokio::task::spawn_blocking(move || filesystem::list(config::session(), request))
                .await
                .unwrap_or_else(|_| Err(Fault::new("IO_ERROR", "directory worker failed"))),
        )
    }

    #[tool(description = "Read bounded UTF-8 text from an allowed absolute path")]
    async fn read_file(
        &self,
        Parameters(request): Parameters<filesystem::ReadRequest>,
    ) -> CallToolResult {
        result(
            tokio::task::spawn_blocking(move || filesystem::read(config::session(), request))
                .await
                .unwrap_or_else(|_| Err(Fault::new("IO_ERROR", "file worker failed"))),
        )
    }

    #[tool(description = "Read up to 8 bounded UTF-8 file slices in one MCP request")]
    async fn read_files(
        &self,
        Parameters(request): Parameters<ReadFilesRequest>,
    ) -> CallToolResult {
        if request.files.is_empty() || request.files.len() > 8 {
            return result(Err(Fault::new(
                "INVALID_REQUEST",
                "files must contain between 1 and 8 entries",
            )));
        }

        let max_total = MAX_TEXT_BYTES;
        let total_limit = request.files.iter().try_fold(0_usize, |total, request| {
            total.checked_add(request.limit.unwrap_or(max_total))
        });
        if total_limit.is_none_or(|total| total > max_total) {
            return result(Err(Fault::new(
                "INVALID_REQUEST",
                "total read limit exceeds max_file_read_bytes",
            )));
        }

        result(
            tokio::task::spawn_blocking(move || {
                let rows = request
                    .files
                    .into_iter()
                    .map(
                        |request| match filesystem::read(config::session(), request) {
                            Ok(value) => json!({"ok": true, "result": value}),
                            Err(error) => json!({
                                "ok": false,
                                "error": serde_json::to_value(error).expect("serializable error")
                            }),
                        },
                    )
                    .collect::<Vec<_>>();
                Ok(json!({"results": rows}))
            })
            .await
            .unwrap_or_else(|_| Err(Fault::new("IO_ERROR", "file batch worker failed"))),
        )
    }

    #[tool(description = "Create, overwrite, or append bounded UTF-8 text")]
    async fn write_file(
        &self,
        Parameters(request): Parameters<filesystem::WriteRequest>,
    ) -> CallToolResult {
        result(
            tokio::task::spawn_blocking(move || {
                let _guard = FILE_MUTATION.lock().unwrap();
                filesystem::write(config::session(), request)
            })
            .await
            .unwrap_or_else(|_| Err(Fault::new("IO_ERROR", "file worker failed"))),
        )
    }

    #[tool(description = "Replace exact text with an expected non-overlapping match count")]
    async fn replace_text(
        &self,
        Parameters(request): Parameters<filesystem::ReplaceRequest>,
    ) -> CallToolResult {
        result(
            tokio::task::spawn_blocking(move || {
                let _guard = FILE_MUTATION.lock().unwrap();
                filesystem::replace(config::session(), request)
            })
            .await
            .unwrap_or_else(|_| Err(Fault::new("IO_ERROR", "file worker failed"))),
        )
    }

    #[tool(
        description = "Read project context for one explicit project directory inside the workspace. Pass project as an absolute path to that project's root. For a Git project, project must be the repository root, not a subdirectory. Before the first workspace file operation or registered command execution for that project in a task, call this tool with generation omitted. Set generation only to read a specific retained historical generation. The result is a complete snapshot: first line GEN<TAB>generation; each following line is kind<TAB>text, where kind is G, R, C, D, F, or T."
    )]
    async fn project_context(
        &self,
        Parameters(request): Parameters<ProjectContextRequest>,
    ) -> CallToolResult {
        context_result(
            tokio::task::spawn_blocking(move || {
                let (base, relative) = project_storage(&request.project)?;
                context::read(&base, relative, request.generation)
            })
            .await
            .unwrap_or_else(|_| {
                Err(context::ContextError {
                    code: "STORAGE_ERROR",
                    message: "context worker failed".into(),
                })
            }),
        )
    }

    #[tool(
        description = "Create the next immutable context generation for one explicit project directory inside the workspace. Pass project as an absolute path to that project's root. For a Git project, project must be the repository root, not a subdirectory. Snapshot format: first line GEN<TAB>expected_generation; each following line is kind<TAB>text. Kinds: G=an outcome or requirement a later task must still satisfy; R=a component, ownership, or interface boundary later changes must not cross unless the boundary is changed; C=an architecture or implementation rule later changes must satisfy; D=a project decision already selected and still in force; F=a fact confirmed by a test, tool, or inspection that is not present in source files and is not directly retrievable from Git or rg; T=an unfinished action intentionally deferred to a later task or chat. Do not save hypotheses, raw command or test output, current build/test status, or facts present in source files or directly retrievable from Git or rg. The snapshot is a complete replacement, not a delta. Preserve records whose statements are still true and in force; remove records whose statements are no longer true or in force; replace records whose stored statement changed. If expected_generation is 0, checkpoint only if at least one record matches a kind definition above. Otherwise call this tool only when at least one record was added, removed, or changed. On CONTEXT_CHANGED, call project_context again for the same project, apply the intended additions, removals, and changes to that latest snapshot, and retry."
    )]
    async fn project_checkpoint(
        &self,
        Parameters(request): Parameters<ProjectCheckpointRequest>,
    ) -> CallToolResult {
        context_result(
            tokio::task::spawn_blocking(move || {
                let (base, relative) = project_storage(&request.project)?;
                context::checkpoint(&base, relative, &request.snapshot, &FILE_MUTATION)
                    .map(|generation| format!("GEN\t{generation}\n"))
            })
            .await
            .unwrap_or_else(|_| {
                Err(context::ContextError {
                    code: "STORAGE_ERROR",
                    message: "context worker failed".into(),
                })
            }),
        )
    }
}

#[tool_handler(router = ROUTER)]
impl rmcp::ServerHandler for Rivet {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(
                Implementation::new("rivet", env!("CARGO_PKG_VERSION"))
                    .with_title("Rivet")
                    .with_description(
                        "Local MCP server for registered commands and the current workspace.",
                    )
                    .with_website_url("https://github.com/agredyaev/rivet"),
            )
            .with_instructions(SERVER_INSTRUCTIONS)
    }
}

#[cfg(test)]
mod direct_tests {
    use super::*;
    use std::{
        fs,
        sync::{
            OnceLock,
            atomic::{AtomicU64, Ordering},
        },
        time::{SystemTime, UNIX_EPOCH},
    };

    static TEST_ROOT: OnceLock<std::path::PathBuf> = OnceLock::new();
    static NEXT_FILE: AtomicU64 = AtomicU64::new(1);

    pub(crate) fn direct_root() -> std::path::PathBuf {
        TEST_ROOT
            .get_or_init(|| {
                let nonce = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let root = config::test_session()
                    .root
                    .path
                    .join(format!(".rivet-direct-mcp-{}-{nonce}", std::process::id()));
                fs::create_dir_all(&root).unwrap();
                root
            })
            .clone()
    }

    fn unique_file(prefix: &str) -> std::path::PathBuf {
        let sequence = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        direct_root().join(format!("{prefix}-{sequence}.txt"))
    }

    #[tokio::test]
    async fn direct_stateless_tools_list_uses_same_router() {
        let _root = direct_root();
        let runtime = Rivet::new();
        let request = br#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#;
        let response = runtime.dispatch_jsonrpc(request).await.unwrap();
        let Dispatch::Response(raw) = response else {
            panic!("tools/list must return a terminal response");
        };
        let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        let tools = value["result"]["tools"].as_array().unwrap();
        for name in [
            "run_command",
            "run_commands",
            "start_process",
            "list_processes",
        ] {
            let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
            let properties = &tool["inputSchema"]["properties"];
            assert!(properties.get("meta").is_none());
            assert!(properties.get("session_id").is_none());
        }
        assert!(tools.iter().any(|tool| tool["name"] == "run_command"));
        assert!(tools.iter().any(|tool| tool["name"] == "read_files"));
        assert!(tools.iter().any(|tool| tool["name"] == "list_processes"));
        assert!(tools.iter().any(|tool| tool["name"] == "project_context"));
        assert!(
            tools
                .iter()
                .any(|tool| tool["name"] == "project_checkpoint")
        );
        assert!(
            !tools
                .iter()
                .any(|tool| tool["name"] == "list_ready_processes")
        );
        runtime.shutdown().await;
    }

    #[tokio::test]
    async fn direct_list_processes_uses_request_scoped_session_metadata() {
        let _root = direct_root();
        let runtime = Rivet::new();
        let request = |id, meta: serde_json::Value| {
            serde_json::to_vec(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": {"name": "list_processes", "_meta": meta}
            }))
            .unwrap()
        };
        let a = request(1, json!({"openai/session": "chat-a"}));
        let b = request(2, json!({"openai/session": "chat-b"}));
        let (a, b) = tokio::join!(runtime.dispatch_jsonrpc(&a), runtime.dispatch_jsonrpc(&b));
        for (response, expected) in [(a, "chat-a"), (b, "chat-b")] {
            let Dispatch::Response(raw) = response.unwrap() else {
                panic!("list_processes must return a terminal response");
            };
            let value: Value = serde_json::from_slice(&raw).unwrap();
            assert_eq!(
                value["result"]["structuredContent"]["current_session_id"],
                expected
            );
        }
        for meta in [json!({}), json!({"openai/session": 7})] {
            let raw = request(3, meta);
            let Dispatch::Response(raw) = runtime.dispatch_jsonrpc(&raw).await.unwrap() else {
                panic!("list_processes must return a terminal response");
            };
            let value: Value = serde_json::from_slice(&raw).unwrap();
            let content = &value["result"]["structuredContent"];
            assert_eq!(content.get("current_session_id"), Some(&Value::Null));
        }
    }

    #[test]
    fn project_storage_accepts_workspace_root() {
        let config = crate::config::test_session();
        let (_, relative) = project_storage(config.root.path.to_str().unwrap()).unwrap();
        assert_eq!(relative, ".rivet/context");
    }

    #[tokio::test]
    async fn direct_project_context_is_scoped_per_project() {
        let runtime = Rivet::new();
        let project_a = direct_root().join("project-a");
        let project_b = direct_root().join("project-b");
        fs::create_dir_all(project_a.join(".git")).unwrap();
        fs::create_dir_all(project_a.join("nested")).unwrap();
        fs::create_dir_all(&project_b).unwrap();

        let read = |id: u64, project: &std::path::Path| {
            serde_json::to_vec(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": {
                    "name": "project_context",
                    "arguments": {"project": project}
                }
            }))
            .unwrap()
        };

        let Dispatch::Response(raw) = runtime
            .dispatch_jsonrpc(&read(20, &project_a))
            .await
            .unwrap()
        else {
            panic!("project_context must return a terminal response");
        };
        let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(value["result"]["content"][0]["text"], "GEN\t0\n");

        let checkpoint_a = serde_json::to_vec(&json!({
            "jsonrpc": "2.0",
            "id": 21,
            "method": "tools/call",
            "params": {
                "name": "project_checkpoint",
                "arguments": {
                    "project": project_a,
                    "snapshot": "GEN\t0\nG\tKeep project A context separate.\n"
                }
            }
        }))
        .unwrap();
        let Dispatch::Response(raw) = runtime.dispatch_jsonrpc(&checkpoint_a).await.unwrap() else {
            panic!("project_checkpoint must return a terminal response");
        };
        let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(value["result"]["isError"], false);
        assert_eq!(value["result"]["content"][0]["text"], "GEN\t1\n");

        let Dispatch::Response(raw) = runtime
            .dispatch_jsonrpc(&read(22, &project_b))
            .await
            .unwrap()
        else {
            panic!("project_context must return a terminal response");
        };
        let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(value["result"]["content"][0]["text"], "GEN\t0\n");

        let Dispatch::Response(raw) = runtime
            .dispatch_jsonrpc(&read(23, &project_a))
            .await
            .unwrap()
        else {
            panic!("project_context must return a terminal response");
        };
        let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(
            value["result"]["content"][0]["text"],
            "GEN\t1\nG\tKeep project A context separate.\n"
        );

        let nested = read(24, &project_a.join("nested"));
        let Dispatch::Response(raw) = runtime.dispatch_jsonrpc(&nested).await.unwrap() else {
            panic!("nested Git project path must return a terminal response");
        };
        let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(value["result"]["isError"], true);
        assert!(
            value["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("INVALID_CONTEXT\tGit project must point to the repository root")
        );

        let outside =
            std::env::temp_dir().join(format!("rivet-outside-context-{}", std::process::id()));
        fs::create_dir_all(&outside).unwrap();
        let denied = read(25, &outside);
        let Dispatch::Response(raw) = runtime.dispatch_jsonrpc(&denied).await.unwrap() else {
            panic!("project_context denial must return a terminal response");
        };
        let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(value["result"]["isError"], true);
        assert!(
            value["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("INVALID_CONTEXT\t")
        );

        runtime.shutdown().await;
        let _ = fs::remove_dir_all(outside);
    }

    #[tokio::test]
    async fn direct_read_files_preserves_results_and_total_bound() {
        let runtime = Rivet::new();
        let a = unique_file("a");
        let b = unique_file("b");
        fs::write(&a, "alpha").unwrap();
        fs::write(&b, "bravo").unwrap();

        let request = serde_json::to_vec(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "read_files",
                "arguments": {
                    "files": [
                        {"path": a, "offset": 0, "limit": 5},
                        {"path": b, "offset": 1, "limit": 3}
                    ]
                }
            }
        }))
        .unwrap();
        let response = runtime.dispatch_jsonrpc(&request).await.unwrap();
        let Dispatch::Response(raw) = response else {
            panic!("read_files must return a terminal response");
        };
        let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        let rows = value["result"]["structuredContent"]["results"]
            .as_array()
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["ok"], true);
        assert_eq!(rows[0]["result"]["text"], "alpha");
        assert_eq!(rows[1]["ok"], true);
        assert_eq!(rows[1]["result"]["text"], "rav");

        let oversized = serde_json::to_vec(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "read_files",
                "arguments": {
                    "files": [
                        {"path": a, "limit": 3 * 1024 * 1024},
                        {"path": b, "limit": 3 * 1024 * 1024}
                    ]
                }
            }
        }))
        .unwrap();
        let response = runtime.dispatch_jsonrpc(&oversized).await.unwrap();
        let Dispatch::Response(raw) = response else {
            panic!("read_files bound failure must return a terminal response");
        };
        let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(
            value["result"]["structuredContent"]["code"],
            "INVALID_REQUEST"
        );

        runtime.shutdown().await;
        let _ = fs::remove_file(a);
        let _ = fs::remove_file(b);
    }

    #[tokio::test]
    async fn direct_notification_is_acknowledged_without_retained_session() {
        let _root = direct_root();
        let runtime = Rivet::new();
        let notification = br#"{"jsonrpc":"2.0","method":"notifications/initialized","params":{}}"#;
        assert!(matches!(
            runtime.dispatch_jsonrpc(notification).await.unwrap(),
            Dispatch::NotificationAck
        ));
        runtime.shutdown().await;
    }
}
