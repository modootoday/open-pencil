return {
  name = "hello",
  version = "0.2.0",
  description = "Example OpenPencil Lua 5.4 plugin",
  capabilities = { "doc:read" },
  commands = {
    summary = {
      description = "Return supported formats summary",
      run = function(input)
        return {
          plugin = "hello",
          formats = openpencil.formats(),
          note = input and input.note or nil,
        }
      end,
    },
  },
  tools = {
    summary = {
      description = "Return supported formats summary via MCP",
      input_schema = {
        type = "object",
        properties = {
          note = { type = "string" },
        },
      },
      run = function(args)
        return {
          plugin = "hello",
          formats = openpencil.formats(),
          note = args and args.note or nil,
        }
      end,
    },
  },
}
