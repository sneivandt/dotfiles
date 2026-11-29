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
    bashls = {
      cmd = { "bash-language-server", "start" },
      filetypes = { "bash", "sh" },
      root_markers = { ".git" },
    },
    taplo = {
      cmd = { "taplo", "lsp", "stdio" },
      filetypes = { "toml" },
      root_markers = { ".taplo.toml", "taplo.toml", ".git" },
    },
    jsonls = {
      cmd = { "vscode-json-language-server", "--stdio" },
      filetypes = { "json", "jsonc" },
      root_markers = { ".git" },
    },
    yamlls = {
      cmd = { "yaml-language-server", "--stdio" },
      filetypes = { "yaml", "yaml.docker-compose", "yaml.gitlab" },
      root_markers = { ".git" },
      settings = {
        redhat = {
          telemetry = { enabled = false },
        },
      },
    },
    ts_ls = {
      cmd = { "typescript-language-server", "--stdio" },
      filetypes = { "javascript", "javascriptreact", "typescript", "typescriptreact" },
      root_markers = { "tsconfig.json", "jsconfig.json", "package.json", ".git" },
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
      local buf = args.buf
      local opts = { buffer = buf }
      vim.keymap.set("n", "gd", vim.lsp.buf.definition, opts)
      vim.keymap.set("n", "<leader>lf", function()
        vim.lsp.buf.format({ async = true })
      end, opts)
      vim.keymap.set("n", "<leader>d", vim.diagnostic.open_float, opts)
      vim.keymap.set("n", "<leader>q", vim.diagnostic.setloclist, opts)

      local client_id = args.data and args.data.client_id
      local client = client_id and vim.lsp.get_client_by_id(client_id)
      if not client then
        return
      end

      if vim.lsp.completion and client:supports_method("textDocument/completion", buf) then
        vim.lsp.completion.enable(true, client.id, buf, { autotrigger = true })
        vim.keymap.set("i", "<C-Space>", vim.lsp.completion.get, opts)
      end

      if vim.lsp.inlay_hint and client:supports_method("textDocument/inlayHint", buf) then
        vim.keymap.set("n", "<leader>lh", function()
          local enabled = vim.lsp.inlay_hint.is_enabled({ bufnr = buf })
          vim.lsp.inlay_hint.enable(not enabled, { bufnr = buf })
        end, opts)
      end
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
