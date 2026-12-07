local function is_blank(text)
  if type(text) ~= "string" then
    return true
  end
  return string.match(text, "^%s*$") ~= nil
end

local function slugify(text)
  if type(text) ~= "string" then
    return "token"
  end
  local s = string.lower(text)
  s = string.gsub(s, "[^%w]+", "-")
  s = string.gsub(s, "^%-+", "")
  s = string.gsub(s, "%-+$", "")
  if s == "" then
    return "token"
  end
  return s
end

local function split_segments(name)
  local segments = {}
  if type(name) == "string" then
    for part in string.gmatch(name, "[^/%.]+") do
      local slug = slugify(part)
      if slug ~= "" then
        table.insert(segments, slug)
      end
    end
  end
  if #segments == 0 then
    table.insert(segments, "token")
  end
  return segments
end

local function clamp01(value)
  local num = tonumber(value) or 0
  if num < 0 then
    return 0
  elseif num > 1 then
    return 1
  end
  return num
end

local function to_byte(channel)
  return math.floor(clamp01(channel) * 255 + 0.5)
end

local function color_to_hex(color)
  local r = to_byte(color.r)
  local g = to_byte(color.g)
  local b = to_byte(color.b)
  local a = to_byte(color.a ~= nil and color.a or 1)
  if a >= 255 then
    return string.format("#%02x%02x%02x", r, g, b)
  end
  return string.format("#%02x%02x%02x%02x", r, g, b, a)
end

local function color_to_css(color)
  local r = to_byte(color.r)
  local g = to_byte(color.g)
  local b = to_byte(color.b)
  local a = clamp01(color.a ~= nil and color.a or 1)
  if to_byte(a) >= 255 then
    return string.format("#%02x%02x%02x", r, g, b)
  end
  local alpha_str = string.format("%.3f", a)
  alpha_str = string.gsub(alpha_str, "0+$", "")
  alpha_str = string.gsub(alpha_str, "%.$", "")
  return string.format("rgba(%d, %d, %d, %s)", r, g, b, alpha_str)
end

local function format_number_str(num)
  local n = tonumber(num) or 0
  if math.floor(n) == n and math.abs(n) < 1e15 then
    return string.format("%d", n)
  end
  local s = string.format("%.6f", n)
  s = string.gsub(s, "0+$", "")
  s = string.gsub(s, "%.$", "")
  return s
end

local function escape_js_string(text)
  local s = tostring(text or "")
  s = string.gsub(s, "\\", "\\\\")
  s = string.gsub(s, '"', '\\"')
  s = string.gsub(s, "\r", "\\r")
  s = string.gsub(s, "\n", "\\n")
  return s
end

local function map_dtcg_type(value_type)
  local upper = string.upper(tostring(value_type or ""))
  if upper == "COLOR" then
    return "color"
  elseif upper == "FLOAT" or upper == "NUMBER" then
    return "number"
  elseif upper == "BOOLEAN" then
    return "boolean"
  end
  return "string"
end

local function normalize_type_filter(value_type)
  local upper = string.upper(tostring(value_type or ""))
  if upper == "NUMBER" or upper == "FLOAT" then
    return "NUMBER"
  end
  return upper
end

local function placeholder_dtcg_value(value_type)
  local upper = string.upper(tostring(value_type or ""))
  if upper == "COLOR" then
    return "#000000"
  elseif upper == "FLOAT" or upper == "NUMBER" then
    return 0
  elseif upper == "BOOLEAN" then
    return false
  end
  return ""
end

local function resolve_dtcg_value(entry)
  local res = entry.resolved
  if type(res) == "table" and res.type ~= nil then
    if res.type == "color" and type(res.value) == "table" then
      return color_to_hex(res.value)
    elseif res.type == "number" and res.value ~= nil then
      return tonumber(res.value) or 0
    elseif res.type == "boolean" and res.value ~= nil then
      return res.value == true
    elseif res.type == "string" and res.value ~= nil then
      return tostring(res.value)
    elseif res.type == "unsupported" and res.value ~= nil then
      return tostring(res.value)
    end
  end
  return placeholder_dtcg_value(entry.value_type)
