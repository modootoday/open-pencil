use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mlua::{Function, Lua, Table, Value};
use open_pencil_core::{DocumentEngine, SafeRoot};

use crate::contract::{
    PluginCapability, PluginCommandSpec, PluginError, PluginHooksSpec, PluginHostApi, PluginMeta,
    PluginPromptArg, PluginPromptMessage, PluginPromptSpec, PluginToolSpec, SandboxLimits,
};
use crate::sandbox::{
    attach_instruction_hook, create_sandboxed_vm, json_to_lua, lua_to_json, map_lua_error,
};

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

    fn create_vm(&self, capabilities: &[PluginCapability]) -> Result<Lua, PluginError> {
        create_sandboxed_vm(&self.engine, &self.safe_root, self.limits, capabilities)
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

    fn list_prompts(&self) -> Vec<PluginPromptSpec> {
        self.plugins
            .iter()
            .flat_map(|p| p.meta.prompts.iter().cloned())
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

        let lua = self.create_vm(&entry.meta.capabilities)?;
        let (_hook_guard, guard) = attach_instruction_hook(&lua, self.limits.max_instructions)?;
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

        let lua = self.create_vm(&entry.meta.capabilities)?;
        let (_hook_guard, guard) = attach_instruction_hook(&lua, self.limits.max_instructions)?;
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

    fn get_prompt(
        &self,
        full_name: &str,
        args: serde_json::Value,
    ) -> Result<Vec<PluginPromptMessage>, PluginError> {
        let (entry, prompt_spec) = self
            .plugins
            .iter()
            .find_map(|p| {
                p.meta
                    .prompts
                    .iter()
                    .find(|prompt| prompt.full_name == full_name)
                    .map(|prompt| (p, prompt))
            })
            .ok_or_else(|| PluginError::PromptNotFound(full_name.to_owned()))?;

        let lua = self.create_vm(&entry.meta.capabilities)?;
        let (_hook_guard, guard) = attach_instruction_hook(&lua, self.limits.max_instructions)?;
        let manifest = self.load_plugin_table(&lua, entry)?;
        guard.check()?;
        let prompts: Table = manifest.get("prompts").map_err(map_lua_error)?;
        let prompt_table: Table = prompts
            .get(prompt_spec.prompt.as_str())
            .map_err(map_lua_error)?;
        let render_fn: Function = prompt_table.get("render").map_err(map_lua_error)?;

        let lua_args = json_to_lua(&lua, &args)?;
        let result: Value = render_fn.call(lua_args).map_err(map_lua_error)?;
        guard.check()?;
        parse_rendered_prompt_messages(&lua, result, &prompt_spec.full_name)
    }

    fn eval_script(
        &self,
        code: &str,
        input: serde_json::Value,
    ) -> Result<serde_json::Value, PluginError> {
        let lua = self.create_vm(&[PluginCapability::DocRead])?;
        let (_hook_guard, guard) = attach_instruction_hook(&lua, self.limits.max_instructions)?;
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
    let lua = create_sandboxed_vm(engine, safe_root, limits, &[])?;
    let (_hook_guard, guard) = attach_instruction_hook(&lua, limits.max_instructions)?;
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

    let capabilities = parse_capabilities(&table, chunk_name)?;
    let hooks = parse_hooks(&table, chunk_name)?;
    let commands = parse_commands(&table, chunk_name)?;
    let tools = parse_tools(&lua, &table, &name, chunk_name)?;
    let prompts = parse_prompts(&table, &name, chunk_name)?;

    Ok(PluginMeta {
        name,
        version,
        description,
        capabilities,
        hooks,
        commands,
        tools,
        prompts,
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

fn parse_rendered_prompt_messages(
    lua: &Lua,
    value: Value,
    context: &str,
) -> Result<Vec<PluginPromptMessage>, PluginError> {
    match value {
        Value::String(text) => Ok(vec![PluginPromptMessage {
            role: "user".to_owned(),
            content: text
                .to_str()
                .map_err(|err| {
                    PluginError::InvalidManifest(format!("{context}: invalid UTF-8 prompt: {err}"))
                })?
                .to_owned(),
        }]),
        Value::Table(_) => {
            let json = lua_to_json(lua, value)?;
            serde_json::from_value::<Vec<PluginPromptMessage>>(json).map_err(|err| {
                PluginError::InvalidManifest(format!(
                    "{context}: prompt render must return string or message array: {err}"
                ))
            })
        }
        other => Err(PluginError::InvalidManifest(format!(
            "{context}: prompt render returned unsupported type {}",
            other.type_name()
        ))),
    }
}

fn parse_capabilities(
    manifest: &Table,
    context: &str,
) -> Result<Vec<PluginCapability>, PluginError> {
    let Some(caps_table) = optional_table(manifest, "capabilities", context)? else {
        return Ok(Vec::new());
    };
    let mut caps = Vec::new();
    for item in caps_table.sequence_values::<Value>() {
        let Value::String(raw) = item.map_err(map_lua_error)? else {
            return Err(PluginError::InvalidManifest(format!(
                "{context}: `capabilities` entries must be strings"
            )));
        };
        let cap_str = raw.to_str().map_err(|err| {
            PluginError::InvalidManifest(format!("{context}: invalid capability string: {err}"))
        })?;
        let parsed = PluginCapability::parse(&cap_str)?;
        if !caps.contains(&parsed) {
            caps.push(parsed);
        }
    }
    caps.sort();
    Ok(caps)
}

fn parse_string_list(
    table: &Table,
    field: &str,
    context: &str,
) -> Result<Vec<String>, PluginError> {
    let Some(list_table) = optional_table(table, field, context)? else {
        return Ok(Vec::new());
    };
    let mut items = Vec::new();
    for val in list_table.sequence_values::<Value>() {
        let Value::String(s) = val.map_err(map_lua_error)? else {
            return Err(PluginError::InvalidManifest(format!(
                "{context}: `{field}` items must be strings"
            )));
        };
        items.push(
            s.to_str()
                .map_err(|err| {
                    PluginError::InvalidManifest(format!(
                        "{context}: invalid UTF-8 `{field}`: {err}"
                    ))
                })?
                .to_owned(),
        );
    }
    Ok(items)
}

fn parse_hooks(manifest: &Table, context: &str) -> Result<PluginHooksSpec, PluginError> {
    let Some(hooks_table) = optional_table(manifest, "hooks", context)? else {
        return Ok(PluginHooksSpec::default());
    };
    let hook_ctx = format!("{context}:hooks");
    Ok(PluginHooksSpec {
        lint_rules: parse_string_list(&hooks_table, "lint_rules", &hook_ctx)?,
        analyzers: parse_string_list(&hooks_table, "analyzers", &hook_ctx)?,
        exporters: parse_string_list(&hooks_table, "exporters", &hook_ctx)?,
        transforms: parse_string_list(&hooks_table, "transforms", &hook_ctx)?,
        prompts: parse_string_list(&hooks_table, "prompts", &hook_ctx)?,
    })
}

fn parse_prompts(
    manifest: &Table,
    plugin_name: &str,
    context: &str,
) -> Result<Vec<PluginPromptSpec>, PluginError> {
    let Some(prompts_table) = optional_table(manifest, "prompts", context)? else {
        return Ok(Vec::new());
    };
    let mut specs = Vec::new();
    for pair in prompts_table.pairs::<Value, Value>() {
        let (key, val) = pair.map_err(map_lua_error)?;
        let Value::String(prompt_str) = key else {
            return Err(PluginError::InvalidManifest(format!(
                "{context}: prompt name must be a string"
            )));
        };
        let prompt_name = prompt_str
            .to_str()
            .map_err(|err| {
                PluginError::InvalidManifest(format!("{context}: invalid prompt name: {err}"))
            })?
            .to_owned();
        validate_identifier(&prompt_name, "prompt", context)?;

        let Value::Table(prompt_table) = val else {
            return Err(PluginError::InvalidManifest(format!(
                "{context}: prompt `{prompt_name}` must be a table"
            )));
        };
        let prompt_ctx = format!("{context}:prompts.{prompt_name}");
        let description = require_non_empty_string(&prompt_table, "description", &prompt_ctx)?;
        require_function(&prompt_table, "render", &prompt_ctx)?;

        let mut arguments = Vec::new();
        if let Some(args_table) = optional_table(&prompt_table, "arguments", &prompt_ctx)? {
            for item in args_table.sequence_values::<Value>() {
                let Value::Table(arg_table) = item.map_err(map_lua_error)? else {
                    return Err(PluginError::InvalidManifest(format!(
                        "{prompt_ctx}: argument entry must be a table"
                    )));
                };
                let arg_name = require_identifier(&arg_table, "name", &prompt_ctx)?;
                let arg_desc = require_non_empty_string(&arg_table, "description", &prompt_ctx)?;
                let required = arg_table
                    .get::<Option<bool>>("required")
                    .map_err(map_lua_error)?
                    .unwrap_or(false);
                arguments.push(PluginPromptArg {
                    name: arg_name,
                    description: arg_desc,
                    required,
                });
            }
        }

        specs.push(PluginPromptSpec {
            plugin: plugin_name.to_owned(),
            full_name: format!("plugin:{plugin_name}:{prompt_name}"),
            prompt: prompt_name,
            description,
            arguments,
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

    use open_pencil_core::{CoreError, MockDocumentEngine};
    use serde_json::json;

    use super::*;

    fn temp_workspace(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "open-pencil-lua-01-test-{name}-{}",
            std::process::id()
        ));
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
                local _, pair_state = pairs(openpencil)
                local keys = {}
                for k, _ in pairs(openpencil) do
                    keys[k] = true
                end
                return {
                    op_mt = getmetatable(openpencil) == false,
                    doc_mt = getmetatable(openpencil.doc) == false,
                    legacy_op_nil = op == nil,
                    pair_state_nil = pair_state == nil,
                    has_formats = keys["formats"] == true,
                }
                "#,
                json!(null),
            )
            .unwrap();
        assert_eq!(mt_locked["op_mt"], json!(true));
        assert_eq!(mt_locked["doc_mt"], json!(true));
        assert_eq!(mt_locked["legacy_op_nil"], json!(true));
        assert_eq!(mt_locked["pair_state_nil"], json!(true));
        assert_eq!(mt_locked["has_formats"], json!(true));

        let err_op_write = host
            .eval_script("openpencil.formats = function() return {} end", json!(null))
            .unwrap_err();
        assert!(matches!(err_op_write, PluginError::Lua(_)));

        let err_rawset = host
            .eval_script(r#"rawset(openpencil, "y", 2)"#, json!(null))
            .unwrap_err();
        assert!(matches!(err_rawset, PluginError::Lua(_)));

        let err_doc_rawset = host
            .eval_script(r#"rawset(openpencil.doc, "y", 2)"#, json!(null))
            .unwrap_err();
        assert!(matches!(err_doc_rawset, PluginError::Lua(_)));

        let err_doc_write = host
            .eval_script("openpencil.doc.open = nil", json!(null))
            .unwrap_err();
        assert!(matches!(err_doc_write, PluginError::Lua(_)));

        let err_setmt = host
            .eval_script("setmetatable(openpencil, {})", json!(null))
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
                local doc = openpencil.doc.open("inside.fig")
                local pages = openpencil.doc.pages(doc)
                local tree = openpencil.doc.tree(doc, 0, 2)
                local node = openpencil.node(doc, 0, "1:2")
                local found = openpencil.doc.find(doc, "card", 0)
                local queried = openpencil.query("inside.fig", "card", nil)
                local vars = openpencil.doc.variables(doc)
                return {
                    formats = #openpencil.formats(),
                    pages = #pages,
                    nodes = #tree.nodes,
                    node_name = node.name,
                    found = #found,
                    queried = #queried,
                    vars = #vars.variables,
                    direct_info = openpencil.info("inside.fig").page_count,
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
            .eval_script(
                r#"return openpencil.info("../outside/secret.fig")"#,
                json!(null),
            )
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

    #[test]
    fn hook_guard_removes_instruction_hook_across_errors_and_unwind() {
        let root = temp_workspace("hook-guard");
        let engine: Arc<dyn DocumentEngine> = Arc::new(MockDocumentEngine);
        let safe_root = SafeRoot::new(&root).unwrap();
        let limits = SandboxLimits {
            max_memory_bytes: 32 * 1024 * 1024,
            max_instructions: 10_000,
        };
        let lua =
            create_sandboxed_vm(&engine, &safe_root, limits, &[PluginCapability::DocRead]).unwrap();

        // 1. Instruction hook removes cleanly after normal evaluation and after Lua errors.
        {
            let (_guard, _) = attach_instruction_hook(&lua, limits.max_instructions).unwrap();
            let err = lua.load("error('boom')").exec().unwrap_err();
            assert!(err.to_string().contains("boom"));
        }

        // 2. Instruction hook also removes cleanly across Rust panic unwinds.
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (_guard, _) = attach_instruction_hook(&lua, limits.max_instructions).unwrap();
            panic!("simulated host unwind");
        }));
        assert!(panicked.is_err());

        // 3. Re-using the same VM succeeds without stale hook aborts.
        {
            let (_guard, guard) = attach_instruction_hook(&lua, limits.max_instructions).unwrap();
            let val: i64 = lua
                .load("local s = 0; for i = 1, 20 do s = s + i end; return s")
                .eval()
                .unwrap();
            guard.check().unwrap();
            assert_eq!(val, 210);
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enforces_fail_closed_plugin_capabilities_and_renders_prompts() {
        let root = temp_workspace("capabilities-and-prompts");
        let plugins_dir = root.join("plugins");

        let no_cap_dir = plugins_dir.join("nocap");
        std::fs::create_dir_all(&no_cap_dir).unwrap();
        std::fs::write(
            no_cap_dir.join("plugin.lua"),
            r#"
            return {
              name = "nocap",
              version = "0.1.0",
              description = "No capabilities declared",
              commands = {
                read_try = {
                  description = "Attempt doc read",
                  run = function() return openpencil.info("demo.fig") end,
                },
                patch_try = {
                  description = "Attempt doc patch",
                  run = function() return openpencil.patch("demo.fig", { { op = "rename_node", node_id = "1:2", name = "X" } }) end,
                },
              },
            }
            "#,
        )
        .unwrap();

        let rw_dir = plugins_dir.join("editor");
        std::fs::create_dir_all(&rw_dir).unwrap();
        std::fs::write(
            rw_dir.join("plugin.lua"),
            r#"
            return {
              name = "editor",
              version = "0.1.0",
              description = "Read and patch capability plugin",
              capabilities = { "doc:read", "doc:patch" },
              hooks = {
                transforms = { "rename" },
                prompts = { "review" },
              },
              commands = {
                patch_dry = {
                  description = "Run dry-run patch",
                  run = function(input)
                    return openpencil.patch("demo.fig", { { op = "rename_node", node_id = "1:2", name = input.name } }, { dry_run = true })
                  end,
                },
              },
              prompts = {
                review = {
                  description = "Summarize a page for review",
                  arguments = {
                    { name = "file", description = "Target .fig file", required = true },
                  },
                  render = function(args)
                    return "Review " .. tostring(args.file)
                  end,
                },
              },
            }
            "#,
        )
        .unwrap();

        let engine: Arc<dyn DocumentEngine> = Arc::new(MockDocumentEngine);
        let safe_root = SafeRoot::new(&root).unwrap();
        let host =
            LuaPluginHost::discover(&plugins_dir, engine, safe_root, SandboxLimits::default())
                .unwrap();

        let read_err = host
            .run_command("nocap", "read_try", json!({}))
            .unwrap_err();
        assert!(matches!(read_err, PluginError::SandboxViolation(_)));

        let patch_err = host
            .run_command("nocap", "patch_try", json!({}))
            .unwrap_err();
        assert!(matches!(patch_err, PluginError::SandboxViolation(_)));

        let patch_ok = host
            .run_command("editor", "patch_dry", json!({ "name": "NextCard" }))
            .unwrap();
        assert_eq!(patch_ok["dry_run"], json!(true));
        assert_eq!(patch_ok["changed_count"], json!(1));

        let prompts = host.list_prompts();
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0].full_name, "plugin:editor:review");
        let messages = host
            .get_prompt("plugin:editor:review", json!({ "file": "demo.fig" }))
            .unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].role, "user");
        assert_eq!(messages[0].content, "Review demo.fig");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn wave5_doc_read_bridges_succeed_and_fail_closed_without_capability() {
        let base = temp_workspace("wave5-bridges-01");
        let workspace = base.join("ws");
        let plugins_dir = base.join("plugins");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(workspace.join("a.fig"), b"a").unwrap();
        std::fs::write(workspace.join("b.fig"), b"b").unwrap();
        std::fs::write(workspace.join("notes.pen"), b"{}").unwrap();

        let nocap_dir = plugins_dir.join("nocap");
        std::fs::create_dir_all(&nocap_dir).unwrap();
        std::fs::write(
            nocap_dir.join("plugin.lua"),
            r#"
            return {
              name = "nocap",
              version = "0.1.0",
              description = "No capabilities",
              commands = {
                call = {
                  description = "Try Wave 5 bridge call",
                  run = function(input)
                    local m = input.method
                    if m == "node_detail" then return openpencil.node_detail("a.fig", 0, "1:2")
                    elseif m == "page_details" then return openpencil.page_details("a.fig", 0, 1)
                    elseif m == "resolved_variables" then return openpencil.resolved_variables("a.fig", "mode:1")
                    elseif m == "components" then return openpencil.components("a.fig")
                    elseif m == "bindings" then return openpencil.bindings("a.fig", 0)
                    elseif m == "fonts" then return openpencil.fonts("a.fig")
                    elseif m == "specs" then return openpencil.specs("a.fig")
                    elseif m == "diff_nodes" then return openpencil.diff_nodes("a.fig", "b.fig", 0)
                    elseif m == "read_text" then return openpencil.read_text("notes.pen")
                    elseif m == "doc_node_detail" then return openpencil.doc.node_detail("a.fig", 0, "1:2")
                    elseif m == "doc_page_details" then return openpencil.doc.page_details("a.fig", 0, 1)
                    elseif m == "doc_resolved_variables" then return openpencil.doc.resolved_variables("a.fig")
                    elseif m == "doc_components" then return openpencil.doc.components("a.fig")
                    elseif m == "doc_bindings" then return openpencil.doc.bindings("a.fig")
                    elseif m == "doc_fonts" then return openpencil.doc.fonts("a.fig")
                    elseif m == "doc_specs" then return openpencil.doc.specs("a.fig")
                    elseif m == "doc_diff_nodes" then return openpencil.doc.diff_nodes("a.fig", "b.fig", 0)
                    elseif m == "doc_read_text" then return openpencil.doc.read_text("notes.pen")
                    end
                    error("unknown method")
                  end,
                },
              },
            }
            "#,
        )
        .unwrap();

        let host = LuaPluginHost::discover(
            &plugins_dir,
            Arc::new(MockDocumentEngine),
            SafeRoot::new(&workspace).unwrap(),
            SandboxLimits::default(),
        )
        .unwrap();

        let ok = host
            .eval_script(
                r#"
                local detail = openpencil.node_detail("a.fig", 0, "1:2")
                local doc_detail = openpencil.doc.node_detail({ path = "a.fig" }, 0, "1:2")
                local page_details = openpencil.page_details("a.fig", 0, 1)
                local doc_page_details = openpencil.doc.page_details("a.fig", 0, 0)
                local rvars = openpencil.resolved_variables("a.fig", "mode:1")
                local doc_rvars = openpencil.doc.resolved_variables("a.fig")
                local comps = openpencil.components("a.fig")
                local doc_comps = openpencil.doc.components("a.fig")
                local binds = openpencil.bindings("a.fig", 0)
                local doc_binds = openpencil.doc.bindings("a.fig")
                local fonts = openpencil.fonts("a.fig")
                local doc_fonts = openpencil.doc.fonts("a.fig")
                local specs = openpencil.specs("a.fig")
                local doc_specs = openpencil.doc.specs("a.fig")
                local diff = openpencil.diff_nodes("a.fig", "b.fig", 0)
                local doc_diff = openpencil.doc.diff_nodes("a.fig", "b.fig", 0)
                local txt = openpencil.read_text("notes.pen")
                local doc_txt = openpencil.doc.read_text("notes.pen")
                return {
                    detail_name = detail.name,
                    doc_detail_width = doc_detail.bounds.width,
                    page_details_count = #page_details,
                    doc_page_details_count = #doc_page_details,
                    first_bounds_nil = page_details[1].bounds == nil,
                    first_stroke_nil = page_details[1].stroke_weight == nil,
                    rvars_mode = rvars.mode,
                    doc_rvars_mode_nil = doc_rvars.mode == nil,
                    doc_rvars_count = #doc_rvars.variables,
                    comps_count = #comps,
                    doc_comps_count = #doc_comps,
                    binds_count = #binds,
                    doc_binds_count = #doc_binds,
                    fonts_family = fonts[1].family,
                    doc_fonts_count = #doc_fonts,
                    specs_count = #specs,
                    doc_specs_count = #doc_specs,
                    diff_page = diff.page_index,
                    doc_diff_page = doc_diff.page_index,
                    has_txt = type(txt) == "string" and #txt > 0,
                    same_txt = txt == doc_txt,
                }
                "#,
                json!(null),
            )
            .unwrap();

        assert_eq!(ok["detail_name"], json!("Card"));
        assert_eq!(ok["doc_detail_width"], json!(320.0));
        assert_eq!(ok["page_details_count"], json!(2));
        assert_eq!(ok["doc_page_details_count"], json!(1));
        assert_eq!(ok["first_bounds_nil"], json!(true));
        assert_eq!(ok["first_stroke_nil"], json!(true));
        assert_eq!(ok["rvars_mode"], json!("mode:1"));
        assert_eq!(ok["doc_rvars_mode_nil"], json!(true));
        assert_eq!(ok["doc_rvars_count"], json!(1));
        assert_eq!(ok["comps_count"], json!(1));
        assert_eq!(ok["doc_comps_count"], json!(1));
        assert_eq!(ok["binds_count"], json!(1));
        assert_eq!(ok["doc_binds_count"], json!(1));
        assert_eq!(ok["fonts_family"], json!("Inter"));
        assert_eq!(ok["doc_fonts_count"], json!(1));
        assert_eq!(ok["specs_count"], json!(0));
        assert_eq!(ok["doc_specs_count"], json!(0));
        assert_eq!(ok["diff_page"], json!(0));
        assert_eq!(ok["doc_diff_page"], json!(0));
        assert_eq!(ok["has_txt"], json!(true));
        assert_eq!(ok["same_txt"], json!(true));

        for method in [
            "node_detail",
            "page_details",
            "resolved_variables",
            "components",
            "bindings",
            "fonts",
            "specs",
            "diff_nodes",
            "read_text",
            "doc_node_detail",
            "doc_page_details",
            "doc_resolved_variables",
            "doc_components",
            "doc_bindings",
            "doc_fonts",
            "doc_specs",
            "doc_diff_nodes",
            "doc_read_text",
        ] {
            let err = host
                .run_command("nocap", "call", json!({ "method": method }))
                .unwrap_err();
            assert!(
                matches!(err, PluginError::SandboxViolation(_)),
                "{method} must fail closed without doc:read, got {err:?}"
            );
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn diff_nodes_enforces_safe_root_on_both_before_and_after_paths() {
        let base = temp_workspace("diff-nodes-dual-saferoot");
        let workspace = base.join("ws");
        let outside = base.join("outside");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(workspace.join("before.fig"), b"before").unwrap();
        std::fs::write(workspace.join("after.fig"), b"after").unwrap();
        std::fs::write(outside.join("secret.fig"), b"secret").unwrap();

        let host = make_host(&workspace);

        let valid = host
            .eval_script(
                r#"
                local a = openpencil.diff_nodes("before.fig", "after.fig", 0)
                local b = openpencil.doc.diff_nodes({ path = "before.fig" }, { path = "after.fig" }, nil)
                return { a_page = a.page_index, b_page = b.page_index }
                "#,
                json!(null),
            )
            .unwrap();
        assert_eq!(valid["a_page"], json!(0));
        assert_eq!(valid["b_page"], json!(0));

        for script in [
            r#"return openpencil.diff_nodes("../outside/secret.fig", "after.fig", 0)"#,
            r#"return openpencil.diff_nodes("before.fig", "../outside/secret.fig", 0)"#,
            r#"return openpencil.diff_nodes({ path = "../outside/secret.fig" }, "after.fig", 0)"#,
            r#"return openpencil.diff_nodes("before.fig", { path = "../outside/secret.fig" }, 0)"#,
            r#"return openpencil.doc.diff_nodes("../outside/secret.fig", "after.fig", 0)"#,
            r#"return openpencil.doc.diff_nodes("before.fig", "../outside/secret.fig", 0)"#,
        ] {
            let err = host.eval_script(script, json!(null)).unwrap_err();
            assert!(
                matches!(err, PluginError::Core(CoreError::PathOutsideRoot(_))),
                "expected PathOutsideRoot for `{script}`, got {err:?}"
            );
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn read_text_enforces_capability_safe_root_and_error_propagation() {
        struct ReadTextProbeEngine;

        impl DocumentEngine for ReadTextProbeEngine {
            fn info(&self, path: &Path) -> Result<open_pencil_core::DocumentInfo, CoreError> {
                MockDocumentEngine.info(path)
            }
            fn pages(&self, path: &Path) -> Result<Vec<open_pencil_core::PageSummary>, CoreError> {
                MockDocumentEngine.pages(path)
            }
            fn tree(
                &self,
                path: &Path,
                page_index: usize,
                max_depth: Option<usize>,
            ) -> Result<open_pencil_core::PageTree, CoreError> {
                MockDocumentEngine.tree(path, page_index, max_depth)
            }
            fn node(
                &self,
                path: &Path,
                page_index: usize,
                node_id: &str,
            ) -> Result<open_pencil_core::NodeSummary, CoreError> {
                MockDocumentEngine.node(path, page_index, node_id)
            }
            fn find(
                &self,
                path: &Path,
                query: &str,
                page_index: Option<usize>,
            ) -> Result<Vec<open_pencil_core::LayerMatch>, CoreError> {
                MockDocumentEngine.find(path, query, page_index)
            }
            fn query(
                &self,
                path: &Path,
                selector: &str,
                page_index: Option<usize>,
            ) -> Result<Vec<open_pencil_core::LayerMatch>, CoreError> {
                MockDocumentEngine.query(path, selector, page_index)
            }
            fn variables(
                &self,
                path: &Path,
            ) -> Result<open_pencil_core::VariablesSummary, CoreError> {
                MockDocumentEngine.variables(path)
            }
            fn diff_files(
                &self,
                before: &Path,
                after: &Path,
                page_index: usize,
            ) -> Result<open_pencil_core::DiffReport, CoreError> {
                MockDocumentEngine.diff_files(before, after, page_index)
            }
            fn read_design_text(&self, path: &Path) -> Result<String, CoreError> {
                match path.extension().and_then(|ext| ext.to_str()) {
                    Some("pen" | "drawio" | "mmd") => std::fs::read_to_string(path)
                        .map_err(|err| CoreError::NotFound(err.to_string())),
                    _ => Err(CoreError::InvalidPatch(format!(
                        "unsupported design text extension for {}",
                        path.display()
                    ))),
                }
            }
        }

        let base = temp_workspace("read-text-cap-err");
        let workspace = base.join("ws");
        let outside = base.join("outside");
        let plugins_dir = base.join("plugins");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(workspace.join("design.mmd"), "flowchart LR\n  A-->B\n").unwrap();
        std::fs::write(workspace.join("secret.txt"), "disallowed").unwrap();
        std::fs::write(outside.join("escape.pen"), "{}").unwrap();

        let patch_only_dir = plugins_dir.join("patchonly");
        std::fs::create_dir_all(&patch_only_dir).unwrap();
        std::fs::write(
            patch_only_dir.join("plugin.lua"),
            r#"
            return {
              name = "patchonly",
              version = "0.1.0",
              description = "Has only doc:patch capability",
              capabilities = { "doc:patch" },
              commands = {
                read_try = {
                  description = "Attempt read_text without doc:read",
                  run = function() return openpencil.read_text("design.mmd") end,
                },
                doc_read_try = {
                  description = "Attempt openpencil.doc.read_text without doc:read",
                  run = function() return openpencil.doc.read_text("design.mmd") end,
                },
              },
            }
            "#,
        )
        .unwrap();

        let host = LuaPluginHost::discover(
            &plugins_dir,
            Arc::new(ReadTextProbeEngine),
            SafeRoot::new(&workspace).unwrap(),
            SandboxLimits::default(),
        )
        .unwrap();

        let text = host
            .eval_script(
                r#"return { a = openpencil.read_text("design.mmd"), b = openpencil.doc.read_text("design.mmd") }"#,
                json!(null),
            )
            .unwrap();
        assert_eq!(text["a"], json!("flowchart LR\n  A-->B\n"));
        assert_eq!(text["b"], json!("flowchart LR\n  A-->B\n"));

        for cmd in ["read_try", "doc_read_try"] {
            let err = host.run_command("patchonly", cmd, json!({})).unwrap_err();
            assert!(
                matches!(err, PluginError::SandboxViolation(_)),
                "{cmd} must fail closed with only doc:patch, got {err:?}"
            );
        }

        for script in [
            r#"return openpencil.read_text("../outside/escape.pen")"#,
            r#"return openpencil.doc.read_text("../outside/escape.pen")"#,
        ] {
            let err = host.eval_script(script, json!(null)).unwrap_err();
            assert!(
                matches!(err, PluginError::Core(CoreError::PathOutsideRoot(_))),
                "expected PathOutsideRoot for `{script}`, got {err:?}"
            );
        }

        let ext_err = host
            .eval_script(r#"return openpencil.read_text("secret.txt")"#, json!(null))
            .unwrap_err();
        assert!(
            matches!(ext_err, PluginError::Core(CoreError::InvalidPatch(_))),
            "expected CoreError::InvalidPatch propagation, got {ext_err:?}"
        );

        let missing_err = host
            .eval_script(
                r#"return openpencil.doc.read_text("missing.pen")"#,
                json!(null),
            )
            .unwrap_err();
        assert!(
            matches!(missing_err, PluginError::Core(CoreError::NotFound(_))),
            "expected CoreError::NotFound propagation, got {missing_err:?}"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn wave7_ancestors_describe_and_sketch_inspect_strict_validation() {
        let base = temp_workspace("wave7-doc-read-strict");
        let workspace = base.join("ws");
        let outside = base.join("outside");
        let plugins_dir = base.join("plugins");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(workspace.join("a.fig"), b"fig").unwrap();
        std::fs::write(workspace.join("demo.sketch"), b"sketch").unwrap();
        std::fs::write(outside.join("secret.fig"), b"secret").unwrap();
        std::fs::write(outside.join("secret.sketch"), b"secret").unwrap();

        let nocap_dir = plugins_dir.join("nocap");
        std::fs::create_dir_all(&nocap_dir).unwrap();
        std::fs::write(
            nocap_dir.join("plugin.lua"),
            r#"
            return {
              name = "nocap",
              version = "0.1.0",
              description = "No capabilities declared",
              commands = {
                call = {
                  description = "Attempt Wave 7 doc:read calls",
                  run = function(input)
                    local m = input.method
                    if m == "ancestors" then return openpencil.ancestors("a.fig", 0, "1:2")
                    elseif m == "doc_ancestors" then return openpencil.doc.ancestors("a.fig", 0, "1:2")
                    elseif m == "describe" then return openpencil.describe("a.fig", 0, "1:2")
                    elseif m == "doc_describe" then return openpencil.doc.describe("a.fig", 0, "1:2")
                    elseif m == "sketch_inspect" then return openpencil.sketch_inspect("demo.sketch")
                    elseif m == "doc_sketch_inspect" then return openpencil.doc.sketch_inspect("demo.sketch")
                    end
                    error("unknown method")
                  end,
                },
              },
            }
            "#,
        )
        .unwrap();

        let patchonly_dir = plugins_dir.join("patchonly");
        std::fs::create_dir_all(&patchonly_dir).unwrap();
        std::fs::write(
            patchonly_dir.join("plugin.lua"),
            r#"
            return {
              name = "patchonly",
              version = "0.1.0",
              description = "Has only doc:patch",
              capabilities = { "doc:patch" },
              commands = {
                call = {
                  description = "Attempt Wave 7 doc:read calls with doc:patch only",
                  run = function(input)
                    if input.method == "ancestors" then return openpencil.ancestors("a.fig", 0, "1:2")
                    elseif input.method == "describe" then return openpencil.doc.describe("a.fig", 0, "1:2")
                    elseif input.method == "sketch_inspect" then return openpencil.sketch_inspect("demo.sketch")
                    end
                    error("unknown method")
                  end,
                },
              },
            }
            "#,
        )
        .unwrap();

        let host = LuaPluginHost::discover(
            &plugins_dir,
            Arc::new(MockDocumentEngine),
            SafeRoot::new(&workspace).unwrap(),
            SandboxLimits::default(),
        )
        .unwrap();

        let ok = host
            .eval_script(
                r#"
                local anc = openpencil.ancestors("a.fig", 0, "1:2")
                local doc_anc = openpencil.doc.ancestors({ path = "a.fig" }, nil, "1:2")
                local desc = openpencil.describe("a.fig", 0, "1:2")
                local doc_desc = openpencil.doc.describe({ path = "a.fig" }, nil, "1:2")
                local sk = openpencil.sketch_inspect("demo.sketch")
                local doc_sk = openpencil.doc.sketch_inspect({ path = "demo.sketch" })
                return {
                    op_is_nil = op == nil,
                    anc_count = #anc,
                    anc_first_id = anc[1].id,
                    doc_anc_name = doc_anc[1].name,
                    desc_page = desc.page_index,
                    desc_node_id = desc.node.id,
                    desc_anc_count = #desc.ancestors,
                    desc_children_count = #desc.children,
                    doc_desc_width = doc_desc.node.bounds.width,
                    sk_pages = sk.page_count,
                    sk_layer_name = sk.pages[1].layers[1].name,
                    doc_sk_version = doc_sk.app_version,
                }
                "#,
                json!(null),
            )
            .unwrap();

        assert_eq!(ok["op_is_nil"], json!(true));
        assert_eq!(ok["anc_count"], json!(1));
        assert_eq!(ok["anc_first_id"], json!("0:1"));
        assert_eq!(ok["doc_anc_name"], json!("Page 1"));
        assert_eq!(ok["desc_page"], json!(0));
        assert_eq!(ok["desc_node_id"], json!("1:2"));
        assert_eq!(ok["desc_anc_count"], json!(1));
        assert_eq!(ok["desc_children_count"], json!(0));
        assert_eq!(ok["doc_desc_width"], json!(320.0));
        assert_eq!(ok["sk_pages"], json!(1));
        assert_eq!(ok["sk_layer_name"], json!("Card"));
        assert_eq!(ok["doc_sk_version"], json!("99.0"));

        for method in [
            "ancestors",
            "doc_ancestors",
            "describe",
            "doc_describe",
            "sketch_inspect",
            "doc_sketch_inspect",
        ] {
            let err = host
                .run_command("nocap", "call", json!({ "method": method }))
                .unwrap_err();
            assert!(
                matches!(err, PluginError::SandboxViolation(_)),
                "{method} must fail closed without doc:read, got {err:?}"
            );
        }

        for method in ["ancestors", "describe", "sketch_inspect"] {
            let err = host
                .run_command("patchonly", "call", json!({ "method": method }))
                .unwrap_err();
            assert!(
                matches!(err, PluginError::SandboxViolation(_)),
                "{method} must fail closed with doc:patch only, got {err:?}"
            );
        }

        for script in [
            r#"return openpencil.ancestors("../outside/secret.fig", 0, "1:2")"#,
            r#"return openpencil.doc.ancestors("../outside/secret.fig", 0, "1:2")"#,
            r#"return openpencil.describe("../outside/secret.fig", 0, "1:2")"#,
            r#"return openpencil.doc.describe("../outside/secret.fig", 0, "1:2")"#,
            r#"return openpencil.sketch_inspect("../outside/secret.sketch")"#,
            r#"return openpencil.doc.sketch_inspect("../outside/secret.sketch")"#,
        ] {
            let err = host.eval_script(script, json!(null)).unwrap_err();
            assert!(
                matches!(err, PluginError::Core(CoreError::PathOutsideRoot(_))),
                "expected PathOutsideRoot for `{script}`, got {err:?}"
            );
        }

        for script in [
            r#"return openpencil.ancestors("a.fig", 0, "   ")"#,
            r#"return openpencil.doc.describe("a.fig", 0, "")"#,
        ] {
            let err = host.eval_script(script, json!(null)).unwrap_err();
            assert!(
                matches!(err, PluginError::Lua(_)),
                "expected validation Lua error for `{script}`, got {err:?}"
            );
        }

        let bad_page = host
            .eval_script(
                r#"return openpencil.ancestors("a.fig", 9, "1:2")"#,
                json!(null),
            )
            .unwrap_err();
        assert!(matches!(
            bad_page,
            PluginError::Core(CoreError::InvalidPage { .. })
        ));

        let missing_node = host
            .eval_script(
                r#"return openpencil.doc.describe("a.fig", 0, "99:99")"#,
                json!(null),
            )
            .unwrap_err();
        assert!(matches!(
            missing_node,
            PluginError::Core(CoreError::NotFound(_))
        ));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn wave7_patch_deserializes_all_14_variants_and_validates_inputs() {
        let base = temp_workspace("wave7-patch-14-strict");
        let workspace = base.join("ws");
        let outside = base.join("outside");
        let plugins_dir = base.join("plugins");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(workspace.join("demo.fig"), b"fig").unwrap();
        std::fs::write(outside.join("out.fig"), b"fig").unwrap();

        let patch_dir = plugins_dir.join("patcher");
        std::fs::create_dir_all(&patch_dir).unwrap();
        std::fs::write(
            patch_dir.join("plugin.lua"),
            r#"
            return {
              name = "patcher",
              version = "0.1.0",
              description = "Exercises all 14 PatchOp variants and validation paths",
              capabilities = { "doc:read", "doc:patch" },
              commands = {
                apply_all = {
                  description = "Run all 14 PatchOp variants",
                  run = function()
                    local ops = {
                      { op = "rename_node", node_id = "1:2", name = "Renamed" },
                      { op = "set_text", node_id = "1:3", characters = "Hello" },
                      { op = "set_visible", node_id = "1:4", visible = false },
                      { op = "set_opacity", node_id = "1:5", opacity = 0.75 },
                      { op = "set_solid_fill", node_id = "1:6", color = { r = 1, g = 0, b = 0, a = 1 } },
                      { op = "set_variable_string", node_id = "var:str", value = "ok" },
                      { op = "set_variable_float", node_id = "var:flt", value = 16.0 },
                      { op = "set_variable_color", node_id = "var:clr", color = { r = 0, g = 1, b = 0, a = 1 } },
                      { op = "set_bounds", node_id = "1:7", x = 10, y = 20, width = 300, height = 120 },
                      { op = "set_corner_radius", node_id = "1:8", radius = 12 },
                      { op = "set_stroke", node_id = "1:9", color = { r = 0, g = 0, b = 1, a = 1 }, weight = 2 },
                      { op = "set_auto_layout", node_id = "1:10", item_spacing = 8, padding_top = 12, padding_right = 12, padding_bottom = 12, padding_left = 12 },
                      { op = "set_text_style", node_id = "1:11", font_size = 18, line_height = 24, letter_spacing = 0.5 },
                      { op = "set_variable_boolean", node_id = "var:bool", value = true },
                    }
                    local report = openpencil.patch("demo.fig", ops, { dry_run = true })
                    local partial = openpencil.doc.patch("demo.fig", {
                      { op = "set_bounds", node_id = "1:7", width = 200 },
                      { op = "set_stroke", node_id = "1:9", color = { r = 0.2, g = 0.3, b = 0.4, a = 1 } },
                      { op = "set_auto_layout", node_id = "1:10", item_spacing = 4 },
                      { op = "set_text_style", node_id = "1:11", font_size = 14 },
                      { op = "set_variable_boolean", node_id = "var:bool", value = false },
                    }, { dry_run = true })
                    return {
                      op_is_nil = op == nil,
                      report = report,
                      partial_changed = partial.changed_count,
                    }
                  end,
                },
                bad_empty = {
                  description = "Reject empty ops array",
                  run = function() return openpencil.patch("demo.fig", {}) end,
                },
                bad_type = {
                  description = "Reject non-table ops",
                  run = function() return openpencil.patch("demo.fig", "invalid") end,
                },
                bad_empty_id = {
                  description = "Reject blank node_id in PatchOp",
                  run = function()
                    return openpencil.patch("demo.fig", {
                      { op = "set_corner_radius", node_id = "  ", radius = 4 },
                    })
                  end,
                },
                bad_output_escape = {
                  description = "Reject SafeRoot escape in output option",
                  run = function()
                    return openpencil.patch("demo.fig", {
                      { op = "set_variable_boolean", node_id = "var:bool", value = true },
                    }, { output = "../outside/out.fig", dry_run = true })
                  end,
                },
              },
            }
            "#,
        )
        .unwrap();

        let host = LuaPluginHost::discover(
            &plugins_dir,
            Arc::new(MockDocumentEngine),
            SafeRoot::new(&workspace).unwrap(),
            SandboxLimits::default(),
        )
        .unwrap();

        let out = host.run_command("patcher", "apply_all", json!({})).unwrap();
        assert_eq!(out["op_is_nil"], json!(true));
        assert_eq!(out["partial_changed"], json!(5));
        assert_eq!(out["report"]["changed_count"], json!(14));
        let expected_fields = [
            "name",
            "textData.characters",
            "visible",
            "opacity",
            "fillPaints[0].color",
            "variableDataValues.textValue",
            "variableDataValues.floatValue",
            "variableDataValues.colorValue",
            "size/transform",
            "cornerRadius",
            "strokePaints[0]",
            "stackSpacing/stackPadding",
            "textData.style",
            "variableDataValues.boolValue",
        ];
        for (idx, field) in expected_fields.iter().enumerate() {
            assert_eq!(out["report"]["changes"][idx]["field"], json!(field));
        }

        let empty_err = host
            .run_command("patcher", "bad_empty", json!({}))
            .unwrap_err();
        assert!(matches!(
            empty_err,
            PluginError::Core(CoreError::InvalidPatch(_))
        ));

        let type_err = host
            .run_command("patcher", "bad_type", json!({}))
            .unwrap_err();
        assert!(matches!(type_err, PluginError::Lua(_)));

        let id_err = host
            .run_command("patcher", "bad_empty_id", json!({}))
            .unwrap_err();
        assert!(matches!(
            id_err,
            PluginError::Core(CoreError::InvalidPatch(_))
        ));

        let out_err = host
            .run_command("patcher", "bad_output_escape", json!({}))
            .unwrap_err();
        assert!(matches!(
            out_err,
            PluginError::Core(CoreError::PathOutsideRoot(_))
        ));

        let _ = std::fs::remove_dir_all(&base);
    }
}
