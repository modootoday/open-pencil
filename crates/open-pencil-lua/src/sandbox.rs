use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use mlua::serde::SerializeOptions;
use mlua::{
    FromLuaMulti, Function, HookTriggers, Lua, LuaOptions, LuaSerdeExt, MetaMethod, MultiValue,
    RegistryKey, StdLib, Table, UserData, UserDataMethods, Value, Variadic, VmState,
};
use open_pencil_core::{CoreError, DocumentEngine, PatchOp, SafeRoot};

use crate::contract::{PluginCapability, PluginError, SandboxLimits};

const INSTRUCTION_STEP: u32 = 256;
const MAX_PCALL_DEPTH: usize = 64;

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
    "print",
    "warn",
];

#[derive(Debug)]
struct SandboxAbortError(String);

impl fmt::Display for SandboxAbortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for SandboxAbortError {}

/// RAII guard guaranteeing `lua.remove_hook()` executes on normal return, error, or panic unwind.
pub(crate) struct HookGuard<'a> {
    lua: &'a Lua,
}

impl Drop for HookGuard<'_> {
    fn drop(&mut self) {
        self.lua.remove_hook();
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SandboxGuard {
    aborted: Arc<AtomicBool>,
    max_instructions: u64,
}

impl SandboxGuard {
    pub(crate) fn check(&self) -> Result<(), PluginError> {
        if self.aborted.load(Ordering::Relaxed) {
            return Err(PluginError::SandboxViolation(format!(
                "instruction limit exceeded ({})",
                self.max_instructions
            )));
        }
        Ok(())
    }
}

struct ReadOnlyNamespace {
    label: String,
    backing: RegistryKey,
}

impl UserData for ReadOnlyNamespace {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: Value| {
            let table: Table = lua.registry_value(&this.backing)?;
            table.get::<Value>(key)
        });

        methods.add_meta_method(
            MetaMethod::NewIndex,
            |_lua, this, (key, _val): (Value, Value)| -> mlua::Result<()> {
                Err(mlua::Error::RuntimeError(format!(
                    "attempt to mutate read-only `{}` bridge key ({})",
                    this.label,
                    key.type_name()
                )))
            },
        );

        methods.add_meta_method(MetaMethod::Pairs, |lua, this, ()| {
            let table: Table = lua.registry_value(&this.backing)?;
            let mut items: Vec<(RegistryKey, RegistryKey)> = Vec::new();
            for pair in table.pairs::<Value, Value>() {
                let (k, v) = pair?;
                items.push((lua.create_registry_value(k)?, lua.create_registry_value(v)?));
            }
            let mut idx = 0usize;
            let iter = lua.create_function_mut(move |lua, ()| {
                if let Some((k_ref, v_ref)) = items.get(idx) {
                    idx += 1;
                    let k: Value = lua.registry_value(k_ref)?;
                    let v: Value = lua.registry_value(v_ref)?;
                    Ok(MultiValue::from_vec(vec![k, v]))
                } else {
                    Ok(MultiValue::new())
                }
            })?;
            Ok((iter, Value::Nil, Value::Nil))
        });
    }
}

pub(crate) fn create_sandboxed_vm(
    engine: &Arc<dyn DocumentEngine>,
    safe_root: &SafeRoot,
    limits: SandboxLimits,
    capabilities: &[PluginCapability],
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

    register_openpencil_bridge(&lua, engine, safe_root, capabilities)?;

    Ok(lua)
}

pub(crate) fn attach_instruction_hook<'a>(
    lua: &'a Lua,
    max_instructions: u64,
) -> Result<(HookGuard<'a>, SandboxGuard), PluginError> {
    let executed = Arc::new(AtomicU64::new(0));
    let aborted = Arc::new(AtomicBool::new(false));

    let hook_aborted = Arc::clone(&aborted);
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(INSTRUCTION_STEP),
        move |_lua, _debug| {
            if hook_aborted.load(Ordering::Relaxed) {
                return Err(mlua::Error::external(SandboxAbortError(format!(
                    "instruction limit exceeded ({max_instructions})"
                ))));
            }
            let total = executed.fetch_add(u64::from(INSTRUCTION_STEP), Ordering::Relaxed)
                + u64::from(INSTRUCTION_STEP);
            if total > max_instructions {
                hook_aborted.store(true, Ordering::Relaxed);
                return Err(mlua::Error::external(SandboxAbortError(format!(
                    "instruction limit exceeded ({max_instructions})"
                ))));
            }
            Ok(VmState::Continue)
        },
    )
    .map_err(map_lua_error)?;

    let hook_guard = HookGuard { lua };
    register_hardened_pcall(lua, &aborted, max_instructions)?;

    Ok((
        hook_guard,
        SandboxGuard {
            aborted,
            max_instructions,
        },
    ))
}

