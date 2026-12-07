local NULL = {}

local function is_blank(text)
  return type(text) ~= "string" or string.match(text, "^%s*$") ~= nil
end

local function skip_ws(src, pos)
  local _, next_pos = string.find(src, "^[ \t\r\n]*", pos)
  return (next_pos or pos - 1) + 1
end

local function decode_unicode_escape(hex4)
  local cp = tonumber(hex4, 16)
  if cp == nil then
    error("invalid unicode escape in JSON")
  end
  return cp
end

local function parse_json_string(src, pos)
  local i = pos + 1
  local out = {}
  local len = #src
  while i <= len do
    local ch = string.sub(src, i, i)
    if ch == '"' then
      return table.concat(out), i + 1
    elseif ch == "\\" then
      i = i + 1
      local esc = string.sub(src, i, i)
      if esc == '"' or esc == "\\" or esc == "/" then
        table.insert(out, esc)
        i = i + 1
      elseif esc == "b" then
        table.insert(out, "\b")
        i = i + 1
      elseif esc == "f" then
        table.insert(out, "\f")
        i = i + 1
      elseif esc == "n" then
        table.insert(out, "\n")
        i = i + 1
      elseif esc == "r" then
        table.insert(out, "\r")
        i = i + 1
      elseif esc == "t" then
        table.insert(out, "\t")
        i = i + 1
      elseif esc == "u" then
        local hex4 = string.sub(src, i + 1, i + 4)
        if not string.match(hex4, "^[%da-fA-F][%da-fA-F][%da-fA-F][%da-fA-F]$") then
          error("invalid \\u escape in JSON")
        end
        local cp = decode_unicode_escape(hex4)
        i = i + 5
        if cp >= 0xD800 and cp <= 0xDBFF and string.sub(src, i, i + 1) == "\\u" then
          local low_hex = string.sub(src, i + 2, i + 5)
          if string.match(low_hex, "^[%da-fA-F][%da-fA-F][%da-fA-F][%da-fA-F]$") then
            local low = decode_unicode_escape(low_hex)
            if low >= 0xDC00 and low <= 0xDFFF then
              cp = 0x10000 + (cp - 0xD800) * 0x400 + (low - 0xDC00)
              i = i + 6
            end
          end
        end
        if cp >= 0xD800 and cp <= 0xDFFF then
          table.insert(out, "\xEF\xBF\xBD")
        else
          table.insert(out, utf8.char(cp))
        end
      else
        error(string.format("invalid JSON escape \\%s", esc))
      end
    else
      local next_special = string.find(src, '["\\]', i)
      if next_special == nil then
        error("unterminated JSON string")
      end
      if next_special > i then
        table.insert(out, string.sub(src, i, next_special - 1))
      end
      i = next_special
    end
  end
  error("unterminated JSON string")
end

local parse_json_value

local function parse_json_array(src, pos, depth)
  local arr = {}
  local i = skip_ws(src, pos + 1)
  if string.sub(src, i, i) == "]" then
    return arr, i + 1
  end
  while i <= #src do
    local val
    val, i = parse_json_value(src, i, depth + 1)
    if val == NULL then
      table.insert(arr, false)
    else
      table.insert(arr, val)
    end
    i = skip_ws(src, i)
    local sep = string.sub(src, i, i)
    if sep == "]" then
      return arr, i + 1
    elseif sep == "," then
      i = skip_ws(src, i + 1)
    else
      error(string.format("expected ',' or ']' in JSON array at byte %d", i))
    end
  end
  error("unterminated JSON array")
end

local function parse_json_object(src, pos, depth)
  local obj = {}
  local i = skip_ws(src, pos + 1)
  if string.sub(src, i, i) == "}" then
    return obj, i + 1
  end
  while i <= #src do
    if string.sub(src, i, i) ~= '"' then
      error(string.format("expected string key in JSON object at byte %d", i))
    end
    local key
    key, i = parse_json_string(src, i)
    i = skip_ws(src, i)
    if string.sub(src, i, i) ~= ":" then
      error(string.format("expected ':' after JSON object key at byte %d", i))
    end
    i = skip_ws(src, i + 1)
    local val
    val, i = parse_json_value(src, i, depth + 1)
    if val ~= NULL then
      obj[key] = val
    end
    i = skip_ws(src, i)
    local sep = string.sub(src, i, i)
    if sep == "}" then
      return obj, i + 1
    elseif sep == "," then
      i = skip_ws(src, i + 1)
    else
      error(string.format("expected ',' or '}' in JSON object at byte %d", i))
    end
  end
  error("unterminated JSON object")
end

parse_json_value = function(src, pos, depth)
  if depth > 128 then
    error("JSON nesting depth exceeds 128")
  end
  local i = skip_ws(src, pos)
  local ch = string.sub(src, i, i)
  if ch == '"' then
    return parse_json_string(src, i)
  elseif ch == "{" then
    return parse_json_object(src, i, depth)
  elseif ch == "[" then
    return parse_json_array(src, i, depth)
  elseif string.sub(src, i, i + 3) == "true" then
    return true, i + 4
  elseif string.sub(src, i, i + 4) == "false" then
    return false, i + 5
  elseif string.sub(src, i, i + 3) == "null" then
    return NULL, i + 4
  else
    local num_str = string.match(src, "^%-?%d+%.?%d*[eE]?[%+%-]?%d*", i)
    if num_str and num_str ~= "" then
      local num = tonumber(num_str)
      if num ~= nil then
        return num, i + #num_str
      end
    end
    error(string.format("unexpected JSON token at byte %d", i))
  end
