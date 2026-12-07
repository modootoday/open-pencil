local function is_blank(text)
  return type(text) ~= "string" or string.match(text, "^%s*$") ~= nil
end

local function is_finite(num)
  return type(num) == "number" and num == num and num ~= math.huge and num ~= -math.huge
end

local function parse_non_negative_int(value, field_name)
  local num = tonumber(value)
  if num == nil or num < 0 or math.floor(num) ~= num then
    error(string.format("%s must be a non-negative integer", field_name))
  end
  return num
end

local function clamp01(value)
  local num = tonumber(value) or 0
  if not is_finite(num) or num < 0 then return 0 end
  if num > 1 then return 1 end
  return num
end

local function to_byte(channel)
  return math.floor(clamp01(channel) * 255 + 0.5)
end

local function color_to_hex6(color)
  return string.format("#%02x%02x%02x", to_byte(color.r), to_byte(color.g), to_byte(color.b))
end

local function strip_xml_ctrl(text)
  return string.gsub(tostring(text or ""), "[%z\1-\8\11\12\14-\31]", "")
end

local function escape_xml_attr(text)
  local s = strip_xml_ctrl(text)
  s = string.gsub(s, "&", "&amp;")
  s = string.gsub(s, '"', "&quot;")
  s = string.gsub(s, "'", "&apos;")
  s = string.gsub(s, "<", "&lt;")
  s = string.gsub(s, ">", "&gt;")
  return s
end

local function fmt_num(num)
  local n = tonumber(num) or 0
  if not is_finite(n) then return "0" end
  if math.floor(n) == n and math.abs(n) < 1e12 then return string.format("%d", n) end
  local s = string.gsub(string.format("%.2f", n), "0+$", "")
  s = string.gsub(s, "%.$", "")
  return s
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

local function unwrap_details(res)
  if type(res) ~= "table" then return {} end
  if type(res.nodes) == "table" then return res.nodes end
  return res
end

local function first_visible_solid(paints)
  if type(paints) ~= "table" then return nil end
  for _, p in ipairs(paints) do
    if type(p) == "table" and p.visible ~= false and type(p.color) == "table" then
      local alpha = clamp01(p.opacity ~= nil and p.opacity or 1) * clamp01(p.color.a ~= nil and p.color.a or 1)
      if alpha > 0 then return p.color end
    end
  end
  return nil
end

local function build_mx_style(kind, detail)
  local parts = {}
  if kind == "ELLIPSE" then
    table.insert(parts, "ellipse")
    table.insert(parts, "whiteSpace=wrap")
    table.insert(parts, "html=1")
  elseif kind == "TEXT" then
    table.insert(parts, "text")
    table.insert(parts, "html=1")
    table.insert(parts, "align=left")
    table.insert(parts, "verticalAlign=top")
    table.insert(parts, "whiteSpace=wrap")
  elseif kind == "SECTION" then
    table.insert(parts, "swimlane")
    table.insert(parts, "html=1")
    table.insert(parts, "startSize=30")
  elseif kind == "GROUP" then
    table.insert(parts, "group")
  elseif kind == "FRAME" or kind == "COMPONENT" or kind == "SYMBOL" or kind == "STATE_GROUP" or kind == "INSTANCE" then
    table.insert(parts, "rounded=1")
    table.insert(parts, "whiteSpace=wrap")
    table.insert(parts, "html=1")
    table.insert(parts, "container=1")
  else
    local rounded = (detail and is_finite(detail.corner_radius) and detail.corner_radius > 0) and "1" or "0"
    table.insert(parts, "rounded=" .. rounded)
    table.insert(parts, "whiteSpace=wrap")
    table.insert(parts, "html=1")
  end

  if detail ~= nil then
    local fill_col = first_visible_solid(detail.fills)
    local stroke_col = first_visible_solid(detail.strokes)
    if kind == "TEXT" then
      table.insert(parts, "fillColor=none")
      table.insert(parts, "strokeColor=none")
      if fill_col ~= nil then
        table.insert(parts, "fontColor=" .. color_to_hex6(fill_col))
      end
      if type(detail.text) == "table" and is_finite(detail.text.font_size) then
        table.insert(parts, "fontSize=" .. fmt_num(detail.text.font_size))
      end
    elseif kind ~= "GROUP" then
      table.insert(parts, "fillColor=" .. (fill_col ~= nil and color_to_hex6(fill_col) or "none"))
      table.insert(parts, "strokeColor=" .. (stroke_col ~= nil and color_to_hex6(stroke_col) or "none"))
    end
    if detail.opacity ~= nil and detail.opacity < 1 then
      table.insert(parts, string.format("opacity=%d", math.floor(clamp01(detail.opacity) * 100 + 0.5)))
    end
  end

  return table.concat(parts, ";") .. ";"
