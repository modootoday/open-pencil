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

local function placeholder_css_value(value_type)
  local upper = string.upper(tostring(value_type or ""))
  if upper == "COLOR" then
    return "#000000"
  elseif upper == "FLOAT" or upper == "NUMBER" then
    return "0"
  elseif upper == "BOOLEAN" then
    return "false"
  end
  return '""'
end

local function escape_js_string(text)
  local s = tostring(text or "")
  s = string.gsub(s, "\\", "\\\\")
  s = string.gsub(s, '"', '\\"')
  s = string.gsub(s, "\r", "\\r")
  s = string.gsub(s, "\n", "\\n")
  return s
end

local function prepare_entries(vars)
  local collections = vars.collections or {}
  local variables = vars.variables or {}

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
    local col_slug = slugify(col_name)
    local segments = split_segments(var.name)
    local var_slug = table.concat(segments, "-")
    table.insert(entries, {
      id = tostring(var.id or ""),
      name = tostring(var.name or "token"),
      collection_id = tostring(var.collection_id or ""),
      collection_name = tostring(col_name),
      collection_slug = col_slug,
      segments = segments,
      css_name = string.format("--%s-%s", col_slug, var_slug),
      token_key = string.format("%s-%s", col_slug, var_slug),
      value_type = tostring(var.value_type or "STRING"),
    })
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
    cursor[leaf_key] = {
      ["$type"] = map_dtcg_type(entry.value_type),
      ["$value"] = placeholder_dtcg_value(entry.value_type),
      ["$description"] = string.format("id=%s collection=%s", entry.id, entry.collection_name),
    }
  end
  return root
end

local function build_css(file, collections, variables, entries)
  local lines = {
    "/* OpenPencil Design Tokens (CSS custom properties skeleton) */",
    string.format("/* Source: %s | Collections: %d | Variables: %d */", file, #collections, #variables),
    ":root {",
  }

  local current_collection = nil
  for _, entry in ipairs(entries) do
    if entry.collection_name ~= current_collection then
      current_collection = entry.collection_name
      table.insert(lines, string.format("  /* Collection: %s */", current_collection))
    end
    table.insert(
      lines,
      string.format(
        "  %s: %s; /* %s (%s) */",
        entry.css_name,
        placeholder_css_value(entry.value_type),
        entry.value_type,
        entry.id
      )
    )
  end

  table.insert(lines, "}")
  return table.concat(lines, "\n")
end

local function append_tailwind_group(lines, group_name, items)
  table.insert(lines, string.format("      %s: {", group_name))
  for _, entry in ipairs(items) do
    table.insert(
      lines,
      string.format(
        '        "%s": "var(%s)",',
        escape_js_string(entry.token_key),
        escape_js_string(entry.css_name)
      )
    )
  end
  table.insert(lines, "      },")
end

local function build_tailwind(file, collections, variables, entries)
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
    "// OpenPencil Design Tokens (Tailwind theme skeleton)",
    string.format("// Source: %s | Collections: %d | Variables: %d", file, #collections, #variables),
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

  local vars = op.variables(file)
  local collections, variables, entries = prepare_entries(vars)

  local output
  if format == "dtcg" then
    output = build_dtcg(entries)
  elseif format == "css" then
    output = build_css(file, collections, variables, entries)
  else
    output = build_tailwind(file, collections, variables, entries)
  end

  return {
    file = file,
    format = format,
    collection_count = #collections,
    variable_count = #variables,
    output = output,
  }
end

return {
  name = "tokens",
  version = "0.2.0",
  description = "Extract .fig variable collections into DTCG, CSS, or Tailwind token skeletons",
  capabilities = { "doc:read" },
  hooks = {
    exporters = { "dtcg", "css", "tailwind" },
  },
  commands = {
    extract = {
      description = "Extract design tokens from a .fig document in dtcg, css, or tailwind format",
      run = run_extract,
    },
  },
  tools = {
    extract = {
      description = "Extract design token collections and variables as DTCG JSON, CSS custom properties, or Tailwind theme skeleton",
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
        },
      },
      run = run_extract,
    },
  },
}