end

local function resolve_css_value(entry)
  local res = entry.resolved
  if type(res) == "table" and res.type ~= nil then
    if res.type == "color" and type(res.value) == "table" then
      return color_to_css(res.value)
    elseif res.type == "number" and res.value ~= nil then
      return format_number_str(res.value)
    elseif res.type == "boolean" and res.value ~= nil then
      return res.value and "true" or "false"
    elseif res.type == "string" and res.value ~= nil then
      return string.format('"%s"', escape_js_string(res.value))
    end
  end
  local upper = string.upper(tostring(entry.value_type or ""))
  if upper == "COLOR" then
    return "#000000"
  elseif upper == "FLOAT" or upper == "NUMBER" then
    return "0"
  elseif upper == "BOOLEAN" then
    return "false"
  end
  return '""'
end

local function resolve_tailwind_value(entry)
  local res = entry.resolved
  if type(res) == "table" and res.type ~= nil then
    if res.type == "color" and type(res.value) == "table" then
      return color_to_hex(res.value)
    elseif res.type == "number" and res.value ~= nil then
      return format_number_str(res.value)
    elseif res.type == "boolean" and res.value ~= nil then
      return res.value and "true" or "false"
    elseif res.type == "string" and res.value ~= nil then
      return tostring(res.value)
    end
  end
  return string.format("var(%s)", entry.css_name)
end

local function prepare_entries(report, filters)
  local collections = report.collections or {}
  local variables = report.variables or {}
  local col_filter = filters and filters.collection or nil
  local type_filter = filters and filters.value_type or nil
  if type(col_filter) == "string" and is_blank(col_filter) then
    col_filter = nil
  end
  if type(type_filter) == "string" and is_blank(type_filter) then
    type_filter = nil
  end
  local col_filter_lower = col_filter and string.lower(col_filter) or nil
  local type_filter_norm = type_filter and normalize_type_filter(type_filter) or nil

  local collection_by_id = {}
  for _, col in ipairs(collections) do
    if col.id ~= nil then
      collection_by_id[col.id] = col
    end
  end

  local entries = {}
  for _, var in ipairs(variables) do
    local col = collection_by_id[var.collection_id]
    local col_name = col and col.name or "default"
    local col_id = tostring(var.collection_id or "")
    local vtype = tostring(var.value_type or "STRING")

    local include = true
    if col_filter_lower ~= nil then
      include = string.lower(col_id) == col_filter_lower
        or string.lower(col_name) == col_filter_lower
    end
    if include and type_filter_norm ~= nil then
      include = normalize_type_filter(vtype) == type_filter_norm
    end

    if include then
      local col_slug = slugify(col_name)
      local segments = split_segments(var.name)
      local var_slug = table.concat(segments, "-")
      table.insert(entries, {
        id = tostring(var.id or ""),
        name = tostring(var.name or "token"),
        collection_id = col_id,
        collection_name = tostring(col_name),
        collection_slug = col_slug,
        segments = segments,
        css_name = string.format("--%s-%s", col_slug, var_slug),
        token_key = string.format("%s-%s", col_slug, var_slug),
        value_type = vtype,
        mode_id = var.mode_id,
        resolved = var.resolved,
        alias_target = var.alias_target,
      })
    end
  end

  table.sort(entries, function(a, b)
    if a.collection_name ~= b.collection_name then
      return a.collection_name < b.collection_name
    end
    if a.name ~= b.name then
      return a.name < b.name
    end
    return a.id < b.id
  end)

  return collections, variables, entries
end

