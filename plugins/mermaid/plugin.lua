local VALID_DIRECTIONS = {
  TD = true,
  TB = true,
  LR = true,
  RL = true,
  BT = true,
}

local function is_blank(text)
  return type(text) ~= "string" or string.match(text, "^%s*$") ~= nil
end

local function trim(text)
  if type(text) ~= "string" then
    return ""
  end
  local s = string.gsub(text, "^%s+", "")
  s = string.gsub(s, "%s+$", "")
  return s
end

local function parse_non_negative_int(value, field_name)
  local num = tonumber(value)
  if num == nil or num < 0 or math.floor(num) ~= num then
    error(string.format("%s must be a non-negative integer", field_name))
  end
  return num
end

local function strip_quotes(text)
  local s = trim(text)
  if #s >= 2 then
    local first = string.sub(s, 1, 1)
    local last = string.sub(s, -1, -1)
    if (first == '"' and last == '"') or (first == "'" and last == "'") then
      return string.sub(s, 2, -2)
    end
  end
  return s
end

local SHAPE_PATTERNS = {
  { pat = "^([%w_%-%.]+)%[%[(.-)%]%]$", shape = "subroutine" },
  { pat = "^([%w_%-%.]+)%(%((.-)%)%)$", shape = "circle" },
  { pat = "^([%w_%-%.]+)%(%[(.-)%]%)$", shape = "stadium" },
  { pat = "^([%w_%-%.]+)%[%((.-)%)%]$", shape = "cylinder" },
  { pat = "^([%w_%-%.]+)%{%{(.-)%}%}$", shape = "hexagon" },
  { pat = "^([%w_%-%.]+)%[(.-)%]$", shape = "rect" },
  { pat = "^([%w_%-%.]+)%((.-)%)$", shape = "round" },
  { pat = "^([%w_%-%.]+)%{(.-)%}$", shape = "diamond" },
  { pat = "^([%w_%-%.]+)>(.-)%]$", shape = "asymmetric" },
}

local function parse_node_expr(raw_expr)
  local s = trim(raw_expr)
  s = string.gsub(s, ":::[%w_%-]+$", "")
  s = trim(s)
  if s == "" then
    return nil
  end
  if s == "[*]" then
    return { id = "[*]", label = "[*]", shape = "state_terminal" }
  end
  for _, entry in ipairs(SHAPE_PATTERNS) do
    local id, label = string.match(s, entry.pat)
    if id ~= nil then
      return {
        id = id,
        label = strip_quotes(label),
        shape = entry.shape,
      }
    end
  end
  local bare_id = string.match(s, "^([%w_%-%.]+)$")
  if bare_id ~= nil then
    return { id = bare_id, label = bare_id, shape = "default" }
  end
  return nil
end

local function ensure_node(node_map, node_list, parsed, current_subgraph)
  if parsed == nil or parsed.id == "" then
    return nil
  end
  local existing = node_map[parsed.id]
  if existing == nil then
    existing = {
      id = parsed.id,
      label = parsed.label ~= "" and parsed.label or parsed.id,
      shape = parsed.shape or "default",
      subgraph = current_subgraph,
    }
    node_map[parsed.id] = existing
    table.insert(node_list, existing)
  else
    if parsed.shape ~= nil and parsed.shape ~= "default" and existing.shape == "default" then
      existing.shape = parsed.shape
    end
    if parsed.label ~= nil and parsed.label ~= "" and existing.label == existing.id then
      existing.label = parsed.label
    end
    if existing.subgraph == nil and current_subgraph ~= nil then
      existing.subgraph = current_subgraph
    end
  end
  return existing
end

local function split_ampersand_nodes(expr)
  local results = {}
  local pos = 1
  local depth = 0
  local in_quote = nil
  for i = 1, #expr do
    local ch = string.sub(expr, i, i)
    if in_quote ~= nil then
      if ch == in_quote then
        in_quote = nil
      end
    elseif ch == '"' or ch == "'" then
      in_quote = ch
    elseif ch == "[" or ch == "(" or ch == "{" then
      depth = depth + 1
    elseif ch == "]" or ch == ")" or ch == "}" then
      if depth > 0 then depth = depth - 1 end
    elseif ch == "&" and depth == 0 then
      table.insert(results, trim(string.sub(expr, pos, i - 1)))
      pos = i + 1
    end
  end
  table.insert(results, trim(string.sub(expr, pos)))
  return results
end