struct DepthGuard(Arc<AtomicUsize>);

impl Drop for DepthGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn is_sandbox_fatal(err: &mlua::Error) -> bool {
    matches!(
        inspect_lua_error(err),
        Some(PluginError::SandboxViolation(_))
    )
}

fn format_lua_err_value(lua: &Lua, err: &mlua::Error) -> Value {
    let msg = err.to_string();
    lua.create_string(&msg)
        .map(Value::String)
        .unwrap_or(Value::Nil)
}

fn register_hardened_pcall(
    lua: &Lua,
    aborted: &Arc<AtomicBool>,
    max_instructions: u64,
) -> Result<(), PluginError> {
    let pcall_depth = Arc::new(AtomicUsize::new(0));

    let pcall_aborted = Arc::clone(aborted);
    let pcall_depth_ref = Arc::clone(&pcall_depth);
    let hardened_pcall = lua
        .create_function(
            move |lua, (func, args): (Function, Variadic<Value>)| -> mlua::Result<MultiValue> {
                if pcall_aborted.load(Ordering::Relaxed) {
                    return Err(mlua::Error::external(SandboxAbortError(format!(
                        "instruction limit exceeded ({max_instructions})"
                    ))));
                }
                let prev_depth = pcall_depth_ref.fetch_add(1, Ordering::Relaxed);
                let _guard = DepthGuard(Arc::clone(&pcall_depth_ref));
                if prev_depth >= MAX_PCALL_DEPTH {
                    pcall_aborted.store(true, Ordering::Relaxed);
                    return Err(mlua::Error::external(SandboxAbortError(format!(
                        "protected call recursion limit exceeded ({MAX_PCALL_DEPTH})"
                    ))));
                }

                match func.call::<MultiValue>(args) {
                    Ok(results) => {
                        if pcall_aborted.load(Ordering::Relaxed) {
                            return Err(mlua::Error::external(SandboxAbortError(format!(
                                "instruction limit exceeded ({max_instructions})"
                            ))));
                        }
                        let mut out = Vec::with_capacity(results.len() + 1);
                        out.push(Value::Boolean(true));
                        out.extend(results);
                        Ok(MultiValue::from_vec(out))
                    }
                    Err(err) => {
                        if pcall_aborted.load(Ordering::Relaxed) || is_sandbox_fatal(&err) {
                            pcall_aborted.store(true, Ordering::Relaxed);
                            return Err(err);
                        }
                        Ok(MultiValue::from_vec(vec![
                            Value::Boolean(false),
                            format_lua_err_value(lua, &err),
                        ]))
                    }
                }
            },
        )
        .map_err(map_lua_error)?;

    let xpcall_aborted = Arc::clone(aborted);
    let xpcall_depth_ref = Arc::clone(&pcall_depth);
    let hardened_xpcall = lua
        .create_function(
            move |lua,
                  (func, msgh, args): (Function, Function, Variadic<Value>)|
                  -> mlua::Result<MultiValue> {
                if xpcall_aborted.load(Ordering::Relaxed) {
                    return Err(mlua::Error::external(SandboxAbortError(format!(
                        "instruction limit exceeded ({max_instructions})"
                    ))));
                }
                let prev_depth = xpcall_depth_ref.fetch_add(1, Ordering::Relaxed);
                let _guard = DepthGuard(Arc::clone(&xpcall_depth_ref));
                if prev_depth >= MAX_PCALL_DEPTH {
                    xpcall_aborted.store(true, Ordering::Relaxed);
                    return Err(mlua::Error::external(SandboxAbortError(format!(
                        "protected call recursion limit exceeded ({MAX_PCALL_DEPTH})"
                    ))));
                }

                match func.call::<MultiValue>(args) {
                    Ok(results) => {
                        if xpcall_aborted.load(Ordering::Relaxed) {
                            return Err(mlua::Error::external(SandboxAbortError(format!(
                                "instruction limit exceeded ({max_instructions})"
                            ))));
                        }
                        let mut out = Vec::with_capacity(results.len() + 1);
                        out.push(Value::Boolean(true));
                        out.extend(results);
                        Ok(MultiValue::from_vec(out))
                    }
                    Err(err) => {
                        if xpcall_aborted.load(Ordering::Relaxed) || is_sandbox_fatal(&err) {
                            xpcall_aborted.store(true, Ordering::Relaxed);
                            return Err(err);
                        }
                        let err_val = format_lua_err_value(lua, &err);
                        match msgh.call::<Value>(err_val) {
                            Ok(handled) => {
                                if xpcall_aborted.load(Ordering::Relaxed) {
                                    return Err(mlua::Error::external(SandboxAbortError(format!(
                                        "instruction limit exceeded ({max_instructions})"
                                    ))));
                                }
                                Ok(MultiValue::from_vec(vec![Value::Boolean(false), handled]))
                            }
                            Err(handler_err) => {
                                if xpcall_aborted.load(Ordering::Relaxed)
                                    || is_sandbox_fatal(&handler_err)
                                {
                                    xpcall_aborted.store(true, Ordering::Relaxed);
                                    return Err(handler_err);
                                }
                                Ok(MultiValue::from_vec(vec![
                                    Value::Boolean(false),
                                    format_lua_err_value(lua, &handler_err),
                                ]))
                            }
                        }
                    }
                }
            },
        )
        .map_err(map_lua_error)?;

    let globals = lua.globals();
    globals
        .set("pcall", hardened_pcall)
        .map_err(map_lua_error)?;
    globals
        .set("xpcall", hardened_xpcall)
        .map_err(map_lua_error)?;
    Ok(())
}

