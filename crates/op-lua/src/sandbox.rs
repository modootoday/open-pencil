use std::error::Error;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use mlua::serde::SerializeOptions;
use mlua::{HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, Value, VmState};
use op_core::{CoreError, DocumentEngine, SafeRoot};

use crate::contract::{PluginError, SandboxLimits};

const INSTRUCTION_STEP: u32 = 256;

const BLOCKED_GLOBALS: &[&str] = &[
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
];

#[derive(Debug)]
struct SandboxAbortError(String);

impl fmt::Display for SandboxAbortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for SandboxAbortError {}

pub(crate) fn create_sandboxed_vm(
    engine: &Arc<dyn DocumentEngine>,
    safe_root: &SafeRoot,
    limits: SandboxLimits,
) -> Result<Lua, PluginError> {
    let lua = Lua::new_with(
        StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8,
        LuaOptions::default(),
    )
    .map_err(map_lua_error)?;

    let globals = lua.globals();
    for name in BLOCKED_GLOBALS {
        globals.set(*name, Value::Nil).map_err(map_lua_error)?;
    }

    lua.set_memory_limit(limits.max_memory_bytes)
        .map_err(map_lua_error)?;

    let executed = Arc::new(AtomicU64::new(0));
    let max_instructions = limits.max_instructions;
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(INSTRUCTION_STEP),
        move |_lua, _debug| {
            let total = executed.fetch_add(u64::from(INSTRUCTION_STEP), Ordering::Relaxed)
                + u64::from(INSTRUCTION_STEP);
            if total > max_instructions {
                return Err(mlua::Error::external(SandboxAbortError(format!(
                    "instruction limit exceeded ({max_instructions})"
                ))));
            }
            Ok(VmState::Continue)
        },
    )
    .map_err(map_lua_error)?;

    register_op_bridge(&lua, engine, safe_root)?;
    Ok(lua)
}

pub(crate) fn json_to_lua(lua: &Lua, value: &serde_json::Value) -> Result<Value, PluginError> {
    if value.is_null() {
        return Ok(Value::Nil);
    }
    let options = SerializeOptions::new()
        .serialize_none_to_null(false)
        .serialize_unit_to_null(false);
    lua.to_value_with(value, options).map_err(map_lua_error)
}

pub(crate) fn lua_to_json(lua: &Lua, value: Value) -> Result<serde_json::Value, PluginError> {
    if matches!(value, Value::Nil) {
        return Ok(serde_json::Value::Null);
    }
    lua.from_value(value).map_err(map_lua_error)
}

pub(crate) fn map_lua_error(err: mlua::Error) -> PluginError {
    if let Some(mapped) = inspect_lua_error(&err) {
        return mapped;
    }
    PluginError::Lua(err)
}

fn inspect_lua_error(err: &mlua::Error) -> Option<PluginError> {
    match err {
        mlua::Error::MemoryError(msg) => Some(PluginError::SandboxViolation(format!(
            "memory limit exceeded: {msg}"
        ))),
        mlua::Error::ExternalError(ext) => {
            if let Some(abort) = ext.downcast_ref::<SandboxAbortError>() {
                return Some(PluginError::SandboxViolation(abort.0.clone()));
            }
            if let Some(core_err) = ext.downcast_ref::<CoreError>() {
                return Some(PluginError::Core(clone_core_error(core_err)));
            }
            None
        }
        mlua::Error::CallbackError { cause, .. } => inspect_lua_error(cause),
        _ => None,
    }
}

fn clone_core_error(err: &CoreError) -> CoreError {
    match err {
        CoreError::PathOutsideRoot(path) => CoreError::PathOutsideRoot(path.clone()),
        CoreError::InvalidPage { index, page_count } => CoreError::InvalidPage {
            index: *index,
            page_count: *page_count,
        },
        CoreError::NotFound(msg) => CoreError::NotFound(msg.clone()),
        CoreError::NotImplemented(msg) => CoreError::NotImplemented(msg),
        other => CoreError::NotFound(other.to_string()),
    }
}

