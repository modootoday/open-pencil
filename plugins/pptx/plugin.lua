-- OpenPencil PPTX exporter (enhanced deterministic builder).
-- Features: multi-slide decks, deck size normalized from frame bounds, roundRect geometry with `adj`,
-- fills + strokes (`a:ln`), multi-line text with `a:br`, paragraph alignment and line spacing.
local fmt, ins = string.format, table.insert

local EMU_PER_PX = 9525
local MIN_SLIDE_EMU, MAX_SLIDE_EMU = 914400, 51206400
local MAX_SLIDES = 50
local MAX_SHAPES = 400
local MAX_TEXT_BYTES = 8192

local ALIGN = { l = "l", left = "l", ctr = "ctr", center = "ctr", r = "r", right = "r", just = "just", justify = "just", justified = "just" }
local NODE_ALIGN = { LEFT = "l", CENTER = "ctr", RIGHT = "r", JUSTIFIED = "just" }

local NS = 'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
  .. 'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
  .. 'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"'
local XML_DECL = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
local REL_NS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
local PKG_REL_NS = "http://schemas.openxmlformats.org/package/2006/relationships"
local CT_PREFIX = "application/vnd.openxmlformats-officedocument."
local GROUP_PROPS = '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>'
  .. '<p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>'

local function is_blank(text)
  return type(text) ~= "string" or string.match(text, "^%s*$") ~= nil
end

local function is_finite(num)
  return type(num) == "number" and num == num and num ~= math.huge and num ~= -math.huge
end

local function clamp(value, lo, hi)
  if value < lo then return lo end
  if value > hi then return hi end
  return value
end

local function clamp01(value)
  local num = tonumber(value) or 0
  if not is_finite(num) then return 0 end
  return clamp(num, 0, 1)
end

local function to_byte(channel)
  return math.floor(clamp01(channel) * 255 + 0.5)
end

local function parse_non_negative_int(value, field_name)
  local num = tonumber(value)
  if num == nil or num < 0 or math.floor(num) ~= num then
    error(fmt("%s must be a non-negative integer", field_name))
  end
  return num
end

local function escape_xml(text)
  local s = string.gsub(tostring(text or ""), "[%z\1-\8\11\12\14-\31]", "")
  s = string.gsub(s, "&", "&amp;")
  s = string.gsub(s, '"', "&quot;")
  s = string.gsub(s, "'", "&apos;")
  s = string.gsub(s, "<", "&lt;")
  s = string.gsub(s, ">", "&gt;")
  return s
end

-- Returns an `a:solidFill` fragment for the first visible paint with a color, or nil.
local function solid_fill(paints)
  if type(paints) ~= "table" then return nil end
  for _, p in ipairs(paints) do
    if type(p) == "table" and p.visible ~= false and type(p.color) == "table" then
      local alpha = clamp01(p.opacity ~= nil and p.opacity or 1) * clamp01(p.color.a ~= nil and p.color.a or 1)
      if alpha > 0 then
        local c = p.color
        local hex = fmt("%02X%02X%02X", to_byte(c.r), to_byte(c.g), to_byte(c.b))
        if alpha >= 1 then
          return fmt('<a:solidFill><a:srgbClr val="%s"/></a:solidFill>', hex)
        end
        return fmt('<a:solidFill><a:srgbClr val="%s"><a:alpha val="%d"/></a:srgbClr></a:solidFill>', hex, math.floor(alpha * 100000 + 0.5))
      end
    end
  end
  return nil
end

local function unwrap_details(res)
  if type(res) ~= "table" then return {} end
  if type(res.nodes) == "table" then return res.nodes end
  return res
end