fn lua_serde_options() -> SerializeOptions {
    SerializeOptions::new()
        .serialize_none_to_null(false)
        .serialize_unit_to_null(false)
}

pub(crate) fn json_to_lua(lua: &Lua, value: &serde_json::Value) -> Result<Value, PluginError> {
    if value.is_null() {
        return Ok(Value::Nil);
    }
    lua.to_value_with(value, lua_serde_options())
        .map_err(map_lua_error)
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
        CoreError::InvalidPatch(msg) => CoreError::InvalidPatch(msg.clone()),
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
    lua.to_value_with(&val, lua_serde_options())
}

fn wrap_readonly_namespace(lua: &Lua, backing: Table, label: &str) -> Result<Value, PluginError> {
    let key = lua.create_registry_value(backing).map_err(map_lua_error)?;
    let ud = lua
        .create_userdata(ReadOnlyNamespace {
            label: label.to_owned(),
            backing: key,
        })
        .map_err(map_lua_error)?;
    Ok(Value::UserData(ud))
}

fn attach_shared_handlers(
    bridge: &Table,
    doc: &Table,
    shared: &[(&str, Function)],
) -> Result<(), PluginError> {
    for (name, func) in shared {
        bridge.set(*name, func.clone()).map_err(map_lua_error)?;
        doc.set(*name, func.clone()).map_err(map_lua_error)?;
    }
    Ok(())
}

fn require_capability(granted: bool, cap_name: &str) -> mlua::Result<()> {
    if granted {
        Ok(())
    } else {
        Err(mlua::Error::external(SandboxAbortError(format!(
            "missing required plugin capability `{cap_name}`"
        ))))
    }
}

fn validate_node_id(node_id: &str, op_name: &str) -> mlua::Result<()> {
    if node_id.trim().is_empty() {
        return Err(mlua::Error::RuntimeError(format!(
            "{op_name}: `node_id` must not be empty"
        )));
    }
    Ok(())
}

fn parse_patch_ops(lua: &Lua, ops_val: Value) -> mlua::Result<Vec<PatchOp>> {
    if !matches!(ops_val, Value::Table(_)) {
        return Err(mlua::Error::FromLuaConversionError {
            from: ops_val.type_name(),
            to: "PatchOp[]".to_owned(),
            message: Some(
                "openpencil.patch `ops` must be a non-empty array of PatchOp tables".to_owned(),
            ),
        });
    }
    let ops: Vec<PatchOp> = lua.from_value(ops_val).map_err(|err| {
        mlua::Error::RuntimeError(format!("openpencil.patch invalid PatchOp entry: {err}"))
    })?;
    if ops.is_empty() {
        return Err(mlua::Error::external(CoreError::InvalidPatch(
            "openpencil.patch requires at least one PatchOp".to_owned(),
        )));
    }
    for (idx, op) in ops.iter().enumerate() {
        if op.node_id().trim().is_empty() {
            return Err(mlua::Error::external(CoreError::InvalidPatch(format!(
                "openpencil.patch ops[{}] `node_id` must not be empty",
                idx + 1
            ))));
        }
    }
    Ok(ops)
}

