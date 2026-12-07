local function is_blank(text)
  return type(text) ~= "string" or string.match(text, "^%s*$") ~= nil
end

local function decode_xml_entities(text)
  if type(text) ~= "string" then
    return ""
  end
  local s = string.gsub(text, "&#x([%da-fA-F]+);", function(hex)
    local cp = tonumber(hex, 16)
    if cp and cp > 0 and cp <= 0x10FFFF then
      return utf8.char(cp)
    end
    return ""
  end)
  s = string.gsub(s, "&#(%d+);", function(dec)
    local cp = tonumber(dec, 10)
    if cp and cp > 0 and cp <= 0x10FFFF then
      return utf8.char(cp)
    end
    return ""
  end)
  s = string.gsub(s, "&quot;", '"')
  s = string.gsub(s, "&apos;", "'")
  s = string.gsub(s, "&lt;", "<")
  s = string.gsub(s, "&gt;", ">")
  s = string.gsub(s, "&amp;", "&")
  return s
end

local function clean_label(raw_value)
  local decoded = decode_xml_entities(raw_value)
  local plain = string.gsub(decoded, "<br%s*/?>", " ")
  plain = string.gsub(plain, "<[^>]+>", "")
  plain = string.gsub(plain, "%s+", " ")
  plain = string.gsub(plain, "^%s+", "")
  plain = string.gsub(plain, "%s+$", "")
  return plain
end

local function parse_attrs(attr_str)
  local attrs = {}
  if type(attr_str) ~= "string" then
    return attrs
  end
  for name, quote, val in string.gmatch(attr_str, "([%a_:][%w_:%.-]*)%s*=%s*([\"'])(.-)%2") do
    attrs[name] = decode_xml_entities(val)
  end
  return attrs
end

local function find_open_tag(xml, pos, tag_name)
  local s, e = string.find(xml, "<" .. tag_name .. "(%f[%s/>])", pos)
  if s == nil then
    return nil
  end
  local i = e + 1
  local len = #xml
  local in_quote = nil
  while i <= len do
    local ch = string.sub(xml, i, i)
    if in_quote ~= nil then
      if ch == in_quote then
        in_quote = nil
      end
      i = i + 1
    elseif ch == '"' or ch == "'" then
      in_quote = ch
      i = i + 1
    elseif ch == ">" then
      local self_close = string.sub(xml, i - 1, i - 1) == "/"
      local attr_end = self_close and (i - 2) or (i - 1)
      local attr_str = attr_end >= (e + 1) and string.sub(xml, e + 1, attr_end) or ""
      return s, i, attr_str, self_close
    else
      i = i + 1
    end
  end
  return nil
end

local function parse_geometry(inner_xml)
  if type(inner_xml) ~= "string" or inner_xml == "" then
    return nil
  end
  local gs, _, geom_attrs_str = find_open_tag(inner_xml, 1, "mxGeometry")
  if gs == nil then
    return nil
  end
  local ga = parse_attrs(geom_attrs_str)
  if ga.x == nil and ga.y == nil and ga.width == nil and ga.height == nil then
    return nil
  end
  return {
    x = tonumber(ga.x) or 0,
    y = tonumber(ga.y) or 0,
    width = tonumber(ga.width) or 0,
    height = tonumber(ga.height) or 0,
  }
end

local function record_cell(attrs, inner_xml, diagram_id, layers, vertices, edges)
  local cell_id = tostring(attrs.id or "")
  local label = clean_label(attrs.label or attrs.value or "")
  local parent = attrs.parent
  local style = attrs.style
  local is_vertex = attrs.vertex == "1"
  local is_edge = attrs.edge == "1"

  if is_vertex then
    table.insert(vertices, {
      diagram_id = diagram_id,
      id = cell_id,
      label = label,
      parent = parent,
      style = style,
      geometry = parse_geometry(inner_xml),
    })
  elseif is_edge then
    table.insert(edges, {
      diagram_id = diagram_id,
      id = cell_id,
      label = label,
      source = attrs.source,
      target = attrs.target,
      parent = parent,
      style = style,
    })
  elseif cell_id ~= "" then
    table.insert(layers, {
      diagram_id = diagram_id,
      id = cell_id,
      label = label,
      parent = parent,
    })
  end
end