end

local function parse_json(src)
  if type(src) ~= "string" or is_blank(src) then
    error("empty JSON input")
  end
  local val, next_pos = parse_json_value(src, 1, 0)
  next_pos = skip_ws(src, next_pos)
  if next_pos <= #src then
    error(string.format("trailing data in JSON at byte %d", next_pos))
  end
  if val == NULL then
    return nil
  end
  return val
end

local function extract_themes(themes_tbl)
  local list = {}
  if type(themes_tbl) ~= "table" then
    return list
  end
  for name, modes in pairs(themes_tbl) do
    if type(name) == "string" then
      table.insert(list, {
        name = name,
        modes = type(modes) == "table" and modes or {},
      })
    end
  end
  table.sort(list, function(a, b) return a.name < b.name end)
  return list
end

local function extract_variables(vars_tbl)
  local list = {}
  if type(vars_tbl) ~= "table" then
    return list
  end
  for name, def in pairs(vars_tbl) do
    if type(name) == "string" and type(def) == "table" then
      local values = {}
      if type(def.value) == "table" and #def.value > 0 then
        for _, v in ipairs(def.value) do
          if type(v) == "table" then
            table.insert(values, {
              value = v.value,
              theme = v.theme,
            })
          end
        end
      elseif def.value ~= nil then
        table.insert(values, { value = def.value })
      end
      table.insert(list, {
        name = name,
        type = tostring(def.type or "unknown"),
        values = values,
      })
    end
  end
  table.sort(list, function(a, b) return a.name < b.name end)
  return list
end

local function flatten_nodes(children, depth, flat_nodes, kind_counts, stats)
  if type(children) ~= "table" then
    return
  end
  for _, node in ipairs(children) do
    if type(node) == "table" then
      local ntype = tostring(node.type or "unknown")
      local child_list = type(node.children) == "table" and node.children or {}
      kind_counts[ntype] = (kind_counts[ntype] or 0) + 1
      if ntype == "frame" then
        stats.frame_count = stats.frame_count + 1
      end
      if node.reusable == true then
        stats.reusable_count = stats.reusable_count + 1
      end
      local preview = nil
      if type(node.content) == "string" and node.content ~= "" then
        preview = string.sub(node.content, 1, 80)
      end
      table.insert(flat_nodes, {
        id = tostring(node.id or ""),
        name = tostring(node.name or ""),
        type = ntype,
        depth = depth,
        x = tonumber(node.x),
        y = tonumber(node.y),
        width = tonumber(node.width),
        height = tonumber(node.height),
        reusable = node.reusable == true,
        fill = type(node.fill) == "string" and node.fill or nil,
        font_family = type(node.fontFamily) == "string" and node.fontFamily or nil,
        font_size = tonumber(node.fontSize),
        text_preview = preview,
        child_count = #child_list,
      })
      if #child_list > 0 then
        flatten_nodes(child_list, depth + 1, flat_nodes, kind_counts, stats)
      end
    end
  end
end

local function run_inspect(input)
  local params = input or {}
  local raw = nil
  local source_file = nil

  if type(params.content) == "string" and not is_blank(params.content) then
    raw = params.content
    source_file = type(params.file) == "string" and params.file or "(inline)"
  elseif type(params.file) == "string" and not is_blank(params.file) then
    source_file = params.file
    raw = openpencil.read_text(source_file)
  else
    error("missing required parameter: file or content")
  end

  local doc = parse_json(raw)
  if type(doc) ~= "table" then
    error("expected JSON object at root of .pen document")
  end

  local themes = extract_themes(doc.themes)
  local variables = extract_variables(doc.variables)
  local top_children = type(doc.children) == "table" and doc.children or {}

  local frames = {}
  for _, child in ipairs(top_children) do
    if type(child) == "table" then
      table.insert(frames, {
        id = tostring(child.id or ""),
        name = tostring(child.name or ""),
        type = tostring(child.type or "unknown"),
        reusable = child.reusable == true,
        x = tonumber(child.x),
        y = tonumber(child.y),
        width = tonumber(child.width),
        height = tonumber(child.height),
        child_count = type(child.children) == "table" and #child.children or 0,
      })
    end
  end

  local nodes = {}
  local kind_counts = {}
  local stats = { frame_count = 0, reusable_count = 0 }
  flatten_nodes(top_children, 0, nodes, kind_counts, stats)

  return {
    file = source_file,
    format = "pen",
    version = doc.version ~= nil and tostring(doc.version) or nil,
    theme_count = #themes,
    variable_count = #variables,
    frame_count = stats.frame_count,
    reusable_count = stats.reusable_count,
    node_count = #nodes,
    kind_counts = kind_counts,
    themes = themes,
    variables = variables,
    frames = frames,
    nodes = nodes,
  }
end

return {
  name = "pen",
  version = "0.1.0",
  description = "Inspect .pen JSON design documents for themes, variables, frames, and node trees",
  capabilities = { "doc:read" },
  commands = {
    inspect = {
      description = "Parse and summarize a .pen JSON file or inline content",
      run = run_inspect,
    },
  },
  tools = {
    inspect = {
      description = "Inspect a .pen JSON document (via file path or inline content) to extract themes, variables, frames, and nodes",
      input_schema = {
        type = "object",
        properties = {
          file = {
            type = "string",
            description = "Path to a .pen file within workspace root",
          },
          content = {
            type = "string",
            description = "Optional inline .pen JSON content (used instead of reading file)",
          },
        },
      },
      run = run_inspect,
    },
  },
}