fn extract_doc_target(value: Value) -> mlua::Result<PathBuf> {
    match value {
        Value::String(s) => Ok(PathBuf::from(s.to_str()?.to_owned())),
        Value::Table(table) => {
            let path: String = table.get("path")?;
            Ok(PathBuf::from(path))
        }
        other => Err(mlua::Error::FromLuaConversionError {
            from: other.type_name(),
            to: "string or { path = string }".to_owned(),
            message: Some("expected file path string or document handle table".to_owned()),
        }),
    }
}

fn resolve_target(safe_root: &SafeRoot, target: Value) -> mlua::Result<PathBuf> {
    let raw_path = extract_doc_target(target)?;
    safe_root.resolve(&raw_path).map_err(mlua::Error::external)
}

fn serialize_result<T: serde::Serialize>(
    lua: &Lua,
    res: Result<T, CoreError>,
) -> mlua::Result<Value> {
    let val = res.map_err(mlua::Error::external)?;
    lua.to_value(&val)
}

fn wrap_readonly_table(lua: &Lua, backing: Table, label: &str) -> Result<Table, PluginError> {
    let proxy = lua.create_table().map_err(map_lua_error)?;
    let mt = lua.create_table().map_err(map_lua_error)?;
    mt.set("__metatable", false).map_err(map_lua_error)?;
    mt.set("__index", backing.clone()).map_err(map_lua_error)?;

    let table_name = label.to_owned();
    let newindex = lua
        .create_function(
            move |_, (_tbl, key, _val): (Value, Value, Value)| -> mlua::Result<()> {
                Err(mlua::Error::RuntimeError(format!(
                    "attempt to mutate read-only `{table_name}` bridge key ({})",
                    key.type_name()
                )))
            },
        )
        .map_err(map_lua_error)?;
    mt.set("__newindex", newindex).map_err(map_lua_error)?;

    let pairs_fn = lua
        .create_function(move |lua, _tbl: Value| {
            let iter: mlua::Function = lua.globals().get("pairs")?;
            iter.call::<mlua::MultiValue>(backing.clone())
        })
        .map_err(map_lua_error)?;
    mt.set("__pairs", pairs_fn).map_err(map_lua_error)?;

    proxy.set_metatable(Some(mt)).map_err(map_lua_error)?;
    Ok(proxy)
}

struct BridgeHandlers {
    formats: mlua::Function,
    info: mlua::Function,
    pages: mlua::Function,
    tree: mlua::Function,
    node: mlua::Function,
    find: mlua::Function,
    query: mlua::Function,
    variables: mlua::Function,
}

fn attach_bridge_handlers(
    op: &Table,
    doc: &Table,
    handlers: &BridgeHandlers,
) -> Result<(), PluginError> {
    op.set("formats", handlers.formats.clone())
        .map_err(map_lua_error)?;
    op.set("info", handlers.info.clone())
        .map_err(map_lua_error)?;
    op.set("pages", handlers.pages.clone())
        .map_err(map_lua_error)?;
    op.set("tree", handlers.tree.clone())
        .map_err(map_lua_error)?;
    op.set("node", handlers.node.clone())
        .map_err(map_lua_error)?;
    op.set("find", handlers.find.clone())
        .map_err(map_lua_error)?;
    op.set("query", handlers.query.clone())
        .map_err(map_lua_error)?;
    op.set("variables", handlers.variables.clone())
        .map_err(map_lua_error)?;

    doc.set("open", handlers.info.clone())
        .map_err(map_lua_error)?;
    doc.set("pages", handlers.pages.clone())
        .map_err(map_lua_error)?;
    doc.set("tree", handlers.tree.clone())
        .map_err(map_lua_error)?;
    doc.set("node", handlers.node.clone())
        .map_err(map_lua_error)?;
    doc.set("find", handlers.find.clone())
        .map_err(map_lua_error)?;
    doc.set("query", handlers.query.clone())
        .map_err(map_lua_error)?;
    doc.set("variables", handlers.variables.clone())
        .map_err(map_lua_error)?;
    Ok(())
}

