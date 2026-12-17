//! Local MCP adapter. Only the service can resolve a credential or authorize an operation.
use agent_graph_api::{Level, Operation, Replies};
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt, model::*, service::RequestContext,
    transport::stdio_pipes,
};
use serde_json::{Value, json};
use std::sync::LazyLock;

struct Bridge {
    token: String,
}

impl Bridge {
    async fn request(&self, op: Operation) -> anyhow::Result<Value> {
        let mut replies = Replies::connect(op, Some(&self.token)).await.map_err(|_| {
            anyhow::anyhow!("Cannot reach Agent Graph. Check the service and XDG_STATE_HOME.")
        })?;
        let reply = replies.receive().await;
        // Even a validation error may quote untrusted content from disk.
        let text = match &reply {
            Ok(value) => value.to_string(),
            Err(error) => error.to_string(),
        };
        self.check_credential(&text)?;
        reply
    }

    fn check_credential(&self, text: &str) -> anyhow::Result<()> {
        // Fail closed instead of returning a partially redacted definition that
        // an author could save over the original. Check both directions.
        static CREDENTIAL: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(r#"(?ix)
                \bbearer\s+[^\s"']+ | \bbasic\s+[a-z0-9+/]{12,}={0,2}
                | (?:token|password|secret|api[_-]?key|authorization|credential|private[_-]?key|access[_-]?key|cookie)
                  (?: "\s*:\s*"[^"]+ | \s*[:=]\s*[^\s"']+ )
                | \b(?:gh[pousr]_|github_pat_|sk-|xox[baprs]-)[a-z0-9_-]{8,}
                | (?:AKIA|ASIA)[A-Z0-9]{16}
                | ://[^/\s]+:[^/\s]+@
                | -----BEGIN\s+.*PRIVATE\s+KEY-----
            "#).unwrap()
        });
        anyhow::ensure!(
            !text.contains(&self.token) && !CREDENTIAL.is_match(text),
            "Remove credentials from Workflow data and rotate any exposed grants."
        );
        Ok(())
    }
}

fn tool(
    name: &'static str,
    description: &'static str,
    properties: Value,
    required: &[&str],
) -> Tool {
    let schema = json!({"type":"object","properties":properties,"required":required,"additionalProperties":false});
    Tool::new(name, description, schema.as_object().unwrap().clone())
}

// Discovery reflects the grant. Calling a known tool always goes through the
// service, including calls made from a stale tool list.
fn tools(author: bool, level: Level, loops: bool) -> Vec<Tool> {
    let mut tools = vec![
        tool(
            "providers",
            "Inspect provider readiness, models, efforts and supported actions.",
            json!({}),
            &[],
        ),
        tool(
            "capabilities",
            "Discover your Workflow source, grants and supported operations.",
            json!({}),
            &[],
        ),
        tool(
            "workflowSchema",
            "Get the JSON Schema for a Workflow definition.",
            json!({}),
            &[],
        ),
    ];
    let source = json!({"type":"object","properties":{
        "file":{"type":"string","pattern":r"^[^/]*\.workflow\.json$"},
        "project":{"type":["string","null"],"description":"Absolute repository path. Omit for Global."}
    },"required":["file"],"additionalProperties":false});
    let revision = json!({"type":"string","description":"Revision from loadWorkflow."});
    if author {
        tools.push(tool("prompt","Read a referenced Markdown Prompt or save text. Supply the returned revision to replace it. Shared edits require the desktop owner.",json!({"source":source,"file":{"type":"string"},"text":{"type":"string"},"revision":revision}),&["source","file"]));
        tools.push(tool(
            "loadWorkflow",
            "Read the definition, referenced files and revision.",
            json!({"source":source}),
            &["source"],
        ));
        tools.push(tool(
            "validateWorkflow",
            "Check a draft against its source without saving it.",
            json!({"source":source,"definition":{"type":"object"}}),
            &["source", "definition"],
        ));
        tools.push(tool(
            "saveWorkflow",
            "Save a complete definition. Omit revision only to create a new import, which resets grants.",
            json!({"source":source,"definition":{"type":"object"},"revision":revision}),
            &["source","definition"],
        ));
    }
    if level >= Level::Observe {
        tools.push(tool(
            "projects",
            "List the registered Project in this Workflow grant.",
            json!({}),
            &[],
        ));
        tools.push(tool(
            "inspectWorkspace",
            "Inspect the retained Workspace for an authorized Run.",
            json!({"id":{"type":"integer","minimum":1}}),
            &["id"],
        ));
        tools.push(tool(
            "watch",
            "Read Runs, Attempts, pending decisions, Trigger requests and activity after a cursor (0 for all). Poll with the returned cursor.",
            json!({"after":{"type":"integer","minimum":0}}),
            &["after"],
        ));
    }
    let id = json!({"type":"integer","minimum":1});
    if level >= Level::Operate {
        tools.push(tool(
            "startWorkflow",
            "Supply typed inputs, or name an agent Trigger and pass event data in inputs. Returns a Run or a queued, skipped or failed request.",
            json!({"source":source,"revision":revision,"trigger":{"type":"string"},"inputs":{"type":"object"}}),
            &["source", "inputs"],
        ));
        for (name, description) in [
            (
                "pause",
                "Pause new work in this Run. Active work can finish.",
            ),
            ("resume", "Resume a paused Run without granting approval."),
            ("cancel", "Cancel a Run and report retained effects."),
            (
                "retry",
                "Retry a failed or cancelled Run from its frozen snapshot.",
            ),
        ] {
            tools.push(tool(name, description, json!({"id":id}), &["id"]));
        }
    }
    if level >= Level::Override {
        tools.push(tool("sessionAction","Use the current session turn and one of its advertised actions. Reply and redirect require text. Tool consent never changes the Execution Profile.",json!({"id":id,"turn":{"type":"string"},"action":{"enum":["reply","redirect","allow","deny","interrupt"]},"text":{"type":"string"}}),&["id","turn","action"]));
        if loops {
            tools.push(tool(
                "extendLoop",
                "Grant additional Iterations at the current Loop limit using loopPause.id.",
                json!({"id":id,"decision":{"type":"string"},"additional":{"type":"integer","minimum":1},"reason":{"type":"string"}}),
                &["id","decision","additional","reason"],
            ));
        }
        tools.push(tool(
            "overrideStep",
            "Adjust an active paused Step only where all reachable successors are unprotected data. Supply instructions, outputs or an outgoing Step ID as branch.",
            json!({
                "id":id,"stepId":{"type":"string"},"attempt":id,"reason":{"type":"string"},
                "instructions":{"type":"string"},"outputs":{"type":"object"},"branch":{"type":"string"}
            }),
            &["id","stepId","attempt","reason"],
        ));
    }
    tools
}

fn discovered(caps: &Value) -> Vec<Tool> {
    tools(
        caps["author"] == true,
        serde_json::from_value(caps["level"].clone()).unwrap_or(Level::None),
        caps["loops"] == true,
    )
}

impl Bridge {
    async fn call(&self, request: CallToolRequestParams) -> anyhow::Result<Value> {
        let tool = tools(true, Level::Override, true)
            .into_iter()
            .find(|t| t.name == request.name)
            .ok_or_else(|| anyhow::anyhow!("Unknown or human-only operation. Use tools/list."))?;
        let mut args = request.arguments.unwrap_or_default();
        self.check_credential(&serde_json::to_string(&args)?)?;
        let schema = Value::Object((*tool.input_schema).clone());
        if let Err(error) = jsonschema::validate(&schema, &Value::Object(args.clone())) {
            anyhow::bail!(
                "Invalid {} arguments at {}. Check the input schema in tools/list.",
                tool.name,
                error.instance_path()
            );
        }
        args.insert("op".into(), json!(tool.name));
        let op = serde_json::from_value(Value::Object(args))
            .map_err(|_| anyhow::anyhow!("Invalid {} arguments. Check tools/list.", tool.name))?;
        let mut value = self.request(op).await?;
        if tool.name == "capabilities" {
            value["operations"] = json!(
                discovered(&value)
                    .iter()
                    .map(|t| &t.name)
                    .collect::<Vec<_>>()
            );
        }
        Ok(value)
    }
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new("agent-graph", env!("CARGO_PKG_VERSION")),
        )
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let caps = self
            .request(Operation::Capabilities)
            .await
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        Ok(ListToolsResult {
            tools: discovered(&caps),
            ..Default::default()
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        Ok(match self.call(request).await {
            Ok(value) => CallToolResult::structured(value),
            Err(e) => CallToolResult::structured_error(json!({"error":e.to_string()})),
        }
        .into())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let token = std::env::var("AGENT_GRAPH_TOKEN")
        .ok()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| anyhow::anyhow!("Supply a Workflow credential in AGENT_GRAPH_TOKEN"))?;
    Bridge { token }
        .serve(stdio_pipes())
        .await?
        .waiting()
        .await?;
    Ok(())
}