fn parse_patch_options(
    root: &SafeRoot,
    opts_val: Option<Table>,
) -> mlua::Result<(Option<PathBuf>, bool)> {
    let mut output_path: Option<PathBuf> = None;
    let mut dry_run = true;
    if let Some(opts) = opts_val {
        if let Some(raw_out) = opts.get::<Option<String>>("output")? {
            if raw_out.trim().is_empty() {
                return Err(mlua::Error::external(CoreError::InvalidPatch(
                    "openpencil.patch `output` path must not be empty".to_owned(),
                )));
            }
            output_path = Some(
                root.resolve(PathBuf::from(raw_out).as_path())
                    .map_err(mlua::Error::external)?,
            );
        }
        if let Some(flag) = opts.get::<Option<bool>>("dry_run")? {
            dry_run = flag;
        }
    }
    Ok((output_path, dry_run))
}

fn make_node_read_handler<R, F>(
    lua: &Lua,
    engine: &Arc<dyn DocumentEngine>,
    safe_root: &SafeRoot,
    can_read: bool,
    op_name: &'static str,
    op_fn: F,
) -> Result<Function, PluginError>
where
    R: serde::Serialize,
    F: Fn(&dyn DocumentEngine, &Path, usize, &str) -> Result<R, CoreError> + Send + Sync + 'static,
{
    let eng = Arc::clone(engine);
    let root = safe_root.clone();
    lua.create_function(
        move |lua, (target, page, id): (Value, Option<usize>, String)| {
            require_capability(can_read, "doc:read")?;
            validate_node_id(&id, op_name)?;
            let resolved = resolve_target(&root, target)?;
            serialize_result(lua, op_fn(eng.as_ref(), &resolved, page.unwrap_or(0), &id))
        },
    )
    .map_err(map_lua_error)
}

fn make_doc_read_handler<A, R, F>(
    lua: &Lua,
    engine: &Arc<dyn DocumentEngine>,
    safe_root: &SafeRoot,
    can_read: bool,
    op_fn: F,
) -> Result<Function, PluginError>
where
    A: FromLuaMulti,
    R: serde::Serialize,
    F: Fn(&dyn DocumentEngine, &Path, A) -> Result<R, CoreError> + Send + Sync + 'static,
{
    let eng = Arc::clone(engine);
    let root = safe_root.clone();
    lua.create_function(move |lua, (target, args): (Value, A)| {
        require_capability(can_read, "doc:read")?;
        let resolved = resolve_target(&root, target)?;
        serialize_result(lua, op_fn(eng.as_ref(), &resolved, args))
    })
    .map_err(map_lua_error)
}

