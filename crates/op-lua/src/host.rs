use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mlua::{Function, Lua, Table, Value};
use op_core::{DocumentEngine, SafeRoot};

use crate::contract::{
    PluginCommandSpec, PluginError, PluginHostApi, PluginMeta, PluginToolSpec, SandboxLimits,
};
use crate::sandbox::{SandboxGuard, create_sandboxed_vm, json_to_lua, lua_to_json, map_lua_error};

#[derive(Debug, Clone)]
struct RegisteredPlugin {
    meta: PluginMeta,
    source: String,
    chunk_name: String,
}

#[derive(Clone)]
pub struct LuaPluginHost {
    engine: Arc<dyn DocumentEngine>,
    safe_root: SafeRoot,
    limits: SandboxLimits,
    plugins: Vec<RegisteredPlugin>,
}

impl fmt::Debug for LuaPluginHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LuaPluginHost")
            .field("safe_root", &self.safe_root)
            .field("limits", &self.limits)
            .field("plugin_count", &self.plugins.len())
            .finish()
    }
}

impl LuaPluginHost {
    #[must_use]
    pub fn new(
        engine: Arc<dyn DocumentEngine>,
        safe_root: SafeRoot,
        limits: SandboxLimits,
    ) -> Self {
        Self {
            engine,
            safe_root,
            limits,
            plugins: Vec::new(),
        }
    }

    pub fn discover(
        plugins_dir: &Path,
        engine: Arc<dyn DocumentEngine>,
        safe_root: SafeRoot,
        limits: SandboxLimits,
    ) -> Result<Self, PluginError> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        for entry in std::fs::read_dir(plugins_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            }
        }
        dirs.sort();

        let mut plugins = Vec::new();
        let mut seen_names = HashSet::new();
        for dir in dirs {
            let manifest_path = dir.join("plugin.lua");
            if !manifest_path.is_file() {
                continue;
            }
            let dir_name = dir
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("plugin");
            let chunk_name = format!("@plugins/{dir_name}/plugin.lua");
            let source = std::fs::read_to_string(&manifest_path)?;
            let meta = parse_plugin_manifest(&engine, &safe_root, limits, &source, &chunk_name)?;
            if !seen_names.insert(meta.name.clone()) {
                return Err(PluginError::InvalidManifest(format!(
                    "duplicate plugin name `{}`",
                    meta.name
                )));
            }
            plugins.push(RegisteredPlugin {
                meta,
                source,
                chunk_name,
            });
        }
        plugins.sort_by(|a, b| a.meta.name.cmp(&b.meta.name));

        Ok(Self {
            engine,
            safe_root,
            limits,
            plugins,
        })
    }

    fn create_vm(&self) -> Result<(Lua, SandboxGuard), PluginError> {
        create_sandboxed_vm(&self.engine, &self.safe_root, self.limits)
    }

    fn load_plugin_table(
        &self,
        lua: &Lua,
        plugin: &RegisteredPlugin,
    ) -> Result<Table, PluginError> {
        let value: Value = lua
            .load(&plugin.source)
            .set_name(&plugin.chunk_name)
            .eval()
            .map_err(map_lua_error)?;
        match value {
            Value::Table(table) => Ok(table),
            other => Err(PluginError::InvalidManifest(format!(
                "plugin `{}` must return a table, got {}",
                plugin.meta.name,
                other.type_name()
            ))),
        }
    }
}

impl PluginHostApi for LuaPluginHost {
    fn list_plugins(&self) -> Vec<PluginMeta> {
        self.plugins.iter().map(|p| p.meta.clone()).collect()
    }

    fn list_mcp_tools(&self) -> Vec<PluginToolSpec> {
        self.plugins
            .iter()
            .flat_map(|p| p.meta.tools.iter().cloned())
            .collect()
    }