fn register_op_bridge(
    lua: &Lua,
    engine: &Arc<dyn DocumentEngine>,
    safe_root: &SafeRoot,
) -> Result<(), PluginError> {
    let op = lua.create_table().map_err(map_lua_error)?;
    let doc = lua.create_table().map_err(map_lua_error)?;

    let eng = Arc::clone(engine);
    let formats_fn = lua
        .create_function(move |lua, ()| lua.to_value(&eng.formats()))
        .map_err(map_lua_error)?;

    let eng = Arc::clone(engine);
    let root = safe_root.clone();
    let info_fn = lua
        .create_function(move |lua, target: Value| {
            let resolved = resolve_target(&root, target)?;
            serialize_result(lua, eng.info(&resolved))
        })
        .map_err(map_lua_error)?;

    let eng = Arc::clone(engine);
    let root = safe_root.clone();
    let pages_fn = lua
        .create_function(move |lua, target: Value| {
            let resolved = resolve_target(&root, target)?;
            serialize_result(lua, eng.pages(&resolved))
        })
        .map_err(map_lua_error)?;

    let eng = Arc::clone(engine);
    let root = safe_root.clone();
    let tree_fn = lua
        .create_function(
            move |lua, (target, page, depth): (Value, Option<usize>, Option<usize>)| {
                let resolved = resolve_target(&root, target)?;
                serialize_result(lua, eng.tree(&resolved, page.unwrap_or(0), depth))
            },
        )
        .map_err(map_lua_error)?;

    let eng = Arc::clone(engine);
    let root = safe_root.clone();
    let node_fn = lua
        .create_function(
            move |lua, (target, page, id): (Value, Option<usize>, String)| {
                let resolved = resolve_target(&root, target)?;
                serialize_result(lua, eng.node(&resolved, page.unwrap_or(0), &id))
            },
        )
        .map_err(map_lua_error)?;

    let eng = Arc::clone(engine);
    let root = safe_root.clone();
    let find_fn = lua
        .create_function(
            move |lua, (target, query, page): (Value, String, Option<usize>)| {
                let resolved = resolve_target(&root, target)?;
                serialize_result(lua, eng.find(&resolved, &query, page))
            },
        )
        .map_err(map_lua_error)?;

    let eng = Arc::clone(engine);
    let root = safe_root.clone();
    let query_fn = lua
        .create_function(
            move |lua, (target, selector, page): (Value, String, Option<usize>)| {
                let resolved = resolve_target(&root, target)?;
                serialize_result(lua, eng.query(&resolved, &selector, page))
            },
        )
        .map_err(map_lua_error)?;

    let eng = Arc::clone(engine);
    let root = safe_root.clone();
    let variables_fn = lua
        .create_function(move |lua, target: Value| {
            let resolved = resolve_target(&root, target)?;
            serialize_result(lua, eng.variables(&resolved))
        })
        .map_err(map_lua_error)?;

    let handlers = BridgeHandlers {
        formats: formats_fn,
        info: info_fn,
        pages: pages_fn,
        tree: tree_fn,
        node: node_fn,
        find: find_fn,
        query: query_fn,
        variables: variables_fn,
    };
    attach_bridge_handlers(&op, &doc, &handlers)?;
    let readonly_doc = wrap_readonly_table(lua, doc, "op.doc")?;
    op.set("doc", readonly_doc).map_err(map_lua_error)?;
    let readonly_op = wrap_readonly_table(lua, op, "op")?;

    lua.globals()
        .set("op", readonly_op)
        .map_err(map_lua_error)?;
    Ok(())
}