local function drawable_nodes(details)
  local out = {}
  for _, d in ipairs(details) do
    if type(d) == "table" and string.upper(tostring(d.kind or "")) ~= "CANVAS" and d.visible ~= false and type(d.bounds) == "table" then
      local b = d.bounds
      local x, y, w, h = tonumber(b.x), tonumber(b.y), tonumber(b.width), tonumber(b.height)
      local op = d.opacity ~= nil and tonumber(d.opacity) or 1
      if is_finite(x) and is_finite(y) and is_finite(w) and is_finite(h) and w > 0 and h > 0 and is_finite(op) and op > 0 then
        ins(out, { d = d, x = x, y = y, w = w, h = h })
        if #out >= MAX_SHAPES then break end
      end
    end
  end
  return out
end

local function union_bounds(items)
  local min_x, min_y, max_x, max_y
  for _, it in ipairs(items) do
    if min_x == nil or it.x < min_x then min_x = it.x end
    if min_y == nil or it.y < min_y then min_y = it.y end
    if max_x == nil or it.x + it.w > max_x then max_x = it.x + it.w end
    if max_y == nil or it.y + it.h > max_y then max_y = it.y + it.h end
  end
  if min_x == nil then return nil end
  return { x = min_x, y = min_y, w = max_x - min_x, h = max_y - min_y }
end

local function render_text_runs(chars, rpr)
  local parts = {}
  local first = true
  for line in string.gmatch(string.gsub(chars, "\r\n?", "\n") .. "\n", "(.-)\n") do
    if not first then ins(parts, "<a:br/>") end
    first = false
    if line ~= "" then
      ins(parts, fmt("<a:r>%s<a:t>%s</a:t></a:r>", rpr, escape_xml(line)))
    end
  end
  return table.concat(parts)
end

local function render_shape(id, item, view, default_align)
  local d = item.d
  local kind = string.upper(tostring(d.kind or ""))
  local scale = view.scale
  local off_x = math.floor((item.x - view.x) * scale * EMU_PER_PX)
  local off_y = math.floor((item.y - view.y) * scale * EMU_PER_PX)
  local ext_x = math.max(1, math.floor(item.w * scale * EMU_PER_PX))
  local ext_y = math.max(1, math.floor(item.h * scale * EMU_PER_PX))
  local xfrm = fmt('<a:xfrm><a:off x="%d" y="%d"/><a:ext cx="%d" cy="%d"/></a:xfrm>', off_x, off_y, ext_x, ext_y)
  local name = escape_xml((type(d.name) == "string" and d.name ~= "") and d.name or ("Shape " .. id))
  local fill = solid_fill(d.fills)
  local stroke = solid_fill(d.strokes)
  local text = type(d.text) == "table" and d.text or nil

  if kind == "TEXT" or (text ~= nil and not is_blank(text.characters)) then
    local chars = text and text.characters or d.name or ""
    if is_blank(chars) then return nil end
    if #chars > MAX_TEXT_BYTES then chars = string.sub(chars, 1, MAX_TEXT_BYTES) end
    local size_px = tonumber(text and text.font_size) or 14
    if not is_finite(size_px) or size_px < 1 then size_px = 14 end
    local sz = clamp(math.floor(size_px * scale * 75 + 0.5), 100, 400000)
    local face = (text and type(text.font_family) == "string" and text.font_family ~= "") and fmt('<a:latin typeface="%s"/>', escape_xml(text.font_family)) or ""
    local rpr = fmt('<a:rPr lang="en-US" sz="%d" dirty="0">%s%s</a:rPr>', sz, fill or '<a:solidFill><a:srgbClr val="0F172A"/></a:solidFill>', face)
    local algn = (text and NODE_ALIGN[string.upper(tostring(text.text_align_horizontal or ""))]) or default_align
    local line_px = tonumber(text and text.line_height)
    local spacing = ""
    if line_px ~= nil and is_finite(line_px) and line_px > 0 then
      spacing = fmt('<a:lnSpc><a:spcPts val="%d"/></a:lnSpc>', clamp(math.floor(line_px * scale * 75 + 0.5), 100, 400000))
    end
    return fmt(
      '<p:sp><p:nvSpPr><p:cNvPr id="%d" name="%s"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>'
        .. '<p:spPr>%s<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>'
        .. '<p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0" rtlCol="0" anchor="t"><a:noAutofit/></a:bodyPr><a:lstStyle/>'
        .. '<a:p><a:pPr algn="%s">%s</a:pPr>%s</a:p></p:txBody></p:sp>',
      id, name, xfrm, algn, spacing, render_text_runs(chars, rpr)
    )
  end

  if fill == nil and stroke == nil then return nil end
  local geom
  local radius = tonumber(d.corner_radius)
  if kind == "ELLIPSE" then
    geom = '<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>'
  elseif radius ~= nil and is_finite(radius) and radius > 0 then
    local adj = clamp(math.floor(radius / math.min(item.w, item.h) * 100000 + 0.5), 0, 50000)
    geom = fmt('<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val %d"/></a:avLst></a:prstGeom>', adj)
  else
    geom = '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>'
  end
  local line = "<a:ln><a:noFill/></a:ln>"
  if stroke ~= nil then
    local weight = tonumber(d.stroke_weight)
    if weight == nil or not is_finite(weight) or weight <= 0 then weight = 1 end
    line = fmt('<a:ln w="%d">%s</a:ln>', clamp(math.floor(weight * scale * EMU_PER_PX + 0.5), 1, 20116800), stroke)
  end
  return fmt(
    '<p:sp><p:nvSpPr><p:cNvPr id="%d" name="%s"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>'
      .. '<p:spPr>%s%s%s%s</p:spPr></p:sp>',
    id, name, xfrm, geom, fill or "<a:noFill/>", line
  )
