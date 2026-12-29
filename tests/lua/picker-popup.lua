local P = require("herdr-nvim.picker")

local target_win = vim.api.nvim_get_current_win()
local candidates = {
  { path = tmp("other.txt"), session = true },
  { path = tmp("hn.txt"), session = true },
}

-- A picker popup asks for the next UI even when a sidebar UI is already
-- attached. Simulate that attached UI, then fire UIEnter as the popup's
-- remote client would.
local original_list_uis = vim.api.nvim_list_uis
vim.api.nvim_list_uis = function()
  return { { width = 80, height = 24 } }
end
P.open({ candidates = vim.deepcopy(candidates), cwd = TMP, max_files = 20 }, { wait_for_next_ui = true })
vim.api.nvim_list_uis = original_list_uis
check(not P.is_open(), "wait_for_next_ui opened the picker before UIEnter")

vim.api.nvim_exec_autocmds("UIEnter", {})
vim.wait(200, function()
  return P.is_open()
end, 10)
check(P.is_open(), "picker did not open on UIEnter")
local current = vim.api.nvim_get_current_win()
check(vim.api.nvim_win_get_config(current).relative == "win", "picker prompt did not keep focus")
check(vim.api.nvim_win_get_height(current) == 1, "focused picker float is not the prompt")

local floats, popup_win = {}, nil
for _, win in ipairs(vim.api.nvim_list_wins()) do
  local config = vim.api.nvim_win_get_config(win)
  if config.relative ~= "" then
    table.insert(floats, win)
    check(config.relative == "win", "picker float is not window-relative: " .. config.relative)
    popup_win = popup_win or config.win
    check(config.win == popup_win, "picker floats disagree on their target window")
  end
end
check(#floats == 2, "expected prompt + list floats, got " .. #floats)
check(popup_win == target_win, "picker floats are not anchored to the popup window")

-- The selection opens in the window that belonged to the UI which just
-- attached, not whatever window was current before the picker.
vim.api.nvim_feedkeys(vim.api.nvim_replace_termcodes("<CR>", true, false, true), "x", false)
check(not P.is_open(), "picker still open after <CR>")
check(vim.api.nvim_get_current_win() == target_win, "selection did not use the popup's window")
check(
  vim.api.nvim_buf_get_name(vim.api.nvim_win_get_buf(target_win)) == tmp("other.txt"),
  "selection did not open other.txt"
)
pass("picker-popup waits for the next UI and opens in its window")