fn register_openpencil_bridge(
    lua: &Lua,
    engine: &Arc<dyn DocumentEngine>,
    safe_root: &SafeRoot,
    capabilities: &[PluginCapability],
) -> Result<(), PluginError> {
    let bridge = lua.create_table().map_err(map_lua_error)?;
    let doc = lua.create_table().map_err(map_lua_error)?;
    let can_read = capabilities.contains(&PluginCapability::DocRead);
    let can_patch = capabilities.contains(&PluginCapability::DocPatch);

    let eng = Arc::clone(engine);
    let formats_fn = lua
        .create_function(move |lua, ()| lua.to_value_with(&eng.formats(), lua_serde_options()))
        .map_err(map_lua_error)?;
    bridge.set("formats", formats_fn).map_err(map_lua_error)?;

    let info_fn = make_doc_read_handler(lua, engine, safe_root, can_read, |eng, path, (): ()| {
        eng.info(path)
    })?;
    bridge.set("info", info_fn.clone()).map_err(map_lua_error)?;
    doc.set("open", info_fn).map_err(map_lua_error)?;

    let pages_fn = make_doc_read_handler(lua, engine, safe_root, can_read, |eng, path, (): ()| {
        eng.pages(path)
    })?;
    let tree_fn = make_doc_read_handler(
        lua,
        engine,
        safe_root,
        can_read,
        |eng, path, (page, depth): (Option<usize>, Option<usize>)| {
            eng.tree(path, page.unwrap_or(0), depth)
        },
    )?;
    let node_fn = make_doc_read_handler(
        lua,
        engine,
        safe_root,
        can_read,
        |eng, path, (page, id): (Option<usize>, String)| eng.node(path, page.unwrap_or(0), &id),
    )?;
    let find_fn = make_doc_read_handler(
        lua,
        engine,
        safe_root,
        can_read,
        |eng, path, (query, page): (String, Option<usize>)| eng.find(path, &query, page),
    )?;
    let query_fn = make_doc_read_handler(
        lua,
        engine,
        safe_root,
        can_read,
        |eng, path, (selector, page): (String, Option<usize>)| eng.query(path, &selector, page),
    )?;
    let variables_fn =
        make_doc_read_handler(lua, engine, safe_root, can_read, |eng, path, (): ()| {
            eng.variables(path)
        })?;
    let node_detail_fn = make_doc_read_handler(
        lua,
        engine,
        safe_root,
        can_read,
        |eng, path, (page, id): (Option<usize>, String)| {
            eng.node_detail(path, page.unwrap_or(0), &id)
        },
    )?;
    let page_details_fn = make_doc_read_handler(
        lua,
        engine,
        safe_root,
        can_read,
        |eng, path, (page, depth): (Option<usize>, Option<usize>)| {
            eng.page_details(path, page.unwrap_or(0), depth)
        },
    )?;
    let resolved_variables_fn = make_doc_read_handler(
        lua,
        engine,
        safe_root,
        can_read,
        |eng, path, mode: Option<String>| eng.resolved_variables(path, mode.as_deref()),
    )?;
    let components_fn =
        make_doc_read_handler(lua, engine, safe_root, can_read, |eng, path, (): ()| {
            eng.components(path)
        })?;
    let bindings_fn = make_doc_read_handler(
        lua,
        engine,
        safe_root,
        can_read,
        |eng, path, page: Option<usize>| eng.bindings(path, page),
    )?;
    let fonts_fn = make_doc_read_handler(lua, engine, safe_root, can_read, |eng, path, (): ()| {
        eng.fonts(path)
    })?;
    let specs_fn = make_doc_read_handler(lua, engine, safe_root, can_read, |eng, path, (): ()| {
        eng.specs(path)
    })?;
    let read_text_fn =
        make_doc_read_handler(lua, engine, safe_root, can_read, |eng, path, (): ()| {
            eng.read_design_text(path)
        })?;
    let ancestors_fn = make_node_read_handler(
        lua,
        engine,
        safe_root,
        can_read,
        "ancestors",
        |eng, path, page, id| eng.ancestors(path, page, id),
    )?;
    let describe_fn = make_node_read_handler(
        lua,
        engine,
        safe_root,
        can_read,
        "describe",
        |eng, path, page, id| eng.describe(path, page, id),
    )?;
    let sketch_inspect_fn =
        make_doc_read_handler(lua, engine, safe_root, can_read, |eng, path, (): ()| {
            eng.sketch_inspect(path)
        })?;

    let eng = Arc::clone(engine);
    let root = safe_root.clone();
    let diff_nodes_fn = lua
        .create_function(
            move |lua, (before, after, page): (Value, Value, Option<usize>)| {
                require_capability(can_read, "doc:read")?;
                let resolved_before = resolve_target(&root, before)?;
                let resolved_after = resolve_target(&root, after)?;
                serialize_result(
                    lua,
                    eng.diff_nodes(&resolved_before, &resolved_after, page.unwrap_or(0)),
                )
            },
        )
        .map_err(map_lua_error)?;

    let eng = Arc::clone(engine);
    let root = safe_root.clone();
    let patch_fn = lua
        .create_function(
            move |lua, (target, ops_val, opts_val): (Value, Value, Option<Table>)| {
                require_capability(can_patch, "doc:patch")?;
                let resolved_in = resolve_target(&root, target)?;
                let ops = parse_patch_ops(lua, ops_val)?;
                let (output_path, dry_run) = parse_patch_options(&root, opts_val)?;
                serialize_result(
                    lua,
                    eng.patch_file(&resolved_in, output_path.as_deref(), &ops, dry_run),
                )
            },
        )
        .map_err(map_lua_error)?;

    attach_shared_handlers(
        &bridge,
        &doc,
        &[
            ("pages", pages_fn),
            ("tree", tree_fn),
            ("node", node_fn),
            ("find", find_fn),
            ("query", query_fn),
            ("variables", variables_fn),
            ("node_detail", node_detail_fn),
            ("page_details", page_details_fn),
            ("resolved_variables", resolved_variables_fn),
            ("components", components_fn),
            ("bindings", bindings_fn),
            ("fonts", fonts_fn),
            ("specs", specs_fn),
            ("diff_nodes", diff_nodes_fn),
            ("read_text", read_text_fn),
            ("ancestors", ancestors_fn),
            ("describe", describe_fn),
            ("sketch_inspect", sketch_inspect_fn),
            ("patch", patch_fn),
        ],
    )?;
    let readonly_doc = wrap_readonly_namespace(lua, doc, "openpencil.doc")?;
    bridge.set("doc", readonly_doc).map_err(map_lua_error)?;
    let readonly_bridge = wrap_readonly_namespace(lua, bridge, "openpencil")?;

    lua.globals()
        .set("openpencil", readonly_bridge)
        .map_err(map_lua_error)?;
    Ok(())
}