local function find_first_edge(line)
  local best = nil
  local arrow_tokens = {
    "-.->", "-.-", "==>", "===", "<-->", "-->", "---", "--o", "--x", "->>", "-->>", "->",
  }

  local lhs_labeled, lbl_text, rhs_labeled = string.match(line, "^(.-)%s+%-%-%s+([^%-].-)%s+%-%->%s+(.+)$")
  if lhs_labeled ~= nil then
    return lhs_labeled, "-->", strip_quotes(lbl_text), rhs_labeled
  end
  lhs_labeled, lbl_text, rhs_labeled = string.match(line, "^(.-)%s+%.%-%s+(.-)%s+%.%->%s+(.+)$")
  if lhs_labeled ~= nil then
    return lhs_labeled, "-.->", strip_quotes(lbl_text), rhs_labeled
  end
  lhs_labeled, lbl_text, rhs_labeled = string.match(line, "^(.-)%s+==%s+(.-)%s+==>%s+(.+)$")
  if lhs_labeled ~= nil then
    return lhs_labeled, "==>", strip_quotes(lbl_text), rhs_labeled
  end

  local pos = 1
  local depth = 0
  local in_quote = nil
  local len = #line
  while pos <= len do
    local ch = string.sub(line, pos, pos)
    if in_quote ~= nil then
      if ch == in_quote then in_quote = nil end
      pos = pos + 1
    elseif ch == '"' or ch == "'" then
      in_quote = ch
      pos = pos + 1
    elseif ch == "[" or ch == "(" or ch == "{" then
      depth = depth + 1
      pos = pos + 1
    elseif ch == "]" or ch == ")" or ch == "}" then
      if depth > 0 then depth = depth - 1 end
      pos = pos + 1
    else
      local matched_tok = nil
      if depth == 0 then
        for _, tok in ipairs(arrow_tokens) do
          if string.sub(line, pos, pos + #tok - 1) == tok then
            matched_tok = tok
            break
          end
        end
      end
      if matched_tok ~= nil then
        local lhs = trim(string.sub(line, 1, pos - 1))
        local rest = trim(string.sub(line, pos + #matched_tok))
        local pipe_label, after_pipe = string.match(rest, "^|([^|]+)|%s*(.+)$")
        if pipe_label ~= nil then
          best = { lhs = lhs, arrow = matched_tok, label = strip_quotes(pipe_label), rhs = trim(after_pipe) }
        else
          best = { lhs = lhs, arrow = matched_tok, label = nil, rhs = rest }
        end
        break
      end
      pos = pos + 1
    end
  end

  if best ~= nil then
    return best.lhs, best.arrow, best.label, best.rhs
  end
  return nil
end

local function parse_mermaid(raw)
  local lines = {}
  for line in string.gmatch(raw .. "\n", "([^\r\n]*)\r?\n") do
    table.insert(lines, line)
  end

  local diagram_type = nil
  local direction = nil
  local subgraphs = {}
  local subgraph_stack = {}
  local node_map = {}
  local nodes = {}
  local edges = {}
  local in_frontmatter = false

  for idx, raw_line in ipairs(lines) do
    local line = trim(raw_line)
    if idx == 1 and line == "---" then
      in_frontmatter = true
    elseif in_frontmatter then
      if line == "---" then
        in_frontmatter = false
      end
    elseif line == "" or string.sub(line, 1, 2) == "%%" then
      -- Ignore blank lines and Mermaid comments/directives.
    elseif diagram_type == nil then
      local dt, dir = string.match(line, "^(flowchart)%s+([%a]+)$")
      if dt == nil then
        dt, dir = string.match(line, "^(graph)%s+([%a]+)$")
      end
      if dt ~= nil then
        diagram_type = dt
        direction = string.upper(dir)
      else
        local first_word = string.match(line, "^([%w_%-]+)")
        diagram_type = first_word or "unknown"
      end
    else
      local current_sg = #subgraph_stack > 0 and subgraph_stack[#subgraph_stack].id or nil
      local dir_override = string.match(line, "^direction%s+([%a]+)$")
      if dir_override ~= nil and current_sg == nil then
        direction = string.upper(dir_override)
      elseif line == "end" then
        if #subgraph_stack > 0 then
          table.remove(subgraph_stack)
        end
      elseif string.match(line, "^subgraph%s+") then
        local sg_rest = trim(string.sub(line, 10))
        local sg_id, sg_title = string.match(sg_rest, "^([%w_%-]+)%s*%[(.-)%]$")
        if sg_id == nil then
          sg_id = sg_rest
          sg_title = sg_rest
        end
        local sg_entry = { id = sg_id, title = strip_quotes(sg_title), node_ids = {} }
        table.insert(subgraphs, sg_entry)
        table.insert(subgraph_stack, sg_entry)
      elseif string.match(line, "^classDef%s+")
        or string.match(line, "^class%s+")
        or string.match(line, "^style%s+")
        or string.match(line, "^linkStyle%s+")
        or string.match(line, "^click%s+")
      then
        -- Skip styling directives.
      elseif diagram_type == "sequenceDiagram" and (string.match(line, "^participant%s+") or string.match(line, "^actor%s+")) then
        local pid, p_alias = string.match(line, "^%a+%s+([%w_%-]+)%s+as%s+(.+)$")
        if pid == nil then
          pid = string.match(line, "^%a+%s+([%w_%-]+)$")
          p_alias = pid
        end
        if pid ~= nil then
          ensure_node(node_map, nodes, { id = pid, label = strip_quotes(p_alias or pid), shape = "participant" }, current_sg)
        end
      else
        local clean_stmt = string.gsub(line, ";$", "")
        if diagram_type == "sequenceDiagram" then
          local s_lhs, s_arrow, s_rhs, s_msg = nil, nil, nil, nil
          for _, entry in ipairs({
            { tok = "-->>", pat = "%-%->>" },
            { tok = "->>", pat = "%->>" },
            { tok = "-.->", pat = "%-%.%->" },
            { tok = "-->", pat = "%-%->" },
            { tok = "->", pat = "%->" },
            { tok = "-x", pat = "%-x" },
          }) do
            local l, r, m = string.match(clean_stmt, "^([%w_%-]+)%s*" .. entry.pat .. "%s*([%w_%-]+)%s*:%s*(.*)$")
            if l ~= nil then
              s_lhs, s_arrow, s_rhs, s_msg = l, entry.tok, r, m
              break
            end
          end
          if s_lhs ~= nil then
            ensure_node(node_map, nodes, { id = s_lhs, label = s_lhs, shape = "participant" }, current_sg)
            ensure_node(node_map, nodes, { id = s_rhs, label = s_rhs, shape = "participant" }, current_sg)
            table.insert(edges, {
              from = s_lhs,
              to = s_rhs,
              arrow = s_arrow,
              label = trim(s_msg),
              subgraph = current_sg,
            })
          end
        else
          local state_lhs, state_rhs, state_lbl = string.match(clean_stmt, "^(.-)%s*%-%->%s*(.-)%s*:%s*(.+)$")
          local remaining = clean_stmt
          local forced_label = nil
          if state_lhs ~= nil and (diagram_type == "stateDiagram" or diagram_type == "stateDiagram-v2") then
            remaining = state_lhs .. " --> " .. state_rhs
            forced_label = trim(state_lbl)
          end

          local lhs, arrow, elabel, rhs = find_first_edge(remaining)
          if lhs ~= nil then
            local chain_lhs = lhs
            local cur_arrow = arrow
            local cur_label = forced_label or elabel
            local cur_rhs = rhs
            while chain_lhs ~= nil do
              local next_lhs, next_arrow, next_label, next_rhs = find_first_edge(cur_rhs)
              local target_expr = next_lhs ~= nil and next_lhs or cur_rhs

              local left_parts = split_ampersand_nodes(chain_lhs)
              local right_parts = split_ampersand_nodes(target_expr)
              for _, lp in ipairs(left_parts) do
                local ln = ensure_node(node_map, nodes, parse_node_expr(lp), current_sg)
                if ln ~= nil and #subgraph_stack > 0 then
                  table.insert(subgraph_stack[#subgraph_stack].node_ids, ln.id)
                end
                for _, rp in ipairs(right_parts) do
                  local rn = ensure_node(node_map, nodes, parse_node_expr(rp), current_sg)
                  if rn ~= nil and #subgraph_stack > 0 then
                    table.insert(subgraph_stack[#subgraph_stack].node_ids, rn.id)
                  end
                  if ln ~= nil and rn ~= nil then
                    table.insert(edges, {
                      from = ln.id,
                      to = rn.id,
                      arrow = cur_arrow,
                      label = cur_label,
                      subgraph = current_sg,
                    })
                  end
                end
              end

              if next_lhs == nil then
                break
              end
              chain_lhs = next_lhs
              cur_arrow = next_arrow
              cur_label = next_label
              cur_rhs = next_rhs
            end
          else
            local single = parse_node_expr(clean_stmt)
            if single ~= nil then
              local n = ensure_node(node_map, nodes, single, current_sg)
              if n ~= nil and #subgraph_stack > 0 then
                table.insert(subgraph_stack[#subgraph_stack].node_ids, n.id)
              end
            end
          end
        end
      end
    end
  end

  return {
    diagram_type = diagram_type or "unknown",
    direction = direction,
    subgraph_count = #subgraphs,
    node_count = #nodes,
    edge_count = #edges,
    subgraphs = subgraphs,
    nodes = nodes,
    edges = edges,
  }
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

  local parsed = parse_mermaid(raw)
  parsed.file = source_file
  parsed.format = "mermaid"
  return parsed
end

local function sanitize_mermaid_id(raw_id, idx, used_ids)
  local base = string.gsub(tostring(raw_id or ""), "[^%w_%-]", "_")
  base = string.gsub(base, "^_+", "")
  if base == "" or not string.match(base, "^[A-Za-z]") then
    base = "n_" .. (base ~= "" and base or tostring(idx))
  end
  local candidate = base
  local suffix = 1
  while used_ids[candidate] do
    suffix = suffix + 1
    candidate = string.format("%s_%d", base, suffix)
  end
  used_ids[candidate] = true
  return candidate
end

local function escape_mermaid_label(text)
  local s = tostring(text or "")
  s = string.gsub(s, "[\r\n]+", " ")
  s = string.gsub(s, '"', "'")
  s = string.gsub(s, "%[", "(")
  s = string.gsub(s, "%]", ")")
  s = string.gsub(s, "{", "(")
  s = string.gsub(s, "}", ")")
  return trim(s)
end

local function format_mermaid_node(mid, kind, label)
  local safe_label = escape_mermaid_label(string.format("%s: %s", kind, label ~= "" and label or "(unnamed)"))
  if kind == "ELLIPSE" then
    return string.format('%s(("%s"))', mid, safe_label)
  elseif kind == "COMPONENT" or kind == "SYMBOL" or kind == "INSTANCE" or kind == "STATE_GROUP" then
    return string.format('%s{{"%s"}}', mid, safe_label)
  elseif kind == "FRAME" or kind == "SECTION" or kind == "CANVAS" then
    return string.format('%s(["%s"])', mid, safe_label)
  end
  return string.format('%s["%s"]', mid, safe_label)
end

local function run_export(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end
  local page = params.page ~= nil and parse_non_negative_int(params.page, "page") or 0
  local direction = string.upper(tostring(params.direction or "TD"))
  if not VALID_DIRECTIONS[direction] then
    error(string.format("unsupported mermaid direction: %s (expected TD, TB, LR, RL, or BT)", direction))
  end

  openpencil.info(file)
  local tree = openpencil.tree(file, page, nil)
  local page_index = tree.page_index or page
  local page_name = (type(tree.page_name) == "string" and tree.page_name ~= "")
    and tree.page_name
    or ("Page " .. tostring(page_index))
  local nodes = tree.nodes or {}

  local lines = {
    string.format("flowchart %s", direction),
  }
  local stack = {}
  local used_ids = {}
  local edge_count = 0

  for idx, node in ipairs(nodes) do
    local depth = node.depth or 0
    local kind = string.upper(tostring(node.kind or "LAYER"))
    local mid = sanitize_mermaid_id(node.id, idx, used_ids)
    while #stack > 0 and stack[#stack].depth >= depth do
      table.remove(stack)
    end

    table.insert(lines, "  " .. format_mermaid_node(mid, kind, node.name or ""))
    if #stack > 0 then
      table.insert(lines, string.format("  %s --> %s", stack[#stack].mid, mid))
      edge_count = edge_count + 1
    end
    table.insert(stack, { depth = depth, mid = mid })
  end

  return {
    file = file,
    page_index = page_index,
    page_name = page_name,
    format = "mermaid",
    diagram_type = "flowchart",
    direction = direction,
    node_count = #nodes,
    edge_count = edge_count,
    output = table.concat(lines, "\n"),
  }
end

return {
  name = "mermaid",
  version = "0.2.0",
  description = "Inspect .mmd/.mermaid diagrams and export .fig page hierarchies to Mermaid flowchart syntax",
  capabilities = { "doc:read" },
  hooks = {
    exporters = { "mermaid" },
  },
  commands = {
    inspect = {
      description = "Parse and summarize a .mmd/.mermaid file or inline content",
      run = run_inspect,
    },
    export = {
      description = "Export a .fig page hierarchy into Mermaid flowchart TD syntax",
      run = run_export,
    },
  },
  tools = {
    inspect = {
      description = "Inspect a Mermaid diagram (via file path or inline content) to extract direction, subgraphs, nodes, and edges",
      input_schema = {
        type = "object",
        properties = {
          file = {
            type = "string",
            description = "Path to a .mmd or .mermaid file within workspace root",
          },
          content = {
            type = "string",
            description = "Optional inline Mermaid text (used instead of reading file)",
          },
        },
      },
      run = run_inspect,
    },
    export = {
      description = "Export a .fig document page hierarchy to Mermaid flowchart syntax",
      input_schema = {
        type = "object",
        required = { "file" },
        properties = {
          file = {
            type = "string",
            description = "Path to the .fig document within workspace root",
          },
          page = {
            type = "integer",
            minimum = 0,
            default = 0,
            description = "0-based page index (default 0)",
          },
          direction = {
            type = "string",
            enum = { "TD", "TB", "LR", "RL", "BT" },
            default = "TD",
            description = "Flowchart direction (default TD)",
          },
        },
      },
      run = run_export,
    },
  },
}