local function scan_cells(xml_body, diagram_id, layers, vertices, edges)
  local pos = 1
  local len = #xml_body
  while pos <= len do
    local uo_s, uo_e, uo_attr, uo_sc = find_open_tag(xml_body, pos, "UserObject")
    local ob_s, ob_e, ob_attr, ob_sc = find_open_tag(xml_body, pos, "object")
    local next_obj_s, next_obj_e, obj_tag, obj_attr_str, obj_sc = uo_s, uo_e, "UserObject", uo_attr, uo_sc
    if ob_s ~= nil and (next_obj_s == nil or ob_s < next_obj_s) then
      next_obj_s, next_obj_e, obj_tag, obj_attr_str, obj_sc = ob_s, ob_e, "object", ob_attr, ob_sc
    end

    local next_cell_s, next_cell_e, cell_attr_str, self_close = find_open_tag(xml_body, pos, "mxCell")
    if next_cell_s == nil and next_obj_s == nil then
      break
    end

    if next_obj_s ~= nil and (next_cell_s == nil or next_obj_s < next_cell_s) then
      if obj_sc then
        pos = next_obj_e + 1
      else
        local close_pat = "</" .. obj_tag .. ">"
        local close_s, close_e = string.find(xml_body, close_pat, next_obj_e + 1, true)
        if close_s == nil then
          pos = next_obj_e + 1
        else
          local obj_attrs = parse_attrs(obj_attr_str)
          local block = string.sub(xml_body, next_obj_e + 1, close_s - 1)
          local cs, _, c_attrs_str, c_sc = find_open_tag(block, 1, "mxCell")
          if cs ~= nil then
            local c_attrs = parse_attrs(c_attrs_str)
            for k, v in pairs(obj_attrs) do
              if c_attrs[k] == nil then
                c_attrs[k] = v
              end
            end
            local inner = c_sc and "" or block
            record_cell(c_attrs, inner, diagram_id, layers, vertices, edges)
          end
          pos = close_e + 1
        end
      end
    else
      local cell_attrs = parse_attrs(cell_attr_str)
      local inner = ""
      if self_close then
        pos = next_cell_e + 1
      else
        local close_s, close_e = string.find(xml_body, "</mxCell>", next_cell_e + 1, true)
        if close_s ~= nil then
          inner = string.sub(xml_body, next_cell_e + 1, close_s - 1)
          pos = close_e + 1
        else
          pos = next_cell_e + 1
        end
      end
      record_cell(cell_attrs, inner, diagram_id, layers, vertices, edges)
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

  if string.find(raw, "<mxfile", 1, true) == nil
    and string.find(raw, "<diagram", 1, true) == nil
    and string.find(raw, "<mxGraphModel", 1, true) == nil
    and string.find(raw, "<mxCell", 1, true) == nil
  then
    error("input does not appear to be a valid .drawio/.dio XML document")
  end

  local diagrams = {}
  local layers = {}
  local vertices = {}
  local edges = {}

  local pos = 1
  local idx = 0
  while true do
    local ds, de, d_attrs_str, d_sc = find_open_tag(raw, pos, "diagram")
    if ds == nil then
      break
    end
    local body = ""
    if d_sc then
      pos = de + 1
    else
      local close_s, close_e = string.find(raw, "</diagram>", de + 1, true)
      body = close_s ~= nil and string.sub(raw, de + 1, close_s - 1) or string.sub(raw, de + 1)
      pos = close_e ~= nil and (close_e + 1) or (#raw + 1)
    end

    idx = idx + 1
    local d_attrs = parse_attrs(d_attrs_str)
    local diag_id = d_attrs.id or string.format("diagram-%d", idx)
    local diag_name = d_attrs.name or string.format("Page-%d", idx)
    local compressed = string.find(body, "<mxGraphModel", 1, true) == nil
      and string.find(body, "<mxCell", 1, true) == nil
      and not is_blank(body)

    local v_before = #vertices
    local e_before = #edges
    if not compressed then
      scan_cells(body, diag_id, layers, vertices, edges)
    end
    table.insert(diagrams, {
      id = diag_id,
      name = diag_name,
      compressed = compressed,
      vertex_count = #vertices - v_before,
      edge_count = #edges - e_before,
    })
  end

  if #diagrams == 0 then
    scan_cells(raw, "diagram-1", layers, vertices, edges)
    table.insert(diagrams, {
      id = "diagram-1",
      name = "Page-1",
      compressed = false,
      vertex_count = #vertices,
      edge_count = #edges,
    })
  end

  return {
    file = source_file,
    format = "drawio",
    diagram_count = #diagrams,
    layer_count = #layers,
    vertex_count = #vertices,
    edge_count = #edges,
    diagrams = diagrams,
    layers = layers,
    vertices = vertices,
    edges = edges,
  }
end

return {
  name = "drawio",
  version = "0.1.0",
  description = "Inspect .drawio/.dio XML documents for diagrams, mxCell vertices, geometry, and edges",
  capabilities = { "doc:read" },
  commands = {
    inspect = {
      description = "Parse and summarize a .drawio/.dio XML file or inline content",
      run = run_inspect,
    },
  },
  tools = {
    inspect = {
      description = "Inspect a .drawio/.dio XML document (via file path or inline content) to extract diagrams, vertices, and edges",
      input_schema = {
        type = "object",
        properties = {
          file = {
            type = "string",
            description = "Path to a .drawio or .dio file within workspace root",
          },
          content = {
            type = "string",
            description = "Optional inline .drawio XML content (used instead of reading file)",
          },
        },
      },
      run = run_inspect,
    },
  },
}