local function build_dtcg(entries)
  local root = {}
  for _, entry in ipairs(entries) do
    local col_key = entry.collection_slug
    if type(root[col_key]) ~= "table" or root[col_key]["$value"] ~= nil then
      root[col_key] = {}
    end
    local cursor = root[col_key]

    for i = 1, #entry.segments - 1 do
      local seg = entry.segments[i]
      if type(cursor[seg]) ~= "table" or cursor[seg]["$value"] ~= nil then
        cursor[seg] = {}
      end
      cursor = cursor[seg]
    end

    local leaf_key = entry.segments[#entry.segments]
    if cursor[leaf_key] ~= nil then
      leaf_key = leaf_key .. "-" .. slugify(entry.id)
    end
    local desc = string.format("id=%s collection=%s", entry.id, entry.collection_name)
    if type(entry.mode_id) == "string" and entry.mode_id ~= "" then
      desc = desc .. " mode=" .. entry.mode_id
    end
    if type(entry.alias_target) == "string" and entry.alias_target ~= "" then
      desc = desc .. " alias=" .. entry.alias_target
    end
    cursor[leaf_key] = {
      ["$type"] = map_dtcg_type(entry.value_type),
      ["$value"] = resolve_dtcg_value(entry),
      ["$description"] = desc,
    }
  end
  return root
end

local function build_css(file, mode, collections, entries)
  local lines = {
    "/* OpenPencil Design Tokens (CSS custom properties) */",
    string.format(
      "/* Source: %s | Mode: %s | Collections: %d | Variables: %d */",
      file,
      tostring(mode or "default"),
      #collections,
      #entries
    ),
    ":root {",
  }

  local current_collection = nil
  for _, entry in ipairs(entries) do
    if entry.collection_name ~= current_collection then
      current_collection = entry.collection_name
      table.insert(lines, string.format("  /* Collection: %s */", current_collection))
    end
    local comment = string.format("%s (%s)", entry.value_type, entry.id)
    if type(entry.alias_target) == "string" and entry.alias_target ~= "" then
      comment = comment .. " -> " .. entry.alias_target
    end
    table.insert(
      lines,
      string.format("  %s: %s; /* %s */", entry.css_name, resolve_css_value(entry), comment)
    )
  end

  table.insert(lines, "}")
  return table.concat(lines, "\n")
end

local function append_tailwind_group(lines, group_name, items)
  table.insert(lines, string.format("      %s: {", group_name))
  for _, entry in ipairs(items) do
    local val = resolve_tailwind_value(entry)
    table.insert(
      lines,
      string.format(
        '        "%s": "%s", // var(%s)',
        escape_js_string(entry.token_key),
        escape_js_string(val),
        escape_js_string(entry.css_name)
      )
    )
  end
  table.insert(lines, "      },")
end

local function build_tailwind(file, mode, collections, entries)
  local colors = {}
  local spacing = {}
  local custom = {}

  for _, entry in ipairs(entries) do
    local upper = string.upper(entry.value_type)
    if upper == "COLOR" then
      table.insert(colors, entry)
    elseif upper == "FLOAT" or upper == "NUMBER" then
      table.insert(spacing, entry)
    else
      table.insert(custom, entry)
    end
  end

  local lines = {
    "// OpenPencil Design Tokens (Tailwind theme)",
    string.format(
      "// Source: %s | Mode: %s | Collections: %d | Variables: %d",
      file,
      tostring(mode or "default"),
      #collections,
      #entries
    ),
    "module.exports = {",
    "  theme: {",
    "    extend: {",
  }

  append_tailwind_group(lines, "colors", colors)
  append_tailwind_group(lines, "spacing", spacing)
  append_tailwind_group(lines, "tokens", custom)

  table.insert(lines, "    },")
  table.insert(lines, "  },")
  table.insert(lines, "};")
  return table.concat(lines, "\n")
end

local function parse_hex_color(hex)
  if type(hex) ~= "string" then
    return nil
  end
  local body = string.match(hex, "^#([%da-fA-F]+)$")
  if not body then
    return nil
  end
  if #body == 6 then
    return {
      r = tonumber(string.sub(body, 1, 2), 16) / 255,
      g = tonumber(string.sub(body, 3, 4), 16) / 255,
      b = tonumber(string.sub(body, 5, 6), 16) / 255,
      a = 1.0,
    }
  elseif #body == 8 then
    return {
      r = tonumber(string.sub(body, 1, 2), 16) / 255,
      g = tonumber(string.sub(body, 3, 4), 16) / 255,
      b = tonumber(string.sub(body, 5, 6), 16) / 255,
      a = tonumber(string.sub(body, 7, 8), 16) / 255,
    }
  end
  return nil
end

local function parse_color_input(val)
  if type(val) == "string" then
    return parse_hex_color(val)
  elseif type(val) == "table" and val.r ~= nil and val.g ~= nil and val.b ~= nil then
    return {
      r = clamp01(val.r),
      g = clamp01(val.g),
      b = clamp01(val.b),
      a = clamp01(val.a ~= nil and val.a or 1.0),
    }
  end
  return nil
end

local function flatten_import_tokens(tokens_input)
  local items = {}
  if type(tokens_input) ~= "table" then
    return items
  end

  if #tokens_input > 0 then
    for _, item in ipairs(tokens_input) do
      if type(item) == "table" then
        table.insert(items, {
          id = item.id,
          name = item.name or item.key or "",
          value = item.value ~= nil and item.value or item["$value"],
          value_type = item.value_type or item["type"] or item["$type"],
        })
      end
    end
    return items
  end

  local function walk_tree(node, prefix)
    if type(node) ~= "table" then
      return
    end
    if node["$value"] ~= nil then
      table.insert(items, {
        name = prefix,
        value = node["$value"],
        value_type = node["$type"],
      })
      return
    end
    local keys = {}
    for k, _ in pairs(node) do
      if type(k) == "string" and string.sub(k, 1, 1) ~= "$" then
        table.insert(keys, k)
      end
    end
    table.sort(keys)
    for _, k in ipairs(keys) do
      local child = node[k]
      local next_prefix = prefix ~= "" and (prefix .. "/" .. k) or k
      if type(child) == "table" then
        walk_tree(child, next_prefix)
      else
        table.insert(items, {
          name = next_prefix,
          value = child,
        })
      end
    end
  end

  walk_tree(tokens_input, "")
  return items
end

local function run_extract(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end

  local format = params.format or "dtcg"
  if format ~= "dtcg" and format ~= "css" and format ~= "tailwind" then
    error(string.format("unsupported token format: %s (expected dtcg, css, or tailwind)", tostring(format)))
  end

  local mode = nil
  if type(params.mode) == "string" and not is_blank(params.mode) then
    mode = params.mode
  end

  local report = openpencil.resolved_variables(file, mode)
  local collections, variables, entries = prepare_entries(report, {
    collection = params.collection,
    value_type = params.value_type,
  })

  local output
  if format == "dtcg" then
    output = build_dtcg(entries)
  elseif format == "css" then
    output = build_css(file, report.mode or mode, collections, entries)
  else
    output = build_tailwind(file, report.mode or mode, collections, entries)
  end

  return {
    file = file,
    format = format,
    mode = report.mode or mode,
    collection_count = #collections,
    variable_count = #entries,
    total_variable_count = #variables,
    output = output,
  }
end

local function run_plan_import(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end

  local mode = nil
  if type(params.mode) == "string" and not is_blank(params.mode) then
    mode = params.mode
  end

  local report = openpencil.resolved_variables(file, mode)
  local collections = report.collections or {}
  local variables = report.variables or {}

  local col_by_id = {}
  for _, col in ipairs(collections) do
    col_by_id[col.id] = col
  end

  local by_id = {}
  local by_key = {}
  for _, var in ipairs(variables) do
    by_id[tostring(var.id or "")] = var
    local exact_lower = string.lower(tostring(var.name or ""))
    by_key[exact_lower] = var
    local segs = split_segments(var.name)
    local slash_key = table.concat(segs, "/")
    local dash_key = table.concat(segs, "-")
    by_key[slash_key] = by_key[slash_key] or var
    by_key[dash_key] = by_key[dash_key] or var
    local col = col_by_id[var.collection_id]
    if col and col.name then
      local col_slug = slugify(col.name)
      by_key[col_slug .. "/" .. slash_key] = by_key[col_slug .. "/" .. slash_key] or var
      by_key[col_slug .. "-" .. dash_key] = by_key[col_slug .. "-" .. dash_key] or var
    end
  end

  local incoming = flatten_import_tokens(params.tokens)
  local ops = {}
  local unmatched = {}
  local skipped = {}

  for _, item in ipairs(incoming) do
    local target = nil
    if type(item.id) == "string" and by_id[item.id] ~= nil then
      target = by_id[item.id]
    elseif type(item.name) == "string" and item.name ~= "" then
      local lower = string.lower(item.name)
      target = by_key[lower]
      if target == nil then
        local segs = split_segments(item.name)
        target = by_key[table.concat(segs, "/")] or by_key[table.concat(segs, "-")]
      end
    end

    if target == nil then
      table.insert(unmatched, {
        name = item.name,
        id = item.id,
        reason = "no matching variable in document",
      })
    else
      local vtype = string.upper(tostring(target.value_type or "STRING"))
      if vtype == "COLOR" then
        local rgba = parse_color_input(item.value)
        if rgba ~= nil then
          table.insert(ops, {
            op = "set_variable_color",
            node_id = target.id,
            color = rgba,
          })
        else
          table.insert(skipped, {
            node_id = target.id,
            name = target.name,
            reason = "invalid color value (expected #RRGGBB, #RRGGBBAA, or {r,g,b,a})",
          })
        end
      elseif vtype == "FLOAT" or vtype == "NUMBER" then
        local num = tonumber(item.value)
        if num ~= nil then
          table.insert(ops, {
            op = "set_variable_float",
            node_id = target.id,
            value = num,
          })
        else
          table.insert(skipped, {
            node_id = target.id,
            name = target.name,
            reason = "invalid numeric value",
          })
        end
      elseif vtype == "STRING" then
        table.insert(ops, {
          op = "set_variable_string",
          node_id = target.id,
          value = tostring(item.value or ""),
        })
      else
        table.insert(skipped, {
          node_id = target.id,
          name = target.name,
          reason = string.format("PatchOp does not support variable type %s", vtype),
        })
      end
    end
  end

  return {
    file = file,
    mode = report.mode or mode,
    op_count = #ops,
    ops = ops,
    unmatched = unmatched,
    skipped = skipped,
  }
end

return {
  name = "tokens",
  version = "0.4.0",
  description = "Extract resolved .fig design tokens (DTCG, CSS, Tailwind) and plan PatchOp imports",
  capabilities = { "doc:read" },
  hooks = {
    exporters = { "dtcg", "css", "tailwind" },
  },
  commands = {
    extract = {
      description = "Extract resolved design tokens from a .fig document in dtcg, css, or tailwind format",
      run = run_extract,
    },
    plan_import = {
      description = "Plan Track 1 PatchOp updates from input token definitions against .fig variables",
      run = run_plan_import,
    },
  },
  tools = {
    extract = {
      description = "Extract resolved design token collections and variables as DTCG JSON, CSS custom properties, or Tailwind theme",
      input_schema = {
        type = "object",
        required = { "file" },
        properties = {
          file = {
            type = "string",
            description = "Path to the .fig document within workspace root",
          },
          format = {
            type = "string",
            enum = { "dtcg", "css", "tailwind" },
            default = "dtcg",
            description = "Target token output format (default dtcg)",
          },
          mode = {
            type = "string",
            description = "Optional variable mode ID or name to resolve",
          },
          collection = {
            type = "string",
            description = "Optional variable collection ID or name filter",
          },
          value_type = {
            type = "string",
            description = "Optional variable value type filter (COLOR, FLOAT, NUMBER, STRING, BOOLEAN)",
          },
        },
      },
      run = run_extract,
    },
    plan_import = {
      description = "Plan Track 1 PatchOp variable updates from DTCG or flat token definitions without mutating the file",
      input_schema = {
        type = "object",
        required = { "file", "tokens" },
        properties = {
          file = {
            type = "string",
            description = "Path to the .fig document within workspace root",
          },
          mode = {
            type = "string",
            description = "Optional variable mode ID or name for context",
          },
          tokens = {
            type = "object",
            description = "DTCG token tree, flat name->value map, or array of {id/name, value} items",
          },
        },
      },
      run = run_plan_import,
    },
  },
}