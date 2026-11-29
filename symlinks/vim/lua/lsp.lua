-- Native Neovim 0.11+ LSP configuration.
-- Registers lightweight configs for common servers and enables only those
-- whose executable is already available on PATH.

local M = {}

local function qmlls_command()
  if vim.fn.executable("qmlls") == 1 then
    return "qmlls"
  end
  return "qmlls6"
end

function M.servers()
  return {
    rust_analyzer = {
      cmd = { "rust-analyzer" },
      filetypes = { "rust" },
      root_markers = { "Cargo.toml", "rust-project.json", ".git" },
      settings = {
        ["rust-analyzer"] = {
          check = { command = "clippy" },
        },
      },
    },
    gopls = {
      cmd = { "gopls" },
      filetypes = { "go", "gomod", "gowork", "gotmpl" },
      root_markers = { "go.work", "go.mod", ".git" },
    },
    lua_ls = {
      cmd = { "lua-language-server" },
      filetypes = { "lua" },
      root_markers = { ".luarc.json", ".luarc.jsonc", ".luacheckrc", ".git" },
      settings = {
        Lua = {
          telemetry = { enable = false },
        },
      },
    },
    ruff = {
      cmd = { "ruff", "server" },
      filetypes = { "python" },
      root_markers = { "pyproject.toml", "ruff.toml", ".ruff.toml", ".git" },
    },
    basedpyright = {
      cmd = { "basedpyright-langserver", "--stdio" },
      filetypes = { "python" },
      root_markers = {
        "pyproject.toml",
        "pyrightconfig.json",
        "setup.py",
        "setup.cfg",
        "requirements.txt",
        ".git",
      },
    },
    qmlls = {
      cmd = { qmlls_command() },
      filetypes = { "qml", "qmljs" },
      root_markers = { ".qmlls.ini", "shell.qml", ".git" },
    },
  }
end

function M.setup()
  if vim.fn.has("nvim-0.11") ~= 1 then
    return
  end

  vim.diagnostic.config({
    severity_sort = true,
    signs = {
      text = {
        [vim.diagnostic.severity.ERROR] = "E",
        [vim.diagnostic.severity.WARN] = "W",
        [vim.diagnostic.severity.INFO] = "I",
        [vim.diagnostic.severity.HINT] = "H",
      },
    },
    virtual_text = {
      spacing = 2,
      prefix = ">",
    },
  })

  local group = vim.api.nvim_create_augroup("DotfilesLsp", { clear = true })
  vim.api.nvim_create_autocmd("LspAttach", {
    group = group,
    callback = function(args)
      local opts = { buffer = args.buf }
      vim.keymap.set("n", "gd", vim.lsp.buf.definition, opts)
      vim.keymap.set("n", "<leader>lf", function()
        vim.lsp.buf.format({ async = true })
      end, opts)
    end,
  })

  for name, config in pairs(M.servers()) do
    vim.lsp.config(name, config)
    if vim.fn.executable(config.cmd[1]) == 1 then
      vim.lsp.enable(name)
    end
  end
end

return M