    fn run_command(
        &self,
        plugin: &str,
        command: &str,
        input: serde_json::Value,
    ) -> Result<serde_json::Value, PluginError> {
        let entry = self
            .plugins
            .iter()
            .find(|p| p.meta.name == plugin)
            .ok_or_else(|| PluginError::PluginNotFound(plugin.to_owned()))?;

        if !entry.meta.commands.iter().any(|c| c.name == command) {
            return Err(PluginError::CommandNotFound {
                plugin: plugin.to_owned(),
                command: command.to_owned(),
            });
        }

        let (lua, guard) = self.create_vm()?;
        let manifest = self.load_plugin_table(&lua, entry)?;
        guard.check()?;
        let commands: Table = manifest.get("commands").map_err(map_lua_error)?;
        let cmd_table: Table = commands.get(command).map_err(map_lua_error)?;
        let run_fn: Function = cmd_table.get("run").map_err(map_lua_error)?;

        let lua_input = json_to_lua(&lua, &input)?;
        let result: Value = run_fn.call(lua_input).map_err(map_lua_error)?;
        guard.check()?;
        lua_to_json(&lua, result)
    }

    fn call_mcp_tool(
        &self,
        full_name: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, PluginError> {
        let (entry, tool_spec) = self
            .plugins
            .iter()
            .find_map(|p| {
                p.meta
                    .tools
                    .iter()
                    .find(|t| t.full_name == full_name)
                    .map(|t| (p, t))
            })
            .ok_or_else(|| PluginError::ToolNotFound(full_name.to_owned()))?;

        let (lua, guard) = self.create_vm()?;
        let manifest = self.load_plugin_table(&lua, entry)?;
        guard.check()?;
        let tools: Table = manifest.get("tools").map_err(map_lua_error)?;
        let tool_table: Table = tools.get(tool_spec.tool.as_str()).map_err(map_lua_error)?;
        let run_fn: Function = tool_table.get("run").map_err(map_lua_error)?;

        let lua_args = json_to_lua(&lua, &args)?;
        let result: Value = run_fn.call(lua_args).map_err(map_lua_error)?;
        guard.check()?;
        lua_to_json(&lua, result)
    }

    fn eval_script(
        &self,
        code: &str,
        input: serde_json::Value,
    ) -> Result<serde_json::Value, PluginError> {
        let (lua, guard) = self.create_vm()?;
        let lua_input = json_to_lua(&lua, &input)?;
        lua.globals()
            .set("INPUT", lua_input)
            .map_err(map_lua_error)?;
        let result: Value = lua
            .load(code)
            .set_name("@eval")
            .eval()
            .map_err(map_lua_error)?;
        guard.check()?;
        lua_to_json(&lua, result)
    }
}

fn parse_plugin_manifest(
    engine: &Arc<dyn DocumentEngine>,
    safe_root: &SafeRoot,
    limits: SandboxLimits,
    source: &str,
    chunk_name: &str,
) -> Result<PluginMeta, PluginError> {
    let (lua, guard) = create_sandboxed_vm(engine, safe_root, limits)?;
    let value: Value = lua
        .load(source)
        .set_name(chunk_name)
        .eval()
        .map_err(map_lua_error)?;
    guard.check()?;
    let table = match value {
        Value::Table(t) => t,
        other => {
            return Err(PluginError::InvalidManifest(format!(
                "{chunk_name} must return a table, got {}",
                other.type_name()
            )));
        }
    };

    let name = require_identifier(&table, "name", chunk_name)?;
    let version = require_non_empty_string(&table, "version", chunk_name)?;
    let description = require_non_empty_string(&table, "description", chunk_name)?;

    let commands = parse_commands(&table, chunk_name)?;
    let tools = parse_tools(&lua, &table, &name, chunk_name)?;

    Ok(PluginMeta {
        name,
        version,
        description,
        commands,
        tools,
    })
}

fn require_non_empty_string(
    table: &Table,
    field: &str,
    context: &str,
) -> Result<String, PluginError> {
    let val: Value = table.get(field).map_err(map_lua_error)?;
    let Value::String(s) = val else {
        return Err(PluginError::InvalidManifest(format!(
            "{context}: `{field}` must be a string"
        )));
    };
    let text = s
        .to_str()
        .map_err(|err| {
            PluginError::InvalidManifest(format!("{context}: invalid UTF-8 `{field}`: {err}"))
        })?
        .to_owned();
    if text.trim().is_empty() {
        return Err(PluginError::InvalidManifest(format!(
            "{context}: `{field}` must not be empty"
        )));
    }
    Ok(text)
}

fn require_identifier(table: &Table, field: &str, context: &str) -> Result<String, PluginError> {
    let text = require_non_empty_string(table, field, context)?;
    validate_identifier(&text, field, context)?;
    Ok(text)
}

fn validate_identifier(name: &str, kind: &str, context: &str) -> Result<(), PluginError> {
    let valid = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid {
        return Err(PluginError::InvalidManifest(format!(
            "{context}: invalid {kind} identifier `{name}`"
        )));
    }
    Ok(())
}

fn optional_table(table: &Table, field: &str, context: &str) -> Result<Option<Table>, PluginError> {
    let val: Value = table.get(field).map_err(map_lua_error)?;
    match val {
        Value::Nil => Ok(None),
        Value::Table(sub) => Ok(Some(sub)),
        other => Err(PluginError::InvalidManifest(format!(
            "{context}: `{field}` must be a table, got {}",
            other.type_name()
        ))),
    }
}

fn parse_commands(manifest: &Table, context: &str) -> Result<Vec<PluginCommandSpec>, PluginError> {
    let Some(commands_table) = optional_table(manifest, "commands", context)? else {
        return Ok(Vec::new());
    };
    let mut specs = Vec::new();
    for pair in commands_table.pairs::<Value, Value>() {
        let (key, val) = pair.map_err(map_lua_error)?;
        let Value::String(cmd_str) = key else {
            return Err(PluginError::InvalidManifest(format!(
                "{context}: command name must be a string"
            )));
        };
        let cmd_name = cmd_str
            .to_str()
            .map_err(|err| {
                PluginError::InvalidManifest(format!("{context}: invalid command name: {err}"))
            })?
            .to_owned();
        validate_identifier(&cmd_name, "command", context)?;

        let Value::Table(cmd_table) = val else {
            return Err(PluginError::InvalidManifest(format!(
                "{context}: command `{cmd_name}` must be a table"
            )));
        };
        let cmd_ctx = format!("{context}:commands.{cmd_name}");
        let description = require_non_empty_string(&cmd_table, "description", &cmd_ctx)?;
        require_function(&cmd_table, "run", &cmd_ctx)?;

        specs.push(PluginCommandSpec {
            name: cmd_name,
            description,
        });
    }
    specs.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(specs)
}

fn parse_tools(
    lua: &Lua,
    manifest: &Table,
    plugin_name: &str,
    context: &str,
) -> Result<Vec<PluginToolSpec>, PluginError> {
    let Some(tools_table) = optional_table(manifest, "tools", context)? else {
        return Ok(Vec::new());
    };
    let mut specs = Vec::new();
    for pair in tools_table.pairs::<Value, Value>() {
        let (key, val) = pair.map_err(map_lua_error)?;
        let Value::String(tool_str) = key else {
            return Err(PluginError::InvalidManifest(format!(
                "{context}: tool name must be a string"
            )));
        };
        let tool_name = tool_str
            .to_str()
            .map_err(|err| {
                PluginError::InvalidManifest(format!("{context}: invalid tool name: {err}"))
            })?
            .to_owned();
        validate_identifier(&tool_name, "tool", context)?;

        let Value::Table(tool_table) = val else {
            return Err(PluginError::InvalidManifest(format!(
                "{context}: tool `{tool_name}` must be a table"
            )));
        };
        let tool_ctx = format!("{context}:tools.{tool_name}");
        let description = require_non_empty_string(&tool_table, "description", &tool_ctx)?;
        require_function(&tool_table, "run", &tool_ctx)?;

        let schema_val: Value = tool_table.get("input_schema").map_err(map_lua_error)?;
        let input_schema = match schema_val {
            Value::Table(_) => lua_to_json(lua, schema_val)?,
            other => {
                return Err(PluginError::InvalidManifest(format!(
                    "{tool_ctx}: `input_schema` must be a table, got {}",
                    other.type_name()
                )));
            }
        };
        if !input_schema.is_object() {
            return Err(PluginError::InvalidManifest(format!(
                "{tool_ctx}: `input_schema` must serialize to a JSON object"
            )));
        }

        specs.push(PluginToolSpec {
            plugin: plugin_name.to_owned(),
            full_name: format!("plugin:{plugin_name}:{tool_name}"),
            tool: tool_name,
            description,
            input_schema,
        });
    }
    specs.sort_by(|a, b| a.full_name.cmp(&b.full_name));
    Ok(specs)
}

fn require_function(table: &Table, field: &str, context: &str) -> Result<(), PluginError> {
    let val: Value = table.get(field).map_err(map_lua_error)?;
    if matches!(val, Value::Function(_)) {
        Ok(())
    } else {
        Err(PluginError::InvalidManifest(format!(
            "{context}: `{field}` must be a function"
        )))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use op_core::{CoreError, MockDocumentEngine};
    use serde_json::json;

    use super::*;

    fn temp_workspace(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("op-lua-01-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_host(root: &Path) -> LuaPluginHost {
        let engine: Arc<dyn DocumentEngine> = Arc::new(MockDocumentEngine);
        let safe_root = SafeRoot::new(root).unwrap();
        LuaPluginHost::new(engine, safe_root, SandboxLimits::default())
    }

    #[test]
    fn blocked_globals_are_nil_in_sandbox() {
        let root = temp_workspace("blocked-globals");
        let host = make_host(&root);
        let result = host
            .eval_script(
                r#"
                return {
                    io = io == nil,
                    os = os == nil,
                    package = package == nil,
                    debug = debug == nil,
                    ffi = ffi == nil,
                    require = require == nil,
                    dofile = dofile == nil,
                    loadfile = loadfile == nil,
                    load = load == nil,
                    collectgarbage = collectgarbage == nil,
                    print = print == nil,
                    warn = warn == nil,
                }
                "#,
                json!(null),
            )
            .unwrap();

        for key in [
            "io",
            "os",
            "package",
            "debug",
            "ffi",
            "require",
            "dofile",
            "loadfile",
            "load",
            "collectgarbage",
            "print",
            "warn",
        ] {
            assert_eq!(result[key], json!(true), "{key} must be nil");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn op_bridges_are_readonly_and_metatable_locked() {
        let root = temp_workspace("readonly-bridge");
        let host = make_host(&root);

        let mt_locked = host
            .eval_script(
                r#"
                local _, pair_state = pairs(op)
                local keys = {}
                for k, _ in pairs(op) do
                    keys[k] = true
                end
                return {
                    op_mt = getmetatable(op) == false,
                    doc_mt = getmetatable(op.doc) == false,
                    pair_state_nil = pair_state == nil,
                    has_formats = keys["formats"] == true,
                }
                "#,
                json!(null),
            )
            .unwrap();
        assert_eq!(mt_locked["op_mt"], json!(true));
        assert_eq!(mt_locked["doc_mt"], json!(true));
        assert_eq!(mt_locked["pair_state_nil"], json!(true));
        assert_eq!(mt_locked["has_formats"], json!(true));

        let err_op_write = host
            .eval_script("op.formats = function() return {} end", json!(null))
            .unwrap_err();
        assert!(matches!(err_op_write, PluginError::Lua(_)));

        let err_rawset = host
            .eval_script(r#"rawset(op, "y", 2)"#, json!(null))
            .unwrap_err();
        assert!(matches!(err_rawset, PluginError::Lua(_)));

        let err_doc_rawset = host
            .eval_script(r#"rawset(op.doc, "y", 2)"#, json!(null))
            .unwrap_err();
        assert!(matches!(err_doc_rawset, PluginError::Lua(_)));

        let err_doc_write = host
            .eval_script("op.doc.open = nil", json!(null))
            .unwrap_err();
        assert!(matches!(err_doc_write, PluginError::Lua(_)));

        let err_setmt = host
            .eval_script("setmetatable(op, {})", json!(null))
            .unwrap_err();
        assert!(matches!(err_setmt, PluginError::Lua(_)));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn infinite_loop_and_pcall_bypass_hit_sandbox_violation() {
        let root = temp_workspace("infinite-loop");
        let engine: Arc<dyn DocumentEngine> = Arc::new(MockDocumentEngine);
        let safe_root = SafeRoot::new(&root).unwrap();
        let limits = SandboxLimits {
            max_memory_bytes: 32 * 1024 * 1024,
            max_instructions: 2_000,
        };
        let host = LuaPluginHost::new(engine, safe_root, limits);

        for script in [
            "while true do end",
            "pcall(function() while true do end end); return 'escaped'",
            "while true do pcall(function() while true do end end) end",
            "local function f() xpcall(f, f) end; xpcall(f, f)",
        ] {
            let err = host.eval_script(script, json!(null)).unwrap_err();
            assert!(
                matches!(err, PluginError::SandboxViolation(_)),
                "expected SandboxViolation for `{script}`, got {err:?}"
            );
        }

        let normal_pcall = host
            .eval_script(
                r#"local ok, err = pcall(function() error("boom") end); return { ok = ok, has_err = type(err) == "string" }"#,
                json!(null),
            )
            .unwrap();
        assert_eq!(normal_pcall["ok"], json!(false));
        assert_eq!(normal_pcall["has_err"], json!(true));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn memory_bomb_hits_sandbox_violation() {
        let root = temp_workspace("memory-bomb");
        let engine: Arc<dyn DocumentEngine> = Arc::new(MockDocumentEngine);
        let safe_root = SafeRoot::new(&root).unwrap();
        let limits = SandboxLimits {
            max_memory_bytes: 512 * 1024,
            max_instructions: 10_000_000,
        };
        let host = LuaPluginHost::new(engine, safe_root, limits);
        let err = host
            .eval_script(
                r#"
                local t = {}
                local chunk = string.rep("a", 4096)
                for i = 1, 1000 do
                    t[i] = chunk .. tostring(i)
                end
                return #t
                "#,
                json!(null),
            )
            .unwrap_err();
        assert!(
            matches!(err, PluginError::SandboxViolation(_)),
            "expected SandboxViolation, got {err:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn safe_root_path_traversal_and_all_bridge_methods() {
        let base = temp_workspace("safe-root");
        let workspace = base.join("ws");
        let outside = base.join("outside");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(workspace.join("inside.fig"), b"ok").unwrap();
        std::fs::write(outside.join("secret.fig"), b"nope").unwrap();

        let host = make_host(&workspace);

        let ok = host
            .eval_script(
                r#"
                local doc = op.doc.open("inside.fig")
                local pages = op.doc.pages(doc)
                local tree = op.doc.tree(doc, 0, 2)
                local node = op.node(doc, 0, "1:2")
                local found = op.doc.find(doc, "card", 0)
                local queried = op.query("inside.fig", "card", nil)
                local vars = op.doc.variables(doc)
                return {
                    formats = #op.formats(),
                    pages = #pages,
                    nodes = #tree.nodes,
                    node_name = node.name,
                    found = #found,
                    queried = #queried,
                    vars = #vars.variables,
                    direct_info = op.info("inside.fig").page_count,
                }
                "#,
                json!(null),
            )
            .unwrap();
        assert_eq!(ok["formats"], json!(1));
        assert_eq!(ok["pages"], json!(1));
        assert_eq!(ok["nodes"], json!(2));
        assert_eq!(ok["node_name"], json!("Card"));
        assert_eq!(ok["found"], json!(1));
        assert_eq!(ok["queried"], json!(1));
        assert_eq!(ok["vars"], json!(1));
        assert_eq!(ok["direct_info"], json!(1));

        let err = host
            .eval_script(r#"return op.info("../outside/secret.fig")"#, json!(null))
            .unwrap_err();
        assert!(
            matches!(err, PluginError::Core(CoreError::PathOutsideRoot(_))),
            "expected PathOutsideRoot, got {err:?}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn eval_script_binds_input_and_handles_null_safely() {
        let root = temp_workspace("eval-input");
        let host = make_host(&root);

        let res = host
            .eval_script(
                r#"
                return {
                    note = INPUT and INPUT.note or "missing",
                    page_is_nil = INPUT and (INPUT.page == nil) or false,
                }
                "#,
                json!({ "note": "hi", "page": null }),
            )
            .unwrap();
        assert_eq!(res["note"], json!("hi"));
        assert_eq!(res["page_is_nil"], json!(true));

        let null_res = host
            .eval_script("return INPUT == nil", json!(null))
            .unwrap();
        assert_eq!(null_res, json!(true));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn discover_and_dispatch_hello_plugin() {
        let root = temp_workspace("discover-hello");
        let plugins_dir = root.join("plugins");
        let hello_dir = plugins_dir.join("hello");
        std::fs::create_dir_all(&hello_dir).unwrap();
        std::fs::write(
            hello_dir.join("plugin.lua"),
            include_str!("../../../plugins/hello/plugin.lua"),
        )
        .unwrap();

        let engine: Arc<dyn DocumentEngine> = Arc::new(MockDocumentEngine);
        let safe_root = SafeRoot::new(&root).unwrap();
        let host =
            LuaPluginHost::discover(&plugins_dir, engine, safe_root, SandboxLimits::default())
                .unwrap();

        let plugins = host.list_plugins();
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].name, "hello");

        let tools = host.list_mcp_tools();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].full_name, "plugin:hello:summary");

        let cmd_out = host
            .run_command("hello", "summary", json!({ "note": "cli" }))
            .unwrap();
        assert_eq!(cmd_out["plugin"], json!("hello"));
        assert_eq!(cmd_out["note"], json!("cli"));

        let tool_out = host
            .call_mcp_tool("plugin:hello:summary", json!({ "note": "mcp" }))
            .unwrap();
        assert_eq!(tool_out["plugin"], json!("hello"));
        assert_eq!(tool_out["note"], json!("mcp"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manifest_schema_validation_rejects_invalid_manifests() {
        let root = temp_workspace("manifest-validation");
        let engine: Arc<dyn DocumentEngine> = Arc::new(MockDocumentEngine);
        let safe_root = SafeRoot::new(&root).unwrap();

        let invalid_cases = [
            ("non_table", r#"return "not-a-table""#),
            (
                "missing_name",
                r#"return { version = "0.1.0", description = "d" }"#,
            ),
            (
                "invalid_name_colon",
                r#"return { name = "bad:name", version = "0.1.0", description = "d" }"#,
            ),
            (
                "missing_version",
                r#"return { name = "ok", description = "d" }"#,
            ),
            (
                "bad_commands_type",
                r#"return { name = "ok", version = "0.1.0", description = "d", commands = "bad" }"#,
            ),
            (
                "command_missing_run",
                r#"return { name = "ok", version = "0.1.0", description = "d", commands = { ping = { description = "p" } } }"#,
            ),
            (
                "tool_missing_schema",
                r#"return { name = "ok", version = "0.1.0", description = "d", tools = { t = { description = "d", run = function() return {} end } } }"#,
            ),
            (
                "tool_array_schema",
                r#"return { name = "ok", version = "0.1.0", description = "d", tools = { t = { description = "d", input_schema = {"a"}, run = function() return {} end } } }"#,
            ),
        ];

        for (case_name, source) in invalid_cases {
            let plugins_dir = root.join(case_name);
            let plugin_dir = plugins_dir.join("sample");
            std::fs::create_dir_all(&plugin_dir).unwrap();
            std::fs::write(plugin_dir.join("plugin.lua"), source).unwrap();

            let err = LuaPluginHost::discover(
                &plugins_dir,
                Arc::clone(&engine),
                safe_root.clone(),
                SandboxLimits::default(),
            )
            .unwrap_err();
            assert!(
                matches!(err, PluginError::InvalidManifest(_)),
                "{case_name} should return InvalidManifest, got {err:?}"
            );
        }

        let dup_dir = root.join("duplicates");
        for folder in ["a", "b"] {
            let dir = dup_dir.join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("plugin.lua"),
                r#"return { name = "same", version = "0.1.0", description = "d" }"#,
            )
            .unwrap();
        }
        let dup_err =
            LuaPluginHost::discover(&dup_dir, engine, safe_root, SandboxLimits::default())
                .unwrap_err();
        assert!(matches!(dup_err, PluginError::InvalidManifest(_)));

        let _ = std::fs::remove_dir_all(&root);
    }
}