end

local function run_export(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then
    error("missing required parameter: file")
  end
  local page = params.page ~= nil and parse_non_negative_int(params.page, "page") or 0

  openpencil.info(file)
  local tree = openpencil.tree(file, page, nil)
  local details = unwrap_details(openpencil.page_details(file, page, nil))
  local detail_by_id = {}
  for _, d in ipairs(details) do
    if type(d) == "table" and type(d.id) == "string" then
      detail_by_id[d.id] = d
    end
  end

  local page_index = tree.page_index or page
  local page_name = (type(tree.page_name) == "string" and tree.page_name ~= "")
    and tree.page_name
    or ("Page-" .. tostring(page_index + 1))
  local nodes = tree.nodes or {}

  local lines = {
    '<mxfile host="openpencil" agent="openpencil-lua/drawio" version="0.2.0">',
    string.format('  <diagram id="page-%d" name="%s">', page_index, escape_xml_attr(page_name)),
    '    <mxGraphModel dx="1422" dy="794" grid="1" gridSize="10" guides="1" tooltips="1" connect="1" arrows="1" fold="1" page="1" pageScale="1" pageWidth="850" pageHeight="1100">',
    '      <root>',
    '        <mxCell id="0" />',
    '        <mxCell id="1" parent="0" />',
  }

  local stack = {}
  local vertex_count = 0
  local used_ids = { ["0"] = true, ["1"] = true }

  for idx, node in ipairs(nodes) do
    local depth = node.depth or 0
    local kind = string.upper(tostring(node.kind or "LAYER"))
    local raw_id = tostring(node.id or ("node-" .. tostring(idx)))
    while #stack > 0 and stack[#stack].depth >= depth do
      table.remove(stack)
    end

    if kind == "CANVAS" or depth == 0 then
      table.insert(stack, { depth = depth, mx_id = "1" })
    else
      local mx_id = raw_id
      if used_ids[mx_id] then
        mx_id = string.format("%s-%d", raw_id, idx)
      end
      used_ids[mx_id] = true

      local parent_mx_id = #stack > 0 and stack[#stack].mx_id or "1"
      local detail = detail_by_id[raw_id]
      local label = (kind == "TEXT" and detail and type(detail.text) == "table" and type(detail.text.characters) == "string" and detail.text.characters ~= "")
        and detail.text.characters
        or (node.name or "")
      local style_str = build_mx_style(kind, detail)
      local visible_attr = (detail and detail.visible == false) and ' visible="0"' or ""

      local gx, gy, gw, gh = 0, (idx - 1) * 40, 120, 40
      if detail and type(detail.bounds) == "table" then
        gx = tonumber(detail.bounds.x) or 0
        gy = tonumber(detail.bounds.y) or 0
        gw = math.max(1, tonumber(detail.bounds.width) or 1)
        gh = math.max(1, tonumber(detail.bounds.height) or 1)
      end

      table.insert(lines, string.format(
        '        <mxCell id="%s" value="%s" style="%s" vertex="1" parent="%s"%s>',
        escape_xml_attr(mx_id),
        escape_xml_attr(label),
        escape_xml_attr(style_str),
        escape_xml_attr(parent_mx_id),
        visible_attr
      ))
      table.insert(lines, string.format(
        '          <mxGeometry x="%s" y="%s" width="%s" height="%s" as="geometry" />',
        fmt_num(gx),
        fmt_num(gy),
        fmt_num(gw),
        fmt_num(gh)
      ))
      table.insert(lines, '        </mxCell>')

      vertex_count = vertex_count + 1
      table.insert(stack, { depth = depth, mx_id = mx_id })
    end
  end

  table.insert(lines, '      </root>')
  table.insert(lines, '    </mxGraphModel>')
  table.insert(lines, '  </diagram>')
  table.insert(lines, '</mxfile>')

  return {
    file = file,
    page_index = page_index,
    page_name = page_name,
    format = "drawio",
    node_count = #nodes,
    vertex_count = vertex_count,
    output = table.concat(lines, "\n"),
  }
end

return {
  name = "drawio",
  version = "0.2.0",
  description = "Inspect .drawio/.dio XML documents and export .fig pages to draw.io XML",
  capabilities = { "doc:read" },
  hooks = {
    exporters = { "drawio" },
  },
  commands = {
    inspect = {
      description = "Parse and summarize a .drawio/.dio XML file or inline content",
      run = run_inspect,
    },
    export = {
      description = "Export a .fig page hierarchy and layer geometry into .drawio XML",
      run = run_export,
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
    export = {
      description = "Export a .fig document page to .drawio (<mxfile>) XML",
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
        },
      },
      run = run_export,
    },
  },
}
