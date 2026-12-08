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
use crate::zip_bundle::{ZipBundleEntry, build_zip_bundle_base64};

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

fn parse_zip_entries(lua: &Lua, entries_val: Value) -> mlua::Result<Vec<ZipBundleEntry>> {
    if !matches!(entries_val, Value::Table(_)) {
        return Err(mlua::Error::FromLuaConversionError {
            from: entries_val.type_name(),
            to: "ZipBundleEntry[]".to_owned(),
            message: Some(
                "openpencil.zip_bundle `entries` must be a non-empty array of { path, content, base64? } tables"
                    .to_owned(),
            ),
        });
    }
    let entries: Vec<ZipBundleEntry> = lua.from_value(entries_val).map_err(|err| {
        mlua::Error::RuntimeError(format!("openpencil.zip_bundle invalid entry: {err}"))
    })?;
    if entries.is_empty() {
        return Err(mlua::Error::RuntimeError(
            "openpencil.zip_bundle requires at least one entry".to_owned(),
        ));
    }
    Ok(entries)
}

fn zip_error_to_lua(err: PluginError) -> mlua::Error {
    match err {
        PluginError::SandboxViolation(msg) => mlua::Error::external(SandboxAbortError(msg)),
        other => mlua::Error::RuntimeError(format!("openpencil.zip_bundle: {other}")),
    }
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

    let cumulative_zip_bytes = std::cell::Cell::new(0usize);
    let zip_bundle_fn = lua
        .create_function(move |lua, entries_val: Value| {
            require_capability(can_read, "doc:read")?;
            let entries = parse_zip_entries(lua, entries_val)?;
            let batch_estimate: usize = entries
                .iter()
                .map(|entry| {
                    if entry.base64 {
                        (entry.content.len() / 4).saturating_mul(3)
                    } else {
                        entry.content.len()
                    }
                    .max(1)
                })
                .fold(0usize, usize::saturating_add);
            let next_total = cumulative_zip_bytes.get().saturating_add(batch_estimate);
            if next_total > crate::zip_bundle::MAX_VM_ZIP_BUNDLE_CUMULATIVE_BYTES {
                return Err(zip_error_to_lua(PluginError::SandboxViolation(format!(
                    "cumulative zip_bundle payload exceeds {} byte VM budget",
                    crate::zip_bundle::MAX_VM_ZIP_BUNDLE_CUMULATIVE_BYTES
                ))));
            }
            cumulative_zip_bytes.set(next_total);
            build_zip_bundle_base64(&entries).map_err(zip_error_to_lua)
        })
        .map_err(map_lua_error)?;
    bridge
        .set("zip_bundle", zip_bundle_fn)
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io::Read;

    use base64::Engine as _;
    use open_pencil_core::MockDocumentEngine;
    use rawzip::ZipArchive;

    use super::*;

    const PPTX_PLUGIN_SRC: &str = include_str!("../../../plugins/pptx/plugin.lua");

    const FAKE_DOC_PRELUDE: &str = r#"
        local real = openpencil
        local function solid(r, g, b, a)
          return { kind = "SOLID", visible = true, opacity = 1, color = { r = r, g = g, b = b, a = a or 1 } }
        end
        local function node(id, name, kind, x, y, w, h, extra)
          local n = {
            id = id, name = name, kind = kind, depth = 1, child_count = 0, visible = true, opacity = 1,
            bounds = { x = x, y = y, width = w, height = h }, fills = {}, strokes = {}, effect_count = 0,
            bound_variables = {},
          }
          for k, v in pairs(extra or {}) do n[k] = v end
          return n
        end
        local PAGES = {
          {
            { id = "0:1", name = "Cover", kind = "CANVAS", depth = 0, child_count = 4, visible = true, opacity = 1,
              fills = {}, strokes = {}, effect_count = 0, bound_variables = {} },
            node("1:1", "Slide <1>", "FRAME", 100, 200, 800, 450, { fills = { solid(1, 1, 1) } }),
            node("1:2", "Card & Co", "ROUNDED_RECTANGLE", 140, 240, 300, 120,
              { corner_radius = 24, fills = { solid(1, 0, 0, 0.5) }, strokes = { solid(0, 0, 1) }, stroke_weight = 4 }),
            node("1:3", "Title", "TEXT", 160, 260, 400, 40, {
              fills = { solid(0, 0, 0) },
              text = { characters = "Hello & <World>\nSecond line", font_family = "Inter", font_size = 24 },
            }),
            node("1:4", "Hidden", "RECTANGLE", 0, 0, 10, 10, { visible = false, fills = { solid(0, 1, 0) } }),
          },
          {
            { id = "0:2", name = "Second", kind = "CANVAS", depth = 0, child_count = 1, visible = true, opacity = 1,
              fills = {}, strokes = {}, effect_count = 0, bound_variables = {} },
            node("2:1", "Box", "RECTANGLE", 10, 10, 100, 50, { fills = { solid(0, 0, 1) } }),
          },
        }
        local INFO = {
          path = "deck.fig", page_count = 2, collection_count = 0, variable_count = 0,
          pages = { { index = 0, name = "Cover", occurrence_count = 4 }, { index = 1, name = "Second", occurrence_count = 1 } },
        }
        openpencil = {
          info = function() return INFO end,
          page_details = function(_, page) return PAGES[(page or 0) + 1] end,
          zip_bundle = real.zip_bundle,
        }
    "#;

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "open-pencil-sandbox-{name}-{}-{}",
            std::process::id(),
            name.len()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn make_vm(name: &str, caps: &[PluginCapability]) -> Lua {
        let root = temp_root(name);
        let engine: Arc<dyn DocumentEngine> = Arc::new(MockDocumentEngine);
        let safe_root = SafeRoot::new(&root).unwrap();
        create_sandboxed_vm(&engine, &safe_root, SandboxLimits::default(), caps).unwrap()
    }

    fn unzip_base64(encoded: &str) -> BTreeMap<String, String> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap();
        let archive = ZipArchive::from_slice(&bytes).unwrap();
        let mut out = BTreeMap::new();
        for entry_res in archive.entries() {
            let entry = entry_res.unwrap();
            let path = String::from_utf8(entry.file_path().as_ref().to_vec()).unwrap();
            let reader = archive.get_entry(entry.wayfinder()).unwrap();
            let inflated = miniz_oxide::inflate::decompress_to_vec(reader.data()).unwrap();
            let mut text = String::new();
            std::io::Cursor::new(inflated)
                .read_to_string(&mut text)
                .unwrap();
            out.insert(path, text);
        }
        out
    }

    /// Minimal structural XML check: balanced tags, a single root, and no bare ampersands.
    fn assert_well_formed(path: &str, xml: &str) {
        let body = xml.strip_prefix("<?xml").map_or(xml, |rest| {
            rest.split_once("?>").map_or(rest, |(_, after)| after)
        });
        let mut stack: Vec<String> = Vec::new();
        let mut roots = 0usize;
        let mut rest = body;
        while let Some(start) = rest.find('<') {
            let text_between = &rest[..start];
            for (idx, _) in text_between.match_indices('&') {
                let tail = &text_between[idx..];
                assert!(
                    ["&amp;", "&lt;", "&gt;", "&quot;", "&apos;", "&#"]
                        .iter()
                        .any(|ent| tail.starts_with(ent)),
                    "{path}: bare ampersand in text"
                );
            }
            let end = rest[start..]
                .find('>')
                .map(|e| e + start)
                .unwrap_or_else(|| panic!("{path}: unterminated tag"));
            let tag = &rest[start + 1..end];
            if let Some(name) = tag.strip_prefix('/') {
                let open = stack.pop().unwrap_or_else(|| panic!("{path}: stray close"));
                assert_eq!(open, name.trim(), "{path}: mismatched close tag");
            } else {
                let self_closing = tag.ends_with('/');
                let name = tag
                    .trim_end_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_owned();
                assert!(!name.is_empty(), "{path}: empty tag name");
                if stack.is_empty() {
                    roots += 1;
                }
                if !self_closing {
                    stack.push(name);
                }
            }
            rest = &rest[end + 1..];
        }
        assert!(stack.is_empty(), "{path}: unclosed tags {stack:?}");
        assert_eq!(roots, 1, "{path}: expected exactly one root element");
    }

    #[allow(clippy::needless_pass_by_value)]
    fn run_pptx_export(
        lua: &Lua,
        command: &str,
        input: serde_json::Value,
    ) -> Result<serde_json::Value, PluginError> {
        let (_hook, guard) =
            attach_instruction_hook(lua, SandboxLimits::default().max_instructions)?;
        let chunk = format!("{FAKE_DOC_PRELUDE}\n{PPTX_PLUGIN_SRC}");
        let manifest: Table = lua.load(&chunk).eval().map_err(map_lua_error)?;
        let commands: Table = manifest.get("commands").map_err(map_lua_error)?;
        let cmd: Table = commands.get(command).map_err(map_lua_error)?;
        let run: Function = cmd.get("run").map_err(map_lua_error)?;
        let input_val = json_to_lua(lua, &input)?;
        let result: Value = run.call(input_val).map_err(map_lua_error)?;
        guard.check()?;
        lua_to_json(lua, result)
    }

    fn export_parts(lua: &Lua) -> (serde_json::Value, BTreeMap<String, String>) {
        let out = run_pptx_export(
            lua,
            EXPORT_COMMAND,
            serde_json::json!({ "file": "deck.fig" }),
        )
        .unwrap();
        let data = out["data"].as_str().unwrap().to_owned();
        let parts = unzip_base64(&data);
        (out, parts)
    }

    #[test]
    fn zip_bundle_requires_doc_read_capability() {
        let lua = make_vm("zip-nocap", &[]);
        let err = lua
            .load(r#"return openpencil.zip_bundle({ { path = "a.txt", content = "x" } })"#)
            .eval::<String>()
            .map_err(map_lua_error)
            .unwrap_err();
        assert!(
            matches!(&err, PluginError::SandboxViolation(msg) if msg.contains("doc:read")),
            "unexpected error: {err:?}"
        );
    }

    #[test]
    fn zip_bundle_builds_archive_with_deflated_entries() {
        let lua = make_vm("zip-ok", &[PluginCapability::DocRead]);
        let encoded: String = lua
            .load(
                r#"return openpencil.zip_bundle({
                    { path = "a/b.txt", content = "hello" },
                    { path = "bin.dat", content = "AQID", base64 = true },
                })"#,
            )
            .eval()
            .unwrap();
        let parts = unzip_base64(&encoded);
        assert_eq!(parts.get("a/b.txt").map(String::as_str), Some("hello"));
        assert_eq!(
            parts.get("bin.dat").map(String::as_str),
            Some("\u{1}\u{2}\u{3}")
        );
    }

    #[test]
    fn zip_bundle_rejects_unsafe_paths_even_inside_pcall() {
        let lua = make_vm("zip-traversal", &[PluginCapability::DocRead]);
        let (_hook, guard) = attach_instruction_hook(&lua, 100_000).unwrap();
        let res = lua
            .load(
                r#"
                local ok = pcall(openpencil.zip_bundle, { { path = "../escape.txt", content = "x" } })
                return ok
                "#,
            )
            .eval::<bool>();
        let err = res.map_err(map_lua_error).unwrap_err();
        assert!(
            matches!(&err, PluginError::SandboxViolation(msg) if msg.contains("invalid zip entry path")),
            "unexpected error: {err:?}"
        );
        assert!(guard.check().is_err());
    }

    #[test]
    fn zip_bundle_rejects_malformed_entry_lists() {
        let lua = make_vm("zip-malformed", &[PluginCapability::DocRead]);
        for code in [
            r#"return openpencil.zip_bundle("nope")"#,
            "return openpencil.zip_bundle({})",
            r#"return openpencil.zip_bundle({ { path = 1 } })"#,
            r#"return openpencil.zip_bundle({ { path = "a.bin", content = "***", base64 = true } })"#,
        ] {
            assert!(lua.load(code).eval::<String>().is_err(), "accepted: {code}");
        }
    }

    #[test]
    fn pptx_plugin_emits_required_ooxml_parts_for_every_page() {
        let lua = make_vm("pptx-parts", &[PluginCapability::DocRead]);
        let (out, parts) = export_parts(&lua);
        assert_eq!(out["slide_count"], serde_json::json!(2));
        assert_eq!(out["filename"], serde_json::json!("deck.pptx"));
        for required in [
            "[Content_Types].xml",
            "_rels/.rels",
            "ppt/presentation.xml",
            "ppt/_rels/presentation.xml.rels",
            "ppt/slideMasters/slideMaster1.xml",
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            "ppt/slideLayouts/slideLayout1.xml",
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            "ppt/theme/theme1.xml",
            "ppt/slides/slide1.xml",
            "ppt/slides/_rels/slide1.xml.rels",
            "ppt/slides/slide2.xml",
            "ppt/slides/_rels/slide2.xml.rels",
        ] {
            assert!(parts.contains_key(required), "missing part {required}");
        }
        assert_eq!(parts.len(), 13);
        for (path, xml) in &parts {
            assert_well_formed(path, xml);
        }
        let content_types = &parts["[Content_Types].xml"];
        assert!(content_types.contains("/ppt/slides/slide2.xml"));
        let presentation = &parts["ppt/presentation.xml"];
        assert!(presentation.contains(r#"<p:sldId id="257" r:id="rId3"/>"#));
        assert!(parts["ppt/_rels/presentation.xml.rels"].contains("slides/slide2.xml"));
    }

    #[test]
    fn pptx_plugin_maps_shapes_text_and_escapes_xml() {
        let lua = make_vm("pptx-shapes", &[PluginCapability::DocRead]);
        let (_out, parts) = export_parts(&lua);
        let slide1 = &parts["ppt/slides/slide1.xml"];
        assert!(slide1.contains("Hello &amp; &lt;World&gt;"));
        assert!(!slide1.contains("Hello & <World>"));
        assert!(slide1.contains(r#"name="Slide &lt;1&gt;""#));
        assert!(slide1.contains(r#"name="Card &amp; Co""#));
        assert!(
            slide1.contains(r#"<a:srgbClr val="FFFFFF"/>"#) || slide1.contains(r#"val="FFFFFF""#)
        );
        assert!(slide1.contains(r#"<a:alpha val="50000"/>"#));
        assert!(slide1.contains(r#"sz="1800""#));
        assert!(slide1.contains(r#"typeface="Inter""#));
        assert!(!slide1.contains(r#"name="Hidden""#));
        let slide2 = &parts["ppt/slides/slide2.xml"];
        assert!(slide2.contains(r#"name="Box""#));
        assert!(slide2.contains(r#"val="0000FF""#));
    }

    #[test]
    fn pptx_plugin_requires_file_parameter() {
        let lua = make_vm("pptx-nofile", &[PluginCapability::DocRead]);
        let err = run_pptx_export(&lua, EXPORT_COMMAND, serde_json::json!({})).unwrap_err();
        assert!(err.to_string().contains("missing required parameter: file"));
    }

    #[test]
    fn pptx_plugin_stays_within_default_sandbox_budget_for_large_pages() {
        let lua = make_vm("pptx-budget", &[PluginCapability::DocRead]);
        let big = r#"
            local base_page = PAGES[1]
            local crowd = { base_page[1] }
            for i = 1, 300 do
              crowd[#crowd + 1] = node("9:" .. i, "Item " .. i, i % 3 == 0 and "TEXT" or "RECTANGLE",
                (i % 20) * 40, math.floor(i / 20) * 30, 36, 24, {
                  fills = { solid(0.2, 0.4, 0.6) },
                  text = i % 3 == 0 and { characters = "Row " .. i, font_size = 12 } or nil,
                })
            end
            PAGES[1] = crowd
        "#;
        let (_hook, guard) =
            attach_instruction_hook(&lua, SandboxLimits::default().max_instructions).unwrap();
        let chunk = format!("{}\n{big}\n{PPTX_PLUGIN_SRC}", FAKE_DOC_PRELUDE);
        let manifest: Table = lua.load(&chunk).eval().unwrap();
        let commands: Table = manifest.get("commands").unwrap();
        let cmd: Table = commands.get(EXPORT_COMMAND).unwrap();
        let run: Function = cmd.get("run").unwrap();
        let input = json_to_lua(&lua, &serde_json::json!({ "file": "deck.fig" })).unwrap();
        let result: Value = run.call(input).map_err(map_lua_error).unwrap();
        guard.check().unwrap();
        let out = lua_to_json(&lua, result).unwrap();
        assert_eq!(out["slide_count"], serde_json::json!(2));
        assert!(out["shape_count"].as_u64().unwrap_or(0) >= 300);
    }

    const EXPORT_COMMAND: &str = "export";

    #[test]
    fn pptx_plugin_normalizes_deck_size_from_frame_bounds() {
        let lua = make_vm("pptx-size", &[PluginCapability::DocRead]);
        let (out, parts) = export_parts(&lua);
        // Page 1 union bounds are 800x450 px (the largest page), so the deck is 800x450 px in EMU.
        assert_eq!(out["slide_width_emu"], serde_json::json!(7_620_000));
        assert_eq!(out["slide_height_emu"], serde_json::json!(4_286_250));
        assert!(parts["ppt/presentation.xml"].contains(r#"<p:sldSz cx="7620000" cy="4286250"/>"#));
        // Slide 2 is re-origined to its own bounds: the box sits at offset 0,0.
        assert!(
            parts["ppt/slides/slide2.xml"]
                .contains(r#"<a:off x="0" y="0"/><a:ext cx="952500" cy="476250"/>"#)
        );
    }

    #[test]
    fn pptx_plugin_emits_round_rect_adj_and_strokes() {
        let lua = make_vm("pptx-round", &[PluginCapability::DocRead]);
        let (_out, parts) = export_parts(&lua);
        let slide1 = &parts["ppt/slides/slide1.xml"];
        // 24px radius over a 120px short side => 20% of the shape => adj 20000.
        assert!(
            slide1.contains(r#"prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 20000"/>"#)
        );
        // 4px stroke => 38100 EMU, blue.
        assert!(slide1.contains(
            r#"<a:ln w="38100"><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:ln>"#
        ));
        // Plain frame keeps rect geometry with no outline.
        assert!(slide1.contains(r#"prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:ln><a:noFill/></a:ln>"#));
    }

    #[test]
    fn pptx_plugin_emits_line_breaks_and_alignment() {
        let lua = make_vm("pptx-text", &[PluginCapability::DocRead]);
        let (_out, parts) = export_parts(&lua);
        let slide1 = &parts["ppt/slides/slide1.xml"];
        assert!(slide1.contains(r#"<a:pPr algn="l">"#));
        assert!(slide1.contains("</a:r><a:br/><a:r>"));
        assert!(slide1.contains("Second line"));

        let lua = make_vm("pptx-text-center", &[PluginCapability::DocRead]);
        let out = run_pptx_export(
            &lua,
            EXPORT_COMMAND,
            serde_json::json!({ "file": "deck.fig", "align": "center", "pages": [0] }),
        )
        .unwrap();
        assert_eq!(out["slide_count"], serde_json::json!(1));
        let parts = unzip_base64(out["data"].as_str().unwrap());
        assert!(parts["ppt/slides/slide1.xml"].contains(r#"<a:pPr algn="ctr">"#));
        assert!(!parts.contains_key("ppt/slides/slide2.xml"));
    }

    #[test]
    fn pptx_plugin_validates_page_and_alignment_inputs() {
        let lua = make_vm("pptx-bad-input", &[PluginCapability::DocRead]);
        let err = run_pptx_export(
            &lua,
            EXPORT_COMMAND,
            serde_json::json!({ "file": "deck.fig", "pages": [5] }),
        )
        .unwrap_err();
        assert!(err.to_string().contains("out of range"));

        let lua = make_vm("pptx-bad-align", &[PluginCapability::DocRead]);
        let err = run_pptx_export(
            &lua,
            EXPORT_COMMAND,
            serde_json::json!({ "file": "deck.fig", "align": "diagonal" }),
        )
        .unwrap_err();
        assert!(err.to_string().contains("align must be one of"));
    }

    #[test]
    fn pptx_plugin_declares_exporter_hook_and_mcp_tool() {
        let lua = make_vm("pptx-manifest", &[PluginCapability::DocRead]);
        let manifest: Table = lua.load(PPTX_PLUGIN_SRC).eval().unwrap();
        let hooks: Table = manifest.get("hooks").unwrap();
        let exporters: Table = hooks.get("exporters").unwrap();
        assert_eq!(exporters.get::<String>(1).unwrap(), "pptx");
        let tools: Table = manifest.get("tools").unwrap();
        assert!(tools.get::<Table>("export_pptx").is_ok());
    }

    #[test]
    fn zip_bundle_enforces_cumulative_vm_budget_across_calls() {
        let lua = make_vm("zip-cum-cap", &[PluginCapability::DocRead]);
        let err = lua
            .load(
                r#"
                local big = string.rep("a", 3 * 1024 * 1024)
                for i = 1, 12 do
                  openpencil.zip_bundle({ { path = "part.txt", content = big } })
                end
                "#,
            )
            .exec()
            .unwrap_err();
        assert!(
            matches!(map_lua_error(err), PluginError::SandboxViolation(msg) if msg.contains("cumulative"))
        );
    }
}