end

local function render_slide(items, view, default_align)
  local shapes = {}
  for _, it in ipairs(items) do
    local xml = render_shape(#shapes + 2, it, view, default_align)
    if xml ~= nil then ins(shapes, xml) end
  end
  local xml = XML_DECL .. "<p:sld " .. NS .. "><p:cSld><p:spTree>" .. GROUP_PROPS .. table.concat(shapes) .. "</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"
  return xml, #shapes
end

local function rels(items)
  local parts = { XML_DECL, '<Relationships xmlns="', PKG_REL_NS, '">' }
  for _, r in ipairs(items) do
    ins(parts, fmt('<Relationship Id="%s" Type="%s/%s" Target="%s"/>', r[1], REL_NS, r[2], r[3]))
  end
  ins(parts, "</Relationships>")
  return table.concat(parts)
end

local THEME = XML_DECL .. '<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="OpenPencil"><a:themeElements>'
  .. '<a:clrScheme name="OpenPencil"><a:dk1><a:srgbClr val="0F172A"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="1E293B"/></a:dk2><a:lt2><a:srgbClr val="F1F5F9"/></a:lt2>'
  .. '<a:accent1><a:srgbClr val="4F46E5"/></a:accent1><a:accent2><a:srgbClr val="0EA5E9"/></a:accent2><a:accent3><a:srgbClr val="10B981"/></a:accent3><a:accent4><a:srgbClr val="F59E0B"/></a:accent4>'
  .. '<a:accent5><a:srgbClr val="EF4444"/></a:accent5><a:accent6><a:srgbClr val="8B5CF6"/></a:accent6><a:hlink><a:srgbClr val="2563EB"/></a:hlink><a:folHlink><a:srgbClr val="7C3AED"/></a:folHlink></a:clrScheme>'
  .. '<a:fontScheme name="OpenPencil"><a:majorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme>'
  .. '<a:fmtScheme name="OpenPencil"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst>'
  .. '<a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>'
  .. '<a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>'
  .. '<a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme>'
  .. '</a:themeElements></a:theme>'

local MASTER = XML_DECL .. "<p:sldMaster " .. NS .. '><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>' .. GROUP_PROPS .. "</p:spTree></p:cSld>"
  .. '<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>'
  .. '<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>'

local LAYOUT = XML_DECL .. "<p:sldLayout " .. NS .. ' type="blank" preserve="1"><p:cSld name="Blank"><p:spTree>' .. GROUP_PROPS
  .. "</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"

local function build_entries(slides, slide_w, slide_h)
  local n = #slides
  local overrides = {
    fmt('<Override PartName="/ppt/presentation.xml" ContentType="%spresentationml.presentation.main+xml"/>', CT_PREFIX),
    fmt('<Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="%spresentationml.slideMaster+xml"/>', CT_PREFIX),
    fmt('<Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="%spresentationml.slideLayout+xml"/>', CT_PREFIX),
    fmt('<Override PartName="/ppt/theme/theme1.xml" ContentType="%stheme+xml"/>', CT_PREFIX),
  }
  local sld_ids, pres_rels = {}, { { "rId1", "slideMaster", "slideMasters/slideMaster1.xml" } }
  local slide_entries = {}
  for i, slide_xml in ipairs(slides) do
    ins(overrides, fmt('<Override PartName="/ppt/slides/slide%d.xml" ContentType="%spresentationml.slide+xml"/>', i, CT_PREFIX))
    ins(sld_ids, fmt('<p:sldId id="%d" r:id="rId%d"/>', 255 + i, i + 1))
    ins(pres_rels, { fmt("rId%d", i + 1), "slide", fmt("slides/slide%d.xml", i) })
    ins(slide_entries, { path = fmt("ppt/slides/slide%d.xml", i), content = slide_xml })
    ins(slide_entries, { path = fmt("ppt/slides/_rels/slide%d.xml.rels", i), content = rels({ { "rId1", "slideLayout", "../slideLayouts/slideLayout1.xml" } }) })
  end
  ins(pres_rels, { fmt("rId%d", n + 2), "theme", "theme/theme1.xml" })

  local entries = {
    { path = "[Content_Types].xml", content = XML_DECL .. '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>' .. table.concat(overrides) .. "</Types>" },
    { path = "_rels/.rels", content = rels({ { "rId1", "officeDocument", "ppt/presentation.xml" } }) },
    { path = "ppt/presentation.xml", content = XML_DECL .. "<p:presentation " .. NS .. ' saveSubsetFonts="1"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>' .. table.concat(sld_ids) .. fmt('</p:sldIdLst><p:sldSz cx="%d" cy="%d"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>', slide_w, slide_h) },
    { path = "ppt/_rels/presentation.xml.rels", content = rels(pres_rels) },
    { path = "ppt/slideMasters/slideMaster1.xml", content = MASTER },
    { path = "ppt/slideMasters/_rels/slideMaster1.xml.rels", content = rels({ { "rId1", "slideLayout", "../slideLayouts/slideLayout1.xml" }, { "rId2", "theme", "../theme/theme1.xml" } }) },
    { path = "ppt/slideLayouts/slideLayout1.xml", content = LAYOUT },
    { path = "ppt/slideLayouts/_rels/slideLayout1.xml.rels", content = rels({ { "rId1", "slideMaster", "../slideMasters/slideMaster1.xml" } }) },
    { path = "ppt/theme/theme1.xml", content = THEME },
  }
  for _, e in ipairs(slide_entries) do ins(entries, e) end
  return entries
end

local function select_pages(params, info)
  local total = tonumber(info.page_count) or #(info.pages or {})
  local selected = {}
  if params.pages ~= nil then
    if type(params.pages) ~= "table" then error("pages must be an array of page indexes") end
    for _, raw in ipairs(params.pages) do
      local idx = parse_non_negative_int(raw, "pages[]")
      if idx >= total then error(fmt("page %d is out of range (document has %d pages)", idx, total)) end
      ins(selected, idx)
    end
  else
    for idx = 0, total - 1 do ins(selected, idx) end
  end
  local limit = params.max_slides ~= nil and parse_non_negative_int(params.max_slides, "max_slides") or MAX_SLIDES
  limit = math.min(limit, MAX_SLIDES)
  while #selected > limit do table.remove(selected) end
  if #selected == 0 then error("no pages selected for export") end
  return selected
end

local function run_export(input)
  local params = input or {}
  local file = params.file
  if type(file) ~= "string" or is_blank(file) then error("missing required parameter: file") end
  local default_align = ALIGN[string.lower(tostring(params.align or "l"))]
  if default_align == nil then error("align must be one of: left, center, right, justify") end

  local info = openpencil.info(file)
  local pages = select_pages(params, info)

  -- Pass 1: collect drawable nodes and normalize the deck size from per-page frame bounds.
  local collected, deck_w, deck_h = {}, 0, 0
  for _, page in ipairs(pages) do
    local items = drawable_nodes(unwrap_details(openpencil.page_details(file, page, nil)))
    local box = union_bounds(items)
    if box ~= nil then
      deck_w = math.max(deck_w, box.w)
      deck_h = math.max(deck_h, box.h)
    end
    ins(collected, { items = items, box = box })
  end
  if deck_w <= 0 or deck_h <= 0 then deck_w, deck_h = 1280, 720 end
  local scale = 1
  local longest = math.max(deck_w, deck_h) * EMU_PER_PX
  if longest > MAX_SLIDE_EMU then scale = MAX_SLIDE_EMU / longest end
  local slide_w = clamp(math.floor(deck_w * scale * EMU_PER_PX + 0.5), MIN_SLIDE_EMU, MAX_SLIDE_EMU)
  local slide_h = clamp(math.floor(deck_h * scale * EMU_PER_PX + 0.5), MIN_SLIDE_EMU, MAX_SLIDE_EMU)

  -- Pass 2: render each page against its own frame origin.
  local slides, shape_count = {}, 0
  for _, entry in ipairs(collected) do
    local view = { x = entry.box and entry.box.x or 0, y = entry.box and entry.box.y or 0, scale = scale }
    local xml, shapes = render_slide(entry.items, view, default_align)
    ins(slides, xml)
    shape_count = shape_count + shapes
  end

  local base = string.match(file, "([^/\\]+)$") or "presentation"
  base = string.gsub(base, "%.[%w_-]+$", "")
  return {
    file = file,
    filename = base .. ".pptx",
    mime = "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    slide_count = #slides,
    shape_count = shape_count,
    slide_width_emu = slide_w,
    slide_height_emu = slide_h,
    encoding = "base64",
    data = openpencil.zip_bundle(build_entries(slides, slide_w, slide_h)),
  }
end

local INPUT_SCHEMA = {
  type = "object",
  required = { "file" },
  properties = {
    file = { type = "string", description = "Path to the .fig document within workspace root" },
    pages = { type = "array", items = { type = "integer", minimum = 0 }, description = "0-based page indexes to export (default: all pages)" },
    align = { type = "string", enum = { "left", "center", "right", "justify" }, default = "left", description = "Default paragraph alignment for text nodes" },
    max_slides = { type = "integer", minimum = 1, maximum = MAX_SLIDES, description = "Maximum number of slides to emit" },
  },
}

return {
  name = "pptx",
  version = "0.1.0",
  description = "Export .fig pages as an OOXML .pptx deck with rounded rectangles, strokes, and aligned multi-line text",
  capabilities = { "doc:read" },
  hooks = {
    exporters = { "pptx" },
  },
  commands = {
    export = { description = "Export .fig pages into a base64 .pptx archive", run = run_export },
  },
  tools = {
    export_pptx = {
      description = "Export .fig pages as a base64-encoded PowerPoint .pptx deck (deck size normalized from frame bounds)",
      input_schema = INPUT_SCHEMA,
      run = run_export,
    },
  },
}
